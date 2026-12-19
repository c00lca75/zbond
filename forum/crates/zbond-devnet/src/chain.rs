//! Replay core shared by the leader (restart), observers and `zbond-verify`: applies certified blocks
//! with full checks (certificate, envelope signatures, STF, roots, block hash) and, optionally, the
//! validator rule A-9.1 (header Zcash fields against the own treasury scan).

use std::collections::{BTreeMap, BTreeSet};

use zbond_gov_core::cbor::Value;
use zbond_gov_core::state::{Id, MsgId};
use zbond_gov_core::stf::{zk, Envelope, ZcIn, T_PROPOSAL, T_VOTE_COMMIT, T_VOTE_ENC};
use zbond_gov_core::{
    apply_msg, begin_block, block_hash, finish_block, verify_envelope_sig, Genesis, State,
};
use zbond_gov_zcash::{Observed, Observer, TreasuryView, ZcFields};

use crate::block::{verify_cert, Block};
use crate::util::code_name;

/// Client-side metadata of a proposal (from its message; not part of the state).
#[derive(Clone, Debug, Default)]
pub struct PropMeta {
    pub title: String,
    pub body: String,
    pub watch: Option<String>,
}

pub struct Chain {
    pub g: Genesis,
    pub cid: [u8; 32],
    pub st: State,
    pub blocks: Vec<Block>,
    /// `(block_hash, state_root)` per height (index = height − 1).
    pub roots: Vec<([u8; 32], [u8; 32])>,
    pub obs: Observer,
    pub meta: BTreeMap<MsgId, PropMeta>,
    /// Height at which each identity first appeared in the state (0 = genesis). Read-only index
    /// for the dashboard; not part of the state.
    pub id_since: BTreeMap<Id, u64>,
    /// Treasury inputs reported by block headers, in order: `(block height, input)`.
    pub zc_inflows: Vec<(u64, ZcIn)>,
    /// Treasury output (`zk`) → type of the message that used it as a fee or bond (`fee_ref`).
    pub fee_use: BTreeMap<[u8; 34], u64>,
    /// Heights of blocks that emitted a §9 event (`ProposalResult`, `SpendApproved`, `SpendRejected`, `SpendDone`):
    /// the event anchors of §10 p. 4 (see [`crate::anchor`]). Derived from the state, so every replay agrees.
    pub events: BTreeSet<u64>,
}

/// Did the block that turned `before` into `after` emit a §9 event? A proposal's `result` became non-zero
/// (`ProposalResult`), or a pending spend's `status` became non-zero or changed (`SpendApproved` = 1,
/// `SpendDone` = 2, `SpendRejected` = 3). A new proposal (result 0) or a new pending spend in status 0 is not an event.
pub fn has_event(before: &State, after: &State) -> bool {
    let result = |s: &State, pid| s.props.get(pid).map_or(0, |p| p.result);
    let status = |s: &State, pid| s.pending.get(pid).map_or(0, |p| p.status);
    after
        .props
        .keys()
        .any(|pid| result(after, pid) != 0 && result(before, pid) != result(after, pid))
        || after
            .pending
            .keys()
            .any(|pid| status(after, pid) != 0 && status(before, pid) != status(after, pid))
}

/// Zcash scan start height of the devnet treasury (mock "birthday").
// SPEC-AMBIGUITY: genesis has no Zcash birthday height for the treasury scan; the observer starts
// at 0 for the mock. The real view (`zcreal`) starts at the birthday from `treasury.public.json`; a validator
// with a later birthday than the leader would miss outputs and reject the leader's header (`Omitted`).
pub const ZC_SCAN_START: u64 = 0;

fn t_idx(v: &Value) -> Option<u16> {
    v.as_uint().and_then(|i| u16::try_from(i).ok())
}

pub fn zc_fields(b: &Block) -> ZcFields {
    ZcFields {
        zc_tip: b.header.zc_tip,
        zc_in: b.header.zc_in.clone(),
        zc_spent: b.header.zc_spent.clone(),
    }
}

impl Chain {
    pub fn new(g: Genesis) -> Chain {
        let st = State::genesis(&g);
        let id_since = st.ids.keys().map(|id| (*id, 0)).collect();
        Chain {
            cid: g.chain_id(),
            st,
            g,
            blocks: vec![],
            roots: vec![],
            obs: Observer::new(ZC_SCAN_START),
            meta: BTreeMap::new(),
            id_since,
            zc_inflows: vec![],
            fee_use: BTreeMap::new(),
            events: BTreeSet::new(),
        }
    }

    pub fn height(&self) -> u64 {
        self.st.height
    }

    pub fn tip_hash(&self) -> [u8; 32] {
        self.st.prev_hash
    }

    /// Applies a certified block with all checks. With `zc = Some(view)` (the mock chain's view of the treasury
    /// or the real testnet/regtest view), also checks the header's Zcash fields against the own scan (A-9.1)
    /// and advances the observer.
    pub fn apply_checked(&mut self, b: Block, zc: Option<&dyn TreasuryView>) -> Result<(), String> {
        let h = b.header.height;
        verify_cert(&self.g, &b).map_err(|e| format!("block {h}: {e}"))?;
        let conf = self.g.params.zc_conf;
        let found = match zc {
            Some(view) => Some(
                self.obs
                    .check(&view, conf, &zc_fields(&b))
                    .map_err(|e| format!("block {h}: zc header mismatch: {e:?}"))?,
            ),
            None => None,
        };
        let mut s = self.st.clone();
        begin_block(
            &mut s,
            &self.g,
            h,
            b.header.prev,
            b.header.zc_tip,
            &b.header.zc_in,
            &b.header.zc_spent,
        )
        .map_err(|c| format!("block {h}: header rejected {} (0x{c:04X})", code_name(c)))?;
        for (i, m) in b.msgs.iter().enumerate() {
            if !verify_envelope_sig(&s, &self.cid, m) {
                return Err(format!("block {h}: message #{i}: invalid hybrid signature"));
            }
            apply_msg(&mut s, &self.g, m).map_err(|c| {
                format!(
                    "block {h}: message #{i} rejected {} (0x{c:04X})",
                    code_name(c)
                )
            })?;
        }
        let got = finish_block(&mut s);
        if got.msgs_root != b.header.msgs_root {
            return Err(format!("block {h}: msgs_root mismatch"));
        }
        if got.state_root != b.header.state_root {
            return Err(format!("block {h}: state_root mismatch"));
        }
        if got != b.header {
            return Err(format!("block {h}: header/block_hash mismatch"));
        }
        self.commit(b, s, zc.map(|z| (z, found.unwrap_or_default())));
        Ok(())
    }

    /// Records an applied block (state already computed).
    pub fn commit(&mut self, b: Block, s: State, zc: Option<(&dyn TreasuryView, Vec<Observed>)>) {
        if let Some((view, found)) = zc {
            self.obs
                .accept(&view, self.g.params.zc_conf, &zc_fields(&b), &found);
        }
        for m in &b.msgs {
            self.index_msg(m);
        }
        let h = b.header.height;
        for id in s.ids.keys() {
            self.id_since.entry(*id).or_insert(h);
        }
        self.zc_inflows
            .extend(b.header.zc_in.iter().map(|z| (h, z.clone())));
        if has_event(&self.st, &s) {
            self.events.insert(h);
        }
        self.st = s;
        self.roots
            .push((block_hash(&b.header), b.header.state_root));
        self.blocks.push(b);
    }

    fn index_msg(&mut self, m: &[u8]) {
        let Ok(env) = Envelope::from_cbor(m) else {
            return;
        };
        // `fee_ref` field of the body (only messages of an applied block are indexed).
        let fee_field = match env.typ {
            T_PROPOSAL => 5,
            T_VOTE_COMMIT => 3,
            T_VOTE_ENC => 4,
            _ => u64::MAX,
        };
        let fr = env
            .body
            .as_map()
            .and_then(|m| m.iter().find(|(k, _)| k.as_uint() == Some(fee_field)))
            .and_then(|(_, v)| v.as_array());
        if let Some([t, i, _]) = fr {
            if let (Some(t), Some(i)) = (t.as_bytes_n::<32>(), t_idx(i)) {
                self.fee_use.insert(zk(&t, i), env.typ);
            }
        }
        if env.typ != T_PROPOSAL {
            return;
        }
        let mut meta = PropMeta::default();
        if let Some(map) = env.body.as_map() {
            for (k, v) in map {
                match (k.as_uint(), v) {
                    (Some(1), Value::Text(t)) => meta.title = t.clone(),
                    (Some(2), Value::Text(t)) => meta.body = t.clone(),
                    (Some(6), Value::Text(t)) => meta.watch = Some(t.clone()),
                    _ => {}
                }
            }
        }
        self.meta.insert(env.msg_id(&self.cid), meta);
    }
}
