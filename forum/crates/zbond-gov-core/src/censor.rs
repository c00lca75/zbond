//! А-100 (`37` §5.2, §5.4, §9 `CensorshipProof`): a validator's receipt that it took a message, plus the message, is a
//! proof of censorship once the message is still out of the chain `CENSOR_WAIT` blocks later. The proof is itself a
//! message: anyone may post it, and applying it **includes the withheld message** (it must still be valid) and records
//! the fault against the validator's seat (state field 18). So holding back a message costs the censor a public
//! record, and the message goes in anyway the moment any one honest path carries the proof (another validator, or
//! later the Zcash `FORCE` channel, §5.5).

use std::collections::BTreeMap;

use crate::cbor::Value;
use crate::codes::*;
use crate::sig::{verify_ed25519, verify_mldsa87, ED_SIG_LEN, MLDSA_SIG_LEN};
use crate::state::{identity_id, Genesis, State};
use crate::stf::Envelope;

/// `CensorshipProof` (variant 0 of `37` §9: one receipt).
pub const T_CENSOR_PROOF: u64 = 0x0141;
/// Blocks after the receipt's height before a message still out of the chain is withheld (as a forced one, §5.5).
pub const CENSOR_WAIT: u64 = 20;

/// Per validator seat: `(proven faults, height of the last one)`. State field 18, encoded only when non-empty.
pub type CensorFaults = BTreeMap<u64, (u64, u64)>;

pub fn faults_value(f: &CensorFaults) -> Value {
    Value::Map(
        f.iter()
            .map(|(seat, (n, last))| {
                (
                    Value::Uint(*seat),
                    Value::Array(vec![Value::Uint(*n), Value::Uint(*last)]),
                )
            })
            .collect(),
    )
}

/// What a validator signs when it takes a message into its mempool.
pub fn receipt_message(cid: &[u8; 32], msg_id: &[u8; 32], height: u64) -> [u8; 32] {
    crate::hash::h_parts("ZKF_TxReceipt_v1", &[cid, msg_id, &height.to_be_bytes()])
}

/// The receipt verifies under the genesis keys of the validator in `seat`.
pub fn receipt_ok(
    g: &Genesis,
    msg_id: &[u8; 32],
    height: u64,
    seat: u64,
    ed_sig: &[u8],
    mldsa_sig: &[u8],
) -> bool {
    let Some(vid) = g.validators.get(seat as usize) else {
        return false;
    };
    let Some((ed, ml)) = g.ids.iter().find(|(e, m)| identity_id(e, m) == *vid) else {
        return false;
    };
    let m = receipt_message(&g.chain_id(), msg_id, height);
    ed_sig.len() == ED_SIG_LEN
        && mldsa_sig.len() == MLDSA_SIG_LEN
        && verify_ed25519(ed, &m, ed_sig)
        && verify_mldsa87(ml, &m, mldsa_sig)
}

/// Body `{0: env, 1: height, 2: seat, 3: ed_sig, 4: mldsa_sig}`.
pub struct Proof {
    pub env: Vec<u8>,
    pub height: u64,
    pub seat: u64,
    pub ed_sig: Vec<u8>,
    pub mldsa_sig: Vec<u8>,
}

impl Proof {
    pub fn to_value(&self) -> Value {
        Value::umap(vec![
            (0, Value::bytes(&self.env)),
            (1, Value::Uint(self.height)),
            (2, Value::Uint(self.seat)),
            (3, Value::bytes(&self.ed_sig)),
            (4, Value::bytes(&self.mldsa_sig)),
        ])
    }
}

/// The rule: receipt valid, waited long enough, message not in the chain, message valid now (its own signature and
/// its own rules). Then the message is applied and the seat gets the fault.
pub fn apply(s: &mut State, g: &Genesis, p: Proof) -> Result<(), u16> {
    let cid = g.chain_id();
    let inner = Envelope::from_cbor(&p.env).map_err(|_| E_CENSOR_INNER)?;
    if inner.typ == T_CENSOR_PROOF {
        return Err(E_CENSOR_INNER); // no proofs of proofs: one level, bounded work
    }
    let id = inner.msg_id(&cid);
    if s.seen.contains_key(&id) {
        return Err(E_CENSOR_INCLUDED);
    }
    if s.height < p.height.saturating_add(CENSOR_WAIT) {
        return Err(E_CENSOR_EARLY);
    }
    if !receipt_ok(g, &id, p.height, p.seat, &p.ed_sig, &p.mldsa_sig) {
        return Err(E_CENSOR_RECEIPT);
    }
    if !crate::sig::verify_envelope_sig(s, &cid, &p.env) {
        return Err(E_CENSOR_INNER);
    }
    crate::stf::apply_msg(s, g, &p.env).map_err(|_| E_CENSOR_INNER)?;
    let h = s.height;
    let e = s.censor.entry(p.seat).or_insert((0, 0));
    e.0 += 1;
    e.1 = h;
    Ok(())
}
