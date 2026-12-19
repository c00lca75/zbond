//! # zbond-deal-chat — DC-1 deal chat
//!
//! Post-quantum buyer/seller messaging bound to a deal (`docs/spec/deal-chat/DC-1.md`):
//! hybrid KEM handshake (ML-KEM-1024 + X25519), per-direction key chains, committing AEAD
//! envelopes with hybrid signatures (Ed25519 + ML-DSA-87), two transcript hash chains with acks,
//! co-signed `TranscriptAnchor`s, and disclosure to a juror after a finalized dispute.
//!
//! No `unsafe`; parsing of attacker input never panics.

#![forbid(unsafe_code)]

#[doc(hidden)]
pub mod cbor;
pub mod disclose;
pub mod error;
pub mod escrow;
pub mod handshake;
pub mod keys;
pub mod prim;
pub mod profile;
pub mod seal;
pub mod session;
pub mod typed;

pub use disclose::{disclose, juror_open, merge, DisputeGate, MockGate, Transcript, TranscriptMsg};
pub use error::DcError;
pub use handshake::{handshake_peek, handshake_recv, handshake_send};
pub use keys::{addr_cert, identity_id, verify_addr_cert, HybridSig, Party, PartyPublic, SigKeys};
pub use session::{is_envelope, AnchorInfo, Delivered, Received, Session};
