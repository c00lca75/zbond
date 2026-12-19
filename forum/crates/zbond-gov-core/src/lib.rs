//! `zbond-gov-core`: STF-50G governance slice (devnet) — deterministic state transition, encrypted
//! ballots (exp-ElGamal on Pallas with CDS proofs), threshold tally with DLEQ, treasury payout
//! decisions. Spec: `docs/spec/state-transition/50-governance.md`. Integers only, no IO.

#![forbid(unsafe_code)]

pub mod ballot;
pub mod cbor;
pub mod censor;
pub mod codes;
pub mod escrow;
pub mod group;
pub mod hash;
pub mod log;
pub mod memo;
pub mod rep;
pub mod sig;
pub mod state;
pub mod stf;

pub use codes::*;
pub use sig::verify_envelope_sig;
pub use state::{chain_id, state_root, Genesis, State};
pub use stf::{
    apply_block, apply_msg, begin_block, block_hash, finish_block, msgs_root, Envelope, Header,
    ZcIn,
};

#[cfg(all(test, feature = "pq-sig"))]
pub(crate) mod test_support {
    use crate::state::*;
    pub fn empty_state() -> State {
        State {
            height: 0,
            zc_tip: 0,
            ids: Default::default(),
            ncommits: Default::default(),
            names: Default::default(),
            id_name: Default::default(),
            balances: Default::default(),
            zc_pool: Default::default(),
            props: Default::default(),
            ballots: Default::default(),
            pending: Default::default(),
            treasury: Default::default(),
            seen: Default::default(),
            escrows: Default::default(),
            arbs: Default::default(),
            seal_wait: Default::default(),
            seat_keys: Default::default(),
            zkrep: Default::default(),
            censor: Default::default(),
            logs: Default::default(),
            prev_hash: [0; 32],
            open: None,
        }
    }
}
