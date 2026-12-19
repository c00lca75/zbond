//! Sealed-arbiter deal escrow on the forum chain (D-84, `docs/architecture/53-…`, spec STF-50G §15).
//!
//! The escrow key itself lives on Zcash (FROST 2-of-3, seat 3 sealed); the forum chain only carries:
//! - `EscrowSeal` (0x00C4): a dealer's (buyer 1 / seller 2) Feldman commitments `C_i = ([a_i0]G, [a_i1]G)`, the
//!   commitments `D_i1…D_i,t−1` of the sub-sharing of `f_i(3)` (`D_i0 := C_i0 + 3·C_i1`, derived, never sent) and
//!   one KEM-sealed piece per validator seat (opaque here, fixed length);
//! - `SealAck` (0x00C5): a validator seat says its two pieces match the commitments (`ok`) or not;
//! - `DisputeOpen` (0x00C2, slice profile): a party opens the dispute;
//! - `ShareRelease` (0x00C6): a validator re-encrypts its two pieces to the assigned arbiter;
//! - `EscrowDone` (0x00C7): a validator seat attests the outcome transaction it saw mined in its own Zcash scan.
//!
//! Derived state: `opened` (both seals + `t_seal` ok-acks), `arbiter` (lottery at the block after the dispute).
//! The STF never sees a secret and needs no generator: it checks forms, authors, the lifecycle and point encodings.

use std::collections::BTreeMap;

use crate::cbor::{umap_fields, Value};
use crate::codes::*;
use crate::group::{decode_point, is_identity, Point};
use crate::hash::h_parts;
use crate::state::{Genesis, Id, MsgId, State};
use group::Group;

pub const T_DISPUTE_OPEN: u64 = 0x00C2;
pub const T_ESCROW_SEAL: u64 = 0x00C4;
pub const T_SEAL_ACK: u64 = 0x00C5;
pub const T_SHARE_RELEASE: u64 = 0x00C6;
pub const T_ESCROW_DONE: u64 = 0x00C7;
// D-86/D-87 (§15.8): arbiter registration (fee, payout), Zcash stake lock, committee acks, slash, committee signatures.
pub const T_ARB_REGISTER: u64 = 0x00D0;
pub const T_STAKE_LOCK: u64 = 0x00B7;
pub const T_STAKE_ACK: u64 = 0x00BC;
pub const T_STAKE_SLASH: u64 = 0x00B9;
pub const T_STAKE_SLASH_SIG: u64 = 0x00BD;
// D-25/D-31 (§15.12): consent of the arbiter both parties named in their seals.
pub const T_ARB_ACCEPT: u64 = 0x00D6;
// D-94 (§15.14): a seat's vote for the hash of the Zcash block that seeds the lottery.
pub const T_BEACON_VOTE: u64 = 0x00D9;
// D-93 (§15.15): a seat's KEM key for the next epoch; a seat's re-seal of its pieces to its current key.
pub const T_SEAT_KEY: u64 = 0x00DA;
pub const T_SEAL_ROTATE: u64 = 0x00DB;
/// А-80 (§15.16): stand for election as an arbiter.
pub const T_ARB_STAND: u64 = 0x00DC;
/// А-80, А-82 (§15.16): a secret, reputation-weighted ballot on an open arbiter vote, only by people with completed deals.
pub const T_ARB_VOTE: u64 = 0x00DD;
/// А-81 (§15.16): opens a secret vote to remove an arbiter (genesis or elected).
pub const T_ARB_RECALL: u64 = 0x00DE;
/// А-82 (§15.16): a committee member's decryption share of a closed arbiter vote.
pub const T_ARB_TALLY: u64 = 0x00DF;
/// А-84 (§15.17): a member's reputation key `tau = C(s, DOM_TAU)` for zero-knowledge ballots.
pub const T_REP_KEY: u64 = 0x00E0;
/// А-84 (§15.17): a party binds a completed escrow to its secret: the chain appends the deal's leaf.
pub const T_REP_BIND: u64 = 0x00E1;
/// А-84 (§15.17): a secret ballot whose voter and deals stay hidden behind a STARK.
pub const T_ARB_VOTE_ZK: u64 = 0x00E2;
/// А-86 (§15.18, D-50): the assigned arbiter states the outcome of its case; the losing party loses the deal's
/// reputation and, for a year, its say in arbiter elections.
pub const T_ARB_RULED: u64 = 0x00E3;
/// А-110 (§15.20): the party a ruling went against appeals it to the electorate; upheld, the arbiter is removed, its
/// stake is slashed in full and the court pool owes the appellant the deal amount.
pub const T_ARB_APPEAL: u64 = 0x00E4;
/// А-110 (§15.20): a validator seat's signature under the court pool's payout to an upheld appellant.
pub const T_COURT_PAY_SIG: u64 = 0x00E5;
/// А-110 (§15.21): a party accepts an arbiter whose stake covers less than 100 % of the deal (at least 50 %). Both
/// parties must post it; the stricter of the two values counts. Without both, the stake must cover 100 %.
pub const T_COVER_CONSENT: u64 = 0x00E6;
/// А-110 (§15.21): the lowest stake cover two parties may agree to, ‱.
pub const MIN_COVER: u64 = 5_000;
/// А-110: an appeal may be filed for `APPEAL_WINDOW_MULT × ElectCfg.window` forum blocks after the ruling (or the
/// payout, whichever is later).
pub const APPEAL_WINDOW_MULT: u64 = 10;
/// `Poll.kind` of an appeal (0 stand, 1 recall).
pub const POLL_APPEAL: u64 = 2;
pub const ESCROW_TYPES: [u64; 25] = [
    T_DISPUTE_OPEN,
    T_ESCROW_SEAL,
    T_SEAL_ACK,
    T_SHARE_RELEASE,
    T_ESCROW_DONE,
    T_ARB_REGISTER,
    T_STAKE_LOCK,
    T_STAKE_ACK,
    T_STAKE_SLASH,
    T_STAKE_SLASH_SIG,
    T_ARB_ACCEPT,
    T_BEACON_VOTE,
    T_SEAT_KEY,
    T_SEAL_ROTATE,
    T_ARB_STAND,
    T_ARB_VOTE,
    T_ARB_RECALL,
    T_ARB_TALLY,
    T_REP_KEY,
    T_REP_BIND,
    T_ARB_VOTE_ZK,
    T_ARB_RULED,
    T_ARB_APPEAL,
    T_COURT_PAY_SIG,
    T_COVER_CONSENT,
];
/// Zcash `MAX_MONEY`, zat.
pub const MAX_MONEY: u64 = 21_000_000 * 100_000_000;
/// Largest `ArbRegister.payout` (UTF-8 bytes of a UA).
pub const MAX_PAYOUT_LEN: usize = 512;
/// Largest pre-signed penalty transaction in `StakeLock`.
pub const MAX_PENALTY_LEN: usize = 4096;
/// Ruling digest domain (ES-1 §10) — the slash evidence is two such rulings.
pub const DOM_RULING_V2: &str = "ZKF_EscrowRuling_v2";
/// Ed25519 signature length; ML-DSA-87 signature length.
pub const ED_SIG_LEN: usize = 64;
pub const MLDSA87_SIG_LEN: usize = 4627;

/// ML-KEM-1024 encapsulation key length.
pub const KEM_EK_LEN: usize = 1568;

/// X25519 public keys of small order (top bit masked): a seal to one of them yields a fixed shared secret.
const X25519_LOW_ORDER: [[u8; 32]; 7] = {
    const fn d(c: u8) -> u8 {
        if c <= b'9' {
            c - b'0'
        } else {
            c - b'a' + 10
        }
    }
    const fn h(s: &[u8; 64]) -> [u8; 32] {
        let mut o = [0u8; 32];
        let mut i = 0;
        while i < 32 {
            o[i] = d(s[2 * i]) << 4 | d(s[2 * i + 1]);
            i += 1;
        }
        o
    }
    [
        [0; 32],
        h(b"0100000000000000000000000000000000000000000000000000000000000000"),
        h(b"e0eb7a7c3b41b8ae1656e3faf19fc46ada098deb9c32b1fd866205165f49b800"),
        h(b"5f9c95bca3508c24b1d0b1559c83ef5b04445cc4581c8e86d8224eddd09f1157"),
        h(b"ecffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff7f"),
        h(b"edffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff7f"),
        h(b"eeffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff7f"),
    ]
};

/// §15.15 (А-39.1): a KEM address `(ek, x_pk)` anyone can seal to. `ek` is an ML-KEM-1024 encapsulation key
/// (1568 bytes) whose 1024 12-bit coefficients are all below q = 3329 (FIPS 203 §7.2 modulus check), and `x_pk`
/// is not an X25519 point of small order.
pub fn kem_addr_ok(ek: &[u8], x_pk: &[u8; 32]) -> bool {
    if ek.len() != KEM_EK_LEN {
        return false;
    }
    let coeffs_ok = ek[..1536].as_chunks::<3>().0.iter().all(|c| {
        let a = u16::from(c[0]) | (u16::from(c[1] & 0x0f) << 8);
        let b = u16::from(c[1] >> 4) | (u16::from(c[2]) << 4);
        a < 3329 && b < 3329
    });
    let mut x = *x_pk;
    x[31] &= 0x7f;
    coeffs_ok && !X25519_LOW_ORDER.contains(&x)
}
/// A sealed 32-byte piece: `ct_m (1568) ‖ epk (32) ‖ kc (32) ‖ AEAD(32-byte scalar) (48)` (DC-1 seal, §15.3).
pub const SEALED_PIECE_LEN: usize = 1568 + 32 + 32 + 32 + 16;
/// Lottery domain.
pub const DOM_LOTTERY: &str = "ZKF_EscArbLot_v1";
/// Lottery domain with the Zcash beacon (§15.14).
pub const DOM_LOTTERY_V2: &str = "ZKF_EscArbLot_v2";
/// Smallest arbiter registry. One is enough to start (А-109): a case none of them can take (the only arbiter is a
/// party) gets no draw and waits, as a case whose candidates all dropped out (`lottery_in` returns `None`), until an
/// election adds an arbiter or the parties pay out together.
pub const MIN_ARBITERS: usize = 1;

/// Genesis field 7 (optional): the sealed-escrow committee and the arbiter registry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EscrowCfg {
    /// Pieces needed to reconstruct a sealed summand; also the ok-acks needed to open and the `EscrowDone` votes.
    pub t_seal: u64,
    /// KEM address `(ek, x_pk)` of each validator seat, in seat order.
    pub kem: Vec<(Vec<u8>, [u8; 32])>,
    /// Arbiter registry `(ID, ek, x_pk)` in lottery order.
    pub arbiters: Vec<(Id, Vec<u8>, [u8; 32])>,
    /// Field 3 (optional, §15.7): arbiter stake and fee; without it the v0.2 rules are unchanged.
    pub stake: Option<StakeCfg>,
    /// Field 4 (optional, §15.13, А-34.9, А-31.12): forum blocks after which an assigned case without `EscrowDone`
    /// no longer holds its arbiter's capacity, and a seal still waiting for its pair is dropped.
    pub t_case: Option<u64>,
    /// Field 5 (optional, §15.14, D-94, А-31.4): the lottery waits for the hash of Zcash block
    /// `z = zc_tip + beacon_k` (`zc_tip` of the dispute's block), fixed by `t_seal` equal `BeaconVote`s.
    pub beacon_k: Option<u64>,
    /// Field 6 (optional, §15.15, D-93, А-31.3): forum blocks per seat-key epoch; seats rotate their KEM keys
    /// (`SeatKey`) and re-seal their pieces (`SealRotate`).
    pub epoch_len: Option<u64>,
    /// Field 7 (optional, §15.16, А-80): arbiters elected by people with completed deals, after the genesis ones.
    pub elect: Option<ElectCfg>,
}

/// `EscrowCfg.7` (§15.16, А-80): who may stand and vote, and what wins.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ElectCfg {
    /// Completed escrows with this many distinct counterparties are needed to stand and to vote ([`deal_rep`]).
    pub deals: u64,
    /// Yes weight needed to win, in points (1 point = one 0.1 ZEC deal, `rep::deal_weight_milli` / 1000), and at
    /// least ⅔ of the yes + no weight.
    pub quorum: u64,
    /// Forum blocks the vote is open after `ArbStand`.
    pub window: u64,
    /// Field 3 (optional): only escrows of at least this many zat count (`EscrowRec.terms`; an escrow without terms
    /// then does not count), so a ring of sybils cannot farm reputation with dust deals.
    pub min_zat: Option<u64>,
    /// Field 4 (optional, А-83, O-52 п. 2, 4): an elected arbiter's first `probation` cases need a stake of 100 % of
    /// its open cases plus the new one (instead of `ρ`): stealing a case then costs at least what it could take.
    pub probation: Option<u64>,
    /// Field 5 (А-84, §15.17): ballots are zero-knowledge (`ArbVoteZk`); open-voter `ArbVote` is refused.
    pub zk: bool,
    /// Field 6 (А-92, D-104, §15.19): cold start. While nobody can vote ([`cold_open`]: no ID with `deals` yet, or no
    /// arbiter left who can take a case) an `ArbStand` admits the ID at once, without a vote and without deals; such an
    /// arbiter's stake covers 100 % of its cases (as on probation, for good).
    pub cold: bool,
}

impl ElectCfg {
    pub fn to_value(&self) -> Value {
        let mut f = vec![
            (0, Value::Uint(self.deals)),
            (1, Value::Uint(self.quorum)),
            (2, Value::Uint(self.window)),
        ];
        if let Some(m) = self.min_zat {
            f.push((3, Value::Uint(m)));
        }
        if let Some(p) = self.probation {
            f.push((4, Value::Uint(p)));
        }
        if self.zk {
            f.push((5, Value::Uint(1)));
        }
        if self.cold {
            f.push((6, Value::Uint(1)));
        }
        Value::umap(f)
    }

    pub fn from_value(v: &Value) -> Result<ElectCfg, u16> {
        let f = umap_fields(v, &[0, 1, 2], &[3, 4, 5, 6])?;
        let pos = |v: &Value| v.as_uint().filter(|t| *t >= 1).ok_or(E_DECODE);
        Ok(ElectCfg {
            deals: pos(f[&0])?,
            quorum: pos(f[&1])?,
            window: pos(f[&2])?,
            min_zat: f.get(&3).map(|v| pos(v)).transpose()?,
            probation: f.get(&4).map(|v| pos(v)).transpose()?,
            zk: match f.get(&5) {
                None => false,
                Some(v) if v.as_uint() == Some(1) => true,
                Some(_) => return Err(E_DECODE),
            },
            cold: match f.get(&6) {
                None => false,
                Some(v) if v.as_uint() == Some(1) => true,
                Some(_) => return Err(E_DECODE),
            },
        })
    }
}

/// `EscrowCfg.3` (§15.7).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StakeCfg {
    /// Minimal stake, zat.
    pub s_min: u64,
    /// Share of open cases the stake must cover, ‱.
    pub rho: u64,
    /// Ceiling of an arbiter's fee, ‱.
    pub fee_max: u64,
    /// Compressed secp256k1 key of each validator seat (the stake committee), in seat order.
    pub committee: Vec<[u8; 33]>,
    /// Zcash blocks a stake must still have before `refund_after`: checked by the seat against its own Zcash tip
    /// (`StakeAck`) and by the STF lottery against the header `zc_tip` (§15.11).
    pub min_lock: u64,
}

impl StakeCfg {
    pub fn to_value(&self) -> Value {
        Value::umap(vec![
            (0, Value::Uint(self.s_min)),
            (1, Value::Uint(self.rho)),
            (2, Value::Uint(self.fee_max)),
            (
                3,
                Value::Array(self.committee.iter().map(|k| Value::bytes(k)).collect()),
            ),
            (4, Value::Uint(self.min_lock)),
        ])
    }

    pub fn from_value(v: &Value) -> Result<StakeCfg, u16> {
        let f = umap_fields(v, &[0, 1, 2, 3, 4], &[])?;
        let uint = |v: &Value| v.as_uint().ok_or(E_DECODE);
        let committee = f[&3]
            .as_array()
            .ok_or(E_DECODE)?
            .iter()
            .map(|k| k.as_bytes_n::<33>().ok_or(E_DECODE))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(StakeCfg {
            s_min: uint(f[&0])?,
            rho: uint(f[&1])?,
            fee_max: uint(f[&2])?,
            committee,
            min_lock: uint(f[&4])?,
        })
    }

    /// Genesis checks (§15.7): one compressed key per seat, distinct, at most [`STAKE_MAX_COMMITTEE`] seats;
    /// `1 ≤ fee_max ≤ 10 000`; `rho ≤ 10 000`.
    pub fn check(&self, n_validators: usize) -> Result<(), u16> {
        if self.committee.len() != n_validators
            || self.committee.len() > STAKE_MAX_COMMITTEE
            || !(1..=10_000).contains(&self.fee_max)
            || self.rho > 10_000
        {
            return Err(E_RANGE);
        }
        let mut seen = std::collections::BTreeSet::new();
        for k in &self.committee {
            if !matches!(k[0], 2 | 3) || !seen.insert(*k) {
                return Err(E_RANGE);
            }
        }
        Ok(())
    }
}

/// Largest committee whose `redeem_stake` fits the 520-byte P2SH redeem limit: `|redeem_stake| = 83 + 34·n`
/// (ES-1 §14.1), so `n ≤ 12`. A larger committee would lock every stake for good.
pub const STAKE_MAX_COMMITTEE: usize = 12;

impl EscrowCfg {
    pub fn to_value(&self) -> Value {
        let mut f = vec![
            (0, Value::Uint(self.t_seal)),
            (
                1,
                Value::Array(
                    self.kem
                        .iter()
                        .map(|(e, x)| Value::Array(vec![Value::bytes(e), Value::bytes(x)]))
                        .collect(),
                ),
            ),
            (
                2,
                Value::Array(
                    self.arbiters
                        .iter()
                        .map(|(i, e, x)| {
                            Value::Array(vec![Value::bytes(i), Value::bytes(e), Value::bytes(x)])
                        })
                        .collect(),
                ),
            ),
        ];
        if let Some(st) = &self.stake {
            f.push((3, st.to_value()));
        }
        if let Some(t) = self.t_case {
            f.push((4, Value::Uint(t)));
        }
        if let Some(k) = self.beacon_k {
            f.push((5, Value::Uint(k)));
        }
        if let Some(e) = self.epoch_len {
            f.push((6, Value::Uint(e)));
        }
        if let Some(e) = &self.elect {
            f.push((7, e.to_value()));
        }
        Value::umap(f)
    }

    pub fn from_value(v: &Value) -> Result<EscrowCfg, u16> {
        let f = umap_fields(v, &[0, 1, 2], &[3, 4, 5, 6, 7])?;
        let t_seal = f[&0].as_uint().ok_or(E_DECODE)?;
        let ek = |v: &Value| {
            v.as_bytes()
                .filter(|b| b.len() == KEM_EK_LEN)
                .map(|b| b.to_vec())
                .ok_or(E_DECODE)
        };
        let b32 = |v: &Value| v.as_bytes_n::<32>().ok_or(E_DECODE);
        let mut kem = vec![];
        for e in f[&1].as_array().ok_or(E_DECODE)? {
            match e.as_array() {
                Some([a, b]) => kem.push((ek(a)?, b32(b)?)),
                _ => return Err(E_DECODE),
            }
        }
        let mut arbiters = vec![];
        for e in f[&2].as_array().ok_or(E_DECODE)? {
            match e.as_array() {
                Some([i, a, b]) => arbiters.push((b32(i)?, ek(a)?, b32(b)?)),
                _ => return Err(E_DECODE),
            }
        }
        let stake = f.get(&3).map(|v| StakeCfg::from_value(v)).transpose()?;
        let pos = |k: u64| {
            f.get(&k)
                .map(|v| v.as_uint().filter(|t| *t >= 1).ok_or(E_DECODE))
                .transpose()
        };
        Ok(EscrowCfg {
            t_seal,
            kem,
            arbiters,
            stake,
            t_case: pos(4)?,
            beacon_k: pos(5)?,
            epoch_len: pos(6)?,
            elect: f.get(&7).map(|v| ElectCfg::from_value(v)).transpose()?,
        })
    }

    /// Genesis checks (§15.1): one KEM address per validator seat; `1 ≤ t_seal ≤ n`; ≥ `MIN_ARBITERS` arbiters, distinct,
    /// registered in genesis `ids`.
    pub fn check(&self, n_validators: usize, registered: &dyn Fn(&Id) -> bool) -> Result<(), u16> {
        if self.kem.len() != n_validators || self.t_seal < 1 || self.t_seal as usize > n_validators
        {
            return Err(E_RANGE);
        }
        if self.arbiters.len() < MIN_ARBITERS {
            return Err(E_RANGE);
        }
        let mut seen = std::collections::BTreeSet::new();
        for (id, _, _) in &self.arbiters {
            if !seen.insert(*id) || !registered(id) {
                return Err(E_RANGE);
            }
        }
        if let Some(st) = &self.stake {
            st.check(n_validators)?;
        }
        Ok(())
    }

    pub fn arbiter(&self, id: &Id) -> Option<&(Id, Vec<u8>, [u8; 32])> {
        self.arbiters.iter().find(|a| a.0 == *id)
    }

    /// Seat-key epoch of forum height `h` (§15.15): `⌊h / epoch_len⌋`; 0 without epochs.
    pub fn epoch(&self, h: u64) -> u64 {
        self.epoch_len.map_or(0, |l| h / l)
    }
}

/// KEM key `(ek, x_pk)` of `seat` in effect for `epoch` (§15.15): its latest `SeatKey` with epoch `≤ epoch`, else the
/// genesis key `EscrowCfg.kem[seat]`.
pub fn seat_key(g: &Genesis, s: &State, seat: u64, epoch: u64) -> Option<(Vec<u8>, [u8; 32])> {
    let cfg = g.escrow.as_ref()?;
    let gen = cfg.kem.get(seat as usize)?;
    Some(
        s.seat_keys
            .get(&seat)
            .and_then(|m| m.range(..=epoch).next_back())
            .map(|(_, k)| k.clone())
            .unwrap_or_else(|| gen.clone()),
    )
}

/// Keys of all seats in effect for `epoch`, in seat order (what a dealer seals to).
pub fn seat_keys_at(g: &Genesis, s: &State, epoch: u64) -> Vec<(Vec<u8>, [u8; 32])> {
    (0..g.n_validators())
        .filter_map(|v| seat_key(g, s, v, epoch))
        .collect()
}

/// Seat-key epochs (state field 16, §15.15): `seat → epoch → (ML-KEM ek, X25519 pk)`.
pub type SeatKeys = BTreeMap<u64, BTreeMap<u64, (Vec<u8>, [u8; 32])>>;

/// Digest a dealer's seal file records of the seat keys it sealed to (А-39.3): `H("ZKF_SeatKeys_v1", epoch ‖ (ek ‖ x_pk)*)`.
/// The poster recomputes it from its own replay ([`seat_keys_at`]) before the seal goes on chain.
pub fn seat_keys_digest(epoch: u64, keys: &[(Vec<u8>, [u8; 32])]) -> [u8; 32] {
    let e = epoch.to_le_bytes();
    let mut parts: Vec<&[u8]> = vec![&e];
    for (ek, x) in keys {
        parts.push(ek);
        parts.push(x);
    }
    h_parts("ZKF_SeatKeys_v1", &parts)
}

/// `State.seat_keys` → canonical value: `seat => {epoch => [ek, x_pk]}`.
pub fn seat_keys_value(m: &SeatKeys) -> Value {
    Value::Map(
        m.iter()
            .map(|(seat, es)| {
                (
                    Value::Uint(*seat),
                    Value::Map(
                        es.iter()
                            .map(|(e, (ek, x))| {
                                (
                                    Value::Uint(*e),
                                    Value::Array(vec![Value::bytes(ek), Value::bytes(x)]),
                                )
                            })
                            .collect(),
                    ),
                )
            })
            .collect(),
    )
}

/// One dealer's seal as kept in the state (the encrypted pieces stay in the message, `msg`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SealRec {
    pub msg: MsgId,
    /// `C_i0`, `C_i1`.
    pub c: [[u8; 32]; 2],
    /// `D_i1 … D_i,t−1`.
    pub d: Vec<[u8; 32]>,
    /// §15.15: the seat-key epoch the pieces were sealed to (`EscrowSeal.9`, only with `epoch_len`).
    pub epoch: Option<u64>,
}

/// `State.seal_wait[(setup_hash, author)]` (§15.4, А-31.7): a seal whose peer has not answered with the matching seal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SealWait {
    /// Height of the seal's block (§15.13: dropped after `t_case` blocks without a pair).
    pub h: u64,
    pub dealer: u64,
    pub peer: Id,
    pub seal: SealRec,
    pub terms: Option<(u64, u64)>,
    pub named: Option<Id>,
}

fn seal_value(s: &SealRec) -> Value {
    let b = |x: &[u8]| Value::bytes(x);
    let mut v = vec![
        b(&s.msg),
        b(&s.c[0]),
        b(&s.c[1]),
        Value::Array(s.d.iter().map(|x| b(x)).collect()),
    ];
    if let Some(e) = s.epoch {
        v.push(Value::Uint(e));
    }
    Value::Array(v)
}

/// `State.seal_wait` → canonical map value: key `setup_hash ‖ author` (64 bytes),
/// value `[dealer, peer, seal, terms / null, named / null, h]`.
pub fn seal_wait_value(m: &BTreeMap<([u8; 32], Id), SealWait>) -> Value {
    Value::Map(
        m.iter()
            .map(|((sh, a), w)| {
                let mut k = sh.to_vec();
                k.extend_from_slice(a);
                let v = Value::Array(vec![
                    Value::Uint(w.dealer),
                    Value::bytes(&w.peer),
                    seal_value(&w.seal),
                    w.terms
                        .map(|(x, c)| Value::Array(vec![Value::Uint(x), Value::Uint(c)]))
                        .unwrap_or(Value::Null),
                    w.named.map(|a| Value::bytes(&a)).unwrap_or(Value::Null),
                    Value::Uint(w.h),
                ]);
                (Value::bytes(&k), v)
            })
            .collect(),
    )
}

/// `State.escrows[setup_hash]` (§15.4).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct EscrowRec {
    pub buyer: Id,
    pub seller: Id,
    pub seals: [Option<SealRec>; 2],
    /// Seats whose `SealAck` said ok / not ok, ascending.
    pub acks: Vec<u64>,
    pub naks: Vec<u64>,
    /// Height at which the escrow became `EscrowOpened`.
    pub opened: Option<u64>,
    /// `(by, evidence_hash, height)` of the `DisputeOpen`.
    pub dispute: Option<(u64, [u8; 32], u64)>,
    /// `(arbiter ID, height of assignment)` — `ArbiterAssigned`.
    pub arbiter: Option<(Id, u64)>,
    /// Seat → MsgId of its `ShareRelease`.
    pub releases: BTreeMap<u64, MsgId>,
    /// Seat → txid of its `EscrowDone` vote.
    pub done_votes: BTreeMap<u64, [u8; 32]>,
    /// `(txid, height)` once `t_seal` seats attested the same txid.
    pub done: Option<([u8; 32], u64)>,
    /// Field 11 (§15.9): `(amount zat, arb_fee_cap ‱)` from the seals (stake config only).
    pub terms: Option<(u64, u64)>,
    /// Field 12 (§15.11): snapshot `(fee ‱, payout UA)` of the assigned arbiter's `ArbRegister` at the lottery
    /// (named arbiter: its `ArbAccept`).
    pub arb_terms: Option<(u64, String)>,
    /// Field 13 (§15.12): the arbiter both seals named, with its consent `(fee ‱, payout UA, height)` once given.
    pub named: Option<(Id, Option<Consent>)>,
    /// Field 14 (§15.14): the Zcash beacon of the lottery, from the dispute on (beacon config only).
    pub beacon: Option<Beacon>,
    /// Field 15 (§15.15): seat → `(epoch, MsgId)` of its latest `SealRotate`; encoded only when non-empty.
    pub rotations: BTreeMap<u64, (u64, MsgId)>,
    /// Field 16 (§15.18, А-86): `(outcome, height)` of the assigned arbiter's `ArbRuled`; only when present.
    pub ruled: Option<(u64, u64)>,
    /// Field 17 (§15.20, А-110): the appeal against the ruling; only when present.
    pub appeal: Option<AppealRec>,
    /// Field 18 (§15.21, А-110): `[buyer, seller]` stake cover each accepted (`CoverConsent`, ‱); only when one is set.
    pub cover: [Option<u64>; 2],
}

impl EscrowRec {
    /// Stake cover the case needs, ‱ (§15.21): 100 % unless both parties accepted less; then the stricter of the two.
    pub fn cover_need(&self) -> u64 {
        match self.cover {
            [Some(a), Some(b)] => a.max(b).clamp(MIN_COVER, 10_000),
            _ => 10_000,
        }
    }
}

/// `EscrowRec.17` (§15.20, А-110).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppealRec {
    /// The appellant (buyer or seller of the case).
    pub by: Id,
    /// Height of the `ArbAppeal` (= the opening of the vote, `Poll.h`).
    pub h: u64,
    /// The appellant's compressed secp256k1 key: the court pool pays P2PKH of it.
    pub payout_pk: [u8; 33],
    /// BLAKE3 of the appellant's public disclosure of the deal chat (a relay blob voters read).
    pub evidence: [u8; 32],
    /// `(upheld, height)` once the vote was tallied.
    pub result: Option<(bool, u64)>,
    /// Owed to the appellant from the court pool once upheld: the deal amount, zat (the payout caps it by the court
    /// output of the arbiter's `pen_100`).
    pub owed: u64,
    /// Seat → signature under the court payout.
    pub sigs: BTreeMap<u64, Vec<u8>>,
}

impl AppealRec {
    pub fn upheld(&self) -> bool {
        self.result.is_some_and(|(u, _)| u)
    }

    pub fn to_value(&self) -> Value {
        let b = |x: &[u8]| Value::bytes(x);
        Value::umap(vec![
            (0, b(&self.by)),
            (1, Value::Uint(self.h)),
            (2, b(&self.payout_pk)),
            (3, b(&self.evidence)),
            (
                4,
                self.result
                    .map(|(u, h)| Value::Array(vec![Value::Uint(u as u64), Value::Uint(h)]))
                    .unwrap_or(Value::Null),
            ),
            (5, Value::Uint(self.owed)),
            (
                6,
                Value::Map(
                    self.sigs
                        .iter()
                        .map(|(k, v)| (Value::Uint(*k), b(v)))
                        .collect(),
                ),
            ),
        ])
    }
}

/// `EscrowRec.14` (§15.14).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Beacon {
    /// Zcash height whose block hash seeds the lottery: `zc_tip + beacon_k` at the dispute's block.
    pub z: u64,
    /// Seat → the hash it saw at `z`.
    pub votes: BTreeMap<u64, [u8; 32]>,
    /// `(hash, height)` once `t_seal` seats voted the same hash.
    pub fixed: Option<([u8; 32], u64)>,
    /// А-39.2: indices into [`arbiter_list`] (genesis, then elected) of the arbiters eligible at the dispute's block, ascending. The draw
    /// picks from this snapshot, fixed before the seed is known, so nobody can steer the index after seeing `hash_z`.
    pub cands: Vec<u64>,
}

/// A named arbiter's `ArbAccept` (§15.12): `(fee ‱, payout UA, height)`.
pub type Consent = (u64, String, u64);

impl EscrowRec {
    pub fn party(&self, which: u64) -> Option<Id> {
        match which {
            1 => Some(self.buyer),
            2 => Some(self.seller),
            _ => None,
        }
    }

    pub fn to_value(&self) -> Value {
        let b = |x: &[u8]| Value::bytes(x);
        let seal = |s: &Option<SealRec>| match s {
            None => Value::Null,
            Some(s) => seal_value(s),
        };
        let seats = |v: &Vec<u64>| Value::Array(v.iter().map(|x| Value::Uint(*x)).collect());
        let mut f = vec![
            (0, b(&self.buyer)),
            (1, b(&self.seller)),
            (
                2,
                Value::Array(vec![seal(&self.seals[0]), seal(&self.seals[1])]),
            ),
            (3, seats(&self.acks)),
            (4, seats(&self.naks)),
            (5, self.opened.map(Value::Uint).unwrap_or(Value::Null)),
            (
                6,
                self.dispute
                    .map(|(by, e, h)| Value::Array(vec![Value::Uint(by), b(&e), Value::Uint(h)]))
                    .unwrap_or(Value::Null),
            ),
            (
                7,
                self.arbiter
                    .map(|(a, h)| Value::Array(vec![b(&a), Value::Uint(h)]))
                    .unwrap_or(Value::Null),
            ),
            (
                8,
                Value::Map(
                    self.releases
                        .iter()
                        .map(|(k, v)| (Value::Uint(*k), b(v)))
                        .collect(),
                ),
            ),
            (
                9,
                Value::Map(
                    self.done_votes
                        .iter()
                        .map(|(k, v)| (Value::Uint(*k), b(v)))
                        .collect(),
                ),
            ),
            (
                10,
                self.done
                    .map(|(t, h)| Value::Array(vec![b(&t), Value::Uint(h)]))
                    .unwrap_or(Value::Null),
            ),
        ];
        if let Some((a, c)) = self.terms {
            f.push((11, Value::Array(vec![Value::Uint(a), Value::Uint(c)])));
        }
        if let Some((fee, p)) = &self.arb_terms {
            f.push((12, Value::Array(vec![Value::Uint(*fee), Value::text(p)])));
        }
        if let Some((a, acc)) = &self.named {
            let acc = match acc {
                None => Value::Null,
                Some((fee, p, h)) => {
                    Value::Array(vec![Value::Uint(*fee), Value::text(p), Value::Uint(*h)])
                }
            };
            f.push((13, Value::Array(vec![b(a), acc])));
        }
        if let Some(bc) = &self.beacon {
            f.push((
                14,
                Value::Array(vec![
                    Value::Uint(bc.z),
                    Value::Map(
                        bc.votes
                            .iter()
                            .map(|(k, v)| (Value::Uint(*k), b(v)))
                            .collect(),
                    ),
                    bc.fixed
                        .map(|(x, h)| Value::Array(vec![b(&x), Value::Uint(h)]))
                        .unwrap_or(Value::Null),
                    Value::Array(bc.cands.iter().map(|i| Value::Uint(*i)).collect()),
                ]),
            ));
        }
        if !self.rotations.is_empty() {
            f.push((
                15,
                Value::Map(
                    self.rotations
                        .iter()
                        .map(|(k, (e, m))| {
                            (Value::Uint(*k), Value::Array(vec![Value::Uint(*e), b(m)]))
                        })
                        .collect(),
                ),
            ));
        }
        if let Some((o, h)) = self.ruled {
            f.push((16, Value::Array(vec![Value::Uint(o), Value::Uint(h)])));
        }
        if let Some(a) = &self.appeal {
            f.push((17, a.to_value()));
        }
        if self.cover.iter().any(Option::is_some) {
            let c = |x: Option<u64>| x.map(Value::Uint).unwrap_or(Value::Null);
            f.push((18, Value::Array(vec![c(self.cover[0]), c(self.cover[1])])));
        }
        Value::umap(f)
    }

    /// Seat-key epoch of `seat`'s pieces (§15.15): its latest `SealRotate`, else the older of the two seals' epochs.
    pub fn piece_epoch(&self, seat: u64) -> u64 {
        match self.rotations.get(&seat) {
            Some((e, _)) => *e,
            None => self
                .seals
                .iter()
                .map(|x| x.as_ref().and_then(|x| x.epoch).unwrap_or(0))
                .min()
                .unwrap_or(0),
        }
    }

    /// Lifecycle name for reports: `sealing`, `opened`, `disputed`, `assigned`, `released` (≥ t pieces), `done`.
    pub fn phase(&self, t_seal: u64) -> &'static str {
        if self.done.is_some() {
            "done"
        } else if self.arbiter.is_some() && self.releases.len() as u64 >= t_seal {
            "released"
        } else if self.arbiter.is_some() {
            "assigned"
        } else if self.dispute.is_some() {
            "disputed"
        } else if self.opened.is_some() {
            "opened"
        } else {
            "sealing"
        }
    }

    /// Public points derived from both seals: `(group key Y = C_10 + C_20, Y_3 = Σ_i C_i0 + 3·C_i1)`.
    pub fn derived(&self) -> Option<(Point, Point)> {
        use group::Group;
        let mut y = Point::identity();
        let mut y3 = Point::identity();
        let three = crate::group::Scalar::from(3u64);
        for s in &self.seals {
            let s = s.as_ref()?;
            let c0 = decode_point(&s.c[0]).ok()?;
            let c1 = decode_point(&s.c[1]).ok()?;
            y += c0;
            y3 += c0 + c1 * three;
        }
        Some((y, y3))
    }
}

/// `State.escrows` → canonical map value (`setup_hash => EscrowRec`).
pub fn escrows_value(m: &BTreeMap<[u8; 32], EscrowRec>) -> Value {
    Value::Map(
        m.iter()
            .map(|(k, r)| (Value::bytes(k), r.to_value()))
            .collect(),
    )
}

/// `State.arbs[id]` (§15.9).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct ArbRec {
    /// Last `ArbRegister`: `(payout UA, fee ‱, height)`.
    pub reg: Option<(String, u64, u64)>,
    pub stake: Option<StakeRec>,
    /// Field 2 (§15.16): the last vote about this ID — standing (`ArbStand`) or removal (`ArbRecall`); only when present.
    pub poll: Option<Poll>,
    /// Field 3: won its election: `(ek, x_pk, height from which it serves)`; only when present.
    pub elected: Option<(Vec<u8>, [u8; 32], u64)>,
    /// Field 4: removed by vote from this height on; only when present.
    pub recalled: Option<u64>,
    /// Field 5 (А-92): admitted at this height by the cold-start rule, without a vote; only when present.
    pub cold: Option<u64>,
}

/// A secret arbiter vote (§15.16, А-82): `kind` 0 — the ID stands (`ek`, `x_pk` its KEM address), 1 — removal of
/// the arbiter. Ballots are ElGamal under the tally committee's key (as `VoteEnc`), each multiplied by its voter's
/// weight; only the weighted sums are ever decrypted, by `t` committee shares after the window.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Poll {
    pub kind: u64,
    pub ek: Vec<u8>,
    pub x_pk: [u8; 32],
    /// Opening height: ballots in `[h, h + window)`; weights and deals count up to `h`.
    pub h: u64,
    /// Voter → weight (who voted is public, how — not).
    pub voters: BTreeMap<Id, u64>,
    /// `Σ w·[A_y, B_y, A_n, B_n]`.
    pub sums: [[u8; 32]; 4],
    /// Committee member → `[D_y, D_n]`.
    pub shares: BTreeMap<u64, [[u8; 32]; 2]>,
    /// `(yes weight, no weight, height)` once `t` shares decrypted the sums.
    pub result: Option<(u64, u64, u64)>,
    /// Field 8 (А-84): snapshot `(leaf count, root)` of the reputation tree at the opening (`zk` only).
    pub rep: Option<(u64, [u8; 32])>,
    /// Field 9 (А-110): the case of an appeal (`kind` 2); only when present.
    pub case: Option<[u8; 32]>,
}

impl Poll {
    /// The ballot context of this vote: `H("ZKF_ArbPoll_v1", target ‖ LE64(kind) ‖ LE64(h))` (the `proposal` of
    /// `ballot_ctx` and of the tally DLEQ; another domain than governance `MsgId`s).
    pub fn id(&self, target: &Id) -> [u8; 32] {
        h_parts(
            "ZKF_ArbPoll_v1",
            &[target, &self.kind.to_le_bytes(), &self.h.to_le_bytes()],
        )
    }

    pub fn total(&self) -> u64 {
        self.voters.values().sum()
    }

    /// Passed: `yes ≥ quorum` points and `3·yes ≥ 2·(yes + no)`.
    pub fn passed(&self, e: &ElectCfg) -> bool {
        self.result.is_some_and(|(y, n, _)| {
            y >= e.quorum.saturating_mul(10) && 3 * y as u128 >= 2 * (y as u128 + n as u128)
        })
    }

    pub fn to_value(&self) -> Value {
        let b = |x: &[u8]| Value::bytes(x);
        let mut f = vec![
            (0, Value::Uint(self.kind)),
            (1, b(&self.ek)),
            (2, b(&self.x_pk)),
            (3, Value::Uint(self.h)),
            (
                4,
                Value::Map(
                    self.voters
                        .iter()
                        .map(|(k, w)| (b(k), Value::Uint(*w)))
                        .collect(),
                ),
            ),
            (5, Value::Array(self.sums.iter().map(|x| b(x)).collect())),
            (
                6,
                Value::Map(
                    self.shares
                        .iter()
                        .map(|(k, d)| (Value::Uint(*k), Value::Array(vec![b(&d[0]), b(&d[1])])))
                        .collect(),
                ),
            ),
            (
                7,
                self.result
                    .map(|(y, n, h)| {
                        Value::Array(vec![Value::Uint(y), Value::Uint(n), Value::Uint(h)])
                    })
                    .unwrap_or(Value::Null),
            ),
        ];
        if let Some((n, root)) = &self.rep {
            f.push((8, Value::Array(vec![Value::Uint(*n), b(root)])));
        }
        if let Some(c) = &self.case {
            f.push((9, b(c)));
        }
        Value::umap(f)
    }
}

/// The arbiter's Zcash stake as the chain knows it (§15.9). The penalties stay in the `StakeLock` message (`msg`).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct StakeRec {
    pub msg: MsgId,
    pub txid: [u8; 32],
    pub vout: u64,
    pub value: u64,
    pub refund_after: u64,
    pub arb_pk: Vec<u8>,
    pub acks: Vec<u64>,
    pub naks: Vec<u64>,
    /// Height at which `t_seal` seats acked ok.
    pub active: Option<u64>,
    /// `(height, MsgId)` of the accepted `StakeSlash`.
    pub slashed: Option<(u64, MsgId)>,
    /// Seat → committee signature under the 100 % penalty.
    pub sigs: BTreeMap<u64, Vec<u8>>,
}

impl ArbRec {
    pub fn to_value(&self) -> Value {
        let b = |x: &[u8]| Value::bytes(x);
        let seats = |v: &Vec<u64>| Value::Array(v.iter().map(|x| Value::Uint(*x)).collect());
        let reg = match &self.reg {
            None => Value::Null,
            Some((p, fee, h)) => {
                Value::Array(vec![Value::text(p), Value::Uint(*fee), Value::Uint(*h)])
            }
        };
        let stake = match &self.stake {
            None => Value::Null,
            Some(st) => Value::umap(vec![
                (0, b(&st.msg)),
                (1, b(&st.txid)),
                (2, Value::Uint(st.vout)),
                (3, Value::Uint(st.value)),
                (4, Value::Uint(st.refund_after)),
                (5, b(&st.arb_pk)),
                (6, seats(&st.acks)),
                (7, seats(&st.naks)),
                (8, st.active.map(Value::Uint).unwrap_or(Value::Null)),
                (
                    9,
                    st.slashed
                        .map(|(h, m)| Value::Array(vec![Value::Uint(h), b(&m)]))
                        .unwrap_or(Value::Null),
                ),
                (
                    10,
                    Value::Map(
                        st.sigs
                            .iter()
                            .map(|(k, v)| (Value::Uint(*k), b(v)))
                            .collect(),
                    ),
                ),
            ]),
        };
        let mut f = vec![(0, reg), (1, stake)];
        if let Some(p) = &self.poll {
            f.push((2, p.to_value()));
        }
        if let Some((ek, x, from)) = &self.elected {
            f.push((
                3,
                Value::Array(vec![Value::bytes(ek), Value::bytes(x), Value::Uint(*from)]),
            ));
        }
        if let Some(r) = self.recalled {
            f.push((4, Value::Uint(r)));
        }
        if let Some(c) = self.cold {
            f.push((5, Value::Uint(c)));
        }
        Value::umap(f)
    }

    /// The stake is accepted by the committee and not slashed.
    pub fn live_stake(&self) -> Option<&StakeRec> {
        self.stake
            .as_ref()
            .filter(|st| st.active.is_some() && st.slashed.is_none())
    }
}

/// `State.arbs` → canonical map value.
pub fn arbs_value(m: &BTreeMap<Id, ArbRec>) -> Value {
    Value::Map(
        m.iter()
            .map(|(k, r)| (Value::bytes(k), r.to_value()))
            .collect(),
    )
}

/// `H_esc(dom, x) = BLAKE2b-256(personal = "ZKF_EscrowH_v1\0\0", u8(|dom|) ‖ dom ‖ x)` (ES-1 §1; same as
/// `zbond_testnet::escrow::h_esc`, checked by a test there).
pub fn h_esc(dom: &str, parts: &[&[u8]]) -> [u8; 32] {
    assert!(dom.len() <= 255, "domain too long");
    let mut st = blake2b_simd::Params::new()
        .hash_length(32)
        .personal(b"ZKF_EscrowH_v1\0\0")
        .to_state();
    st.update(&[dom.len() as u8]);
    st.update(dom.as_bytes());
    for p in parts {
        st.update(p);
    }
    let mut out = [0u8; 32];
    out.copy_from_slice(st.finalize().as_bytes());
    out
}

/// A well-formed outcome encoding (ES-1 §10): `0x01` release, `0x02` refund, `0x03 ‖ LE64(D)` with `D > 0`.
pub fn outcome_ok(o: &[u8]) -> bool {
    match o {
        [1] | [2] => true,
        [3, d @ ..] if d.len() == 8 => u64::from_le_bytes(d.try_into().expect("8")) > 0,
        _ => false,
    }
}

/// The ruling-v2 digest (ES-1 §10).
pub fn ruling_digest(
    setup_hash: &[u8; 32],
    chain_id: &[u8; 32],
    arbiter: &Id,
    outcome: &[u8],
) -> [u8; 32] {
    h_esc(DOM_RULING_V2, &[setup_hash, chain_id, arbiter, outcome])
}

/// One ruling of the slash evidence: `[outcome, ed_sig, mldsa_sig]`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RulingEv {
    pub outcome: Vec<u8>,
    pub ed_sig: [u8; 64],
    pub mldsa_sig: Vec<u8>,
}

impl RulingEv {
    fn to_value(&self) -> Value {
        Value::Array(vec![
            Value::bytes(&self.outcome),
            Value::bytes(&self.ed_sig),
            Value::bytes(&self.mldsa_sig),
        ])
    }
    fn parse(v: &Value) -> Result<RulingEv, u16> {
        match v.as_array() {
            Some([o, e, m]) => Ok(RulingEv {
                outcome: o.as_bytes().ok_or(E_DECODE)?.to_vec(),
                ed_sig: e.as_bytes_n::<64>().ok_or(E_DECODE)?,
                mldsa_sig: m.as_bytes().ok_or(E_DECODE)?.to_vec(),
            }),
            _ => Err(E_DECODE),
        }
    }
}

// ------------------------------------------------------------------------------------------------ bodies

/// Parsed escrow message body (schema step 4: forms only; rules are in [`apply`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EscBody {
    /// `terms` = fields 6, 7: `(amount, arb_fee_cap)` (§15.8), both or neither.
    Seal {
        setup_hash: [u8; 32],
        dealer: u64,
        peer: Id,
        c: [[u8; 32]; 2],
        d: Vec<[u8; 32]>,
        enc: Vec<Vec<u8>>,
        terms: Option<(u64, u64)>,
        /// Field 8 (§15.12): the arbiter both parties chose (only with `terms`).
        named: Option<Id>,
        /// Field 9 (§15.15): seat-key epoch of the pieces (required iff `epoch_len`).
        epoch: Option<u64>,
    },
    Ack {
        setup_hash: [u8; 32],
        seat: u64,
        ok: bool,
    },
    Dispute {
        setup_hash: [u8; 32],
        by: u64,
        evidence: [u8; 32],
    },
    Release {
        setup_hash: [u8; 32],
        seat: u64,
        enc: [Vec<u8>; 2],
    },
    Done {
        setup_hash: [u8; 32],
        seat: u64,
        txid: [u8; 32],
    },
    ArbRegister {
        payout: String,
        fee: u64,
    },
    ArbStand {
        ek: Vec<u8>,
        x_pk: [u8; 32],
    },
    ArbVote {
        target: Id,
        ct: [[u8; 32]; 4],
        proof: Vec<u8>,
    },
    ArbRecall {
        arbiter: Id,
    },
    /// §15.18 (А-86): the assigned arbiter's outcome of the case (1 release, 2 refund, 3 compensate).
    ArbRuled {
        setup_hash: [u8; 32],
        outcome: u64,
    },
    /// §15.20 (А-110): appeal of the case's ruling by the party it went against.
    ArbAppeal {
        setup_hash: [u8; 32],
        payout_pk: [u8; 33],
        evidence: [u8; 32],
    },
    /// §15.20 (А-110): a seat's signature under the court payout of an upheld appeal.
    CourtPaySig {
        setup_hash: [u8; 32],
        seat: u64,
        sig: Vec<u8>,
    },
    /// §15.21 (А-110): the lowest stake cover (‱, 5 000–10 000) this party accepts for the case's arbiter.
    CoverConsent {
        setup_hash: [u8; 32],
        cover: u64,
    },
    RepKey {
        tau: [u8; 32],
    },
    RepBind {
        escrow: [u8; 32],
        cm: [u8; 32],
        proof: Vec<u8>,
    },
    ArbVoteZk {
        target: Id,
        ct: [[u8; 32]; 4],
        proof: Vec<u8>,
        nu: [u8; 32],
        slots: u64,
        lams: Vec<[u8; 32]>,
        kaps: Vec<[u8; 32]>,
        wsum: u64,
        stark: Vec<u8>,
    },
    ArbTally {
        target: Id,
        member: u64,
        d: [[u8; 32]; 2],
        proof: [u8; 64],
    },
    StakeLock {
        txid: [u8; 32],
        vout: u64,
        value: u64,
        refund_after: u64,
        arb_pk: [u8; 33],
        penalties: [Vec<u8>; 3],
    },
    StakeAck {
        arbiter: Id,
        seat: u64,
        ok: bool,
    },
    StakeSlash {
        setup_hash: [u8; 32],
        ev: [RulingEv; 2],
    },
    StakeSlashSig {
        arbiter: Id,
        seat: u64,
        sig: Vec<u8>,
    },
    ArbAccept {
        setup_hash: [u8; 32],
        fee: u64,
    },
    BeaconVote {
        setup_hash: [u8; 32],
        seat: u64,
        z: u64,
        hash: [u8; 32],
    },
    SeatKey {
        seat: u64,
        epoch: u64,
        ek: Vec<u8>,
        x_pk: [u8; 32],
    },
    SealRotate {
        setup_hash: [u8; 32],
        seat: u64,
        epoch: u64,
        enc: [Vec<u8>; 2],
    },
}

impl EscBody {
    pub fn typ(&self) -> u64 {
        match self {
            EscBody::Seal { .. } => T_ESCROW_SEAL,
            EscBody::Ack { .. } => T_SEAL_ACK,
            EscBody::Dispute { .. } => T_DISPUTE_OPEN,
            EscBody::Release { .. } => T_SHARE_RELEASE,
            EscBody::Done { .. } => T_ESCROW_DONE,
            EscBody::ArbRegister { .. } => T_ARB_REGISTER,
            EscBody::ArbStand { .. } => T_ARB_STAND,
            EscBody::ArbVote { .. } => T_ARB_VOTE,
            EscBody::ArbRecall { .. } => T_ARB_RECALL,
            EscBody::ArbRuled { .. } => T_ARB_RULED,
            EscBody::ArbAppeal { .. } => T_ARB_APPEAL,
            EscBody::CourtPaySig { .. } => T_COURT_PAY_SIG,
            EscBody::CoverConsent { .. } => T_COVER_CONSENT,
            EscBody::ArbTally { .. } => T_ARB_TALLY,
            EscBody::RepKey { .. } => T_REP_KEY,
            EscBody::RepBind { .. } => T_REP_BIND,
            EscBody::ArbVoteZk { .. } => T_ARB_VOTE_ZK,
            EscBody::StakeLock { .. } => T_STAKE_LOCK,
            EscBody::StakeAck { .. } => T_STAKE_ACK,
            EscBody::StakeSlash { .. } => T_STAKE_SLASH,
            EscBody::StakeSlashSig { .. } => T_STAKE_SLASH_SIG,
            EscBody::ArbAccept { .. } => T_ARB_ACCEPT,
            EscBody::BeaconVote { .. } => T_BEACON_VOTE,
            EscBody::SeatKey { .. } => T_SEAT_KEY,
            EscBody::SealRotate { .. } => T_SEAL_ROTATE,
        }
    }

    /// The escrow the message is about (`None` for the arbiter's own registration and stake messages).
    pub fn setup_hash(&self) -> Option<[u8; 32]> {
        match self {
            EscBody::Seal { setup_hash, .. }
            | EscBody::Ack { setup_hash, .. }
            | EscBody::Dispute { setup_hash, .. }
            | EscBody::Release { setup_hash, .. }
            | EscBody::Done { setup_hash, .. }
            | EscBody::StakeSlash { setup_hash, .. }
            | EscBody::ArbAppeal { setup_hash, .. }
            | EscBody::CourtPaySig { setup_hash, .. }
            | EscBody::CoverConsent { setup_hash, .. }
            | EscBody::ArbAccept { setup_hash, .. }
            | EscBody::BeaconVote { setup_hash, .. }
            | EscBody::SealRotate { setup_hash, .. } => Some(*setup_hash),
            _ => None,
        }
    }

    /// The message body (§15.3).
    pub fn to_value(&self) -> Value {
        let b = |x: &[u8]| Value::bytes(x);
        match self {
            EscBody::Seal {
                setup_hash,
                dealer,
                peer,
                c,
                d,
                enc,
                terms,
                named,
                epoch,
            } => {
                let mut f = vec![
                    (0, b(setup_hash)),
                    (1, Value::Uint(*dealer)),
                    (2, b(peer)),
                    (3, Value::Array(vec![b(&c[0]), b(&c[1])])),
                    (4, Value::Array(d.iter().map(|x| b(x)).collect())),
                    (5, Value::Array(enc.iter().map(|x| b(x)).collect())),
                ];
                if let Some((a, cap)) = terms {
                    f.push((6, Value::Uint(*a)));
                    f.push((7, Value::Uint(*cap)));
                }
                if let Some(a) = named {
                    f.push((8, b(a)));
                }
                if let Some(e) = epoch {
                    f.push((9, Value::Uint(*e)));
                }
                Value::umap(f)
            }
            EscBody::Ack {
                setup_hash,
                seat,
                ok,
            } => Value::umap(vec![
                (0, b(setup_hash)),
                (1, Value::Uint(*seat)),
                (2, Value::Bool(*ok)),
            ]),
            EscBody::Dispute {
                setup_hash,
                by,
                evidence,
            } => Value::umap(vec![
                (0, b(setup_hash)),
                (1, Value::Uint(*by)),
                (2, b(evidence)),
            ]),
            EscBody::Release {
                setup_hash,
                seat,
                enc,
            } => Value::umap(vec![
                (0, b(setup_hash)),
                (1, Value::Uint(*seat)),
                (2, Value::Array(vec![b(&enc[0]), b(&enc[1])])),
            ]),
            EscBody::Done {
                setup_hash,
                seat,
                txid,
            } => Value::umap(vec![
                (0, b(setup_hash)),
                (1, Value::Uint(*seat)),
                (2, b(txid)),
            ]),
            EscBody::ArbRegister { payout, fee } => {
                Value::umap(vec![(0, Value::text(payout)), (1, Value::Uint(*fee))])
            }
            EscBody::ArbStand { ek, x_pk } => Value::umap(vec![(0, b(ek)), (1, b(x_pk))]),
            EscBody::ArbVote { target, ct, proof } => Value::umap(vec![
                (0, b(target)),
                (1, Value::Array(ct.iter().map(|x| b(x)).collect())),
                (2, b(proof)),
            ]),
            EscBody::ArbTally {
                target,
                member,
                d,
                proof,
            } => Value::umap(vec![
                (0, b(target)),
                (1, Value::Uint(*member)),
                (2, Value::Array(vec![b(&d[0]), b(&d[1])])),
                (3, b(proof)),
            ]),
            EscBody::ArbRecall { arbiter } => Value::umap(vec![(0, b(arbiter))]),
            EscBody::ArbRuled {
                setup_hash,
                outcome,
            } => Value::umap(vec![(0, b(setup_hash)), (1, Value::Uint(*outcome))]),
            EscBody::ArbAppeal {
                setup_hash,
                payout_pk,
                evidence,
            } => Value::umap(vec![
                (0, b(setup_hash)),
                (1, b(payout_pk)),
                (2, b(evidence)),
            ]),
            EscBody::CourtPaySig {
                setup_hash,
                seat,
                sig,
            } => Value::umap(vec![
                (0, b(setup_hash)),
                (1, Value::Uint(*seat)),
                (2, b(sig)),
            ]),
            EscBody::CoverConsent { setup_hash, cover } => {
                Value::umap(vec![(0, b(setup_hash)), (1, Value::Uint(*cover))])
            }
            EscBody::RepKey { tau } => Value::umap(vec![(0, b(tau))]),
            EscBody::RepBind { escrow, cm, proof } => {
                Value::umap(vec![(0, b(escrow)), (1, b(cm)), (2, b(proof))])
            }
            EscBody::ArbVoteZk {
                target,
                ct,
                proof,
                nu,
                slots,
                lams,
                kaps,
                wsum,
                stark,
            } => Value::umap(vec![
                (0, b(target)),
                (1, Value::Array(ct.iter().map(|x| b(x)).collect())),
                (2, b(proof)),
                (3, b(nu)),
                (4, Value::Uint(*slots)),
                (5, Value::Array(lams.iter().map(|x| b(x)).collect())),
                (6, Value::Array(kaps.iter().map(|x| b(x)).collect())),
                (7, Value::Uint(*wsum)),
                (8, b(stark)),
            ]),
            EscBody::StakeLock {
                txid,
                vout,
                value,
                refund_after,
                arb_pk,
                penalties,
            } => Value::umap(vec![
                (0, b(txid)),
                (1, Value::Uint(*vout)),
                (2, Value::Uint(*value)),
                (3, Value::Uint(*refund_after)),
                (4, b(arb_pk)),
                (5, Value::Array(penalties.iter().map(|x| b(x)).collect())),
            ]),
            EscBody::StakeAck { arbiter, seat, ok } => Value::umap(vec![
                (0, b(arbiter)),
                (1, Value::Uint(*seat)),
                (2, Value::Bool(*ok)),
            ]),
            EscBody::StakeSlash { setup_hash, ev } => Value::umap(vec![
                (0, b(setup_hash)),
                (1, ev[0].to_value()),
                (2, ev[1].to_value()),
            ]),
            EscBody::StakeSlashSig { arbiter, seat, sig } => {
                Value::umap(vec![(0, b(arbiter)), (1, Value::Uint(*seat)), (2, b(sig))])
            }
            EscBody::ArbAccept { setup_hash, fee } => {
                Value::umap(vec![(0, b(setup_hash)), (1, Value::Uint(*fee))])
            }
            EscBody::BeaconVote {
                setup_hash,
                seat,
                z,
                hash,
            } => Value::umap(vec![
                (0, b(setup_hash)),
                (1, Value::Uint(*seat)),
                (2, Value::Uint(*z)),
                (3, b(hash)),
            ]),
            EscBody::SeatKey {
                seat,
                epoch,
                ek,
                x_pk,
            } => Value::umap(vec![
                (0, Value::Uint(*seat)),
                (1, Value::Uint(*epoch)),
                (2, b(ek)),
                (3, b(x_pk)),
            ]),
            EscBody::SealRotate {
                setup_hash,
                seat,
                epoch,
                enc,
            } => Value::umap(vec![
                (0, b(setup_hash)),
                (1, Value::Uint(*seat)),
                (2, Value::Uint(*epoch)),
                (3, Value::Array(vec![b(&enc[0]), b(&enc[1])])),
            ]),
        }
    }

    /// Schema of the five bodies: exact keys, `bytes32`, `uint`, `bool`, `bstr` (lengths of pieces and counts are
    /// rules, `E_ESC_FORM`, because they depend on genesis).
    pub fn parse(typ: u64, v: &Value) -> Result<EscBody, u16> {
        let b32 = |v: &Value| v.as_bytes_n::<32>().ok_or(E_DECODE);
        let uint = |v: &Value| v.as_uint().ok_or(E_DECODE);
        let bstrs = |v: &Value| -> Result<Vec<Vec<u8>>, u16> {
            v.as_array()
                .ok_or(E_DECODE)?
                .iter()
                .map(|x| x.as_bytes().map(|b| b.to_vec()).ok_or(E_DECODE))
                .collect()
        };
        Ok(match typ {
            T_ESCROW_SEAL => {
                let f = umap_fields(v, &[0, 1, 2, 3, 4, 5], &[6, 7, 8, 9])?;
                let c = match f[&3].as_array() {
                    Some([a, b]) => [b32(a)?, b32(b)?],
                    _ => return Err(E_DECODE),
                };
                let d = f[&4]
                    .as_array()
                    .ok_or(E_DECODE)?
                    .iter()
                    .map(b32)
                    .collect::<Result<Vec<_>, _>>()?;
                let terms = match (f.get(&6), f.get(&7)) {
                    (None, None) => None,
                    (Some(a), Some(cap)) => Some((uint(a)?, uint(cap)?)),
                    _ => return Err(E_DECODE),
                };
                let named = match f.get(&8) {
                    None => None,
                    Some(_) if terms.is_none() => return Err(E_DECODE),
                    Some(a) => Some(b32(a)?),
                };
                EscBody::Seal {
                    setup_hash: b32(f[&0])?,
                    dealer: uint(f[&1])?,
                    peer: b32(f[&2])?,
                    c,
                    d,
                    enc: bstrs(f[&5])?,
                    terms,
                    named,
                    epoch: f.get(&9).map(|e| uint(e)).transpose()?,
                }
            }
            T_SEAL_ACK => {
                let f = umap_fields(v, &[0, 1, 2], &[])?;
                EscBody::Ack {
                    setup_hash: b32(f[&0])?,
                    seat: uint(f[&1])?,
                    ok: f[&2].as_bool().ok_or(E_DECODE)?,
                }
            }
            T_DISPUTE_OPEN => {
                let f = umap_fields(v, &[0, 1, 2], &[])?;
                EscBody::Dispute {
                    setup_hash: b32(f[&0])?,
                    by: uint(f[&1])?,
                    evidence: b32(f[&2])?,
                }
            }
            T_SHARE_RELEASE => {
                let f = umap_fields(v, &[0, 1, 2], &[])?;
                let enc: [Vec<u8>; 2] = bstrs(f[&2])?.try_into().map_err(|_| E_DECODE)?;
                EscBody::Release {
                    setup_hash: b32(f[&0])?,
                    seat: uint(f[&1])?,
                    enc,
                }
            }
            T_ESCROW_DONE => {
                let f = umap_fields(v, &[0, 1, 2], &[])?;
                EscBody::Done {
                    setup_hash: b32(f[&0])?,
                    seat: uint(f[&1])?,
                    txid: b32(f[&2])?,
                }
            }
            T_ARB_REGISTER => {
                let f = umap_fields(v, &[0, 1], &[])?;
                EscBody::ArbRegister {
                    payout: f[&0].as_text().ok_or(E_DECODE)?.to_string(),
                    fee: uint(f[&1])?,
                }
            }
            T_ARB_STAND => {
                let f = umap_fields(v, &[0, 1], &[])?;
                EscBody::ArbStand {
                    ek: f[&0].as_bytes().ok_or(E_DECODE)?.to_vec(),
                    x_pk: b32(f[&1])?,
                }
            }
            T_ARB_VOTE => {
                let f = umap_fields(v, &[0, 1, 2], &[])?;
                let ct: [[u8; 32]; 4] = match f[&1].as_array() {
                    Some(a) if a.len() == 4 => {
                        let mut o = [[0u8; 32]; 4];
                        for (k, x) in a.iter().enumerate() {
                            o[k] = b32(x)?;
                        }
                        o
                    }
                    _ => return Err(E_DECODE),
                };
                EscBody::ArbVote {
                    target: b32(f[&0])?,
                    ct,
                    proof: f[&2].as_bytes().ok_or(E_DECODE)?.to_vec(),
                }
            }
            T_ARB_TALLY => {
                let f = umap_fields(v, &[0, 1, 2, 3], &[])?;
                let d = match f[&2].as_array() {
                    Some([a, b]) => [b32(a)?, b32(b)?],
                    _ => return Err(E_DECODE),
                };
                EscBody::ArbTally {
                    target: b32(f[&0])?,
                    member: uint(f[&1])?,
                    d,
                    proof: f[&3].as_bytes_n::<64>().ok_or(E_DECODE)?,
                }
            }
            T_ARB_RECALL => {
                let f = umap_fields(v, &[0], &[])?;
                EscBody::ArbRecall {
                    arbiter: b32(f[&0])?,
                }
            }
            T_ARB_RULED => {
                let f = umap_fields(v, &[0, 1], &[])?;
                EscBody::ArbRuled {
                    setup_hash: b32(f[&0])?,
                    outcome: f[&1].as_uint().ok_or(E_DECODE)?,
                }
            }
            T_ARB_APPEAL => {
                let f = umap_fields(v, &[0, 1, 2], &[])?;
                EscBody::ArbAppeal {
                    setup_hash: b32(f[&0])?,
                    payout_pk: f[&1].as_bytes_n::<33>().ok_or(E_DECODE)?,
                    evidence: b32(f[&2])?,
                }
            }
            T_COVER_CONSENT => {
                let f = umap_fields(v, &[0, 1], &[])?;
                EscBody::CoverConsent {
                    setup_hash: b32(f[&0])?,
                    cover: uint(f[&1])?,
                }
            }
            T_COURT_PAY_SIG => {
                let f = umap_fields(v, &[0, 1, 2], &[])?;
                EscBody::CourtPaySig {
                    setup_hash: b32(f[&0])?,
                    seat: f[&1].as_uint().ok_or(E_DECODE)?,
                    sig: f[&2].as_bytes().ok_or(E_DECODE)?.to_vec(),
                }
            }
            T_REP_KEY => {
                let f = umap_fields(v, &[0], &[])?;
                EscBody::RepKey { tau: b32(f[&0])? }
            }
            T_REP_BIND => {
                let f = umap_fields(v, &[0, 1, 2], &[])?;
                EscBody::RepBind {
                    escrow: b32(f[&0])?,
                    cm: b32(f[&1])?,
                    proof: f[&2].as_bytes().ok_or(E_DECODE)?.to_vec(),
                }
            }
            T_ARB_VOTE_ZK => {
                let f = umap_fields(v, &[0, 1, 2, 3, 4, 5, 6, 7, 8], &[])?;
                let arr = |x: &Value, n: Option<usize>| -> Result<Vec<[u8; 32]>, u16> {
                    let a = x.as_array().ok_or(E_DECODE)?;
                    if n.is_some_and(|n| a.len() != n) || a.len() > zbond_zkrep::MAX_SLOTS {
                        return Err(E_DECODE);
                    }
                    a.iter().map(b32).collect()
                };
                let ct: [[u8; 32]; 4] = arr(f[&1], Some(4))?.try_into().map_err(|_| E_DECODE)?;
                EscBody::ArbVoteZk {
                    target: b32(f[&0])?,
                    ct,
                    proof: f[&2].as_bytes().ok_or(E_DECODE)?.to_vec(),
                    nu: b32(f[&3])?,
                    slots: uint(f[&4])?,
                    lams: arr(f[&5], None)?,
                    kaps: arr(f[&6], None)?,
                    wsum: uint(f[&7])?,
                    stark: f[&8].as_bytes().ok_or(E_DECODE)?.to_vec(),
                }
            }
            T_STAKE_LOCK => {
                let f = umap_fields(v, &[0, 1, 2, 3, 4, 5], &[])?;
                let penalties: [Vec<u8>; 3] = bstrs(f[&5])?.try_into().map_err(|_| E_DECODE)?;
                EscBody::StakeLock {
                    txid: b32(f[&0])?,
                    vout: uint(f[&1])?,
                    value: uint(f[&2])?,
                    refund_after: uint(f[&3])?,
                    arb_pk: f[&4].as_bytes_n::<33>().ok_or(E_DECODE)?,
                    penalties,
                }
            }
            T_STAKE_ACK => {
                let f = umap_fields(v, &[0, 1, 2], &[])?;
                EscBody::StakeAck {
                    arbiter: b32(f[&0])?,
                    seat: uint(f[&1])?,
                    ok: f[&2].as_bool().ok_or(E_DECODE)?,
                }
            }
            T_STAKE_SLASH => {
                let f = umap_fields(v, &[0, 1, 2], &[])?;
                EscBody::StakeSlash {
                    setup_hash: b32(f[&0])?,
                    ev: [RulingEv::parse(f[&1])?, RulingEv::parse(f[&2])?],
                }
            }
            T_ARB_ACCEPT => {
                let f = umap_fields(v, &[0, 1], &[])?;
                EscBody::ArbAccept {
                    setup_hash: b32(f[&0])?,
                    fee: uint(f[&1])?,
                }
            }
            T_BEACON_VOTE => {
                let f = umap_fields(v, &[0, 1, 2, 3], &[])?;
                EscBody::BeaconVote {
                    setup_hash: b32(f[&0])?,
                    seat: uint(f[&1])?,
                    z: uint(f[&2])?,
                    hash: b32(f[&3])?,
                }
            }
            T_SEAT_KEY => {
                let f = umap_fields(v, &[0, 1, 2, 3], &[])?;
                EscBody::SeatKey {
                    seat: uint(f[&0])?,
                    epoch: uint(f[&1])?,
                    ek: f[&2].as_bytes().ok_or(E_DECODE)?.to_vec(),
                    x_pk: b32(f[&3])?,
                }
            }
            T_SEAL_ROTATE => {
                let f = umap_fields(v, &[0, 1, 2, 3], &[])?;
                let enc: [Vec<u8>; 2] = bstrs(f[&3])?.try_into().map_err(|_| E_DECODE)?;
                EscBody::SealRotate {
                    setup_hash: b32(f[&0])?,
                    seat: uint(f[&1])?,
                    epoch: uint(f[&2])?,
                    enc,
                }
            }
            T_STAKE_SLASH_SIG => {
                let f = umap_fields(v, &[0, 1, 2], &[])?;
                EscBody::StakeSlashSig {
                    arbiter: b32(f[&0])?,
                    seat: uint(f[&1])?,
                    sig: f[&2].as_bytes().ok_or(E_DECODE)?.to_vec(),
                }
            }
            _ => return Err(E_UNKNOWN_TYPE),
        })
    }
}

fn point_ok(b: &[u8; 32]) -> Result<(), u16> {
    let p = decode_point(b).map_err(|_| E_ESC_FORM)?;
    if is_identity(&p) {
        return Err(E_ESC_FORM);
    }
    Ok(())
}

fn insert_sorted(v: &mut Vec<u64>, x: u64) {
    if let Err(pos) = v.binary_search(&x) {
        v.insert(pos, x);
    }
}

fn seat_ok(g: &Genesis, author: &Id, seat: u64) -> Result<(), u16> {
    if seat >= g.n_validators() || g.validators[seat as usize] != *author {
        return Err(E_ESC_SEAT);
    }
    Ok(())
}

/// Type rules (§15.5), applied on a copy of the state by `apply_msg` (atomic).
pub fn apply(
    s: &mut State,
    g: &Genesis,
    author: &Id,
    id: &MsgId,
    body: EscBody,
) -> Result<(), u16> {
    let cfg = g.escrow.as_ref().ok_or(E_ESC_CONFIG)?;
    let h = s.height;
    let n = g.n_validators();
    match body {
        EscBody::Seal {
            setup_hash,
            dealer,
            peer,
            c,
            d,
            enc,
            terms,
            named,
            epoch,
        } => {
            if dealer != 1 && dealer != 2 {
                return Err(E_ESC_DEALER);
            }
            // §15.15: with seat-key epochs the seal names the epoch whose keys it used: the current one or the last.
            match (cfg.epoch_len, epoch) {
                (None, None) => {}
                (Some(_), Some(e)) => {
                    let cur = cfg.epoch(h);
                    if e != cur && e.saturating_add(1) != cur {
                        return Err(E_EPOCH);
                    }
                }
                _ => return Err(E_ESC_FORM),
            }
            match (&cfg.stake, terms) {
                (Some(_), Some((amount, cap)))
                    if (1..=MAX_MONEY).contains(&amount) && cap <= 10_000 => {}
                (None, None) => {}
                _ => return Err(E_ESC_FORM),
            }
            if d.len() as u64 != cfg.t_seal - 1
                || enc.len() as u64 != n
                || enc.iter().any(|e| e.len() != SEALED_PIECE_LEN)
            {
                return Err(E_ESC_FORM);
            }
            for p in c.iter().chain(d.iter()) {
                point_ok(p)?;
            }
            if peer == *author || !s.ids.contains_key(&peer) || g.is_banned(&peer) {
                return Err(E_ESC_DEALER);
            }
            let (buyer, seller) = if dealer == 1 {
                (*author, peer)
            } else {
                (peer, *author)
            };
            if let Some(a) = named {
                arbiter_of(g, s, &a).ok_or(E_ARB_NOT_ARBITER)?;
                if a == buyer || a == seller {
                    return Err(E_ESC_FORM);
                }
            }
            // А-31.7: a seal never locks a setup_hash for its author alone. It waits until the peer it names answers
            // with the other dealer's seal naming it back; only that pair creates the EscrowRec. A front-runner's seal
            // for someone else's setup_hash waits forever and is dropped when the real pair forms.
            if s.escrows.contains_key(&setup_hash)
                || s.seal_wait.contains_key(&(setup_hash, *author))
            {
                return Err(E_ESC_DUP);
            }
            let me = SealRec {
                msg: *id,
                c,
                d,
                epoch,
            };
            let pair = s
                .seal_wait
                .get(&(setup_hash, peer))
                .filter(|w| w.dealer == 3 - dealer && w.peer == *author)
                .cloned();
            match pair {
                None => {
                    s.seal_wait.insert(
                        (setup_hash, *author),
                        SealWait {
                            h,
                            dealer,
                            peer,
                            seal: me,
                            terms,
                            named,
                        },
                    );
                }
                Some(w) => {
                    if w.terms != terms || w.named != named {
                        return Err(E_ESC_TERMS);
                    }
                    let mut seals = [None, None];
                    seals[(dealer - 1) as usize] = Some(me);
                    seals[(w.dealer - 1) as usize] = Some(w.seal);
                    s.escrows.insert(
                        setup_hash,
                        EscrowRec {
                            buyer,
                            seller,
                            seals,
                            terms,
                            named: named.map(|a| (a, None)),
                            ..Default::default()
                        },
                    );
                    s.seal_wait.retain(|(k, _), _| *k != setup_hash);
                }
            }
        }
        EscBody::Ack {
            setup_hash,
            seat,
            ok,
        } => {
            let rec = s.escrows.get_mut(&setup_hash).ok_or(E_ESC_UNKNOWN)?;
            seat_ok(g, author, seat)?;
            if rec.seals.iter().any(|x| x.is_none()) {
                return Err(E_ESC_STATE);
            }
            if rec.acks.contains(&seat) || rec.naks.contains(&seat) {
                return Err(E_ESC_DUP);
            }
            if ok {
                insert_sorted(&mut rec.acks, seat);
            } else {
                insert_sorted(&mut rec.naks, seat);
            }
            if rec.opened.is_none() && rec.acks.len() as u64 >= cfg.t_seal {
                rec.opened = Some(h);
            }
        }
        EscBody::Dispute {
            setup_hash,
            by,
            evidence,
        } => {
            let rec = s.escrows.get_mut(&setup_hash).ok_or(E_ESC_UNKNOWN)?;
            if rec.done.is_some() {
                return Err(E_ESC_DONE);
            }
            if rec.opened.is_none() || rec.dispute.is_some() {
                return Err(E_ESC_STATE);
            }
            if rec.party(by) != Some(*author) {
                return Err(E_ESC_NOT_PARTY);
            }
            rec.dispute = Some((by, evidence, h));
            if let Some(k) = cfg.beacon_k {
                // §15.14: the lottery waits for Zcash block z, still unmined by the consensus view of this block; its
                // candidates are fixed now (А-39.2).
                let list = arbiter_list(g, s);
                let cands = (0..list.len())
                    .filter(|i| eligible_in(g, s, &list[*i].0, &setup_hash, None))
                    .map(|i| i as u64)
                    .collect();
                let rec = s.escrows.get_mut(&setup_hash).ok_or(E_ESC_UNKNOWN)?;
                rec.beacon = Some(Beacon {
                    z: s.zc_tip.saturating_add(k),
                    cands,
                    ..Default::default()
                });
            }
        }
        EscBody::Release {
            setup_hash,
            seat,
            enc,
        } => {
            let rec = s.escrows.get_mut(&setup_hash).ok_or(E_ESC_UNKNOWN)?;
            seat_ok(g, author, seat)?;
            if rec.done.is_some() {
                return Err(E_ESC_DONE);
            }
            if rec.arbiter.is_none() {
                return Err(E_ESC_NO_ARBITER);
            }
            if !rec.acks.contains(&seat) {
                return Err(E_ESC_NOT_ACKED);
            }
            if rec.releases.contains_key(&seat) {
                return Err(E_ESC_DUP);
            }
            if enc.iter().any(|e| e.len() != SEALED_PIECE_LEN) {
                return Err(E_ESC_FORM);
            }
            rec.releases.insert(seat, *id);
        }
        EscBody::Done {
            setup_hash,
            seat,
            txid,
        } => {
            let rec = s.escrows.get_mut(&setup_hash).ok_or(E_ESC_UNKNOWN)?;
            seat_ok(g, author, seat)?;
            if rec.done.is_some() {
                return Err(E_ESC_DONE);
            }
            if rec.opened.is_none() {
                return Err(E_ESC_STATE);
            }
            if rec.done_votes.contains_key(&seat) {
                return Err(E_ESC_DUP);
            }
            rec.done_votes.insert(seat, txid);
            if rec.done_votes.values().filter(|t| **t == txid).count() as u64 >= cfg.t_seal {
                rec.done = Some((txid, h));
            }
        }
        EscBody::ArbRegister { payout, fee } => {
            let sc = cfg.stake.as_ref().ok_or(E_ESC_CONFIG)?;
            arbiter_of(g, s, author).ok_or(E_ARB_NOT_ARBITER)?;
            if payout.is_empty() || payout.len() > MAX_PAYOUT_LEN {
                return Err(E_ESC_FORM);
            }
            if fee < 1 || fee > sc.fee_max {
                return Err(E_ARB_FEE);
            }
            s.arbs.entry(*author).or_default().reg = Some((payout, fee, h));
        }
        EscBody::ArbStand { ek, x_pk } => {
            // §15.16 (А-80): only someone with completed deals may stand; the chain admits it only if the secret,
            // reputation-weighted vote of people with completed deals passes (А-82).
            let e = cfg.elect.as_ref().ok_or(E_ESC_CONFIG)?;
            if ek.len() != KEM_EK_LEN {
                return Err(E_ESC_FORM);
            }
            if arbiter_of(g, s, author).is_some() {
                return Err(E_ARB_ELECT);
            }
            let r = s.arbs.get(author);
            if r.is_some_and(|r| {
                r.elected.is_some() || r.poll.as_ref().is_some_and(|p| poll_busy(e, p, h))
            }) {
                return Err(E_ARB_ELECT);
            }
            if cold_open(g, s, e, h) {
                // А-92: nobody can vote yet (or no arbiter is left): the ID serves from the next block
                let r = s.arbs.entry(*author).or_default();
                r.elected = Some((ek, x_pk, h + 1));
                r.cold = Some(h);
                r.poll = None;
                return Ok(());
            }
            if deal_rep_min(s, author, h, e.min_zat) < e.deals || lost_recently(s, author, h) {
                return Err(E_ARB_REP);
            }
            let rep = rep_snapshot(e, s);
            s.arbs.entry(*author).or_default().poll = Some(Poll {
                kind: 0,
                ek,
                x_pk,
                h,
                rep,
                ..Default::default()
            });
        }
        EscBody::ArbRuled {
            setup_hash,
            outcome,
        } => {
            // §15.18 (А-86): only the arbiter the chain assigned to this case, once, before the payout is attested.
            cfg.elect.as_ref().ok_or(E_ESC_CONFIG)?;
            let rec = s.escrows.get_mut(&setup_hash).ok_or(E_ESC_UNKNOWN)?;
            if !(1..=3).contains(&outcome) {
                return Err(E_ESC_FORM);
            }
            if rec.arbiter.map(|a| a.0) != Some(*author) {
                return Err(E_ARB_NOT_ARBITER);
            }
            if rec.done.is_some() {
                return Err(E_ESC_DONE);
            }
            if rec.ruled.is_some() {
                return Err(E_ESC_DUP);
            }
            rec.ruled = Some((outcome, h));
        }
        EscBody::ArbAppeal {
            setup_hash,
            payout_pk,
            evidence,
        } => {
            // §15.20 (А-110): the party the ruling went against (either party if the arbiter never posted its ruling)
            // appeals within the window after the ruling or the payout; the electorate votes as on a recall.
            let e = cfg.elect.as_ref().ok_or(E_ESC_CONFIG)?;
            cfg.stake.as_ref().ok_or(E_ESC_CONFIG)?;
            let rec = s.escrows.get(&setup_hash).ok_or(E_ESC_UNKNOWN)?;
            let (a, _) = rec.arbiter.ok_or(E_ESC_NO_ARBITER)?;
            if *author != rec.buyer && *author != rec.seller {
                return Err(E_ESC_NOT_PARTY);
            }
            if loser(rec).is_some_and(|l| l != *author) {
                return Err(E_ESC_NOT_PARTY);
            }
            let since = match (rec.ruled.map(|r| r.1), rec.done.map(|d| d.1)) {
                (None, None) => return Err(E_ESC_STATE),
                (x, y) => x.max(y).expect("one is some"),
            };
            if h >= since.saturating_add(e.window.saturating_mul(APPEAL_WINDOW_MULT)) {
                return Err(E_WINDOW);
            }
            if rec.appeal.is_some() {
                return Err(E_ESC_DUP);
            }
            if !matches!(payout_pk[0], 2 | 3) {
                return Err(E_ESC_FORM);
            }
            if s.arbs
                .get(&a)
                .and_then(|r| r.poll.as_ref())
                .is_some_and(|p| poll_busy(e, p, h))
            {
                return Err(E_ARB_ELECT);
            }
            let rep = rep_snapshot(e, s);
            s.arbs.entry(a).or_default().poll = Some(Poll {
                kind: POLL_APPEAL,
                h,
                rep,
                case: Some(setup_hash),
                ..Default::default()
            });
            s.escrows.get_mut(&setup_hash).expect("checked").appeal = Some(AppealRec {
                by: *author,
                h,
                payout_pk,
                evidence,
                result: None,
                owed: 0,
                sigs: BTreeMap::new(),
            });
        }
        EscBody::CoverConsent { setup_hash, cover } => {
            // §15.21 (А-110): before an arbiter is assigned; each party once (a change of mind: none, the case keeps
            // the stricter value anyway).
            cfg.stake.as_ref().ok_or(E_ESC_CONFIG)?;
            let rec = s.escrows.get_mut(&setup_hash).ok_or(E_ESC_UNKNOWN)?;
            let i = if *author == rec.buyer {
                0
            } else if *author == rec.seller {
                1
            } else {
                return Err(E_ESC_NOT_PARTY);
            };
            if !(MIN_COVER..=10_000).contains(&cover) {
                return Err(E_ESC_FORM);
            }
            if rec.arbiter.is_some() || rec.done.is_some() || rec.named.is_some() {
                return Err(E_ESC_STATE);
            }
            if rec.cover[i].is_some() {
                return Err(E_ESC_DUP);
            }
            rec.cover[i] = Some(cover);
        }
        EscBody::CourtPaySig {
            setup_hash,
            seat,
            sig,
        } => {
            seat_ok(g, author, seat)?;
            let rec = s.escrows.get_mut(&setup_hash).ok_or(E_ESC_UNKNOWN)?;
            let ap = rec.appeal.as_mut().ok_or(E_ESC_STATE)?;
            if !ap.upheld() || ap.owed == 0 {
                return Err(E_ESC_STATE);
            }
            if ap.sigs.contains_key(&seat) {
                return Err(E_ESC_DUP);
            }
            if !(9..=73).contains(&sig.len()) {
                return Err(E_ESC_FORM);
            }
            ap.sigs.insert(seat, sig);
        }
        EscBody::ArbRecall { arbiter } => {
            // §15.16 (А-81): the same people who elect may remove, genesis arbiters included, by the same secret vote.
            let e = cfg.elect.as_ref().ok_or(E_ESC_CONFIG)?;
            arbiter_of(g, s, &arbiter).ok_or(E_ARB_NOT_ARBITER)?;
            let r = s.arbs.get(&arbiter);
            if r.is_some_and(|r| r.recalled.is_some()) {
                return Err(E_ARB_ELECT);
            }
            if r.and_then(|r| r.poll.as_ref())
                .is_some_and(|p| poll_busy(e, p, h))
            {
                return Err(E_ARB_ELECT);
            }
            voter_ok(s, e, author, &arbiter, h)?;
            let rep = rep_snapshot(e, s);
            s.arbs.entry(arbiter).or_default().poll = Some(Poll {
                kind: 1,
                h,
                rep,
                ..Default::default()
            });
        }
        EscBody::ArbVote { target, ct, proof } => {
            let e = cfg.elect.as_ref().ok_or(E_ESC_CONFIG)?;
            if e.zk {
                // А-84: one ballot per member needs one kind of ballot: an open voter could vote twice otherwise.
                return Err(E_ARB_ELECT);
            }
            let p = s
                .arbs
                .get(&target)
                .and_then(|r| r.poll.as_ref())
                .filter(|p| p.result.is_none())
                .ok_or(E_ARB_ELECT)?;
            if h >= p.h.saturating_add(e.window) {
                return Err(E_WINDOW);
            }
            // Weights and deals count up to the opening: nothing done during the vote changes who votes or how much.
            let w = voter_ok(s, e, author, &target, p.h)?;
            if p.voters.contains_key(author) {
                return Err(E_ESC_DUP);
            }
            let pid = p.id(&target);
            let d = crate::ballot::decode_ballot(&ct, &proof)?;
            crate::ballot::verify_decoded_ballot(
                g.committee_pk(),
                &g.chain_id(),
                &pid,
                author,
                &d,
            )?;
            let p = s
                .arbs
                .get_mut(&target)
                .and_then(|r| r.poll.as_mut())
                .expect("checked");
            let ws = crate::group::Scalar::from(w);
            for (sum, pt) in p.sums.iter_mut().zip(d.pts.iter()) {
                let cur = if *sum == [0u8; 32] {
                    Point::identity()
                } else {
                    decode_point(sum).expect("stored")
                };
                *sum = crate::group::encode_point(&(cur + pt * ws));
            }
            p.voters.insert(*author, w);
        }
        EscBody::RepKey { tau } => {
            let e = cfg.elect.as_ref().ok_or(E_ESC_CONFIG)?;
            if !e.zk {
                return Err(E_ESC_CONFIG);
            }
            if zbond_zkrep::dg_from(&tau).is_none() {
                return Err(E_ESC_FORM);
            }
            // One key per identity, forever: a member cannot split its deals over several secrets (А-84.3).
            if s.zkrep.keys.contains_key(author) {
                return Err(E_ESC_DUP);
            }
            s.zkrep.keys.insert(*author, tau);
        }
        EscBody::RepBind { escrow, cm, proof } => {
            let e = cfg.elect.as_ref().ok_or(E_ESC_CONFIG)?;
            if !e.zk {
                return Err(E_ESC_CONFIG);
            }
            let tau = *s.zkrep.keys.get(author).ok_or(E_ARB_REP)?;
            if s.zkrep.bound.contains(&(escrow, *author)) {
                return Err(E_ESC_DUP);
            }
            let (other, w, ep) = rep_leaf_of(s, &escrow, author, e.min_zat).ok_or(E_ARB_REP)?;
            let cmd = zbond_zkrep::dg_from(&cm).ok_or(E_ESC_FORM)?;
            let td = zbond_zkrep::dg_from(&tau).expect("stored");
            let cid = g.chain_id();
            if !zbond_zkrep::verify_bind(
                &td,
                &deal_nonce(&escrow, author),
                &party_dg(&other),
                &cmd,
                &bind_msg(&cid, &escrow, author, &cm),
                &proof,
            ) {
                return Err(E_REP_PROOF);
            }
            if s.zkrep.leaves.len() >= 1 << zbond_zkrep::DEPTH {
                return Err(E_ARB_ELECT);
            }
            s.zkrep.bound.insert((escrow, *author));
            s.zkrep
                .leaves
                .push(zbond_zkrep::dg_bytes(&zbond_zkrep::leaf(&cmd, w, ep)));
        }
        EscBody::ArbVoteZk {
            target,
            ct,
            proof,
            nu,
            slots,
            lams,
            kaps,
            wsum,
            stark,
        } => {
            // §15.17 (А-84): the author is a throwaway ID; who votes and with which deals is behind the STARK.
            let e = cfg.elect.as_ref().ok_or(E_ESC_CONFIG)?;
            if !e.zk {
                return Err(E_ESC_CONFIG);
            }
            let p = s
                .arbs
                .get(&target)
                .and_then(|r| r.poll.as_ref())
                .filter(|p| p.result.is_none())
                .ok_or(E_ARB_ELECT)?;
            if h >= p.h.saturating_add(e.window) {
                return Err(E_WINDOW);
            }
            let (_, root) = p.rep.ok_or(E_ARB_ELECT)?;
            if p.voters.contains_key(&nu) {
                return Err(E_ESC_DUP);
            }
            let slots = usize::try_from(slots).map_err(|_| E_ESC_FORM)?;
            if slots == 0
                || slots > zbond_zkrep::MAX_SLOTS
                || lams.is_empty()
                || lams.len() != kaps.len()
                || lams.len() > slots
                || wsum > (slots as u64) * zbond_zkrep::MAX_W as u64
            {
                return Err(E_ESC_FORM);
            }
            let uniq = |v: &[[u8; 32]]| v.iter().collect::<std::collections::BTreeSet<_>>().len();
            if uniq(&lams) != lams.len() {
                return Err(E_ESC_FORM);
            }
            // The same rules as open ballots (§15.16): `deals` distinct counterparties, weight ≥ 1, capped at 40 points.
            let w = wsum.min(40_000) / 100;
            if (uniq(&kaps) as u64) < e.deals || w == 0 {
                return Err(E_ARB_REP);
            }
            let excl = zk_exclusions(s, &target, p.h);
            if excl.len() > zbond_zkrep::MAX_EXCL {
                return Err(E_ARB_ELECT);
            }
            let dg = |x: &[u8; 32]| zbond_zkrep::dg_from(x).ok_or(E_ESC_FORM);
            let out = zbond_zkrep::VoteOut {
                nu: dg(&nu)?,
                lams: lams.iter().map(dg).collect::<Result<_, _>>()?,
                kaps: kaps.iter().map(dg).collect::<Result<_, _>>()?,
                wsum: wsum as u32,
            };
            let pid = p.id(&target);
            let cid = g.chain_id();
            let d = crate::ballot::decode_ballot(&ct, &proof)?;
            crate::ballot::verify_decoded_ballot(g.committee_pk(), &cid, &pid, &nu, &d)?;
            if !zbond_zkrep::verify_vote(
                &zk_pid(&pid),
                &dg(&root)?,
                zk_epoch(p.h),
                &excl,
                &vote_msg(&cid, &pid, &ct, &proof),
                slots,
                &out,
                &stark,
            ) {
                return Err(E_REP_PROOF);
            }
            let p = s
                .arbs
                .get_mut(&target)
                .and_then(|r| r.poll.as_mut())
                .expect("checked");
            let ws = crate::group::Scalar::from(w);
            for (sum, pt) in p.sums.iter_mut().zip(d.pts.iter()) {
                let cur = if *sum == [0u8; 32] {
                    Point::identity()
                } else {
                    decode_point(sum).expect("stored")
                };
                *sum = crate::group::encode_point(&(cur + pt * ws));
            }
            p.voters.insert(nu, w);
        }
        EscBody::ArbTally {
            target,
            member,
            d,
            proof,
        } => {
            let e = cfg.elect.as_ref().ok_or(E_ESC_CONFIG)?;
            let p = s
                .arbs
                .get(&target)
                .and_then(|r| r.poll.as_ref())
                .filter(|p| p.result.is_none())
                .ok_or(E_ARB_ELECT)?;
            if h < p.h.saturating_add(e.window) {
                return Err(E_WINDOW);
            }
            let (mid, pk_i) = g.member(member).ok_or(E_TALLY_MEMBER)?;
            if mid != author {
                return Err(E_TALLY_MEMBER);
            }
            if p.shares.contains_key(&member) {
                return Err(E_TALLY_DUP);
            }
            let pid = p.id(&target);
            let sum = |i: usize| {
                if p.sums[i] == [0u8; 32] {
                    Point::identity()
                } else {
                    decode_point(&p.sums[i]).expect("stored")
                }
            };
            let (sa_y, sa_n) = (sum(0), sum(2));
            let dy = decode_point(&d[0])?;
            let dn = decode_point(&d[1])?;
            let c = crate::group::decode_scalar(&proof[..32].try_into().expect("64"))?;
            let z = crate::group::decode_scalar(&proof[32..].try_into().expect("64"))?;
            if !crate::ballot::verify_dleq(
                &g.chain_id(),
                &pid,
                member,
                pk_i,
                &sa_y,
                &sa_n,
                &dy,
                &dn,
                &c,
                &z,
            ) {
                return Err(E_TALLY_PROOF);
            }
            let t = g.committee.t as usize;
            let r = s.arbs.get_mut(&target).expect("checked");
            let p = r.poll.as_mut().expect("checked");
            p.shares.insert(member, d);
            if p.shares.len() >= t {
                let set: Vec<u64> = p.shares.keys().take(t).copied().collect();
                let total = p.total();
                let mut out = [0u64; 2];
                for (vi, (sb, di)) in [(1usize, 0usize), (3, 1)].iter().enumerate() {
                    let sbp = if p.sums[*sb] == [0u8; 32] {
                        Point::identity()
                    } else {
                        decode_point(&p.sums[*sb]).expect("stored")
                    };
                    let mut comb = Point::identity();
                    for &i in &set {
                        comb += decode_point(&p.shares[&i][*di]).expect("checked")
                            * crate::ballot::lagrange_at_zero(i, &set);
                    }
                    out[vi] =
                        crate::ballot::small_dlog(&(sbp - comb), total).ok_or(E_TALLY_PROOF)?;
                }
                p.result = Some((out[0], out[1], h));
                let passed = p.passed(e);
                let case = p.case.filter(|_| p.kind == POLL_APPEAL);
                if passed {
                    // From the next block: the list seen by this block's hooks and messages does not move (append-only).
                    if p.kind == 0 {
                        r.elected = Some((p.ek.clone(), p.x_pk, h + 1));
                    } else if r.recalled.is_none() {
                        r.recalled = Some(h + 1);
                    }
                    // А-110: an upheld appeal slashes the whole stake (the committee then signs pen_100)
                    if case.is_some() {
                        if let Some(st) = r.stake.as_mut().filter(|st| st.active.is_some()) {
                            if st.slashed.is_none() {
                                st.slashed = Some((h, pid));
                            }
                        }
                    }
                }
                if let Some(sh) = case {
                    let rec = s
                        .escrows
                        .get_mut(&sh)
                        .expect("an appeal names a known case");
                    let owed = if passed {
                        rec.terms.map_or(0, |t| t.0)
                    } else {
                        0
                    };
                    let ap = rec.appeal.as_mut().expect("an appeal poll has its record");
                    ap.result = Some((passed, h));
                    ap.owed = owed;
                }
            }
        }
        EscBody::StakeLock {
            txid,
            vout,
            value,
            refund_after,
            arb_pk,
            penalties,
        } => {
            let sc = cfg.stake.as_ref().ok_or(E_ESC_CONFIG)?;
            arbiter_of(g, s, author).ok_or(E_ARB_NOT_ARBITER)?;
            if s.arbs.get(author).is_some_and(|a| a.stake.is_some()) {
                return Err(E_STAKE_DUP);
            }
            if value < sc.s_min || value > MAX_MONEY {
                return Err(E_STAKE_LOW);
            }
            if refund_after == 0 || refund_after >= 500_000_000 || !matches!(arb_pk[0], 2 | 3) {
                return Err(E_ESC_FORM);
            }
            if penalties
                .iter()
                .any(|p| p.is_empty() || p.len() > MAX_PENALTY_LEN)
            {
                return Err(E_ESC_FORM);
            }
            s.arbs.entry(*author).or_default().stake = Some(StakeRec {
                msg: *id,
                txid,
                vout,
                value,
                refund_after,
                arb_pk: arb_pk.to_vec(),
                ..Default::default()
            });
        }
        EscBody::StakeAck { arbiter, seat, ok } => {
            cfg.stake.as_ref().ok_or(E_ESC_CONFIG)?;
            seat_ok(g, author, seat)?;
            let st = s
                .arbs
                .get_mut(&arbiter)
                .and_then(|a| a.stake.as_mut())
                .ok_or(E_STAKE_UNKNOWN)?;
            if st.acks.contains(&seat) || st.naks.contains(&seat) {
                return Err(E_ESC_DUP);
            }
            if ok {
                insert_sorted(&mut st.acks, seat);
            } else {
                insert_sorted(&mut st.naks, seat);
            }
            if st.active.is_none() && st.acks.len() as u64 >= cfg.t_seal {
                st.active = Some(h);
            }
        }
        EscBody::StakeSlash { setup_hash, ev } => {
            cfg.stake.as_ref().ok_or(E_ESC_CONFIG)?;
            let rec = s.escrows.get(&setup_hash).ok_or(E_ESC_UNKNOWN)?;
            let (a, _) = rec.arbiter.ok_or(E_ESC_NO_ARBITER)?;
            let st = s
                .arbs
                .get(&a)
                .and_then(|r| r.stake.as_ref())
                .filter(|st| st.active.is_some())
                .ok_or(E_STAKE_UNKNOWN)?;
            if st.slashed.is_some() {
                return Err(E_STAKE_DUP);
            }
            if !ev.iter().all(|e| outcome_ok(&e.outcome)) || ev[0].outcome == ev[1].outcome {
                return Err(E_SLASH_EVIDENCE);
            }
            let (ed_pk, ml_pk) = s.ids.get(&a).ok_or(E_SLASH_EVIDENCE)?;
            let chain_id = g.chain_id();
            for e in &ev {
                let digest = ruling_digest(&setup_hash, &chain_id, &a, &e.outcome);
                if !crate::sig::verify_ed25519(ed_pk, &digest, &e.ed_sig)
                    || !crate::sig::verify_mldsa87(ml_pk, &digest, &e.mldsa_sig)
                {
                    return Err(E_SLASH_EVIDENCE);
                }
            }
            let st = s
                .arbs
                .get_mut(&a)
                .and_then(|r| r.stake.as_mut())
                .expect("checked above");
            st.slashed = Some((h, *id));
        }
        EscBody::ArbAccept { setup_hash, fee } => {
            cfg.stake.as_ref().ok_or(E_ESC_CONFIG)?;
            let reg = s
                .arbs
                .get(author)
                .and_then(|a| a.reg.clone())
                .ok_or(E_ARB_NOT_ARBITER)?;
            let rec = s.escrows.get_mut(&setup_hash).ok_or(E_ESC_UNKNOWN)?;
            let (a, acc) = rec.named.as_mut().ok_or(E_ARB_NOT_NAMED)?;
            if *a != *author {
                return Err(E_ARB_NOT_NAMED);
            }
            if acc.is_some() {
                return Err(E_ESC_DUP);
            }
            if rec.done.is_some() {
                return Err(E_ESC_DONE);
            }
            if rec.dispute.is_some() {
                return Err(E_ESC_STATE);
            }
            let cap = rec.terms.map_or(0, |t| t.1);
            if fee != reg.1 || fee > cap {
                return Err(E_ARB_FEE);
            }
            *acc = Some((fee, reg.0, h));
        }
        EscBody::BeaconVote {
            setup_hash,
            seat,
            z,
            hash,
        } => {
            cfg.beacon_k.ok_or(E_ESC_CONFIG)?;
            let rec = s.escrows.get_mut(&setup_hash).ok_or(E_ESC_UNKNOWN)?;
            seat_ok(g, author, seat)?;
            if rec.done.is_some() {
                return Err(E_ESC_DONE);
            }
            let assigned = rec.arbiter.is_some();
            let bc = rec.beacon.as_mut().ok_or(E_ESC_STATE)?;
            if assigned || bc.fixed.is_some() {
                return Err(E_ESC_STATE);
            }
            if z != bc.z {
                return Err(E_BEACON_Z);
            }
            if bc.votes.contains_key(&seat) {
                return Err(E_ESC_DUP);
            }
            bc.votes.insert(seat, hash);
            if bc.votes.values().filter(|x| **x == hash).count() as u64 >= cfg.t_seal {
                bc.fixed = Some((hash, h));
            }
        }
        EscBody::SeatKey {
            seat,
            epoch,
            ek,
            x_pk,
        } => {
            cfg.epoch_len.ok_or(E_ESC_CONFIG)?;
            seat_ok(g, author, seat)?;
            if epoch != cfg.epoch(h).saturating_add(1) {
                return Err(E_EPOCH);
            }
            if !kem_addr_ok(&ek, &x_pk) {
                return Err(E_ESC_FORM);
            }
            let m = s.seat_keys.entry(seat).or_default();
            if m.contains_key(&epoch) {
                return Err(E_ESC_DUP);
            }
            m.insert(epoch, (ek, x_pk));
        }
        EscBody::SealRotate {
            setup_hash,
            seat,
            epoch,
            enc,
        } => {
            cfg.epoch_len.ok_or(E_ESC_CONFIG)?;
            let rec = s.escrows.get_mut(&setup_hash).ok_or(E_ESC_UNKNOWN)?;
            seat_ok(g, author, seat)?;
            if rec.done.is_some() {
                return Err(E_ESC_DONE);
            }
            if !rec.acks.contains(&seat) {
                return Err(E_ESC_NOT_ACKED);
            }
            if epoch != cfg.epoch(h) || epoch <= rec.piece_epoch(seat) {
                return Err(E_EPOCH);
            }
            if enc.iter().any(|e| e.len() != SEALED_PIECE_LEN) {
                return Err(E_ESC_FORM);
            }
            rec.rotations.insert(seat, (epoch, *id));
        }
        EscBody::StakeSlashSig { arbiter, seat, sig } => {
            cfg.stake.as_ref().ok_or(E_ESC_CONFIG)?;
            seat_ok(g, author, seat)?;
            let st = s
                .arbs
                .get_mut(&arbiter)
                .and_then(|a| a.stake.as_mut())
                .ok_or(E_STAKE_UNKNOWN)?;
            if st.slashed.is_none() {
                return Err(E_ESC_STATE);
            }
            if st.sigs.contains_key(&seat) {
                return Err(E_ESC_DUP);
            }
            if !(9..=73).contains(&sig.len()) {
                return Err(E_ESC_FORM);
            }
            st.sigs.insert(seat, sig);
        }
    }
    Ok(())
}

/// Stake an arbiter needs to take `rec` (§15.11): `max(s_min, ⌈rho · (open + amount) / 10 000⌉)`, `open` = Σ amount
/// of the other not-done escrows assigned to it.
pub fn stake_needed(
    sc: &StakeCfg,
    escrows: &BTreeMap<[u8; 32], EscrowRec>,
    a: &Id,
    sh: &[u8; 32],
    amount: u64,
) -> u128 {
    stake_needed_at(sc, escrows, a, sh, amount, u64::MAX, None)
}

/// Whether the case of `r` still holds its arbiter's capacity at height `h` (§15.13): assigned, not done, and
/// younger than `t_case` blocks.
pub fn case_open(r: &EscrowRec, h: u64, t_case: Option<u64>) -> bool {
    r.done.is_none()
        && r.arbiter
            .is_some_and(|(_, ah)| t_case.is_none_or(|t| h < ah.saturating_add(t)))
}

/// [`stake_needed`] at height `h` with the case timeout `t_case` (§15.11, §15.13).
pub fn stake_needed_at(
    sc: &StakeCfg,
    escrows: &BTreeMap<[u8; 32], EscrowRec>,
    a: &Id,
    sh: &[u8; 32],
    amount: u64,
    h: u64,
    t_case: Option<u64>,
) -> u128 {
    let open: u128 = escrows
        .iter()
        .filter(|(k, r)| {
            *k != sh && r.arbiter.is_some_and(|(x, _)| x == *a) && case_open(r, h, t_case)
        })
        .map(|(_, r)| r.terms.map_or(0, |t| t.0) as u128)
        .sum();
    need_for(sc, open, amount)
}

fn need_for(sc: &StakeCfg, open: u128, amount: u64) -> u128 {
    let need = (sc.rho as u128 * (open + amount as u128)).div_ceil(10_000);
    need.max(sc.s_min as u128)
}

/// Σ `terms.amount` of the open cases (§15.13) of every arbiter at height `h`: the hook computes it once per block and
/// adds each assignment, instead of a scan of all escrows per arbiter per case (А-34.10).
fn open_index(s: &State, t_case: Option<u64>) -> BTreeMap<Id, u128> {
    let mut m = BTreeMap::new();
    for r in s.escrows.values() {
        if let Some((a, _)) = r.arbiter {
            if case_open(r, s.height, t_case) {
                *m.entry(a).or_insert(0) += r.terms.map_or(0, |t| t.0) as u128;
            }
        }
    }
    m
}

/// The arbiter lottery (§15.6, §15.11): `r = H("ZKF_EscArbLot_v1", prev ‖ setup_hash)`, eligible = registry in genesis
/// order without the two parties and banned IDs — with a stake config also: registered fee ≤ `arb_fee_cap`, a live
/// stake (acked, not slashed) ≥ [`stake_needed`] whose `refund_after ≥ zc_tip + min_lock` (a stake the arbiter can
/// soon take back by CLTV backs no new case, А-34.24); `idx = LE64(r[0..8]) mod |eligible|`. Reads the state as it is
/// (earlier assignments of the same hook included).
pub fn lottery(g: &Genesis, s: &State, prev: &[u8; 32], setup_hash: &[u8; 32]) -> Option<Id> {
    let r = lottery_seed(g, s, prev, setup_hash)?;
    lottery_in(g, s, &r, setup_hash, None)
}

/// Seed `r` of the lottery for `setup_hash` at the state's height (§15.6, §15.14): without a beacon config
/// `H("ZKF_EscArbLot_v1", prev ‖ setup_hash)`; with it `H("ZKF_EscArbLot_v2", hash_z ‖ setup_hash)` once the beacon was
/// fixed in an earlier block, else `None` (the lottery waits).
pub fn lottery_seed(
    g: &Genesis,
    s: &State,
    prev: &[u8; 32],
    setup_hash: &[u8; 32],
) -> Option<[u8; 32]> {
    let cfg = g.escrow.as_ref()?;
    if cfg.beacon_k.is_none() {
        return Some(h_parts(DOM_LOTTERY, &[prev, setup_hash]));
    }
    let (zh, fh) = s.escrows.get(setup_hash)?.beacon.as_ref()?.fixed?;
    (fh < s.height).then(|| h_parts(DOM_LOTTERY_V2, &[&zh, setup_hash]))
}

/// [`lottery`] from seed `r` with the open-case index of the hook (`idx`: only for a case without an arbiter, which it excludes).
fn lottery_in(
    g: &Genesis,
    s: &State,
    r: &[u8; 32],
    setup_hash: &[u8; 32],
    idx: Option<&BTreeMap<Id, u128>>,
) -> Option<Id> {
    let cfg = g.escrow.as_ref()?;
    let rec = s.escrows.get(setup_hash)?;
    let x = u64::from_le_bytes(r[..8].try_into().expect("8 bytes"));
    // А-79 (O-52 п. 6): an arbiter who already dealt with either party is passed over while anyone else can take the
    // case; only if nobody else can is it drawn after all (liveness)
    let tied = dealt_with(s, Some(setup_hash), &[rec.buyer, rec.seller]);
    let ok = |a: &Id, strict: bool| {
        !(strict && tied.contains(a)) && eligible_in(g, s, a, setup_hash, idx)
    };
    if let Some(bc) = rec.beacon.as_ref().filter(|_| cfg.beacon_k.is_some()) {
        // §15.14 (А-39.2): start at `x mod |cands|` in the snapshot of the dispute's block and walk forward cyclically
        // to the first arbiter eligible now; if none is, the same walk over all arbiters from `x mod n` (liveness).
        // Re-registering after the seed is known moves nothing; an arbiter that drops out passes the case on.
        let arbs = arbiter_list(g, s);
        let all: Vec<u64> = (0..arbs.len() as u64).collect();
        let walk = |list: &[u64], strict: bool| {
            let n = list.len() as u64;
            (0..n)
                .filter_map(|j| arbs.get(list[((x % n + j) % n) as usize] as usize))
                .map(|a| a.0)
                .find(|a| ok(a, strict))
        };
        return walk(&bc.cands, true)
            .or_else(|| walk(&all, true))
            .or_else(|| walk(&bc.cands, false))
            .or_else(|| walk(&all, false))
            .or_else(|| uncovered(g, s, x, rec));
    }
    for strict in [true, false] {
        let eligible: Vec<Id> = arbiter_list(g, s)
            .iter()
            .map(|a| a.0)
            .filter(|a| ok(a, strict))
            .collect();
        if !eligible.is_empty() {
            return Some(eligible[(x % eligible.len() as u64) as usize]);
        }
    }
    uncovered(g, s, x, rec)
}

/// А-93 (D-104, §15.19): nobody's stake covers the case. With the cold-start rule on (`ElectCfg.cold`) and a stake
/// config, the case still gets an arbiter (liveness): of the arbiters who are not a party, banned or removed and whose
/// fee (0 without `ArbRegister`) is within the cap, the largest live stake; ties by `x mod |ties|` in registry
/// order. The parties were warned in their own approval that the stake may not cover the deal.
fn uncovered(g: &Genesis, s: &State, x: u64, rec: &EscrowRec) -> Option<Id> {
    let cfg = g.escrow.as_ref()?;
    cfg.stake.as_ref()?;
    if !cfg.elect.as_ref().is_some_and(|e| e.cold) {
        return None;
    }
    let cap = rec.terms.map_or(0, |t| t.1);
    let c: Vec<(Id, u64)> = arbiter_list(g, s)
        .iter()
        .map(|a| a.0)
        .filter(|a| *a != rec.buyer && *a != rec.seller && !g.is_banned(a) && !recalled(g, s, a))
        .filter(|a| {
            s.arbs
                .get(a)
                .and_then(|r| r.reg.as_ref())
                .map_or(0, |r| r.1)
                <= cap
        })
        .map(|a| {
            let v = s
                .arbs
                .get(&a)
                .and_then(|r| r.live_stake())
                .map_or(0, |st| st.value);
            (a, v)
        })
        .collect();
    let top = c.iter().map(|t| t.1).max()?;
    let ties: Vec<Id> = c.into_iter().filter(|t| t.1 == top).map(|t| t.0).collect();
    Some(ties[(x % ties.len() as u64) as usize])
}

/// The live stake of `a` (acked, not slashed) and the part of it not yet backing its open cases, zat
/// (`value − Σ amounts of its open cases`, 0 at least): what the client shows next to a deal amount (D-104).
pub fn free_stake(g: &Genesis, s: &State, a: &Id) -> (u64, u64) {
    let Some(v) = s
        .arbs
        .get(a)
        .and_then(|r| r.live_stake())
        .map(|st| st.value)
    else {
        return (0, 0);
    };
    let t_case = g.escrow.as_ref().and_then(|c| c.t_case);
    let open = open_index(s, t_case).get(a).copied().unwrap_or(0);
    (v, (v as u128).saturating_sub(open) as u64)
}

/// All arbiters at the state's height (§15.16): the genesis registry, then the elected ones by `(height from which
/// they serve, ID)`. Append-only: a winner serves from the block after its tally, so a later winner never sorts
/// before one already listed, and the indices in a beacon snapshot keep naming the same arbiters. A removed arbiter
/// stays listed ([`recalled`] only stops new cases).
pub fn arbiter_list(g: &Genesis, s: &State) -> Vec<(Id, Vec<u8>, [u8; 32])> {
    let Some(cfg) = g.escrow.as_ref() else {
        return vec![];
    };
    let mut out = cfg.arbiters.clone();
    let mut won: Vec<(u64, Id, Vec<u8>, [u8; 32])> = s
        .arbs
        .iter()
        .filter_map(|(id, r)| {
            let (ek, x, from) = r.elected.as_ref()?;
            (*from <= s.height).then(|| (*from, *id, ek.clone(), *x))
        })
        .collect();
    won.sort_by_key(|w| (w.0, w.1));
    out.extend(won.into_iter().map(|(_, id, ek, x)| (id, ek, x)));
    out
}

/// Removed by a passed `ArbRecall` vote (§15.16, А-81): takes no new case (the lottery, a named seal or consent).
pub fn recalled(_g: &Genesis, s: &State, a: &Id) -> bool {
    s.arbs
        .get(a)
        .and_then(|r| r.recalled)
        .is_some_and(|f| f <= s.height)
}

/// А-92 (§15.19): the cold-start rule is on (`ElectCfg.cold`) and at height `h` either no ID could vote or stand
/// (none has `deals` distinct counterparties in completed escrows) or no arbiter is left who could take a case (all
/// recalled or banned). Then an `ArbStand` admits its author at once.
pub fn cold_open(g: &Genesis, s: &State, e: &ElectCfg, h: u64) -> bool {
    if !e.cold {
        return false;
    }
    let live = arbiter_list(g, s)
        .iter()
        .any(|a| !g.is_banned(&a.0) && !recalled(g, s, &a.0));
    if !live {
        return true;
    }
    let mut parties: Vec<Id> = s
        .escrows
        .values()
        .filter(|r| r.done.is_some())
        .flat_map(|r| [r.buyer, r.seller])
        .collect();
    parties.sort();
    parties.dedup();
    !parties
        .iter()
        .any(|p| deal_rep_min(s, p, h, e.min_zat) >= e.deals)
}

/// А-83: an elected (not genesis) arbiter with fewer than `probation` completed cases; always one admitted by the
/// cold-start rule (А-92).
pub fn on_probation(g: &Genesis, s: &State, a: &Id) -> bool {
    if s.arbs.get(a).is_some_and(|r| r.cold.is_some()) {
        return true; // А-92: admitted without a vote, it covers 100 % for good
    }
    let Some(p) = g
        .escrow
        .as_ref()
        .and_then(|c| c.elect.as_ref())
        .and_then(|e| e.probation)
    else {
        return false;
    };
    if s.arbs.get(a).is_none_or(|r| r.elected.is_none()) {
        return false;
    }
    let done = s
        .escrows
        .values()
        .filter(|r| r.done.is_some() && r.arbiter.is_some_and(|(x, _)| x == *a))
        .count() as u64;
    done < p
}

/// `State.zkrep` (field 17, §15.17, А-84): reputation keys, the leaves of completed deals and which are bound.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct ZkRep {
    /// ID → `tau`.
    pub keys: BTreeMap<Id, [u8; 32]>,
    /// Leaves `C(cm, [w, ep, 0..])` in order of binding.
    pub leaves: Vec<[u8; 32]>,
    /// `(setup_hash, party)` already bound.
    pub bound: std::collections::BTreeSet<([u8; 32], Id)>,
}

impl ZkRep {
    pub fn is_empty(&self) -> bool {
        self.keys.is_empty() && self.leaves.is_empty() && self.bound.is_empty()
    }
    pub fn to_value(&self) -> Value {
        let b = |x: &[u8]| Value::bytes(x);
        Value::umap(vec![
            (
                0,
                Value::Map(self.keys.iter().map(|(k, t)| (b(k), b(t))).collect()),
            ),
            (1, Value::Array(self.leaves.iter().map(|l| b(l)).collect())),
            (
                2,
                Value::Array(
                    self.bound
                        .iter()
                        .map(|(e, a)| Value::Array(vec![b(e), b(a)]))
                        .collect(),
                ),
            ),
        ])
    }
    pub fn tree(&self, n: usize) -> zbond_zkrep::Tree {
        zbond_zkrep::Tree {
            leaves: self.leaves[..n.min(self.leaves.len())]
                .iter()
                .map(|l| zbond_zkrep::dg_from(l).expect("stored"))
                .collect(),
        }
    }
}

/// The poll's snapshot of the reputation tree (`zk` only).
fn rep_snapshot(e: &ElectCfg, s: &State) -> Option<(u64, [u8; 32])> {
    e.zk.then(|| {
        let n = s.zkrep.leaves.len();
        (n as u64, zbond_zkrep::dg_bytes(&s.zkrep.tree(n).root()))
    })
}

/// Public nonce of a party's deal: `n = D("deal", setup_hash ‖ party)`.
pub fn deal_nonce(escrow: &[u8; 32], party: &Id) -> zbond_zkrep::Dg {
    zbond_zkrep::digest(b"deal", &[&escrow[..], &party[..]].concat())
}
/// Counterparty digest inside a leaf.
pub fn party_dg(id: &Id) -> zbond_zkrep::Dg {
    zbond_zkrep::digest(b"party", id)
}
/// What a bind proof is bound to (its envelope's content).
pub fn bind_msg(cid: &[u8; 32], escrow: &[u8; 32], party: &Id, cm: &[u8; 32]) -> zbond_zkrep::Dg {
    zbond_zkrep::digest(
        b"bind",
        &[&cid[..], &escrow[..], &party[..], &cm[..]].concat(),
    )
}
/// What a vote proof is bound to: the ballot, so a proof seen in the mempool cannot carry another choice.
pub fn vote_msg(
    cid: &[u8; 32],
    pid: &[u8; 32],
    ct: &[[u8; 32]; 4],
    proof: &[u8],
) -> zbond_zkrep::Dg {
    let mut m = Vec::with_capacity(64 + 128 + proof.len());
    m.extend_from_slice(cid);
    m.extend_from_slice(pid);
    for x in ct {
        m.extend_from_slice(x);
    }
    m.extend_from_slice(proof);
    zbond_zkrep::digest(b"vote", &m)
}
/// The poll identifier inside the STARK.
pub fn zk_pid(pid: &[u8; 32]) -> zbond_zkrep::Dg {
    zbond_zkrep::digest(b"poll", pid)
}
/// Age epochs: 12 × 30 days (`rep::HALF_LIFE`).
pub fn zk_epoch(h: u64) -> u32 {
    (h / crate::rep::HALF_LIFE) as u32
}

/// The leaf of `party`'s completed escrow `setup_hash`: `(counterparty, w milli by §14.14, epoch of completion)`.
/// `k` counts the party's completed escrows with the same counterparty in order `(done height, setup_hash)`, as
/// [`vote_weight`]; escrows below `min_zat` neither count nor bind.
pub fn rep_leaf_of(
    s: &State,
    setup_hash: &[u8; 32],
    party: &Id,
    min_zat: Option<u64>,
) -> Option<(Id, u32, u32)> {
    let r = s.escrows.get(setup_hash)?;
    let (_, dh) = r.done?;
    if loser(r) == Some(*party) {
        return None; // D-50: a lost deal earns nothing
    }
    let other = if r.buyer == *party {
        r.seller
    } else if r.seller == *party {
        r.buyer
    } else {
        return None;
    };
    let big = |r: &EscrowRec| min_zat.is_none_or(|m| r.terms.is_some_and(|t| t.0 >= m));
    if !big(r) {
        return None;
    }
    let k = s
        .escrows
        .iter()
        .filter(|(k2, r2)| {
            big(r2)
                && r2.done.is_some_and(|(_, d2)| (d2, *k2) <= (dh, setup_hash))
                && ((r2.buyer == *party && r2.seller == other)
                    || (r2.seller == *party && r2.buyer == other))
        })
        .count() as u64;
    let v = r.terms.map_or(crate::rep::V_REF, |t| t.0);
    let w = crate::rep::deal_weight_milli(v, k) as u32;
    Some((other, w, zk_epoch(dh)))
}

/// Exclusion fingerprints of a poll on `target`: the keys of the target and of everyone who dealt with it (А-79).
pub fn zk_exclusions(s: &State, target: &Id, at: u64) -> Vec<zbond_zkrep::F> {
    let mut who = dealt_with(s, None, &[*target]);
    who.insert(*target);
    // §15.18 (А-86): who lost a ruling within a year of the poll's opening has no say in it
    who.extend(
        s.escrows
            .values()
            .filter_map(loser)
            .filter(|a| lost_recently(s, a, at)),
    );
    who.iter()
        .filter_map(|a| s.zkrep.keys.get(a))
        .map(|t| zbond_zkrep::fingerprint(&zbond_zkrep::dg_from(t).expect("stored")))
        .collect()
}

// ---- client side of §15.17 (zbondd, devnet CLI, tests) ----

/// The member secret `s` from 32 bytes of key material the member keeps.
pub fn zk_secret(seed: &[u8; 32]) -> zbond_zkrep::Dg {
    zbond_zkrep::digest(b"secret", seed)
}

/// `RepKey` of a secret.
pub fn zk_key_body(secret: &zbond_zkrep::Dg) -> EscBody {
    EscBody::RepKey {
        tau: zbond_zkrep::dg_bytes(&zbond_zkrep::tau_of(secret)),
    }
}

/// Completed escrows of `party` that count and are not bound yet.
pub fn zk_unbound(g: &Genesis, s: &State, party: &Id) -> Vec<[u8; 32]> {
    let min = g
        .escrow
        .as_ref()
        .and_then(|c| c.elect.as_ref())
        .and_then(|e| e.min_zat);
    s.escrows
        .keys()
        .filter(|k| !s.zkrep.bound.contains(&(**k, *party)))
        .filter(|k| rep_leaf_of(s, k, party, min).is_some())
        .copied()
        .collect()
}

/// `RepBind` of `party`'s completed escrow with its proof.
pub fn zk_bind_body(
    g: &Genesis,
    s: &State,
    party: &Id,
    secret: &zbond_zkrep::Dg,
    setup_hash: &[u8; 32],
) -> Result<EscBody, u16> {
    let e = g
        .escrow
        .as_ref()
        .and_then(|c| c.elect.as_ref())
        .ok_or(E_ESC_CONFIG)?;
    let (other, _, _) = rep_leaf_of(s, setup_hash, party, e.min_zat).ok_or(E_ARB_REP)?;
    let n = deal_nonce(setup_hash, party);
    let cp = party_dg(&other);
    let cm = zbond_zkrep::dg_bytes(&zbond_zkrep::cm_of(secret, &n, &cp));
    let msg = bind_msg(&g.chain_id(), setup_hash, party, &cm);
    let (_, _, proof) = zbond_zkrep::prove_bind(secret, &n, &cp, &msg);
    Ok(EscBody::RepBind {
        escrow: *setup_hash,
        cm,
        proof,
    })
}

/// A zero-knowledge ballot of `party` (who knows `secret`) on the open vote about `target`: the leaves of its bound
/// deals in the poll's snapshot, heaviest first. `E_ARB_REP` without usable leaves, `E_ARB_ELECT` when the member
/// is the target or its partner (no proof exists then).
pub fn zk_vote_body(
    g: &Genesis,
    s: &State,
    party: &Id,
    secret: &zbond_zkrep::Dg,
    target: &Id,
    choice: crate::ballot::Choice,
) -> Result<EscBody, u16> {
    let e = g
        .escrow
        .as_ref()
        .and_then(|c| c.elect.as_ref())
        .ok_or(E_ESC_CONFIG)?;
    let p = s
        .arbs
        .get(target)
        .and_then(|r| r.poll.as_ref())
        .filter(|p| p.result.is_none())
        .ok_or(E_ARB_ELECT)?;
    let (n, root) = p.rep.ok_or(E_ARB_ELECT)?;
    let tree = s.zkrep.tree(n as usize);
    let epoch = zk_epoch(p.h);
    let mut used: Vec<zbond_zkrep::Slot> = vec![];
    for (escrow, who) in &s.zkrep.bound {
        if who != party {
            continue;
        }
        let Some((other, w, ep)) = rep_leaf_of(s, escrow, party, e.min_zat) else {
            continue;
        };
        if zbond_zkrep::halved(w, ep, epoch).is_none_or(|x| x == 0) {
            continue;
        }
        let dn = deal_nonce(escrow, party);
        let cp = party_dg(&other);
        let lf = zbond_zkrep::leaf(&zbond_zkrep::cm_of(secret, &dn, &cp), w, ep);
        let Some(i) = tree.leaves.iter().position(|l| *l == lf) else {
            continue;
        };
        used.push(zbond_zkrep::Slot {
            n: dn,
            cp,
            w,
            ep,
            path: tree.path(i),
        });
    }
    used.sort_by_key(|sl| std::cmp::Reverse(zbond_zkrep::halved(sl.w, sl.ep, epoch)));
    used.truncate(zbond_zkrep::MAX_SLOTS);
    if used.is_empty() {
        return Err(E_ARB_REP);
    }
    let excl = zk_exclusions(s, target, p.h);
    if excl.contains(&zbond_zkrep::fingerprint(&zbond_zkrep::tau_of(secret))) {
        return Err(E_ARB_ELECT);
    }
    let pid = p.id(target);
    let cid = g.chain_id();
    let nu = zbond_zkrep::dg_bytes(&zbond_zkrep::nu_of(secret, &zk_pid(&pid)));
    let b = crate::ballot::make_ballot_rand(g.committee_pk(), &cid, &pid, &nu, choice);
    let ct: [[u8; 32]; 4] = b.ct;
    let msg = vote_msg(&cid, &pid, &ct, &b.proof);
    let slots = used.len();
    let (out, stark) = zbond_zkrep::prove_vote(
        secret,
        &zk_pid(&pid),
        &zbond_zkrep::dg_from(&root).expect("stored"),
        epoch,
        &excl,
        &msg,
        slots,
        &used,
    )
    .map_err(|_| E_ARB_ELECT)?;
    Ok(EscBody::ArbVoteZk {
        target: *target,
        ct,
        proof: b.proof,
        nu: zbond_zkrep::dg_bytes(&out.nu),
        slots: slots as u64,
        lams: out.lams.iter().map(zbond_zkrep::dg_bytes).collect(),
        kaps: out.kaps.iter().map(zbond_zkrep::dg_bytes).collect(),
        wsum: out.wsum as u64,
        stark,
    })
}

/// A vote still running or waiting for its tally; one left untallied `2·window` after opening may be replaced.
fn poll_busy(e: &ElectCfg, p: &Poll, h: u64) -> bool {
    p.result.is_none() && h < p.h.saturating_add(e.window.saturating_mul(2))
}

/// May `author` vote on `target` (§15.16): not itself, not its deal partner (А-79/А-80 conflict of interest), at
/// least `deals` distinct counterparties and weight ≥ 1 at height `at`. Returns the weight.
fn voter_ok(s: &State, e: &ElectCfg, author: &Id, target: &Id, at: u64) -> Result<u64, u16> {
    if author == target || dealt_with(s, None, &[*target]).contains(author) {
        return Err(E_ARB_ELECT);
    }
    let w = vote_weight(s, author, at, e.min_zat);
    if deal_rep_min(s, author, at, e.min_zat) < e.deals || w == 0 || lost_recently(s, author, at) {
        return Err(E_ARB_REP);
    }
    Ok(w)
}

/// Ballot weight by the reputation formula (`36` §1.1, §14.14; А-82), in tenths of a point: the sum over `a`'s
/// escrows completed at height ≤ `at` of `w(d) = min(4, log2(1 + V / 0.1 ZEC)) / k` (`V` = `terms.amount`, 0.1 ZEC
/// without terms; `k` = the deal's number with the same counterparty), each halved per 12 × 30 days of age; capped
/// at 40 points (whales do not decide alone). Escrows below `min_zat` do not count.
pub fn vote_weight(s: &State, a: &Id, at: u64, min_zat: Option<u64>) -> u64 {
    let mut deals: Vec<(u64, [u8; 32], Id, u64)> = s
        .escrows
        .iter()
        .filter_map(|(k, r)| {
            let (_, dh) = r.done?;
            if loser(r) == Some(*a) {
                return None; // D-50: a lost deal earns nothing
            }
            let other = if r.buyer == *a {
                r.seller
            } else if r.seller == *a {
                r.buyer
            } else {
                return None;
            };
            let v = r.terms.map_or(crate::rep::V_REF, |t| t.0);
            if dh > at || min_zat.is_some_and(|m| r.terms.is_none_or(|t| t.0 < m)) {
                return None;
            }
            Some((dh, *k, other, v))
        })
        .collect();
    deals.sort();
    let mut seen: BTreeMap<Id, u64> = BTreeMap::new();
    let mut milli = 0u64;
    for (dh, _, other, v) in deals {
        let k = seen.entry(other).or_insert(0);
        *k += 1;
        milli = milli.saturating_add(crate::rep::decayed(
            crate::rep::deal_weight_milli(v, *k),
            dh,
            at,
        ));
    }
    milli.min(40_000) / 100
}

/// The arbiter `id` with its KEM address, genesis or elected (§15.16).
pub fn arbiter_of(g: &Genesis, s: &State, id: &Id) -> Option<(Id, Vec<u8>, [u8; 32])> {
    arbiter_list(g, s).into_iter().find(|a| a.0 == *id)
}

/// §15.18 (А-86, D-50): the party a ruling went against — release: the buyer (it disputed and lost); refund and
/// compensate: the seller.
pub fn loser(r: &EscrowRec) -> Option<Id> {
    // А-110: a ruling overturned on appeal turns around: the party it favoured loses the deal's reputation instead
    if let Some(a) = r.appeal.as_ref().filter(|a| a.upheld()) {
        return Some(if a.by == r.buyer { r.seller } else { r.buyer });
    }
    match r.ruled?.0 {
        1 => Some(r.buyer),
        2 | 3 => Some(r.seller),
        _ => None,
    }
}

/// `a` lost a ruling at a height in `(at − HALF_LIFE, at]`: no say in arbiter elections at `at`.
pub fn lost_recently(s: &State, a: &Id, at: u64) -> bool {
    s.escrows.values().any(|r| {
        loser(r) == Some(*a)
            && r.ruled
                .is_some_and(|(_, rh)| rh <= at && at < rh.saturating_add(crate::rep::HALF_LIFE))
    })
}

/// Deal reputation (§15.16, А-80): distinct counterparties of `a` in escrows completed (`done`) at height ≤ `at`.
/// Each completed escrow is a Zcash payout attested by `t_seal` seats, so a vote costs real deals with real people;
/// counting counterparties, not deals, stops one partner from pumping it.
pub fn deal_rep(s: &State, a: &Id, at: u64) -> u64 {
    deal_rep_min(s, a, at, None)
}

/// [`deal_rep`] counting only escrows with `terms.amount ≥ min_zat` when `min_zat` is set (§15.16 field 3).
pub fn deal_rep_min(s: &State, a: &Id, at: u64, min_zat: Option<u64>) -> u64 {
    let mut who = std::collections::BTreeSet::new();
    for r in s.escrows.values() {
        let big = min_zat.is_none_or(|m| r.terms.is_some_and(|(amt, _)| amt >= m));
        if big && r.done.is_some_and(|(_, dh)| dh <= at) && loser(r) != Some(*a) {
            if r.buyer == *a {
                who.insert(r.seller);
            } else if r.seller == *a {
                who.insert(r.buyer);
            }
        }
    }
    who.len() as u64
}

/// А-79: everyone who was the other party of an opened escrow (other than `setup_hash`) with one of `parties`.
/// Both seals of an escrow are signed by its two parties, so nobody can be made to look tied to someone.
pub fn dealt_with(
    s: &State,
    skip: Option<&[u8; 32]>,
    parties: &[Id],
) -> std::collections::BTreeSet<Id> {
    let mut t = std::collections::BTreeSet::new();
    for (k, r) in &s.escrows {
        if Some(k) == skip || r.opened.is_none() {
            continue;
        }
        if parties.contains(&r.buyer) {
            t.insert(r.seller);
        }
        if parties.contains(&r.seller) {
            t.insert(r.buyer);
        }
    }
    t
}

/// Lottery eligibility of `a` (§15.6): [`can_take`] and, with a stake config, a registered fee `≤ arb_fee_cap`.
fn eligible_in(
    g: &Genesis,
    s: &State,
    a: &Id,
    setup_hash: &[u8; 32],
    idx: Option<&BTreeMap<Id, u128>>,
) -> bool {
    let Some(cfg) = g.escrow.as_ref() else {
        return false;
    };
    match &cfg.stake {
        None => can_take_in(g, s, a, setup_hash, idx),
        Some(_) => {
            let (Some((_, fee, _)), Some((_, cap))) = (
                s.arbs.get(a).and_then(|r| r.reg.as_ref()),
                s.escrows.get(setup_hash).and_then(|r| r.terms),
            ) else {
                return false;
            };
            *fee <= cap && can_take_in(g, s, a, setup_hash, idx)
        }
    }
}

/// Can arbiter `a` take the case `setup_hash` now (§15.11 without the fee test): not a party, not banned, and with a
/// stake config a live stake (acked, not slashed) with `refund_after ≥ zc_tip + min_lock` (А-34.24) and
/// `value ≥` [`stake_needed`]. The lottery adds `fee ≤ arb_fee_cap`; a named arbiter (§15.12) has its accepted fee.
pub fn can_take(g: &Genesis, s: &State, a: &Id, setup_hash: &[u8; 32]) -> bool {
    can_take_in(g, s, a, setup_hash, None)
}

fn can_take_in(
    g: &Genesis,
    s: &State,
    a: &Id,
    setup_hash: &[u8; 32],
    idx: Option<&BTreeMap<Id, u128>>,
) -> bool {
    let (Some(cfg), Some(rec)) = (g.escrow.as_ref(), s.escrows.get(setup_hash)) else {
        return false;
    };
    if *a == rec.buyer || *a == rec.seller || g.is_banned(a) || recalled(g, s, a) {
        return false;
    }
    let Some(sc) = &cfg.stake else {
        return true;
    };
    let (Some(st), Some((amount, _))) = (s.arbs.get(a).and_then(|r| r.live_stake()), rec.terms)
    else {
        return false;
    };
    let need = match idx {
        Some(m) => need_for(sc, m.get(a).copied().unwrap_or(0), amount),
        None => stake_needed_at(sc, &s.escrows, a, setup_hash, amount, s.height, cfg.t_case),
    };
    // А-110 (§15.21): where appeals exist (an election config), the stake covers `cover_need` of the open cases and
    // this one (100 % unless both parties accepted down to 50 %), instead of ρ and the probation rule.
    if cfg.elect.is_some() {
        let c = StakeCfg {
            rho: rec.cover_need(),
            ..sc.clone()
        };
        let need = match idx {
            Some(m) => need_for(&c, m.get(a).copied().unwrap_or(0), amount),
            None => stake_needed_at(&c, &s.escrows, a, setup_hash, amount, s.height, cfg.t_case),
        };
        return st.refund_after >= s.zc_tip.saturating_add(sc.min_lock) && st.value as u128 >= need;
    }
    // А-83: on probation the stake covers 100 % (need_for with ρ = 10 000 ‱ is open + amount).
    let need = if on_probation(g, s, a) {
        let full = StakeCfg {
            rho: 10_000,
            ..sc.clone()
        };
        need.max(match idx {
            Some(m) => need_for(&full, m.get(a).copied().unwrap_or(0), amount),
            None => stake_needed_at(
                &full, &s.escrows, a, setup_hash, amount, s.height, cfg.t_case,
            ),
        })
    } else {
        need
    };
    st.refund_after >= s.zc_tip.saturating_add(sc.min_lock) && st.value as u128 >= need
}

/// The arbiter both seals named, if it accepted and [`can_take`] the case (§15.12): `(arbiter, fee, payout)`.
pub fn named_arbiter(g: &Genesis, s: &State, setup_hash: &[u8; 32]) -> Option<(Id, u64, String)> {
    named_in(g, s, setup_hash, None)
}

fn named_in(
    g: &Genesis,
    s: &State,
    setup_hash: &[u8; 32],
    idx: Option<&BTreeMap<Id, u128>>,
) -> Option<(Id, u64, String)> {
    let (a, acc) = s.escrows.get(setup_hash)?.named.as_ref()?;
    let (fee, payout, _) = acc.as_ref()?;
    can_take_in(g, s, a, setup_hash, idx).then(|| (*a, *fee, payout.clone()))
}

/// Begin-block hook (§15.6), after the tally and execution hooks: every disputed escrow without an arbiter (its
/// `DisputeOpen` accepted in a block `< h`) gets one from `prev = block_hash(h − 1)`; one that finds no eligible
/// arbiter is retried in every later block (А-34.25). Ascending `setup_hash` (map order); with a stake config the
/// fee and payout are snapshot (§15.11). With `t_case` the stale waiting seals are dropped first (§15.13).
pub fn hook_assign(s: &mut State, g: &Genesis, prev: &[u8; 32]) {
    let h = s.height;
    if let Some(t) = g.escrow.as_ref().and_then(|c| c.t_case) {
        // §15.13 (А-31.12): a seal that found no pair within `t_case` blocks is dropped.
        s.seal_wait.retain(|_, w| w.h.saturating_add(t) > h);
    }
    if let Some(cfg) = g.escrow.as_ref().filter(|c| c.epoch_len.is_some()) {
        // §15.15: a waiting seal sealed to keys older than the last epoch is dropped (its seats may have destroyed
        // them), and of each seat's keys only those in effect from the last epoch on are kept.
        let last = cfg.epoch(h).saturating_sub(1);
        s.seal_wait
            .retain(|_, w| w.seal.epoch.is_none_or(|e| e >= last));
        for m in s.seat_keys.values_mut() {
            if let Some(&keep) = m.range(..=last).next_back().map(|(e, _)| e) {
                m.retain(|e, _| *e >= keep);
            }
        }
    }
    let due: Vec<[u8; 32]> = s
        .escrows
        .iter()
        .filter(|(_, r)| r.arbiter.is_none() && r.dispute.is_some_and(|(_, _, dh)| dh < h))
        .map(|(k, _)| *k)
        .collect();
    if due.is_empty() {
        return;
    }
    let t_case = g.escrow.as_ref().and_then(|c| c.t_case);
    let mut idx = open_index(s, t_case);
    for sh in due {
        let pick = match named_in(g, s, &sh, Some(&idx)) {
            Some((a, fee, p)) => Some((a, Some((fee, p)))),
            None => lottery_seed(g, s, prev, &sh)
                .and_then(|r| lottery_in(g, s, &r, &sh, Some(&idx)))
                .map(|a| {
                    let snap = s
                        .arbs
                        .get(&a)
                        .and_then(|r| r.reg.as_ref())
                        .map(|(p, fee, _)| (*fee, p.clone()));
                    (a, snap)
                }),
        };
        if let Some((a, snap)) = pick {
            let rec = s.escrows.get_mut(&sh).expect("due escrow");
            rec.arbiter = Some((a, h));
            // a new case is open at h (h < h + t_case)
            *idx.entry(a).or_insert(0) += rec.terms.map_or(0, |t| t.0) as u128;
            if g.escrow.as_ref().is_some_and(|c| c.stake.is_some()) {
                rec.arb_terms = snap;
            }
        }
    }
}

/// Names of the escrow error codes (for clients).
pub fn code_name(c: u16) -> Option<&'static str> {
    Some(match c {
        E_ESC_CONFIG => "E_ESC_CONFIG",
        E_ESC_UNKNOWN => "E_ESC_UNKNOWN",
        E_ESC_DEALER => "E_ESC_DEALER",
        E_ESC_FORM => "E_ESC_FORM",
        E_ESC_SEAT => "E_ESC_SEAT",
        E_ESC_DUP => "E_ESC_DUP",
        E_ESC_STATE => "E_ESC_STATE",
        E_ESC_NOT_PARTY => "E_ESC_NOT_PARTY",
        E_ESC_NO_ARBITER => "E_ESC_NO_ARBITER",
        E_ESC_DONE => "E_ESC_DONE",
        E_ESC_NOT_ACKED => "E_ESC_NOT_ACKED",
        E_ESC_TERMS => "E_ESC_TERMS",
        E_ARB_FEE => "E_ARB_FEE",
        E_ARB_NOT_ARBITER => "E_ARB_NOT_ARBITER",
        E_STAKE_UNKNOWN => "E_STAKE_UNKNOWN",
        E_STAKE_DUP => "E_STAKE_DUP",
        E_STAKE_LOW => "E_STAKE_LOW",
        E_SLASH_EVIDENCE => "E_SLASH_EVIDENCE",
        E_ARB_NOT_NAMED => "E_ARB_NOT_NAMED",
        E_BEACON_Z => "E_BEACON_Z",
        E_EPOCH => "E_EPOCH",
        E_ARB_ELECT => "E_ARB_ELECT",
        E_ARB_REP => "E_ARB_REP",
        E_REP_PROOF => "E_REP_PROOF",
        E_CENSOR_EARLY => "E_CENSOR_EARLY",
        E_CENSOR_RECEIPT => "E_CENSOR_RECEIPT",
        E_CENSOR_INCLUDED => "E_CENSOR_INCLUDED",
        E_CENSOR_INNER => "E_CENSOR_INNER",
        _ => return None,
    })
}

pub fn type_name(t: u64) -> Option<&'static str> {
    Some(match t {
        T_DISPUTE_OPEN => "DisputeOpen",
        T_ESCROW_SEAL => "EscrowSeal",
        T_SEAL_ACK => "SealAck",
        T_SHARE_RELEASE => "ShareRelease",
        T_ESCROW_DONE => "EscrowDone",
        T_ARB_REGISTER => "ArbRegister",
        T_STAKE_LOCK => "StakeLock",
        T_STAKE_ACK => "StakeAck",
        T_STAKE_SLASH => "StakeSlash",
        T_STAKE_SLASH_SIG => "StakeSlashSig",
        T_ARB_ACCEPT => "ArbAccept",
        T_BEACON_VOTE => "BeaconVote",
        T_SEAT_KEY => "SeatKey",
        T_SEAL_ROTATE => "SealRotate",
        T_ARB_STAND => "ArbStand",
        T_ARB_VOTE => "ArbVote",
        T_ARB_RECALL => "ArbRecall",
        T_ARB_RULED => "ArbRuled",
        T_ARB_APPEAL => "ArbAppeal",
        T_COURT_PAY_SIG => "CourtPaySig",
        T_COVER_CONSENT => "CoverConsent",
        T_ARB_TALLY => "ArbTally",
        T_REP_KEY => "RepKey",
        T_REP_BIND => "RepBind",
        T_ARB_VOTE_ZK => "ArbVoteZk",
        _ => return None,
    })
}
