//! zbondd's own replay of the forum chain (А-60.1, `docs/architecture/55-web-only-client.md` §6c).
//!
//! The deal escrow with a sealed arbiter seat (D-84) needs facts from the forum chain: the validators' KEM keys in
//! effect (where the arbiter's key piece is sealed to), whether both seals are on chain and how many validator seats
//! acked them (the deposit gate, А-31.2). zbondd does not take the node's word for them: it pins the forum genesis in its
//! home on first contact (a node serving another chain later is refused), fetches the certified blocks and applies each
//! one with [`zbond_devnet::chain::Chain::apply_checked`] (validator certificate, every envelope's hybrid signature, the
//! STF, the roots and the block hash). The node can withhold blocks (the deal waits) but cannot invent a fact.
//!
//! zbondd also posts its own messages there (`IdRegister`, `EscrowSeal`), signed by the zbondd identity key: the chat
//! [`Party`] key is the chain's `HybridKey` (Ed25519 + ML-DSA-87 over `H("ZKF_SliceSig_v1", MsgId)`, the same `ID`).

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use zbond_deal_chat::keys::Party;
use zbond_devnet::block::Block;
use zbond_devnet::chain::Chain;
use zbond_gov_core::cbor::Value;
use zbond_gov_core::sig::sig_message;
use zbond_gov_core::stf::{unsigned_envelope, Envelope, T_ID_REGISTER};
use zbond_gov_core::Genesis;

use crate::node::{self, MsgState, NodeCfg};

/// The genesis zbondd replays from (canonical bytes) and its pinned `chain_id` (hex), in the zbondd home.
pub const GENESIS_FILE: &str = "forum-genesis.cbor";
pub const PIN_FILE: &str = "forum-genesis.pin";
/// Blocks asked per request (halved on a too-large answer).
const BLOCKS_PER_CALL: u64 = 200;
/// Requests per sync at most (a long chain is caught up over several syncs).
const CALLS_PER_SYNC: usize = 40;
/// Blocks applied per sync at most. Each block is checked in full (certificate, signatures, STF, roots): about 20 ms
/// in the browser. A long catch-up after sign-in is spread over several syncs, so the chats, the deal list and every
/// other call keep answering meanwhile (the browser engine runs one call at a time).
#[cfg(target_arch = "wasm32")]
const APPLY_PER_SYNC: usize = 120;
#[cfg(not(target_arch = "wasm32"))]
const APPLY_PER_SYNC: usize = 8000;
/// A sync is reused this long.
const SYNC_GAP: Duration = Duration::from_millis(500);

struct Inner {
    chain: Option<Chain>,
    synced: Option<Instant>,
    /// The node served something the own replay refused, or another genesis: permanent for this run.
    broken: Option<String>,
}

/// The forum chain as this zbondd sees it.
pub struct Forum {
    cfg: NodeCfg,
    dir: PathBuf,
    st: Mutex<Inner>,
}

fn perr(e: node::ProxyError) -> String {
    e.message()
}

impl Forum {
    pub fn new(cfg: NodeCfg, home_dir: PathBuf) -> Forum {
        Forum {
            cfg,
            dir: home_dir,
            st: Mutex::new(Inner {
                chain: None,
                synced: None,
                broken: None,
            }),
        }
    }

    /// The genesis: from the home if pinned (and the node must serve the same one), else from the node, then pinned.
    /// The error says whether it is fatal (`true`: the node serves another chain than the pinned one) or worth a
    /// retry (`false`: the node cannot be reached or answered badly).
    fn load_genesis(&self) -> Result<Genesis, (bool, String)> {
        let gp = self.dir.join(GENESIS_FILE);
        let pp = self.dir.join(PIN_FILE);
        let from_node = node::get_genesis(&self.cfg).map_err(|e| (false, perr(e)))?;
        let g = Genesis::from_cbor(&from_node).map_err(|c| {
            (
                false,
                format!("forum genesis from the node does not parse (0x{c:04X})"),
            )
        })?;
        match std::fs::read_to_string(&pp) {
            Ok(pin) => {
                if pin.trim() != hex::encode(g.chain_id()) {
                    return Err((true, format!(
                        "the node serves another forum chain ({}…) than the one pinned in this zbondd home ({}…): refused",
                        &hex::encode(g.chain_id())[..16],
                        pin.trim().get(..16).unwrap_or("?")
                    )));
                }
                let mine =
                    std::fs::read(&gp).map_err(|e| (false, format!("{}: {e}", gp.display())))?;
                if mine != from_node {
                    return Err((
                        true,
                        "pinned forum genesis file differs from the node's".into(),
                    ));
                }
            }
            Err(_) => {
                zbond_chat::write_atomic(&gp, &from_node).map_err(|e| (false, e))?;
                zbond_chat::write_atomic(&pp, hex::encode(g.chain_id()).as_bytes())
                    .map_err(|e| (false, e))?;
            }
        }
        Ok(g)
    }

    /// (pinned chain_id, the node's chain_id), hex: for the "follow the new forum chain" question.
    pub fn pins(&self) -> Result<(Option<String>, String), String> {
        let from_node = node::get_genesis(&self.cfg).map_err(perr)?;
        let g = Genesis::from_cbor(&from_node)
            .map_err(|c| format!("forum genesis from the node does not parse (0x{c:04X})"))?;
        let pin = std::fs::read_to_string(self.dir.join(PIN_FILE))
            .ok()
            .map(|x| x.trim().to_string());
        Ok((pin, hex::encode(g.chain_id())))
    }

    /// Drops the pin and follows the chain the node serves now, if it is still `expect` (approved in the secure
    /// window: a node that switches chains is otherwise refused for good).
    pub fn repin(&self, expect: &str) -> Result<(), String> {
        let (_, now) = self.pins()?;
        if now != expect {
            return Err("the node changed its forum chain again: not switched".into());
        }
        let mut st = self.st.lock().unwrap();
        let _ = std::fs::remove_file(self.dir.join(PIN_FILE));
        let _ = std::fs::remove_file(self.dir.join(GENESIS_FILE));
        st.chain = None;
        st.synced = None;
        st.broken = None;
        Ok(())
    }

    /// Catches the own replay up with the node (at most every [`SYNC_GAP`]).
    pub fn sync(&self) -> Result<(), String> {
        let mut st = self.st.lock().unwrap();
        if let Some(e) = &st.broken {
            return Err(e.clone());
        }
        if st.synced.is_some_and(|t| t.elapsed() < SYNC_GAP) {
            return Ok(());
        }
        if st.chain.is_none() {
            match self.load_genesis() {
                Ok(g) => st.chain = Some(Chain::new(g)),
                // only a node that serves another chain than the pinned one breaks this home for good; a node that
                // is not up yet ("connection refused") is retried at the next sync
                Err((true, e)) => {
                    st.broken = Some(e.clone());
                    return Err(e);
                }
                Err((false, e)) => return Err(e),
            }
        }
        let c = st.chain.as_mut().expect("set");
        let mut limit = BLOCKS_PER_CALL;
        let mut applied = 0usize;
        for _ in 0..CALLS_PER_SYNC {
            if applied >= APPLY_PER_SYNC {
                break;
            }
            let from = c.height() + 1;
            let limit_now = limit.min((APPLY_PER_SYNC - applied) as u64).max(1);
            let (_, blocks) = match node::get_blocks(&self.cfg, from, limit_now) {
                Ok(x) => x,
                Err(node::ProxyError::TooLarge) if limit > 1 => {
                    limit = (limit / 2).max(1);
                    continue;
                }
                Err(e) => return Err(perr(e)),
            };
            if blocks.is_empty() {
                break;
            }
            for raw in blocks {
                let b = Block::from_cbor(&raw)
                    .map_err(|c| format!("block {from}+: does not parse (0x{c:04X})"))?;
                if b.header.height != c.height() + 1 {
                    let e = format!(
                        "the node sent block {} where {} was expected",
                        b.header.height,
                        c.height() + 1
                    );
                    return Err(e);
                }
                if let Err(e) = c.apply_checked(b, None) {
                    let e = format!("own replay REJECTED the node's chain: {e}");
                    st.broken = Some(e.clone());
                    return Err(e);
                }
                applied += 1;
            }
        }
        st.synced = Some(Instant::now());
        Ok(())
    }

    /// Runs `f` on the replayed chain after a sync.
    pub fn with<T>(&self, f: impl FnOnce(&Chain) -> T) -> Result<T, String> {
        self.sync()?;
        let st = self.st.lock().unwrap();
        Ok(f(st.chain.as_ref().ok_or("no forum chain yet")?))
    }

    /// `chain_id` of the forum chain (after a sync).
    pub fn chain_id(&self) -> Result<[u8; 32], String> {
        self.with(|c| c.cid)
    }

    /// Posts a signed envelope; checks that the node names it by the id this zbondd computed.
    pub fn submit(&self, env: &Envelope, cid: &[u8; 32]) -> Result<[u8; 32], String> {
        let bytes = env.to_cbor();
        let (id, receipt) = node::submit(&self.cfg, &bytes).map_err(perr)?;
        if id != env.msg_id(cid) {
            return Err("the node named the message by another id".into());
        }
        // А-99: keep the validator's signed receipt with the message itself; a receipt that does not verify is
        // worth nothing as proof, so it is not kept (the message still went out)
        if let Some(r) = receipt
            .as_ref()
            .and_then(|r| self.check_receipt(&id, env.typ, &bytes, r))
        {
            crate::censor::keep(&self.dir, r);
        }
        Ok(id)
    }

    /// Posts envelope bytes as they are (no receipt kept): `CensorshipProof` (А-100).
    pub fn submit_raw(&self, env: &[u8]) -> Result<[u8; 32], String> {
        node::submit(&self.cfg, env).map(|(id, _)| id).map_err(perr)
    }

    fn check_receipt(
        &self,
        id: &[u8; 32],
        typ: u64,
        env: &[u8],
        r: &serde_json::Value,
    ) -> Option<crate::censor::Receipt> {
        let height = r.get("height")?.as_u64()?;
        let sig = zbond_devnet::block::CertSig {
            seat: r.get("seat")?.as_u64()?,
            ed_sig: hex::decode(r.get("ed_sig")?.as_str()?).ok()?,
            mldsa_sig: hex::decode(r.get("mldsa_sig")?.as_str()?).ok()?,
        };
        let ok = self
            .with(|c| zbond_devnet::block::verify_receipt(&c.g, &c.cid, id, height, &sig))
            .unwrap_or(false);
        ok.then(|| crate::censor::Receipt {
            msg: hex::encode(id),
            typ,
            env: hex::encode(env),
            height,
            seat: sig.seat,
            ed_sig: hex::encode(&sig.ed_sig),
            mldsa_sig: hex::encode(&sig.mldsa_sig),
            at: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0),
        })
    }

    pub(crate) fn dir(&self) -> &std::path::Path {
        &self.dir
    }

    /// The node's word on a submitted message (advisory: the own replay decides).
    pub fn msg_state(&self, id: &[u8; 32]) -> Result<MsgState, String> {
        node::get_msg(&self.cfg, id).map_err(perr)
    }

    pub fn authority(&self) -> String {
        self.cfg.authority()
    }
}

/// A chain envelope signed by the zbondd identity: author = `Party::id()`, both signatures over
/// `H("ZKF_SliceSig_v1", MsgId)` exactly as `zbond_gov_core::sig::HybridKey::sign`.
pub fn sign_envelope(me: &Party, chain_id: &[u8; 32], typ: u64, body: Value) -> Envelope {
    let mut env = unsigned_envelope(typ, me.id(), body);
    let s = me.sign(&sig_message(&env.msg_id(chain_id)));
    env.ed_sig = s.ed.to_vec();
    env.mldsa_sig = s.mldsa;
    env
}

/// `IdRegister` of the zbondd identity (no fee, STF §4).
pub fn id_register(me: &Party, chain_id: &[u8; 32]) -> Envelope {
    let p = me.public();
    sign_envelope(
        me,
        chain_id,
        T_ID_REGISTER,
        Value::umap(vec![
            (0, Value::bytes(&p.sig.ed_pk)),
            (1, Value::bytes(&p.sig.mldsa_pk)),
        ]),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use zbond_gov_core::{apply_msg, begin_block, verify_envelope_sig, State};

    #[test]
    fn zbondd_identity_signs_chain_envelopes() {
        let (g, _) = zbond_devnet::keys::demo_genesis(
            "zbondd-forum-test",
            zbond_devnet::keys::demo_params(),
        )
        .unwrap();
        let cid = g.chain_id();
        let me = Party::from_seed(&[42; 32]);
        // the same ID formula on both sides
        let p = me.public();
        assert_eq!(
            me.id(),
            zbond_gov_core::state::identity_id(&p.sig.ed_pk, &p.sig.mldsa_pk)
        );
        // IdRegister: keys from the body; the chain's verifier accepts it and the author is the zbondd ID
        let reg = id_register(&me, &cid);
        assert_eq!(reg.author, me.id());
        let st0 = State::genesis(&g);
        assert!(verify_envelope_sig(&st0, &cid, &reg.to_cbor()));
        assert!(!verify_envelope_sig(&st0, &[7; 32], &reg.to_cbor()));
        // applied by the STF: the ID is now registered with the zbondd keys
        let mut st = st0.clone();
        begin_block(&mut st, &g, 1, g.chain_id(), 0, &[], &[]).unwrap();
        apply_msg(&mut st, &g, &reg.to_cbor()).unwrap();
        assert_eq!(
            st.ids.get(&me.id()),
            Some(&(p.sig.ed_pk, p.sig.mldsa_pk.clone()))
        );
        // any later envelope of the zbondd identity verifies against the state's keys
        let env = sign_envelope(
            &me,
            &cid,
            0x0100,
            Value::umap(vec![(0, Value::bytes(&[1; 32]))]),
        );
        assert!(verify_envelope_sig(&st, &cid, &env.to_cbor()));
        let mut bad = env.clone();
        bad.mldsa_sig[7] ^= 1;
        assert!(!verify_envelope_sig(&st, &cid, &bad.to_cbor()));
        let other = Party::from_seed(&[43; 32]);
        let mut forged = sign_envelope(&other, &cid, 0x0100, env.body.clone());
        forged.author = me.id();
        assert!(!verify_envelope_sig(&st, &cid, &forged.to_cbor()));
    }
}
