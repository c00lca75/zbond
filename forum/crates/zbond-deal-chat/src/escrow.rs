//! Escrow over the deal chat (DC-1 §12, `kind = 6`): typed messages that carry a per-deal FROST 2-of-3 escrow
//! (buyer = seat 1, seller = seat 2, arbiter = seat 3) between three `zbondd` instances.
//!
//! This module is only the wire format: canonical CBOR bodies, their field rules and the hashes that name things.
//! The protocol (who sends what to whom, the DKG, the signer policy, the console approvals) lives in `zbondd`.
//! Key packages, commitments and signature shares are opaque byte strings here (FROST serialization).
//!
//! Every message travels inside an open DC-1 session, so its author, order and completeness come from the session.
//! The deal chat is strictly two-party; the arbiter therefore talks to each party over a separate **link session**
//! whose `deal32` is [`link_deal`] (the party is the session's "buyer" side, the arbiter its "seller" side).
//! Parsing never panics; every rule violation is `E_DC_ESCROW`.

use crate::cbor::{self, Value};
use crate::error::*;
use crate::prim::{aead_open, aead_seal, h, mac};

/// `kind` of an escrow message (§4.2 list, DC-1 §12).
pub const KIND_ESCROW: u64 = 6;

/// Largest PCZT piece per [`EscMsg::PcztChunk`] (the body map must stay ≤ 16 383 bytes, §4.2).
pub const MAX_CHUNK: usize = 12_288;
/// At most this many pieces per PCZT (768 KiB).
pub const MAX_CHUNKS: u64 = 64;
/// Largest Unified Address text.
pub const MAX_UA: usize = 512;
/// Largest serialized FROST DKG package.
pub const MAX_PKG: usize = 4096;
/// Largest serialized commitment / signature share, and the most of them per message (one per spend).
pub const MAX_ITEM: usize = 256;
pub const MAX_ITEMS: usize = 64;
/// Longest dispute reason (UTF-8 bytes).
pub const MAX_REASON: usize = 500;
/// `21·10^14` zatoshi.
pub const MAX_ZAT: u64 = 2_100_000_000_000_000;
/// D-100: the most a mainnet deal may hold (amount + the seller's collateral): 0.1 ZEC. Real money runs on code that
/// had no outside audit, so a deal can only lose this much. Every party checks it on the invite.
pub const MAINNET_DEAL_CAP_ZAT: u64 = 10_000_000;

pub const SEAT_BUYER: u8 = 1;
pub const SEAT_SELLER: u8 = 2;
pub const SEAT_ARBITER: u8 = 3;

/// Message type codes (field `0`).
pub mod ty {
    pub const INVITE: u64 = 1;
    pub const JOIN: u64 = 2;
    pub const DKG1: u64 = 3;
    pub const DKG2: u64 = 4;
    pub const SETUP_ACK: u64 = 5;
    pub const FUNDING: u64 = 6;
    pub const PCZT_CHUNK: u64 = 7;
    pub const OUTCOME_REQUEST: u64 = 8;
    pub const ROUND1: u64 = 9;
    pub const ROUND2: u64 = 10;
    pub const DONE: u64 = 11;
    pub const DISPUTE: u64 = 12;
    pub const RULING: u64 = 13;
    /// D-84 sealed seat (А-60.1): the two-dealer DKG of buyer and seller (`zbond-escrow-seal`).
    pub const SEAL_COMMIT: u64 = 14;
    pub const SEAL_REVEAL: u64 = 15;
    pub const SEAL_SHARE: u64 = 16;
    /// D-84 phase B (А-60.3): a party hands the drawn arbiter the public case; the arbiter's hybrid ruling.
    pub const SEALED_CASE: u64 = 17;
    pub const SEALED_RULING: u64 = 18;
}

/// Most attempts of the two-dealer DKG (each odd-ỹ group key starts a new attempt; ½ chance each).
pub const MAX_SEAL_ATTEMPTS: u64 = 64;
/// `Reveal` of `zbond-escrow-seal`: `C_i0 ‖ C_i1 ‖ R ‖ z` (4 × 32 bytes).
pub const SEAL_REVEAL_LEN: usize = 128;
/// A sealed `f_i(j)` (32-byte scalar + 16-byte tag).
pub const SEAL_SHARE_LEN: usize = 48;
/// ML-DSA-87 signature (FIPS 204) of a [`EscMsg::SealedRuling`].
pub const MLDSA87_SIG_LEN: usize = 4627;

/// What an escrow pays out (same codes as the escrow layer: release = 1, refund = 2, compensate = 3).
///
/// Wire form: `release`/`refund` are the bare code (`uint`); D-85 `compensate` is `[3, damage]` (`damage > 0`
/// zat out of the seller's collateral to the buyer; only under an arbiter ruling).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Outcome {
    Release,
    Refund,
    Compensate(u64),
}

impl Outcome {
    pub fn code(self) -> u64 {
        match self {
            Outcome::Release => 1,
            Outcome::Refund => 2,
            Outcome::Compensate(_) => 3,
        }
    }
    /// Only the bare codes (1, 2); `compensate` needs its damage ([`Outcome::from_value`]).
    pub fn from_code(c: u64) -> Option<Outcome> {
        match c {
            1 => Some(Outcome::Release),
            2 => Some(Outcome::Refund),
            _ => None,
        }
    }
    /// Canonical wire value (see the type's doc).
    pub fn to_value(self) -> Value {
        match self {
            Outcome::Compensate(d) => Value::Array(vec![Value::Uint(3), Value::Uint(d)]),
            o => Value::Uint(o.code()),
        }
    }
    pub fn from_value(v: &Value) -> Option<Outcome> {
        if let Some(c) = v.as_uint() {
            return Outcome::from_code(c);
        }
        match v.as_array()? {
            [c, d] if c.as_uint() == Some(3) => match d.as_uint()? {
                d @ 1..=MAX_ZAT => Some(Outcome::Compensate(d)),
                _ => None,
            },
            _ => None,
        }
    }
    pub fn name(self) -> String {
        match self {
            Outcome::Release => "release".into(),
            Outcome::Refund => "refund".into(),
            Outcome::Compensate(d) => format!("compensate:{d}"),
        }
    }
    /// `release`, `refund` or `compensate:<damage zat>`.
    pub fn parse(s: &str) -> Option<Outcome> {
        match s {
            "release" => Some(Outcome::Release),
            "refund" => Some(Outcome::Refund),
            _ => match s.strip_prefix("compensate:")?.parse::<u64>().ok()? {
                d @ 1..=MAX_ZAT => Some(Outcome::Compensate(d)),
                _ => None,
            },
        }
    }
    /// Seat that receives the money (and therefore co-signs every request for this outcome). `compensate` pays the
    /// buyer out of the seller's collateral: the buyer co-signs the arbiter's request.
    pub fn beneficiary(self) -> u8 {
        match self {
            Outcome::Release => SEAT_SELLER,
            Outcome::Refund | Outcome::Compensate(_) => SEAT_BUYER,
        }
    }
    fn ok(self) -> bool {
        !matches!(self, Outcome::Compensate(d) if d == 0 || d > MAX_ZAT)
    }
}

/// Why the requester consents to an outcome against its own interest (field 4 of `OutcomeRequest`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Basis {
    /// Buyer: "I confirm receipt" → release.
    ConfirmReceipt,
    /// Seller: "I agree to refund" → refund.
    AgreeRefund,
    /// Arbiter: its own ruling (signature in field 5).
    Ruling,
}

impl Basis {
    pub fn code(self) -> u64 {
        match self {
            Basis::ConfirmReceipt => 1,
            Basis::AgreeRefund => 2,
            Basis::Ruling => 3,
        }
    }
    pub fn from_code(c: u64) -> Option<Basis> {
        match c {
            1 => Some(Basis::ConfirmReceipt),
            2 => Some(Basis::AgreeRefund),
            3 => Some(Basis::Ruling),
            _ => None,
        }
    }
    /// The only (requester seat, outcome) pair this basis allows.
    pub fn allows(self, seat: u8, o: Outcome) -> bool {
        matches!(
            (self, seat, o),
            (Basis::ConfirmReceipt, SEAT_BUYER, Outcome::Release)
                | (Basis::AgreeRefund, SEAT_SELLER, Outcome::Refund)
                | (Basis::Ruling, SEAT_ARBITER, _)
        )
    }
}

/// `EscrowInvite`: the buyer proposes an escrow for the deal's accepted terms.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Invite {
    pub deal32: [u8; 32],
    pub terms_hash: [u8; 32],
    pub amount_zat: u64,
    pub fee_cap: u64,
    /// Zcash height from which the escrow is scanned (the buyer's tip at creation).
    pub birthday: u64,
    /// `"regtest"` or `"test"`; mainnet is not representable.
    pub network: String,
    pub buyer_id: [u8; 32],
    pub seller_id: [u8; 32],
    /// Chat ID (DC-1 identity) of the arbiter.
    pub arbiter_id: [u8; 32],
    /// Buyer's refund Unified Address.
    pub buyer_ua: String,
    pub nonce: [u8; 32],
    /// D-85: the seller's collateral (zat) deposited into the same escrow before the buyer pays; 0 = none
    /// (key 12, present only when > 0).
    pub collateral_zat: u64,
    /// D-84 / А-60.1 (key 13, present only for a sealed escrow): the forum chain (`chain_id`) whose validator
    /// committee holds seat 3 sealed; the arbiter is drawn there after a dispute. Then `arbiter_id` is all zero.
    pub forum: Option<[u8; 32]>,
    /// D-86 (key 14, present only when > 0, only with `forum`): the most the drawn arbiter may take as its fee, in
    /// ‱ of the amount. The buyer sets it; both seals carry it to the forum chain (§15.8) and the lottery draws only
    /// arbiters whose registered fee fits.
    pub arb_fee_cap: u64,
}

/// One escrow message (`kind = 6` body).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EscMsg {
    Invite(Invite),
    /// Seller (seat 2: `payout_ua`) or arbiter (seat 3: Ed25519 ruling key) joins the invite `esc_id`.
    Join {
        esc_id: [u8; 32],
        seat: u8,
        payout_ua: Option<String>,
        ruling_key: Option<[u8; 32]>,
    },
    /// FROST DKG round-1 package of `seat` (broadcast: sent to both other seats).
    DkgRound1 {
        esc_id: [u8; 32],
        seat: u8,
        package: Vec<u8>,
    },
    /// FROST DKG round-2 package from `from` to `to` (secret: sent only to `to`, over the E2E session).
    DkgRound2 {
        esc_id: [u8; 32],
        from: u8,
        to: u8,
        package: Vec<u8>,
    },
    /// `seat` derived `setup_hash` from the DKG transcript `transcript_hash` and approved it in its trusted window.
    SetupAck {
        esc_id: [u8; 32],
        seat: u8,
        setup_hash: [u8; 32],
        transcript_hash: [u8; 32],
    },
    FundingNotice {
        setup_hash: [u8; 32],
        txid: [u8; 32],
    },
    PcztChunk {
        setup_hash: [u8; 32],
        pczt_hash: [u8; 32],
        j: u64,
        n: u64,
        data: Vec<u8>,
    },
    OutcomeRequest {
        setup_hash: [u8; 32],
        outcome: Outcome,
        pczt_hash: [u8; 32],
        basis: Basis,
        ruling_sig: Option<[u8; 64]>,
    },
    Round1 {
        setup_hash: [u8; 32],
        sighash: [u8; 32],
        seat: u8,
        commitments: Vec<Vec<u8>>,
    },
    Round2 {
        setup_hash: [u8; 32],
        sighash: [u8; 32],
        seat: u8,
        shares: Vec<Vec<u8>>,
    },
    /// `ReleaseConfirm`: the coordinator broadcast the outcome transaction `txid`.
    Done {
        setup_hash: [u8; 32],
        outcome: Outcome,
        txid: [u8; 32],
    },
    Dispute {
        setup_hash: [u8; 32],
        seat: u8,
        reason: String,
    },
    Ruling {
        setup_hash: [u8; 32],
        outcome: Outcome,
        sig: [u8; 64],
    },
    /// Sealed escrow (D-84): dealer `seat` (buyer 1 / seller 2) commits to its polynomial for DKG attempt `attempt`;
    /// `ctx` = `ctx_hash(forum chain, deal, terms, buyer, seller)`. Sent to the other dealer only.
    SealCommit {
        esc_id: [u8; 32],
        attempt: u64,
        seat: u8,
        ctx: [u8; 32],
        commit: [u8; 32],
    },
    /// The dealer's reveal (Feldman commitments + proof of knowledge), sent only after the peer's commitment arrived.
    SealReveal {
        esc_id: [u8; 32],
        attempt: u64,
        seat: u8,
        reveal: Vec<u8>,
    },
    /// `f_from(to)` sealed under the session's `k_root` ([`seal_share`]): secret, to the other dealer only.
    SealShare {
        esc_id: [u8; 32],
        attempt: u64,
        from: u8,
        to: u8,
        share: Vec<u8>,
    },
    /// Sealed escrow, after `ArbiterAssigned` (А-60.3): party `seat` gives the drawn arbiter the public setup v2
    /// (`zbond-testnet` setup JSON); the arbiter takes it only if its OWN forum replay assigns it this `setup_hash`.
    SealedCase {
        seat: u8,
        setup: Vec<u8>,
    },
    /// D-84 ruling v2 of the arbiter of a sealed escrow (`zbond_testnet::sealed::SealedRuling`): Ed25519 + ML-DSA-87
    /// of the arbiter's forum identity over `H_esc("ZKF_EscrowRuling_v2", setup_hash ‖ chain_id ‖ arbiter_id ‖ outcome)`.
    SealedRuling {
        setup_hash: [u8; 32],
        outcome: Outcome,
        arbiter_id: [u8; 32],
        ed_sig: [u8; 64],
        mldsa_sig: Vec<u8>,
    },
}

fn bad() -> DcError {
    DcError::new(E_DC_ESCROW)
}

fn seat_ok(s: u8) -> bool {
    (SEAT_BUYER..=SEAT_ARBITER).contains(&s)
}

fn dealer_ok(s: u8) -> bool {
    s == SEAT_BUYER || s == SEAT_SELLER
}

fn ua_ok(s: &str) -> bool {
    !s.is_empty() && s.len() <= MAX_UA && s.bytes().all(|b| b.is_ascii_alphanumeric())
}

fn items_ok(v: &[Vec<u8>]) -> bool {
    !v.is_empty() && v.len() <= MAX_ITEMS && v.iter().all(|x| !x.is_empty() && x.len() <= MAX_ITEM)
}

impl Invite {
    fn check(&self) -> Result<()> {
        let ids = [self.buyer_id, self.seller_id, self.arbiter_id];
        if self.amount_zat == 0
            || self.amount_zat > MAX_ZAT
            || self.fee_cap == 0
            || self.fee_cap > self.amount_zat
            || self
                .amount_zat
                .checked_add(self.collateral_zat)
                .is_none_or(|t| t > MAX_ZAT)
            || !matches!(self.network.as_str(), "regtest" | "test" | "main")
            // D-100: on the mainnet a deal is capped (amount + collateral)
            || (self.network == "main"
                && self.amount_zat.saturating_add(self.collateral_zat) > MAINNET_DEAL_CAP_ZAT)
            || !ua_ok(&self.buyer_ua)
            || ids[0] == ids[1]
            || ids[0] == ids[2]
            || ids[1] == ids[2]
            // a sealed escrow names no arbiter; a named one must name someone
            || (self.forum.is_some() != (self.arbiter_id == [0u8; 32]))
            || self.arb_fee_cap > 10_000
            || (self.arb_fee_cap > 0 && self.forum.is_none())
        {
            return Err(bad());
        }
        Ok(())
    }
}

impl EscMsg {
    pub fn type_code(&self) -> u64 {
        match self {
            EscMsg::Invite(_) => ty::INVITE,
            EscMsg::Join { .. } => ty::JOIN,
            EscMsg::DkgRound1 { .. } => ty::DKG1,
            EscMsg::DkgRound2 { .. } => ty::DKG2,
            EscMsg::SetupAck { .. } => ty::SETUP_ACK,
            EscMsg::FundingNotice { .. } => ty::FUNDING,
            EscMsg::PcztChunk { .. } => ty::PCZT_CHUNK,
            EscMsg::OutcomeRequest { .. } => ty::OUTCOME_REQUEST,
            EscMsg::Round1 { .. } => ty::ROUND1,
            EscMsg::Round2 { .. } => ty::ROUND2,
            EscMsg::Done { .. } => ty::DONE,
            EscMsg::Dispute { .. } => ty::DISPUTE,
            EscMsg::Ruling { .. } => ty::RULING,
            EscMsg::SealCommit { .. } => ty::SEAL_COMMIT,
            EscMsg::SealReveal { .. } => ty::SEAL_REVEAL,
            EscMsg::SealShare { .. } => ty::SEAL_SHARE,
            EscMsg::SealedCase { .. } => ty::SEALED_CASE,
            EscMsg::SealedRuling { .. } => ty::SEALED_RULING,
        }
    }

    /// Short name for logs and the UI.
    pub fn name(&self) -> &'static str {
        match self {
            EscMsg::Invite(_) => "EscrowInvite",
            EscMsg::Join { .. } => "EscrowJoin",
            EscMsg::DkgRound1 { .. } => "DkgRound1",
            EscMsg::DkgRound2 { .. } => "DkgRound2",
            EscMsg::SetupAck { .. } => "EscrowSetupAck",
            EscMsg::FundingNotice { .. } => "FundingNotice",
            EscMsg::PcztChunk { .. } => "PcztChunk",
            EscMsg::OutcomeRequest { .. } => "OutcomeRequest",
            EscMsg::Round1 { .. } => "Round1",
            EscMsg::Round2 { .. } => "Round2",
            EscMsg::Done { .. } => "ReleaseConfirm",
            EscMsg::Dispute { .. } => "Dispute",
            EscMsg::Ruling { .. } => "Ruling",
            EscMsg::SealCommit { .. } => "SealCommit",
            EscMsg::SealReveal { .. } => "SealReveal",
            EscMsg::SealShare { .. } => "SealShare",
            EscMsg::SealedCase { .. } => "SealedCase",
            EscMsg::SealedRuling { .. } => "SealedRuling",
        }
    }

    /// The rules every parsed message satisfies (also enforced on encode).
    fn check(&self) -> Result<()> {
        let ok = match self {
            EscMsg::Invite(i) => return i.check(),
            EscMsg::Join {
                seat,
                payout_ua,
                ruling_key,
                ..
            } => match seat {
                2 => payout_ua.as_deref().is_some_and(ua_ok) && ruling_key.is_none(),
                3 => payout_ua.is_none() && ruling_key.is_some(),
                _ => false,
            },
            EscMsg::DkgRound1 { seat, package, .. } => {
                seat_ok(*seat) && !package.is_empty() && package.len() <= MAX_PKG
            }
            EscMsg::DkgRound2 {
                from, to, package, ..
            } => {
                seat_ok(*from)
                    && seat_ok(*to)
                    && from != to
                    && !package.is_empty()
                    && package.len() <= MAX_PKG
            }
            EscMsg::SetupAck { seat, .. } => seat_ok(*seat),
            EscMsg::FundingNotice { .. } => true,
            EscMsg::Done { outcome, .. } | EscMsg::Ruling { outcome, .. } => outcome.ok(),
            EscMsg::PcztChunk { j, n, data, .. } => {
                *n >= 1 && *n <= MAX_CHUNKS && j < n && !data.is_empty() && data.len() <= MAX_CHUNK
            }
            EscMsg::OutcomeRequest {
                basis,
                ruling_sig,
                outcome,
                ..
            } => {
                (*basis == Basis::Ruling) == ruling_sig.is_some()
                    && outcome.ok()
                    && (*basis == Basis::Ruling || !matches!(outcome, Outcome::Compensate(_)))
            }
            EscMsg::Round1 {
                seat,
                commitments: v,
                ..
            }
            | EscMsg::Round2 {
                seat, shares: v, ..
            } => seat_ok(*seat) && items_ok(v),
            EscMsg::Dispute { seat, reason, .. } => {
                (*seat == SEAT_BUYER || *seat == SEAT_SELLER) && reason.len() <= MAX_REASON
            }
            EscMsg::SealCommit { attempt, seat, .. } => {
                dealer_ok(*seat) && *attempt < MAX_SEAL_ATTEMPTS
            }
            EscMsg::SealReveal {
                attempt,
                seat,
                reveal,
                ..
            } => {
                dealer_ok(*seat) && *attempt < MAX_SEAL_ATTEMPTS && reveal.len() == SEAL_REVEAL_LEN
            }
            EscMsg::SealShare {
                attempt,
                from,
                to,
                share,
                ..
            } => {
                dealer_ok(*from)
                    && dealer_ok(*to)
                    && from != to
                    && *attempt < MAX_SEAL_ATTEMPTS
                    && share.len() == SEAL_SHARE_LEN
            }
            EscMsg::SealedCase { seat, setup } => {
                dealer_ok(*seat) && !setup.is_empty() && setup.len() <= MAX_CHUNK
            }
            EscMsg::SealedRuling {
                outcome, mldsa_sig, ..
            } => outcome.ok() && mldsa_sig.len() == MLDSA87_SIG_LEN,
        };
        if ok {
            Ok(())
        } else {
            Err(bad())
        }
    }

    /// Canonical body bytes. Fails with `E_DC_ESCROW` on a field outside its rule.
    pub fn encode(&self) -> Result<Vec<u8>> {
        self.check()?;
        let b = Value::bytes;
        let u = Value::Uint;
        let arr = |v: &[Vec<u8>]| Value::Array(v.iter().map(|x| Value::bytes(x)).collect());
        let mut f: Vec<(u64, Value)> = vec![(0, u(self.type_code()))];
        match self {
            EscMsg::Invite(i) => {
                f.extend([
                    (1, b(&i.deal32)),
                    (2, b(&i.terms_hash)),
                    (3, u(i.amount_zat)),
                    (4, u(i.fee_cap)),
                    (5, u(i.birthday)),
                    (6, Value::Text(i.network.clone())),
                    (7, b(&i.buyer_id)),
                    (8, b(&i.seller_id)),
                    (9, b(&i.arbiter_id)),
                    (10, Value::Text(i.buyer_ua.clone())),
                    (11, b(&i.nonce)),
                ]);
                if i.collateral_zat > 0 {
                    f.push((12, u(i.collateral_zat)));
                }
                if let Some(c) = &i.forum {
                    f.push((13, b(c)));
                }
                if i.arb_fee_cap > 0 {
                    f.push((14, u(i.arb_fee_cap)));
                }
            }
            EscMsg::Join {
                esc_id,
                seat,
                payout_ua,
                ruling_key,
            } => {
                f.extend([(1, b(esc_id)), (2, u(*seat as u64))]);
                f.push((
                    3,
                    match (payout_ua, ruling_key) {
                        (Some(ua), _) => Value::Text(ua.clone()),
                        (_, Some(k)) => b(k),
                        _ => return Err(bad()),
                    },
                ));
            }
            EscMsg::DkgRound1 {
                esc_id,
                seat,
                package,
            } => f.extend([(1, b(esc_id)), (2, u(*seat as u64)), (3, b(package))]),
            EscMsg::DkgRound2 {
                esc_id,
                from,
                to,
                package,
            } => f.extend([
                (1, b(esc_id)),
                (2, u(*from as u64)),
                (3, u(*to as u64)),
                (4, b(package)),
            ]),
            EscMsg::SetupAck {
                esc_id,
                seat,
                setup_hash,
                transcript_hash,
            } => f.extend([
                (1, b(esc_id)),
                (2, u(*seat as u64)),
                (3, b(setup_hash)),
                (4, b(transcript_hash)),
            ]),
            EscMsg::FundingNotice { setup_hash, txid } => {
                f.extend([(1, b(setup_hash)), (2, b(txid))])
            }
            EscMsg::PcztChunk {
                setup_hash,
                pczt_hash,
                j,
                n,
                data,
            } => f.extend([
                (1, b(setup_hash)),
                (2, b(pczt_hash)),
                (3, u(*j)),
                (4, u(*n)),
                (5, b(data)),
            ]),
            EscMsg::OutcomeRequest {
                setup_hash,
                outcome,
                pczt_hash,
                basis,
                ruling_sig,
            } => {
                f.extend([
                    (1, b(setup_hash)),
                    (2, outcome.to_value()),
                    (3, b(pczt_hash)),
                    (4, u(basis.code())),
                ]);
                if let Some(s) = ruling_sig {
                    f.push((5, b(s)));
                }
            }
            EscMsg::Round1 {
                setup_hash,
                sighash,
                seat,
                commitments,
            } => f.extend([
                (1, b(setup_hash)),
                (2, b(sighash)),
                (3, u(*seat as u64)),
                (4, arr(commitments)),
            ]),
            EscMsg::Round2 {
                setup_hash,
                sighash,
                seat,
                shares,
            } => f.extend([
                (1, b(setup_hash)),
                (2, b(sighash)),
                (3, u(*seat as u64)),
                (4, arr(shares)),
            ]),
            EscMsg::Done {
                setup_hash,
                outcome,
                txid,
            } => f.extend([(1, b(setup_hash)), (2, outcome.to_value()), (3, b(txid))]),
            EscMsg::Dispute {
                setup_hash,
                seat,
                reason,
            } => f.extend([
                (1, b(setup_hash)),
                (2, u(*seat as u64)),
                (3, Value::Text(reason.clone())),
            ]),
            EscMsg::Ruling {
                setup_hash,
                outcome,
                sig,
            } => f.extend([(1, b(setup_hash)), (2, outcome.to_value()), (3, b(sig))]),
            EscMsg::SealCommit {
                esc_id,
                attempt,
                seat,
                ctx,
                commit,
            } => f.extend([
                (1, b(esc_id)),
                (2, u(*attempt)),
                (3, u(*seat as u64)),
                (4, b(ctx)),
                (5, b(commit)),
            ]),
            EscMsg::SealReveal {
                esc_id,
                attempt,
                seat,
                reveal,
            } => f.extend([
                (1, b(esc_id)),
                (2, u(*attempt)),
                (3, u(*seat as u64)),
                (4, b(reveal)),
            ]),
            EscMsg::SealShare {
                esc_id,
                attempt,
                from,
                to,
                share,
            } => f.extend([
                (1, b(esc_id)),
                (2, u(*attempt)),
                (3, u(*from as u64)),
                (4, u(*to as u64)),
                (5, b(share)),
            ]),
            EscMsg::SealedCase { seat, setup } => f.extend([(1, u(*seat as u64)), (2, b(setup))]),
            EscMsg::SealedRuling {
                setup_hash,
                outcome,
                arbiter_id,
                ed_sig,
                mldsa_sig,
            } => f.extend([
                (1, b(setup_hash)),
                (2, outcome.to_value()),
                (3, b(arbiter_id)),
                (4, b(ed_sig)),
                (5, b(mldsa_sig)),
            ]),
        }
        Ok(cbor::encode(&Value::umap(f)))
    }

    /// Parses a `kind = 6` body; anything malformed, with a missing or extra key, or outside its rule is `E_DC_ESCROW`.
    pub fn parse(body: &[u8]) -> Result<EscMsg> {
        let v = cbor::decode(body).map_err(|_| bad())?;
        let m = v.as_map().ok_or_else(bad)?;
        let t = m
            .first()
            .and_then(|(k, v)| (k.as_uint() == Some(0)).then(|| v.as_uint()).flatten())
            .ok_or_else(bad)?;
        let req: &[u64] = match t {
            ty::INVITE => &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11],
            ty::JOIN | ty::DKG1 | ty::DONE | ty::DISPUTE | ty::RULING => &[0, 1, 2, 3],
            ty::DKG2
            | ty::SETUP_ACK
            | ty::ROUND1
            | ty::ROUND2
            | ty::OUTCOME_REQUEST
            | ty::SEAL_REVEAL => &[0, 1, 2, 3, 4],
            ty::SEAL_COMMIT | ty::SEAL_SHARE | ty::SEALED_RULING => &[0, 1, 2, 3, 4, 5],
            ty::FUNDING | ty::SEALED_CASE => &[0, 1, 2],
            ty::PCZT_CHUNK => &[0, 1, 2, 3, 4, 5],
            _ => return Err(bad()),
        };
        let opt: &[u64] = match t {
            ty::OUTCOME_REQUEST => &[5],
            ty::INVITE => &[12, 13, 14],
            _ => &[],
        };
        let f = cbor::umap_fields(&v, req, opt).map_err(|_| bad())?;
        let h32 = |k: u64| f[&k].as_bytes_n::<32>().ok_or_else(bad);
        let un = |k: u64| f[&k].as_uint().ok_or_else(bad);
        let seat = |k: u64| {
            un(k).and_then(|s| {
                if (1..=3).contains(&s) {
                    Ok(s as u8)
                } else {
                    Err(bad())
                }
            })
        };
        let text = |k: u64| match f[&k] {
            Value::Text(s) => Ok(s.clone()),
            _ => Err(bad()),
        };
        let bytes = |k: u64| f[&k].as_bytes().map(<[u8]>::to_vec).ok_or_else(bad);
        let outcome = |k: u64| Outcome::from_value(f[&k]).ok_or_else(bad);
        let list = |k: u64| -> Result<Vec<Vec<u8>>> {
            f[&k]
                .as_array()
                .ok_or_else(bad)?
                .iter()
                .map(|x| x.as_bytes().map(<[u8]>::to_vec).ok_or_else(bad))
                .collect()
        };
        let msg = match t {
            ty::INVITE => EscMsg::Invite(Invite {
                deal32: h32(1)?,
                terms_hash: h32(2)?,
                amount_zat: un(3)?,
                fee_cap: un(4)?,
                birthday: un(5)?,
                network: text(6)?,
                buyer_id: h32(7)?,
                seller_id: h32(8)?,
                arbiter_id: h32(9)?,
                buyer_ua: text(10)?,
                nonce: h32(11)?,
                collateral_zat: match f.get(&12) {
                    // present ⇒ > 0 (canonical: 0 is encoded by omission)
                    Some(v) => v.as_uint().filter(|c| *c > 0).ok_or_else(bad)?,
                    None => 0,
                },
                forum: match f.get(&13) {
                    Some(v) => Some(v.as_bytes_n::<32>().ok_or_else(bad)?),
                    None => None,
                },
                arb_fee_cap: match f.get(&14) {
                    Some(v) => v.as_uint().filter(|c| *c > 0).ok_or_else(bad)?,
                    None => 0,
                },
            }),
            ty::JOIN => {
                let s = seat(2)?;
                let (payout_ua, ruling_key) = match s {
                    SEAT_SELLER => (Some(text(3)?), None),
                    SEAT_ARBITER => (None, Some(h32(3)?)),
                    _ => return Err(bad()),
                };
                EscMsg::Join {
                    esc_id: h32(1)?,
                    seat: s,
                    payout_ua,
                    ruling_key,
                }
            }
            ty::DKG1 => EscMsg::DkgRound1 {
                esc_id: h32(1)?,
                seat: seat(2)?,
                package: bytes(3)?,
            },
            ty::DKG2 => EscMsg::DkgRound2 {
                esc_id: h32(1)?,
                from: seat(2)?,
                to: seat(3)?,
                package: bytes(4)?,
            },
            ty::SETUP_ACK => EscMsg::SetupAck {
                esc_id: h32(1)?,
                seat: seat(2)?,
                setup_hash: h32(3)?,
                transcript_hash: h32(4)?,
            },
            ty::FUNDING => EscMsg::FundingNotice {
                setup_hash: h32(1)?,
                txid: h32(2)?,
            },
            ty::PCZT_CHUNK => EscMsg::PcztChunk {
                setup_hash: h32(1)?,
                pczt_hash: h32(2)?,
                j: un(3)?,
                n: un(4)?,
                data: bytes(5)?,
            },
            ty::OUTCOME_REQUEST => EscMsg::OutcomeRequest {
                setup_hash: h32(1)?,
                outcome: outcome(2)?,
                pczt_hash: h32(3)?,
                basis: un(4).and_then(|c| Basis::from_code(c).ok_or_else(bad))?,
                ruling_sig: match f.get(&5) {
                    Some(v) => Some(v.as_bytes_n::<64>().ok_or_else(bad)?),
                    None => None,
                },
            },
            ty::ROUND1 => EscMsg::Round1 {
                setup_hash: h32(1)?,
                sighash: h32(2)?,
                seat: seat(3)?,
                commitments: list(4)?,
            },
            ty::ROUND2 => EscMsg::Round2 {
                setup_hash: h32(1)?,
                sighash: h32(2)?,
                seat: seat(3)?,
                shares: list(4)?,
            },
            ty::DONE => EscMsg::Done {
                setup_hash: h32(1)?,
                outcome: outcome(2)?,
                txid: h32(3)?,
            },
            ty::DISPUTE => EscMsg::Dispute {
                setup_hash: h32(1)?,
                seat: seat(2)?,
                reason: text(3)?,
            },
            ty::RULING => EscMsg::Ruling {
                setup_hash: h32(1)?,
                outcome: outcome(2)?,
                sig: f[&3].as_bytes_n::<64>().ok_or_else(bad)?,
            },
            ty::SEAL_COMMIT => EscMsg::SealCommit {
                esc_id: h32(1)?,
                attempt: un(2)?,
                seat: seat(3)?,
                ctx: h32(4)?,
                commit: h32(5)?,
            },
            ty::SEAL_REVEAL => EscMsg::SealReveal {
                esc_id: h32(1)?,
                attempt: un(2)?,
                seat: seat(3)?,
                reveal: bytes(4)?,
            },
            ty::SEAL_SHARE => EscMsg::SealShare {
                esc_id: h32(1)?,
                attempt: un(2)?,
                from: seat(3)?,
                to: seat(4)?,
                share: bytes(5)?,
            },
            ty::SEALED_CASE => EscMsg::SealedCase {
                seat: seat(1)?,
                setup: bytes(2)?,
            },
            ty::SEALED_RULING => EscMsg::SealedRuling {
                setup_hash: h32(1)?,
                outcome: outcome(2)?,
                arbiter_id: h32(3)?,
                ed_sig: f[&4].as_bytes_n::<64>().ok_or_else(bad)?,
                mldsa_sig: bytes(5)?,
            },
            _ => return Err(bad()),
        };
        msg.check()?;
        Ok(msg)
    }

    /// The seat that must have authored this message, when the message names one.
    pub fn claimed_seat(&self) -> Option<u8> {
        match self {
            EscMsg::Invite(_) => Some(SEAT_BUYER),
            EscMsg::Join { seat, .. }
            | EscMsg::DkgRound1 { seat, .. }
            | EscMsg::SetupAck { seat, .. }
            | EscMsg::Round1 { seat, .. }
            | EscMsg::Round2 { seat, .. }
            | EscMsg::Dispute { seat, .. }
            | EscMsg::SealCommit { seat, .. }
            | EscMsg::SealReveal { seat, .. }
            | EscMsg::SealedCase { seat, .. } => Some(*seat),
            EscMsg::DkgRound2 { from, .. } | EscMsg::SealShare { from, .. } => Some(*from),
            EscMsg::Ruling { .. } | EscMsg::SealedRuling { .. } => Some(SEAT_ARBITER),
            _ => None,
        }
    }
}

/// Domain of the [`EscMsg::DkgRound2`] sealing key (DC-1 §12.3a).
pub const DOM_DKG2: &[u8] = b"ZKF v1 escrow dkg2";

/// `k_2 = MAC(k_root, DOM_DKG2 ‖ esc_id ‖ u8(from) ‖ u8(to))`: the key of one round-2 package, derived from the
/// `k_root` of the session it travels in. A juror gets only the message keys of a disclosed chat (§6), never
/// `k_root`, so the package stays sealed in a disclosure (А-41). One package per `(esc_id, from, to)`: the key is
/// single-use, as the zero nonce of [`aead_seal`] needs.
fn dkg2_key(
    k_root: &[u8; 32],
    esc_id: &[u8; 32],
    from: u8,
    to: u8,
) -> zeroize::Zeroizing<[u8; 32]> {
    zeroize::Zeroizing::new(mac(k_root, &[DOM_DKG2, esc_id, &[from], &[to]]))
}

fn dkg2_ad(esc_id: &[u8; 32], from: u8, to: u8) -> Vec<u8> {
    let mut ad = esc_id.to_vec();
    ad.extend([from, to]);
    ad
}

/// Seals a FROST round-2 package for [`EscMsg::DkgRound2::package`] (ChaCha20-Poly1305, `ad = esc_id ‖ from ‖ to`).
pub fn seal_dkg2(k_root: &[u8; 32], esc_id: &[u8; 32], from: u8, to: u8, pkg: &[u8]) -> Vec<u8> {
    aead_seal(
        &dkg2_key(k_root, esc_id, from, to),
        &dkg2_ad(esc_id, from, to),
        pkg,
    )
}

/// Opens [`seal_dkg2`]; `E_DC_AEAD` on a wrong key, a moved package (other `esc_id`, `from` or `to`) or a change.
pub fn open_dkg2(
    k_root: &[u8; 32],
    esc_id: &[u8; 32],
    from: u8,
    to: u8,
    sealed: &[u8],
) -> Result<zeroize::Zeroizing<Vec<u8>>> {
    aead_open(
        &dkg2_key(k_root, esc_id, from, to),
        &dkg2_ad(esc_id, from, to),
        sealed,
    )
    .map(zeroize::Zeroizing::new)
}

/// Domain of the [`EscMsg::SealShare`] sealing key (А-60.1).
pub const DOM_SEAL_SHARE: &[u8] = b"ZKF v1 escrow sealshare";

/// `k = MAC(k_root, DOM_SEAL_SHARE ‖ esc_id ‖ LE64(attempt) ‖ u8(from) ‖ u8(to))`: one key per DKG attempt and
/// direction (each attempt sends a fresh share; the zero nonce of [`aead_seal`] needs a single-use key).
fn seal_share_key(
    k_root: &[u8; 32],
    esc_id: &[u8; 32],
    attempt: u64,
    from: u8,
    to: u8,
) -> zeroize::Zeroizing<[u8; 32]> {
    zeroize::Zeroizing::new(mac(
        k_root,
        &[
            DOM_SEAL_SHARE,
            esc_id,
            &attempt.to_le_bytes(),
            &[from],
            &[to],
        ],
    ))
}

fn seal_share_ad(esc_id: &[u8; 32], attempt: u64, from: u8, to: u8) -> Vec<u8> {
    let mut ad = esc_id.to_vec();
    ad.extend(attempt.to_le_bytes());
    ad.extend([from, to]);
    ad
}

/// Seals a dealer's `f_from(to)` (32-byte scalar) for [`EscMsg::SealShare::share`]; a juror shown the chat later gets
/// message keys only, never `k_root`, so the share stays sealed in a disclosure (as [`seal_dkg2`], А-41).
pub fn seal_share(
    k_root: &[u8; 32],
    esc_id: &[u8; 32],
    attempt: u64,
    from: u8,
    to: u8,
    share: &[u8; 32],
) -> Vec<u8> {
    aead_seal(
        &seal_share_key(k_root, esc_id, attempt, from, to),
        &seal_share_ad(esc_id, attempt, from, to),
        share,
    )
}

/// Opens [`seal_share`]; `E_DC_AEAD` on a wrong key, a moved share (other escrow, attempt or direction) or a change.
pub fn open_share(
    k_root: &[u8; 32],
    esc_id: &[u8; 32],
    attempt: u64,
    from: u8,
    to: u8,
    sealed: &[u8],
) -> Result<zeroize::Zeroizing<[u8; 32]>> {
    let pt = zeroize::Zeroizing::new(aead_open(
        &seal_share_key(k_root, esc_id, attempt, from, to),
        &seal_share_ad(esc_id, attempt, from, to),
        sealed,
    )?);
    let mut out = zeroize::Zeroizing::new([0u8; 32]);
    if pt.len() != 32 {
        return err(E_DC_ESCROW);
    }
    out.copy_from_slice(&pt);
    Ok(out)
}

/// `esc_id = H("ZKF_DcEscInv_v1", chain_id ‖ EscrowInvite)` — names the escrow until its setup exists.
pub fn esc_id(chain_id: &[u8; 32], invite_body: &[u8]) -> [u8; 32] {
    h("ZKF_DcEscInv_v1", &[chain_id, invite_body])
}

/// `deal32` of the link session between party `seat` (1 or 2) and the arbiter:
/// `H("ZKF_DcEscLink_v1", chain_id ‖ deal32 ‖ seat)`.
pub fn link_deal(chain_id: &[u8; 32], deal32: &[u8; 32], seat: u8) -> [u8; 32] {
    h("ZKF_DcEscLink_v1", &[chain_id, deal32, &[seat]])
}

/// `pczt_hash = H("ZKF_DcEscPczt_v1", PCZT bytes)`.
pub fn pczt_hash(pczt: &[u8]) -> [u8; 32] {
    h("ZKF_DcEscPczt_v1", &[pczt])
}

/// `transcript_hash = H("ZKF_DcEscDkg_v1", esc_id ‖ Σ_{seat=1..3} LE32(|pkg|) ‖ pkg)` over the three round-1 packages.
pub fn dkg_transcript(esc_id: &[u8; 32], r1: [&[u8]; 3]) -> [u8; 32] {
    let lens: Vec<[u8; 4]> = r1.iter().map(|p| (p.len() as u32).to_le_bytes()).collect();
    let mut parts: Vec<&[u8]> = vec![esc_id];
    for (l, p) in lens.iter().zip(r1.iter()) {
        parts.push(l);
        parts.push(p);
    }
    h("ZKF_DcEscDkg_v1", &parts)
}

/// Splits a PCZT into `PcztChunk` messages.
pub fn chunks(setup_hash: &[u8; 32], pczt: &[u8]) -> Result<Vec<EscMsg>> {
    let ph = pczt_hash(pczt);
    let n = pczt.len().div_ceil(MAX_CHUNK) as u64;
    if pczt.is_empty() || n > MAX_CHUNKS {
        return Err(bad());
    }
    Ok(pczt
        .chunks(MAX_CHUNK)
        .enumerate()
        .map(|(j, c)| EscMsg::PcztChunk {
            setup_hash: *setup_hash,
            pczt_hash: ph,
            j: j as u64,
            n,
            data: c.to_vec(),
        })
        .collect())
}

/// Reassembles the PCZT named `pczt_hash` from chunks (any order, duplicates ignored). `None` until all pieces are
/// present; `Err` if the pieces disagree on `n`, repeat an index with other bytes, or do not hash to `pczt_hash`.
pub fn reassemble<'a>(
    want: &[u8; 32],
    msgs: impl IntoIterator<Item = &'a EscMsg>,
) -> Result<Option<Vec<u8>>> {
    let mut n_seen: Option<u64> = None;
    let mut parts: std::collections::BTreeMap<u64, &[u8]> = Default::default();
    for m in msgs {
        if let EscMsg::PcztChunk {
            pczt_hash: ph,
            j,
            n,
            data,
            ..
        } = m
        {
            if ph != want {
                continue;
            }
            if n_seen.is_some_and(|x| x != *n) {
                return Err(bad());
            }
            n_seen = Some(*n);
            if let Some(prev) = parts.insert(*j, data) {
                if prev != data.as_slice() {
                    return Err(bad());
                }
            }
        }
    }
    let Some(n) = n_seen else { return Ok(None) };
    if parts.len() as u64 != n {
        return Ok(None);
    }
    let all: Vec<u8> = parts.values().flat_map(|x| x.iter().copied()).collect();
    if pczt_hash(&all) != *want {
        return Err(bad());
    }
    Ok(Some(all))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn invite() -> Invite {
        Invite {
            deal32: [1; 32],
            terms_hash: [2; 32],
            amount_zat: 100_000_000,
            fee_cap: 50_000,
            birthday: 377,
            network: "regtest".into(),
            buyer_id: [0xB1; 32],
            seller_id: [0x51; 32],
            arbiter_id: [0xA1; 32],
            buyer_ua: "uregtest1abc".into(),
            nonce: [9; 32],
            collateral_zat: 0,
            forum: None,
            arb_fee_cap: 0,
        }
    }

    fn all() -> Vec<EscMsg> {
        let e = [3u8; 32];
        let s = [4u8; 32];
        vec![
            EscMsg::Invite(invite()),
            EscMsg::Invite(Invite {
                collateral_zat: 30_000_000,
                ..invite()
            }),
            EscMsg::Join {
                esc_id: e,
                seat: 2,
                payout_ua: Some("uregtest1xyz".into()),
                ruling_key: None,
            },
            EscMsg::Join {
                esc_id: e,
                seat: 3,
                payout_ua: None,
                ruling_key: Some([7; 32]),
            },
            EscMsg::DkgRound1 {
                esc_id: e,
                seat: 1,
                package: vec![1, 2, 3],
            },
            EscMsg::DkgRound2 {
                esc_id: e,
                from: 1,
                to: 3,
                package: vec![4],
            },
            EscMsg::SetupAck {
                esc_id: e,
                seat: 3,
                setup_hash: s,
                transcript_hash: [5; 32],
            },
            EscMsg::FundingNotice {
                setup_hash: s,
                txid: [6; 32],
            },
            EscMsg::PcztChunk {
                setup_hash: s,
                pczt_hash: [8; 32],
                j: 0,
                n: 2,
                data: vec![0; 10],
            },
            EscMsg::OutcomeRequest {
                setup_hash: s,
                outcome: Outcome::Release,
                pczt_hash: [8; 32],
                basis: Basis::ConfirmReceipt,
                ruling_sig: None,
            },
            EscMsg::OutcomeRequest {
                setup_hash: s,
                outcome: Outcome::Refund,
                pczt_hash: [8; 32],
                basis: Basis::Ruling,
                ruling_sig: Some([1; 64]),
            },
            EscMsg::OutcomeRequest {
                setup_hash: s,
                outcome: Outcome::Compensate(200_000),
                pczt_hash: [8; 32],
                basis: Basis::Ruling,
                ruling_sig: Some([1; 64]),
            },
            EscMsg::Round1 {
                setup_hash: s,
                sighash: [9; 32],
                seat: 1,
                commitments: vec![vec![1; 69]],
            },
            EscMsg::Round2 {
                setup_hash: s,
                sighash: [9; 32],
                seat: 2,
                shares: vec![vec![2; 32], vec![3; 32]],
            },
            EscMsg::Done {
                setup_hash: s,
                outcome: Outcome::Refund,
                txid: [6; 32],
            },
            EscMsg::Dispute {
                setup_hash: s,
                seat: 1,
                reason: "not delivered".into(),
            },
            EscMsg::Ruling {
                setup_hash: s,
                outcome: Outcome::Refund,
                sig: [2; 64],
            },
            EscMsg::Ruling {
                setup_hash: s,
                outcome: Outcome::Compensate(1),
                sig: [2; 64],
            },
            EscMsg::Done {
                setup_hash: s,
                outcome: Outcome::Compensate(MAX_ZAT),
                txid: [6; 32],
            },
            EscMsg::Invite(Invite {
                arbiter_id: [0; 32],
                forum: Some([0xF0; 32]),
                ..invite()
            }),
            EscMsg::SealCommit {
                esc_id: e,
                attempt: 0,
                seat: 1,
                ctx: [5; 32],
                commit: [6; 32],
            },
            EscMsg::SealReveal {
                esc_id: e,
                attempt: 3,
                seat: 2,
                reveal: vec![7; SEAL_REVEAL_LEN],
            },
            EscMsg::SealShare {
                esc_id: e,
                attempt: 1,
                from: 2,
                to: 1,
                share: vec![8; SEAL_SHARE_LEN],
            },
            EscMsg::SealedCase {
                seat: 2,
                setup: b"{\"format\":\"x\"}".to_vec(),
            },
            EscMsg::SealedRuling {
                setup_hash: s,
                outcome: Outcome::Refund,
                arbiter_id: [9; 32],
                ed_sig: [10; 64],
                mldsa_sig: vec![11; MLDSA87_SIG_LEN],
            },
        ]
    }

    #[test]
    fn mainnet_invite_is_capped() {
        let main = |amount_zat, collateral_zat| Invite {
            network: "main".into(),
            buyer_ua: "u1abc".into(),
            amount_zat,
            fee_cap: 10_000,
            collateral_zat,
            ..invite()
        };
        assert!(main(MAINNET_DEAL_CAP_ZAT, 0).check().is_ok());
        assert!(main(MAINNET_DEAL_CAP_ZAT - 1_000_000, 1_000_000)
            .check()
            .is_ok());
        assert!(main(MAINNET_DEAL_CAP_ZAT + 1, 0).check().is_err());
        assert!(main(MAINNET_DEAL_CAP_ZAT, 1).check().is_err());
        // the cap is for the mainnet only
        assert!(Invite {
            amount_zat: MAINNET_DEAL_CAP_ZAT * 100,
            ..invite()
        }
        .check()
        .is_ok());
        assert!(Invite {
            network: "mainnet".into(),
            ..invite()
        }
        .check()
        .is_err());
    }

    #[test]
    fn roundtrip_every_type() {
        for m in all() {
            let b = m.encode().unwrap();
            assert_eq!(EscMsg::parse(&b).unwrap(), m, "{}", m.name());
            // canonical: re-encoding gives the same bytes; a trailing byte is refused
            assert_eq!(EscMsg::parse(&b).unwrap().encode().unwrap(), b);
            let mut t = b.clone();
            t.push(0);
            assert!(EscMsg::parse(&t).is_err());
        }
    }

    #[test]
    fn field_rules() {
        let bad_invites = [
            Invite {
                amount_zat: 0,
                ..invite()
            },
            Invite {
                fee_cap: 0,
                ..invite()
            },
            Invite {
                fee_cap: 100_000_001,
                ..invite()
            },
            Invite {
                network: "main".into(),
                ..invite()
            },
            Invite {
                buyer_ua: "".into(),
                ..invite()
            },
            Invite {
                buyer_ua: "uregtest1<script>".into(),
                ..invite()
            },
            Invite {
                seller_id: [0xB1; 32],
                ..invite()
            },
            Invite {
                arbiter_id: [0x51; 32],
                ..invite()
            },
            Invite {
                collateral_zat: MAX_ZAT - 100_000_000 + 1,
                ..invite()
            },
            Invite {
                collateral_zat: u64::MAX,
                ..invite()
            },
        ];
        for i in bad_invites {
            assert_eq!(EscMsg::Invite(i).encode().unwrap_err().code, E_DC_ESCROW);
        }
        let e = [3u8; 32];
        let s = [4u8; 32];
        let bad = [
            EscMsg::Join {
                esc_id: e,
                seat: 1,
                payout_ua: Some("u1".into()),
                ruling_key: None,
            },
            EscMsg::Join {
                esc_id: e,
                seat: 2,
                payout_ua: None,
                ruling_key: Some([1; 32]),
            },
            EscMsg::DkgRound1 {
                esc_id: e,
                seat: 4,
                package: vec![1],
            },
            EscMsg::DkgRound1 {
                esc_id: e,
                seat: 1,
                package: vec![],
            },
            EscMsg::DkgRound2 {
                esc_id: e,
                from: 2,
                to: 2,
                package: vec![1],
            },
            EscMsg::PcztChunk {
                setup_hash: s,
                pczt_hash: s,
                j: 2,
                n: 2,
                data: vec![1],
            },
            EscMsg::PcztChunk {
                setup_hash: s,
                pczt_hash: s,
                j: 0,
                n: 1,
                data: vec![0; MAX_CHUNK + 1],
            },
            EscMsg::OutcomeRequest {
                setup_hash: s,
                outcome: Outcome::Release,
                pczt_hash: s,
                basis: Basis::Ruling,
                ruling_sig: None,
            },
            EscMsg::OutcomeRequest {
                setup_hash: s,
                outcome: Outcome::Release,
                pczt_hash: s,
                basis: Basis::ConfirmReceipt,
                ruling_sig: Some([0; 64]),
            },
            EscMsg::Round1 {
                setup_hash: s,
                sighash: s,
                seat: 1,
                commitments: vec![],
            },
            EscMsg::Round2 {
                setup_hash: s,
                sighash: s,
                seat: 1,
                shares: vec![vec![0; MAX_ITEM + 1]],
            },
            // compensate: only under a ruling, damage in (0, MAX_ZAT]
            EscMsg::OutcomeRequest {
                setup_hash: s,
                outcome: Outcome::Compensate(5),
                pczt_hash: s,
                basis: Basis::ConfirmReceipt,
                ruling_sig: None,
            },
            EscMsg::OutcomeRequest {
                setup_hash: s,
                outcome: Outcome::Compensate(0),
                pczt_hash: s,
                basis: Basis::Ruling,
                ruling_sig: Some([0; 64]),
            },
            EscMsg::Ruling {
                setup_hash: s,
                outcome: Outcome::Compensate(0),
                sig: [0; 64],
            },
            EscMsg::Done {
                setup_hash: s,
                outcome: Outcome::Compensate(MAX_ZAT + 1),
                txid: s,
            },
            EscMsg::Dispute {
                setup_hash: s,
                seat: 3,
                reason: "x".into(),
            },
            EscMsg::Dispute {
                setup_hash: s,
                seat: 1,
                reason: "x".repeat(MAX_REASON + 1),
            },
        ];
        for m in bad {
            assert_eq!(m.encode().unwrap_err().code, E_DC_ESCROW, "{m:?}");
        }
        // unknown type, extra key, wrong outcome code
        assert!(EscMsg::parse(&cbor::encode(&Value::umap(vec![(0, Value::Uint(99))]))).is_err());
        let mut f = EscMsg::FundingNotice {
            setup_hash: s,
            txid: s,
        }
        .encode()
        .unwrap();
        f[0] += 1; // map of 4 entries claims a 4th key that is not there → malformed
        assert!(EscMsg::parse(&f).is_err());
        let extra = cbor::encode(&Value::umap(vec![
            (0, Value::Uint(6)),
            (1, Value::bytes(&s)),
            (2, Value::bytes(&s)),
            (3, Value::Uint(0)),
        ]));
        assert!(EscMsg::parse(&extra).is_err());
        let wrong = cbor::encode(&Value::umap(vec![
            (0, Value::Uint(11)),
            (1, Value::bytes(&s)),
            (2, Value::Uint(3)),
            (3, Value::bytes(&s)),
        ]));
        assert!(EscMsg::parse(&wrong).is_err());
        // compensate wire forms: [3, d] only; [3, 0], [3], [1, d], [3, d, x] and a bare 3 are refused
        let ruling = |o: Value| {
            cbor::encode(&Value::umap(vec![
                (0, Value::Uint(13)),
                (1, Value::bytes(&s)),
                (2, o),
                (3, Value::bytes(&[0u8; 64])),
            ]))
        };
        let a = |v: &[u64]| Value::Array(v.iter().map(|x| Value::Uint(*x)).collect());
        assert!(EscMsg::parse(&ruling(a(&[3, 7]))).is_ok());
        for o in [
            a(&[3, 0]),
            a(&[3]),
            a(&[1, 7]),
            a(&[3, 7, 1]),
            Value::Uint(3),
        ] {
            assert!(EscMsg::parse(&ruling(o)).is_err());
        }
        // invite key 12 present with 0 is not canonical
        let mut m = cbor::decode(&EscMsg::Invite(invite()).encode().unwrap()).unwrap();
        if let Value::Map(v) = &mut m {
            v.push((Value::Uint(12), Value::Uint(0)));
        }
        assert!(EscMsg::parse(&cbor::encode(&m)).is_err());
    }

    #[test]
    fn basis_allows_only_its_pair() {
        assert!(Basis::ConfirmReceipt.allows(1, Outcome::Release));
        assert!(!Basis::ConfirmReceipt.allows(1, Outcome::Refund));
        assert!(!Basis::ConfirmReceipt.allows(2, Outcome::Release));
        assert!(Basis::AgreeRefund.allows(2, Outcome::Refund));
        assert!(!Basis::AgreeRefund.allows(1, Outcome::Refund));
        assert!(
            Basis::Ruling.allows(3, Outcome::Release) && Basis::Ruling.allows(3, Outcome::Refund)
        );
        assert!(!Basis::Ruling.allows(1, Outcome::Refund));
        assert_eq!(Outcome::Release.beneficiary(), SEAT_SELLER);
        assert_eq!(Outcome::Refund.beneficiary(), SEAT_BUYER);
        assert_eq!(Outcome::Compensate(9).beneficiary(), SEAT_BUYER);
        assert!(Basis::Ruling.allows(3, Outcome::Compensate(9)));
        assert!(!Basis::ConfirmReceipt.allows(1, Outcome::Compensate(9)));
        assert!(!Basis::AgreeRefund.allows(2, Outcome::Compensate(9)));
        assert_eq!(Outcome::parse("compensate:9"), Some(Outcome::Compensate(9)));
        assert_eq!(Outcome::parse("compensate:0"), None);
        assert_eq!(
            Outcome::parse(&Outcome::Refund.name()),
            Some(Outcome::Refund)
        );
    }

    #[test]
    fn chunking() {
        let s = [4u8; 32];
        let pczt: Vec<u8> = (0..30_000u32).map(|i| (i % 251) as u8).collect();
        let c = chunks(&s, &pczt).unwrap();
        assert_eq!(c.len(), 3);
        for m in &c {
            assert!(m.encode().unwrap().len() < 16_000);
        }
        let ph = pczt_hash(&pczt);
        let mut rev: Vec<EscMsg> = c.iter().rev().cloned().collect();
        rev.push(c[0].clone()); // duplicate is fine
        assert_eq!(reassemble(&ph, &rev).unwrap().unwrap(), pczt);
        assert_eq!(reassemble(&ph, &c[..2]).unwrap(), None);
        // a piece with other bytes under the same index is an error
        let mut evil = c.clone();
        if let EscMsg::PcztChunk { data, .. } = &mut evil[1] {
            data[0] ^= 1;
        }
        evil.push(c[1].clone());
        assert!(reassemble(&ph, &evil).is_err());
        // all pieces present but they do not hash to pczt_hash
        let mut wrong = c.clone();
        if let EscMsg::PcztChunk { data, .. } = &mut wrong[2] {
            data[0] ^= 1;
        }
        assert!(reassemble(&ph, &wrong).is_err());
    }

    #[test]
    fn hashes_are_domain_separated() {
        let c = [0xC1; 32];
        let d = [0xD1; 32];
        assert_ne!(link_deal(&c, &d, 1), link_deal(&c, &d, 2));
        assert_ne!(esc_id(&c, b"x"), pczt_hash(b"x"));
        // length prefix: moving a byte between packages changes the transcript
        assert_ne!(
            dkg_transcript(&d, [b"ab", b"c", b"d"]),
            dkg_transcript(&d, [b"a", b"bc", b"d"])
        );
    }

    #[test]
    fn sealed_invite_and_dkg_rules() {
        // a sealed invite names no arbiter; a named one names someone
        assert!(EscMsg::Invite(Invite {
            forum: Some([1; 32]),
            ..invite()
        })
        .encode()
        .is_err());
        assert!(EscMsg::Invite(Invite {
            arbiter_id: [0; 32],
            ..invite()
        })
        .encode()
        .is_err());
        let e = [3u8; 32];
        let bad_msgs = [
            // the arbiter is no dealer
            EscMsg::SealCommit {
                esc_id: e,
                attempt: 0,
                seat: 3,
                ctx: [0; 32],
                commit: [0; 32],
            },
            EscMsg::SealCommit {
                esc_id: e,
                attempt: MAX_SEAL_ATTEMPTS,
                seat: 1,
                ctx: [0; 32],
                commit: [0; 32],
            },
            EscMsg::SealReveal {
                esc_id: e,
                attempt: 0,
                seat: 1,
                reveal: vec![0; SEAL_REVEAL_LEN - 1],
            },
            EscMsg::SealShare {
                esc_id: e,
                attempt: 0,
                from: 1,
                to: 1,
                share: vec![0; SEAL_SHARE_LEN],
            },
            EscMsg::SealShare {
                esc_id: e,
                attempt: 0,
                from: 1,
                to: 3,
                share: vec![0; SEAL_SHARE_LEN],
            },
            // the case comes from a party, not the arbiter; it is bounded and not empty
            EscMsg::SealedCase {
                seat: 3,
                setup: vec![1],
            },
            EscMsg::SealedCase {
                seat: 1,
                setup: vec![],
            },
            EscMsg::SealedCase {
                seat: 1,
                setup: vec![1; MAX_CHUNK + 1],
            },
            // a ruling v2 carries a whole ML-DSA-87 signature
            EscMsg::SealedRuling {
                setup_hash: e,
                outcome: Outcome::Release,
                arbiter_id: e,
                ed_sig: [0; 64],
                mldsa_sig: vec![0; MLDSA87_SIG_LEN - 1],
            },
        ];
        for m in bad_msgs {
            assert!(m.encode().is_err(), "{m:?}");
        }
        assert_eq!(
            EscMsg::SealShare {
                esc_id: e,
                attempt: 0,
                from: 2,
                to: 1,
                share: vec![0; SEAL_SHARE_LEN]
            }
            .claimed_seat(),
            Some(2)
        );
        let r = EscMsg::SealedRuling {
            setup_hash: e,
            outcome: Outcome::Refund,
            arbiter_id: e,
            ed_sig: [0; 64],
            mldsa_sig: vec![0; MLDSA87_SIG_LEN],
        };
        assert_eq!(r.claimed_seat(), Some(SEAT_ARBITER));
    }

    #[test]
    fn seal_share_is_bound_to_attempt_and_direction() {
        let k = [7u8; 32];
        let e = [3u8; 32];
        let s = [9u8; 32];
        let c = seal_share(&k, &e, 2, 1, 2, &s);
        assert_eq!(c.len(), SEAL_SHARE_LEN);
        assert_eq!(*open_share(&k, &e, 2, 1, 2, &c).unwrap(), s);
        assert!(open_share(&k, &e, 3, 1, 2, &c).is_err());
        assert!(open_share(&k, &e, 2, 2, 1, &c).is_err());
        assert!(open_share(&[8; 32], &e, 2, 1, 2, &c).is_err());
        assert!(open_share(&k, &[4; 32], 2, 1, 2, &c).is_err());
        // a new attempt seals under a new key (the zero nonce is never reused)
        assert_ne!(seal_share(&k, &e, 3, 1, 2, &s), c);
    }

    #[test]
    fn dkg2_is_sealed_under_k_root() {
        let k = [7u8; 32];
        let e = [9u8; 32];
        let pkg = b"frost round-2 secret package".to_vec();
        let c = seal_dkg2(&k, &e, 1, 2, &pkg);
        assert_eq!(c.len(), pkg.len() + 16);
        assert!(!c.windows(pkg.len()).any(|w| w == &pkg[..]));
        assert_eq!(&*open_dkg2(&k, &e, 1, 2, &c).unwrap(), &pkg);
        // Another session, escrow, direction or a flipped bit: refused.
        assert!(open_dkg2(&[8u8; 32], &e, 1, 2, &c).is_err());
        assert!(open_dkg2(&k, &[1u8; 32], 1, 2, &c).is_err());
        assert!(open_dkg2(&k, &e, 2, 1, &c).is_err());
        assert!(open_dkg2(&k, &e, 1, 3, &c).is_err());
        let mut bad = c.clone();
        bad[0] ^= 1;
        assert!(open_dkg2(&k, &e, 1, 2, &bad).is_err());
        // The message keys a juror receives (DC-1 §6) are not the sealing key.
        let ch = crate::session::chain_key(&k, 0);
        let mk = crate::session::msg_key(&ch, &[3u8; 32], 0);
        assert!(open_dkg2(&mk, &e, 1, 2, &c).is_err());
    }
}
