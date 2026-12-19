//! Devnet node: genesis + append-only block log in a data dir, mempool, leader block production
//! (timer outside), observer mode, and the in-process mock Zcash (journaled).

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};

use zbond_gov_core::sig::HybridKey;
use zbond_gov_core::state::MsgId;
use zbond_gov_core::stf::{Envelope, Header};
use zbond_gov_core::{apply_msg, begin_block, finish_block, memo, verify_envelope_sig, Genesis};

use crate::block::{need, sign_cert, split_log, Block};
use crate::chain::{zc_fields, Chain};
use crate::mockzc::{MockZcash, Op, OutReq};
use crate::util::E_SIG;
use crate::zcreal::{check_mode, RealZc};
use zbond_gov_zcash::{Observer, TreasuryView};

/// The treasury view of a node: the real one if attached, else the mock chain's view of `ufvk`.
pub fn view_of<'a>(
    zc: &'a MockZcash,
    real: &'a Option<RealZc>,
    ufvk: &'a str,
) -> Box<dyn TreasuryView + 'a> {
    match real {
        Some(r) => Box::new(&*r.view),
        None => Box::new(zc.view(ufvk)),
    }
}

/// Spec §10 p. 4: an anchor every `ANCHOR_EVERY` = 30 devnet blocks, plus one at every block with a §9 event
/// (§10 p. 4 addition, see [`anchor_due`]).
// А-30.10: genesis field 8 `anchor_every` carries the number (the demo genesis sets this constant); without it the
// node and the verifier take their `--anchor-every` flags.
// The mock sends a 0-zat output with memo `H("ZKF_Anchor_v1", …)` to the address string
// `Genesis.treasury.anchor_ivk`; real mode: a 0-zat output of the anchor wallet to itself (`zcreal::step2`).
pub const ANCHOR_EVERY: u64 = 30;

/// Is height `h` anchored (§10 p. 4 + addition)? Every multiple of `every` (`every = 0`: no periodic anchors) and
/// every block that emitted a §9 event (`Chain::events`).
pub fn anchor_due(chain: &Chain, h: u64, every: u64) -> bool {
    (every > 0 && h.is_multiple_of(every)) || chain.events.contains(&h)
}

/// Heights a verifier requires an anchor for: every event height, and every multiple of `every` up to the last
/// event. Nothing before the first event. Later periodic anchors are checked if present but not required (the
/// operator anchors asynchronously, the chain keeps growing).
pub fn anchors_required(chain: &Chain, every: u64) -> std::collections::BTreeSet<u64> {
    let mut r = chain.events.clone();
    if let (Some(&last), true) = (chain.events.last(), every > 0) {
        r.extend((1..=last / every).map(|k| k * every));
    }
    r
}
/// Mock Zcash height at devnet start.
pub const ZC_START_TIP: u64 = 1_000;

pub const GENESIS_FILE: &str = "genesis.cbor";
pub const BLOCKS_FILE: &str = "blocks.cbor";
pub const ZC_FILE: &str = "zc.jsonl";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MsgStatus {
    Pending,
    Included(u64),
    Rejected(u16),
}

#[derive(Clone, Debug)]
pub struct NodeCfg {
    pub anchor_every: u64,
    /// Mock Zcash blocks mined before each devnet block (the mock chain advances with the devnet).
    pub mine_per_block: u64,
    /// TEST ONLY (А-99, the walk's malicious leader): message types this leader takes, gives a receipt for, and then
    /// never puts in a block. Clients must notice and say so. Empty in every real run.
    pub censor_types: Vec<u64>,
}

impl Default for NodeCfg {
    fn default() -> Self {
        NodeCfg {
            anchor_every: ANCHOR_EVERY,
            mine_per_block: 1,
            censor_types: vec![],
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Role {
    Leader,
    /// Re-applies blocks fetched from a leader URL.
    Follower(String),
    /// Re-applies blocks from a data dir written by another process (read-only).
    ReadOnly,
}

pub struct Node {
    pub chain: Chain,
    pub zc: MockZcash,
    /// Real Zcash (testnet/regtest) view; `None` = the mock (default).
    pub real: Option<RealZc>,
    pub mempool: Vec<Vec<u8>>,
    pub results: BTreeMap<MsgId, MsgStatus>,
    pub keys: Vec<(u64, HybridKey)>,
    pub cfg: NodeCfg,
    pub role: Role,
    pub data_dir: Option<PathBuf>,
    /// Anchors this node published: `(height, txid)`.
    pub anchors: Vec<(u64, [u8; 32])>,
    /// Real mode with an anchor wallet attached: anchors not yet mined, `(height, memo hash)`, in height order.
    /// The anchor worker (`zcreal::step2::spawn_anchorer`) sends the head and pops it once mined. `None` = no
    /// anchoring in real mode.
    pub anchor_queue: Option<Vec<(u64, [u8; 32])>>,
    /// Bytes of the block log already applied (read-only mode).
    log_offset: usize,
}

impl Node {
    /// In-memory leader (tests).
    pub fn in_memory(g: Genesis, keys: Vec<(u64, HybridKey)>, cfg: NodeCfg) -> Node {
        Node {
            chain: Chain::new(g),
            zc: MockZcash::new(ZC_START_TIP),
            real: None,
            mempool: vec![],
            results: BTreeMap::new(),
            keys,
            cfg,
            role: Role::Leader,
            data_dir: None,
            anchors: vec![],
            anchor_queue: None,
            log_offset: 0,
        }
    }

    /// Initializes a data dir with a genesis (if absent) and opens it as leader; replays the log.
    pub fn open_leader(
        dir: &Path,
        genesis: Option<&[u8]>,
        keys: Vec<(u64, HybridKey)>,
        cfg: NodeCfg,
    ) -> Result<Node, String> {
        Self::open_leader_with(dir, genesis, keys, cfg, None)
    }

    /// Attaches the real view before any block is replayed: observer from the treasury birthday, no mock mining;
    /// anchors only through an anchor wallet (`anchor_queue`).
    fn attach_real(&mut self, real: Option<RealZc>) -> Result<(), String> {
        check_mode(&self.chain.g, real.is_some())?;
        if let Some(r) = real {
            self.chain.obs = Observer::new(r.birthday);
            self.cfg.mine_per_block = 0;
            self.real = Some(r);
        }
        Ok(())
    }

    /// [`Node::open_leader`] with an optional real Zcash view (`zbond-node --zcash lightwalletd=…`).
    pub fn open_leader_with(
        dir: &Path,
        genesis: Option<&[u8]>,
        keys: Vec<(u64, HybridKey)>,
        cfg: NodeCfg,
        real: Option<RealZc>,
    ) -> Result<Node, String> {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        let gp = dir.join(GENESIS_FILE);
        match (gp.exists(), genesis) {
            (false, Some(g)) => std::fs::write(&gp, g).map_err(|e| e.to_string())?,
            (true, Some(g)) if std::fs::read(&gp).map_err(|e| e.to_string())? != g => {
                return Err("data dir holds a different genesis".into())
            }
            (false, None) => return Err("no genesis in data dir (pass --genesis)".into()),
            _ => {}
        }
        let g = crate::keys::load_genesis(&gp)?;
        if g.params.zc_conf == 0 && real.is_none() {
            // The mock pays at the current tip; with zc_conf = 0 a payment made after the scan at the
            // same height would be skipped by the scan cursor forever.
            return Err("zc_conf must be >= 1 for the mock Zcash".into());
        }
        let n = g.n_validators();
        if (keys.len() as u64) < need(n) {
            return Err(format!(
                "leader has {} validator keys, needs {} to certify blocks",
                keys.len(),
                need(n)
            ));
        }
        let zc = MockZcash::open(&dir.join(ZC_FILE), ZC_START_TIP)?;
        let mut cfg = cfg;
        if let Some(n) = g.anchor_every {
            // А-30.10: the chain's own number wins over the flag, so the node and every verifier agree
            if cfg.anchor_every != n {
                eprintln!(
                    "zbond-node: genesis sets anchor_every = {n}; --anchor-every {} ignored",
                    cfg.anchor_every
                );
            }
            cfg.anchor_every = n;
        }
        let mut node = Node {
            zc,
            keys,
            cfg,
            data_dir: Some(dir.to_path_buf()),
            ..Node::in_memory(g, vec![], NodeCfg::default())
        };
        node.attach_real(real)?;
        node.reload_log()?;
        node.anchors = node.find_own_anchors();
        node.repair_anchors()?;
        Ok(node)
    }

    /// Opens a data dir written by a leader, read-only.
    pub fn open_readonly(dir: &Path) -> Result<Node, String> {
        Self::open_readonly_with(dir, None)
    }

    pub fn open_readonly_with(dir: &Path, real: Option<RealZc>) -> Result<Node, String> {
        let g = crate::keys::load_genesis(&dir.join(GENESIS_FILE))?;
        let mut node = Node {
            role: Role::ReadOnly,
            data_dir: Some(dir.to_path_buf()),
            ..Node::in_memory(g, vec![], NodeCfg::default())
        };
        node.attach_real(real)?;
        node.refresh()?;
        Ok(node)
    }

    /// Observer of a leader URL (genesis fetched from it).
    pub fn follower(g: Genesis, url: &str) -> Node {
        Node {
            role: Role::Follower(url.to_string()),
            ..Node::in_memory(g, vec![], NodeCfg::default())
        }
    }

    /// Observer with its own real Zcash view (re-checks the leader's `zc_*` against its own scan, A-9.1).
    pub fn follower_with(g: Genesis, url: &str, real: Option<RealZc>) -> Result<Node, String> {
        let mut n = Self::follower(g, url);
        n.attach_real(real)?;
        Ok(n)
    }

    fn reload_log(&mut self) -> Result<(), String> {
        let Some(dir) = &self.data_dir else {
            return Ok(());
        };
        let p = dir.join(BLOCKS_FILE);
        let bytes = if p.exists() {
            std::fs::read(&p).map_err(|e| e.to_string())?
        } else {
            vec![]
        };
        let blocks = split_log(&bytes[self.log_offset..])?;
        let ufvk = self.chain.g.treasury_ufvk.clone();
        for b in blocks {
            let id_list: Vec<MsgId> = b
                .msgs
                .iter()
                .filter_map(|m| Envelope::from_cbor(m).ok())
                .map(|e| e.msg_id(&self.chain.cid))
                .collect();
            let h = b.header.height;
            let view = view_of(&self.zc, &self.real, &ufvk);
            self.chain.apply_checked(b, Some(&*view))?;
            for id in id_list {
                self.results.insert(id, MsgStatus::Included(h));
            }
        }
        self.log_offset = bytes.len();
        Ok(())
    }

    /// Read-only mode: re-read the mock journal and new blocks from the data dir.
    pub fn refresh(&mut self) -> Result<(), String> {
        if self.role != Role::ReadOnly {
            return Ok(());
        }
        if self.real.is_none() {
            let dir = self.data_dir.clone().unwrap();
            let mut z = MockZcash::open(&dir.join(ZC_FILE), ZC_START_TIP)?;
            z.detach_journal();
            self.zc = z;
        }
        self.reload_log()
    }

    /// Follower: apply blocks fetched from the leader (`zc` = the leader's mock chain dump; ignored with a real
    /// view, which the follower queries itself).
    pub fn apply_remote(&mut self, blocks: Vec<Block>, zc: MockZcash) -> Result<usize, String> {
        if self.real.is_none() {
            self.zc = zc;
        }
        let ufvk = self.chain.g.treasury_ufvk.clone();
        let mut n = 0;
        for b in blocks {
            if b.header.height <= self.chain.height() {
                continue;
            }
            let ids: Vec<MsgId> = b
                .msgs
                .iter()
                .filter_map(|m| Envelope::from_cbor(m).ok())
                .map(|e| e.msg_id(&self.chain.cid))
                .collect();
            let h = b.header.height;
            let view = view_of(&self.zc, &self.real, &ufvk);
            self.chain.apply_checked(b, Some(&*view))?;
            for id in ids {
                self.results.insert(id, MsgStatus::Included(h));
            }
            n += 1;
        }
        Ok(n)
    }

    /// Queues an envelope. Returns its MsgId. Malformed envelopes are refused immediately.
    pub fn submit(&mut self, env: Vec<u8>) -> Result<MsgId, String> {
        if self.role != Role::Leader {
            return Err("not a leader: submit to the leader node".into());
        }
        let e =
            Envelope::from_cbor(&env).map_err(|c| format!("envelope decode error 0x{c:04X}"))?;
        let id = e.msg_id(&self.chain.cid);
        match self.results.get(&id) {
            Some(MsgStatus::Included(_)) | Some(MsgStatus::Pending) => return Ok(id),
            _ => {}
        }
        if self.mempool.len() >= 10_000 {
            return Err("mempool full".into());
        }
        self.results.insert(id, MsgStatus::Pending);
        self.mempool.push(env);
        Ok(id)
    }

    /// А-99: the receipt of a message this leader took (`37` §5.2): `(height, seat signature)`. A leader without keys
    /// gives none.
    pub fn receipt(&self, id: &MsgId) -> Option<(u64, crate::block::CertSig)> {
        let (seat, k) = self.keys.first()?;
        let h = self.chain.st.height;
        Some((
            h,
            crate::block::sign_receipt(k, *seat, &self.chain.cid, id, h),
        ))
    }

    /// Leader: produce, certify and append the next block. Messages failing the signature check or
    /// `apply_msg` are dropped (recorded as rejected), never make the block invalid.
    pub fn produce_block(&mut self) -> Result<Header, String> {
        if self.role != Role::Leader {
            return Err("not a leader".into());
        }
        if self.cfg.mine_per_block > 0 && self.real.is_none() {
            self.zc.exec(Op::Mine(self.cfg.mine_per_block))?;
        }
        let ufvk = self.chain.g.treasury_ufvk.clone();
        let Node {
            chain,
            zc,
            real,
            mempool,
            results,
            keys,
            cfg,
            ..
        } = self;
        let g = &chain.g;
        let conf = g.params.zc_conf;
        let view = view_of(zc, real, &ufvk);
        let (fields, _) = chain
            .obs
            .propose(&view, conf)
            .map_err(|e| format!("treasury view: {e:?}"))?;
        // Validator rule A-9.1: each signer re-checks the header against its own scan. In the
        // devnet all present keys share this process's view, so the check runs once.
        let found = chain
            .obs
            .check(&view, conf, &fields)
            .map_err(|e| format!("own scan disagrees: {e:?}"))?;
        drop(view);
        let mut s = chain.st.clone();
        let h = s.height + 1;
        let prev = s.prev_hash;
        begin_block(
            &mut s,
            g,
            h,
            prev,
            fields.zc_tip,
            &fields.zc_in,
            &fields.zc_spent,
        )
        .map_err(|c| format!("begin_block failed 0x{c:04X} (hook overflow?)"))?;
        let mut included = vec![];
        let mut held = vec![];
        for m in std::mem::take(mempool) {
            if !cfg.censor_types.is_empty()
                && Envelope::from_cbor(&m).is_ok_and(|e| cfg.censor_types.contains(&e.typ))
            {
                held.push(m); // the test censor: kept "pending" for ever
                continue;
            }
            let id = Envelope::from_cbor(&m).map(|e| e.msg_id(&chain.cid)).ok();
            let r = if !verify_envelope_sig(&s, &chain.cid, &m) {
                Err(E_SIG)
            } else {
                apply_msg(&mut s, g, &m)
            };
            match (r, id) {
                (Ok(id), _) => {
                    results.insert(id, MsgStatus::Included(h));
                    included.push(m);
                }
                (Err(c), Some(id)) => {
                    if results.get(&id) == Some(&MsgStatus::Pending) {
                        results.insert(id, MsgStatus::Rejected(c));
                    }
                }
                (Err(_), None) => {}
            }
        }
        *mempool = held;
        let header = finish_block(&mut s);
        let bh = zbond_gov_core::block_hash(&header);
        let cert = keys
            .iter()
            .map(|(seat, k)| sign_cert(k, *seat, &bh))
            .collect();
        let b = Block {
            header: header.clone(),
            msgs: included,
            cert,
        };
        debug_assert_eq!(zc_fields(&b), fields);
        if let Some(dir) = &self.data_dir {
            let mut f = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(dir.join(BLOCKS_FILE))
                .map_err(|e| e.to_string())?;
            f.write_all(&b.to_cbor()).map_err(|e| e.to_string())?;
            f.sync_data().map_err(|e| e.to_string())?;
        }
        let view = view_of(&self.zc, &self.real, &ufvk);
        self.chain.commit(b, s, Some((&*view, found)));
        drop(view);
        if anchor_due(&self.chain, h, self.cfg.anchor_every) {
            let m = memo::anchor(&self.chain.cid, h, &bh, &header.state_root);
            if self.real.is_none() {
                let addr = self.chain.g.anchor_ivk.clone();
                if let Some(tx) = self.zc.exec(Op::Pay(OutReq {
                    addr,
                    value: 0,
                    memo_hash: Some(m),
                }))? {
                    self.anchors.push((h, tx.txid));
                }
            } else if let Some(q) = &mut self.anchor_queue {
                q.push((h, m));
            }
        }
        Ok(header)
    }

    /// А-15.10: the block log and the mock Zcash journal are two files. A crash after a block is written and before
    /// its anchor reaches the mock journal left that anchor missing for good (the verifier then fails). On restart
    /// the mock leader sends every due anchor it does not find. Real mode keeps its queue in memory and finds no own
    /// anchors here, so it is left alone (its anchors are re-checked by the worker, А-30.6).
    fn repair_anchors(&mut self) -> Result<(), String> {
        if self.real.is_some() {
            return Ok(());
        }
        let have: std::collections::BTreeSet<u64> = self.anchors.iter().map(|x| x.0).collect();
        let due: Vec<(u64, [u8; 32])> = (1..=self.chain.height())
            .filter(|h| !have.contains(h) && anchor_due(&self.chain, *h, self.cfg.anchor_every))
            .map(|h| {
                let (bh, sr) = self.chain.roots[(h - 1) as usize];
                (h, memo::anchor(&self.chain.cid, h, &bh, &sr))
            })
            .collect();
        for (h, m) in due {
            let addr = self.chain.g.anchor_ivk.clone();
            if let Some(tx) = self.zc.exec(Op::Pay(OutReq {
                addr,
                value: 0,
                memo_hash: Some(m),
            }))? {
                eprintln!(
                    "zbond-node: anchor of devnet height {h} was missing after a restart; sent"
                );
                self.anchors.push((h, tx.txid));
            }
        }
        Ok(())
    }

    fn find_own_anchors(&self) -> Vec<(u64, [u8; 32])> {
        let mut out = vec![];
        for o in self.zc.observed(&self.chain.g.anchor_ivk) {
            for (i, (bh, sr)) in self.chain.roots.iter().enumerate() {
                let h = i as u64 + 1;
                if Some(memo::anchor(&self.chain.cid, h, bh, sr)) == o.memo_hash {
                    out.push((h, o.txid));
                }
            }
        }
        out
    }

    pub fn status_of(&self, id: &MsgId) -> Option<&MsgStatus> {
        self.results.get(id)
    }
}

impl MockZcash {
    /// Drops the journal path (read-only replicas must never write it).
    pub fn detach_journal(&mut self) {
        *self = MockZcash::from_json(&self.to_json()).expect("own dump parses");
    }
}
