//! Genesis (§3), State (§4.6) and their canonical encodings.

use std::collections::{BTreeMap, BTreeSet};

use crate::ballot::lagrange_at_zero;
use crate::cbor::{decode, encode, umap_fields, Value};
use crate::codes::*;
use crate::group::{decode_point, is_identity, Point};
use crate::hash::{h, h_parts};
use group::Group;

pub type Id = [u8; 32];
pub type MsgId = [u8; 32];

pub const MLDSA_PK_LEN: usize = 2592;

/// `ID = H("ZKF_Identity_v1", ed_pk ‖ mldsa_pk)`.
pub fn identity_id(ed_pk: &[u8; 32], mldsa_pk: &[u8]) -> Id {
    h_parts("ZKF_Identity_v1", &[ed_pk, mldsa_pk])
}

/// Devnet parameters (§2), indexed by field number 0…14.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Params {
    pub zc_conf: u64,
    pub t_d: u64,
    pub t_v: u64,
    pub t_r: u64,
    pub snap_d: u64,
    pub exec_delay: u64,
    pub q_min: u64,
    pub q_frac: u64,
    pub b_p: u64,
    pub f_v: u64,
    pub cap_bp: u64,
    pub quarter: u64,
    pub r_max: u64,
    pub name_ttl: u64,
    pub name_min_age: u64,
}

impl Default for Params {
    fn default() -> Self {
        Params {
            zc_conf: 2,
            t_d: 3,
            t_v: 30,
            t_r: 15,
            snap_d: 5,
            exec_delay: 5,
            q_min: 2,
            q_frac: 500,
            b_p: 100_000,
            f_v: 10_000,
            cap_bp: 1_000,
            quarter: 43_200,
            r_max: 16,
            name_ttl: 100,
            name_min_age: 1,
        }
    }
}

impl Params {
    pub fn to_array(&self) -> [u64; 15] {
        [
            self.zc_conf,
            self.t_d,
            self.t_v,
            self.t_r,
            self.snap_d,
            self.exec_delay,
            self.q_min,
            self.q_frac,
            self.b_p,
            self.f_v,
            self.cap_bp,
            self.quarter,
            self.r_max,
            self.name_ttl,
            self.name_min_age,
        ]
    }
    pub fn from_array(a: [u64; 15]) -> Params {
        Params {
            zc_conf: a[0],
            t_d: a[1],
            t_v: a[2],
            t_r: a[3],
            snap_d: a[4],
            exec_delay: a[5],
            q_min: a[6],
            q_frac: a[7],
            b_p: a[8],
            f_v: a[9],
            cap_bp: a[10],
            quarter: a[11],
            r_max: a[12],
            name_ttl: a[13],
            name_min_age: a[14],
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Member {
    pub index: u64,
    pub id: Id,
    pub pk_i: [u8; 32],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Committee {
    pub t: u64,
    pub pk: [u8; 32],
    pub members: Vec<Member>,
}

#[derive(Clone, Debug)]
pub struct Genesis {
    pub params: Params,
    pub ids: Vec<([u8; 32], Vec<u8>)>,
    pub validators: Vec<Id>,
    pub committee: Committee,
    pub banned: Vec<Id>,
    pub treasury_ufvk: String,
    pub anchor_ivk: String,
    pub name: String,
    /// Field 7 (optional): sealed-arbiter escrow committee and arbiter registry (§15.1).
    pub escrow: Option<crate::escrow::EscrowCfg>,
    /// Field 8 (optional, §10 п. 4, А-30.10): periodic anchor every `anchor_every` blocks, so that the node and every
    /// verifier take the number from the chain itself; without it each takes its own setting (`--anchor-every`).
    pub anchor_every: Option<u64>,
    /// Canonical bytes (`canonical(Genesis)`).
    raw: Vec<u8>,
    chain_id: [u8; 32],
    banned_set: BTreeSet<Id>,
    committee_pk: Point,
    member_pks: BTreeMap<u64, (Id, Point)>,
}

fn bytes32(v: &Value) -> Result<[u8; 32], u16> {
    v.as_bytes_n::<32>().ok_or(E_DECODE)
}

fn uint(v: &Value) -> Result<u64, u16> {
    v.as_uint().ok_or(E_DECODE)
}

fn text(v: &Value) -> Result<String, u16> {
    v.as_text().map(|s| s.to_string()).ok_or(E_DECODE)
}

fn binom_capped(n: u64, k: u64, cap: u64) -> u64 {
    let k = k.min(n - k);
    let mut acc: u128 = 1;
    for i in 0..k {
        acc = acc * (n - i) as u128 / (i + 1) as u128;
        if acc > cap as u128 {
            return cap + 1;
        }
    }
    acc as u64
}

impl Genesis {
    /// Builds a genesis from parts (encodes it canonically and runs all checks).
    #[allow(clippy::too_many_arguments)]
    pub fn build(
        params: Params,
        ids: Vec<([u8; 32], Vec<u8>)>,
        validators: Vec<Id>,
        committee: Committee,
        banned: Vec<Id>,
        treasury_ufvk: &str,
        anchor_ivk: &str,
        name: &str,
    ) -> Result<Genesis, u16> {
        Self::build_with_escrow(
            params,
            ids,
            validators,
            committee,
            banned,
            treasury_ufvk,
            anchor_ivk,
            name,
            None,
        )
    }

    /// [`Self::build`] with the optional escrow field 7 (§15.1).
    #[allow(clippy::too_many_arguments)]
    pub fn build_with_escrow(
        params: Params,
        ids: Vec<([u8; 32], Vec<u8>)>,
        validators: Vec<Id>,
        committee: Committee,
        banned: Vec<Id>,
        treasury_ufvk: &str,
        anchor_ivk: &str,
        name: &str,
        escrow: Option<&crate::escrow::EscrowCfg>,
    ) -> Result<Genesis, u16> {
        let mut fields = vec![
            (
                0,
                Value::umap(
                    params
                        .to_array()
                        .iter()
                        .enumerate()
                        .map(|(i, x)| (i as u64, Value::Uint(*x)))
                        .collect(),
                ),
            ),
            (
                1,
                Value::Array(
                    ids.iter()
                        .map(|(e, m)| Value::Array(vec![Value::bytes(e), Value::bytes(m)]))
                        .collect(),
                ),
            ),
            (
                2,
                Value::Array(validators.iter().map(|x| Value::bytes(x)).collect()),
            ),
            (
                3,
                Value::umap(vec![
                    (0, Value::Uint(committee.t)),
                    (1, Value::bytes(&committee.pk)),
                    (
                        2,
                        Value::Array(
                            committee
                                .members
                                .iter()
                                .map(|m| {
                                    Value::Array(vec![
                                        Value::Uint(m.index),
                                        Value::bytes(&m.id),
                                        Value::bytes(&m.pk_i),
                                    ])
                                })
                                .collect(),
                        ),
                    ),
                ]),
            ),
            (
                4,
                Value::Array(banned.iter().map(|x| Value::bytes(x)).collect()),
            ),
            (
                5,
                Value::umap(vec![
                    (0, Value::text(treasury_ufvk)),
                    (1, Value::text(anchor_ivk)),
                ]),
            ),
            (6, Value::text(name)),
        ];
        if let Some(e) = escrow {
            fields.push((7, e.to_value()));
        }
        Genesis::from_cbor(&encode(&Value::umap(fields)))
    }

    /// The same genesis with field 8 `anchor_every` set (А-30.10). A new genesis, hence a new `chain_id`.
    pub fn with_anchor_every(&self, n: u64) -> Result<Genesis, u16> {
        let v = decode(&self.raw)?;
        let Value::Map(mut m) = v else {
            return Err(E_DECODE);
        };
        m.retain(|(k, _)| *k != Value::Uint(8));
        m.push((Value::Uint(8), Value::Uint(n)));
        let fields = m
            .into_iter()
            .map(|(k, v)| match k {
                Value::Uint(k) => Ok((k, v)),
                _ => Err(E_DECODE),
            })
            .collect::<Result<Vec<_>, _>>()?;
        Genesis::from_cbor(&encode(&Value::umap(fields)))
    }

    /// Strict decode + genesis checks (§3). Form errors → `E_DECODE`; failed checks 1–3 → `E_RANGE`.
    // SPEC-AMBIGUITY: §3 gives no error code for a bad genesis ("the node does not start").
    // We return E_DECODE for CBOR/schema violations and E_RANGE for violations of checks 1–3,
    // unsorted/duplicate `banned`, and QUARTER = 0 (which would make quarter(h) undefined).
    pub fn from_cbor(bytes: &[u8]) -> Result<Genesis, u16> {
        let v = decode(bytes)?;
        let f = umap_fields(&v, &[0, 1, 2, 3, 4, 5, 6], &[7, 8])?;
        // params: exactly the 15 fields 0..14.
        // SPEC-AMBIGUITY: "{ * uint => uint }, all 15 fields" — we require exactly keys 0..14
        // (extra keys rejected with E_DECODE).
        let pf = umap_fields(f[&0], &(0..15).collect::<Vec<u64>>(), &[])?;
        let mut pa = [0u64; 15];
        for (k, val) in pf {
            pa[k as usize] = uint(val)?;
        }
        let params = Params::from_array(pa);

        let mut ids = Vec::new();
        for e in f[&1].as_array().ok_or(E_DECODE)? {
            let a = e.as_array().ok_or(E_DECODE)?;
            if a.len() != 2 {
                return Err(E_DECODE);
            }
            let ed = bytes32(&a[0])?;
            let ml = a[1].as_bytes().ok_or(E_DECODE)?;
            if ml.len() != MLDSA_PK_LEN {
                return Err(E_DECODE);
            }
            ids.push((ed, ml.to_vec()));
        }
        let vals = f[&2].as_array().ok_or(E_DECODE)?;
        if vals.is_empty() {
            return Err(E_DECODE);
        }
        let validators = vals.iter().map(bytes32).collect::<Result<Vec<_>, _>>()?;

        let cf = umap_fields(f[&3], &[0, 1, 2], &[])?;
        let t = uint(cf[&0])?;
        let pk = bytes32(cf[&1])?;
        let mut members = Vec::new();
        let ms = cf[&2].as_array().ok_or(E_DECODE)?;
        if ms.is_empty() {
            return Err(E_DECODE);
        }
        for m in ms {
            let a = m.as_array().ok_or(E_DECODE)?;
            if a.len() != 3 {
                return Err(E_DECODE);
            }
            members.push(Member {
                index: uint(&a[0])?,
                id: bytes32(&a[1])?,
                pk_i: bytes32(&a[2])?,
            });
        }
        let banned = f[&4]
            .as_array()
            .ok_or(E_DECODE)?
            .iter()
            .map(bytes32)
            .collect::<Result<Vec<_>, _>>()?;
        let tf = umap_fields(f[&5], &[0, 1], &[])?;
        let treasury_ufvk = text(tf[&0])?;
        let anchor_ivk = text(tf[&1])?;
        let name = text(f[&6])?;
        let escrow = match f.get(&7) {
            Some(e) => Some(crate::escrow::EscrowCfg::from_value(e)?),
            None => None,
        };
        let anchor_every = f
            .get(&8)
            .map(|v| uint(v).and_then(|n| if n >= 1 { Ok(n) } else { Err(E_RANGE) }))
            .transpose()?;

        // --- checks ---
        // banned ascending, no duplicates
        for w in banned.windows(2) {
            if w[0] >= w[1] {
                return Err(E_RANGE);
            }
        }
        if params.quarter == 0 {
            return Err(E_RANGE);
        }
        // 1. ids unique; validators and members registered
        let mut id_set = BTreeSet::new();
        for (e, m) in &ids {
            if !id_set.insert(identity_id(e, m)) {
                return Err(E_RANGE);
            }
        }
        if !validators.iter().all(|v| id_set.contains(v))
            || !members.iter().all(|m| id_set.contains(&m.id))
        {
            return Err(E_RANGE);
        }
        // 2. indices 1..n ascending; 1 ≤ t ≤ n; points decode, not identity
        let n = members.len() as u64;
        for (k, m) in members.iter().enumerate() {
            if m.index != k as u64 + 1 {
                return Err(E_RANGE);
            }
        }
        if t < 1 || t > n {
            return Err(E_RANGE);
        }
        let committee_pk = decode_point(&pk).map_err(|_| E_RANGE)?;
        if is_identity(&committee_pk) {
            return Err(E_RANGE);
        }
        let mut member_pks = BTreeMap::new();
        for m in &members {
            let p = decode_point(&m.pk_i).map_err(|_| E_RANGE)?;
            if is_identity(&p) {
                return Err(E_RANGE);
            }
            member_pks.insert(m.index, (m.id, p));
        }
        // 3. key consistency over every t-subset
        if !committee_consistent(t, &member_pks, &committee_pk) {
            return Err(E_RANGE);
        }

        // 4. escrow field (§15.1)
        if let Some(e) = &escrow {
            e.check(validators.len(), &|id| id_set.contains(id))?;
        }

        let banned_set = banned.iter().copied().collect();
        Ok(Genesis {
            params,
            ids,
            validators,
            committee: Committee { t, pk, members },
            banned,
            treasury_ufvk,
            anchor_ivk,
            name,
            escrow,
            anchor_every,
            raw: bytes.to_vec(),
            chain_id: h("ZKF_ChainId_v1", bytes),
            banned_set,
            committee_pk,
            member_pks,
        })
    }

    pub fn to_cbor(&self) -> &[u8] {
        &self.raw
    }
    pub fn chain_id(&self) -> [u8; 32] {
        self.chain_id
    }
    pub fn is_banned(&self, id: &Id) -> bool {
        self.banned_set.contains(id)
    }
    pub fn committee_pk(&self) -> &Point {
        &self.committee_pk
    }
    /// Committee member by index → (id, PK_i).
    pub fn member(&self, index: u64) -> Option<&(Id, Point)> {
        self.member_pks.get(&index)
    }
    pub fn n_validators(&self) -> u64 {
        self.validators.len() as u64
    }
}

/// `Σ_{i∈S} λ_i·PK_i = PK` for every t-subset S. Enumerates subsets literally when there are at most
/// 100 000 of them; otherwise uses the equivalent check (all PK_i lie on one degree-(t−1)
/// polynomial through PK at 0), which accepts exactly the same inputs.
fn committee_consistent(t: u64, pks: &BTreeMap<u64, (Id, Point)>, pk: &Point) -> bool {
    let idx: Vec<u64> = pks.keys().copied().collect();
    let n = idx.len() as u64;
    let combine = |set: &[u64]| -> Point {
        let mut acc = Point::identity();
        for &i in set {
            acc += pks[&i].1 * lagrange_at_zero(i, set);
        }
        acc
    };
    if binom_capped(n, t, 100_000) <= 100_000 {
        // iterate over combinations of size t
        let t = t as usize;
        let mut c: Vec<usize> = (0..t).collect();
        loop {
            let set: Vec<u64> = c.iter().map(|&k| idx[k]).collect();
            if combine(&set) != *pk {
                return false;
            }
            // next combination
            let mut i = t;
            loop {
                if i == 0 {
                    return true;
                }
                i -= 1;
                if c[i] != i + idx.len() - t {
                    break;
                }
                if i == 0 && c[0] == idx.len() - t {
                    return true;
                }
            }
            c[i] += 1;
            for j in i + 1..t {
                c[j] = c[j - 1] + 1;
            }
        }
    } else {
        // Equivalent: with base set B = first t, combine(B) = PK and every other PK_j equals the
        // interpolation of {0: PK} ∪ (B \ {b}) for any b — use the polynomial through B evaluated at j.
        let base: Vec<u64> = idx[..t as usize].to_vec();
        if combine(&base) != *pk {
            return false;
        }
        for &j in &idx[t as usize..] {
            // λ_i(j) = Π_{k≠i} (j − k)/(i − k)
            let mut acc = Point::identity();
            for &i in &base {
                let mut l = crate::group::Scalar::from(1u64);
                for &k in &base {
                    if k != i {
                        let num = crate::group::Scalar::from(j) - crate::group::Scalar::from(k);
                        let den = crate::group::Scalar::from(i) - crate::group::Scalar::from(k);
                        let inv: Option<crate::group::Scalar> = ff::Field::invert(&den).into();
                        l *= num * inv.unwrap();
                    }
                }
                acc += pks[&i].1 * l;
            }
            if acc != pks[&j].1 {
                return false;
            }
        }
        true
    }
}

/// `chain_id = H("ZKF_ChainId_v1", canonical(Genesis))`.
pub fn chain_id(g: &Genesis) -> [u8; 32] {
    g.chain_id
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NCommit {
    pub author: Id,
    pub h: u64,
    pub c: [u8; 32],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NameRec {
    pub owner: Id,
    pub since: u64,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ZcOut {
    pub value: u64,
    pub memo_hash: Option<[u8; 32]>,
    pub height: u64,
    pub used: bool,
    pub spent: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PropState {
    pub author: Id,
    pub start: u64,
    pub vote_start: u64,
    pub end: u64,
    pub reveal_end: u64,
    pub snapshot: u64,
    pub method: u64,
    pub eligible: u64,
    pub amount: u64,
    pub to: Vec<u8>,
    pub bond: u64,
    pub commits: u64,
    pub yes: u64,
    pub no: u64,
    pub abstain: u64,
    /// `[AY, BY, AN, BN]` for method 3.
    pub sums: Option<[[u8; 32]; 4]>,
    pub shares: BTreeMap<u64, [[u8; 32]; 2]>,
    pub result: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ballot {
    Commit { c: [u8; 32], n: u64 },
    Revealed { choice: u64 },
    Enc { ct: [[u8; 32]; 4], n: u64 },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingSpend {
    pub not_before: u64,
    pub amount: u64,
    pub to: Vec<u8>,
    pub confirms: Vec<u64>,
    pub status: u64,
    pub exec_ref: Option<[u8; 34]>,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Treasury {
    pub quarter: u64,
    pub spent_q: u64,
    pub reserved: u64,
}

/// Header fields known at `begin_block` (non-canonical bookkeeping).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenBlock {
    pub height: u64,
    pub prev: [u8; 32],
    pub zc_tip: u64,
    pub zc_in: Vec<crate::stf::ZcIn>,
    pub zc_spent: Vec<([u8; 32], u16)>,
    pub msg_ids: Vec<MsgId>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct State {
    pub height: u64,
    pub zc_tip: u64,
    pub ids: BTreeMap<Id, ([u8; 32], Vec<u8>)>,
    pub ncommits: BTreeMap<MsgId, NCommit>,
    pub names: BTreeMap<[u8; 32], NameRec>,
    pub id_name: BTreeMap<Id, [u8; 32]>,
    pub balances: BTreeMap<Id, u64>,
    pub zc_pool: BTreeMap<[u8; 34], ZcOut>,
    pub props: BTreeMap<MsgId, PropState>,
    pub ballots: BTreeMap<[u8; 64], Ballot>,
    pub pending: BTreeMap<MsgId, PendingSpend>,
    pub treasury: Treasury,
    pub seen: BTreeMap<MsgId, u64>,
    /// Field 13 (§15.4): sealed-arbiter escrows by `setup_hash`; encoded only when non-empty, so states without
    /// escrows keep their v0.1.1 roots.
    pub escrows: BTreeMap<[u8; 32], crate::escrow::EscrowRec>,
    /// Field 14 (§15.9): arbiter registrations and stakes; encoded only when non-empty.
    pub arbs: BTreeMap<Id, crate::escrow::ArbRec>,
    /// Field 15 (§15.4, А-31.7): seals waiting for the peer's matching seal, by `(setup_hash, author)`; encoded only
    /// when non-empty. An `EscrowRec` exists only once two seals name each other.
    pub seal_wait: BTreeMap<([u8; 32], Id), crate::escrow::SealWait>,
    /// Field 16 (§15.15, D-93): seat → epoch → `(ek, x_pk)` from `SeatKey`; encoded only when non-empty.
    pub seat_keys: crate::escrow::SeatKeys,
    /// Field 17 (§15.17, А-84): zero-knowledge reputation keys and leaves; encoded only when non-empty.
    pub zkrep: crate::escrow::ZkRep,
    /// Field 18 (А-100): proven censorship per validator seat; encoded only when non-empty.
    pub censor: crate::censor::CensorFaults,
    /// Field 19 (А-112): head of each append-only log announced on chain (`LogBatch`), by its owner; encoded only
    /// when non-empty.
    pub logs: crate::log::LogHeads,
    // ---- not part of state_root ----
    /// `block_hash` of the last finished block (`chain_id` at genesis).
    pub prev_hash: [u8; 32],
    /// Block in progress (between `begin_block` and `finish_block`).
    pub open: Option<OpenBlock>,
}

impl State {
    /// Genesis state (§3).
    pub fn genesis(g: &Genesis) -> State {
        let ids = g
            .ids
            .iter()
            .map(|(e, m)| (identity_id(e, m), (*e, m.clone())))
            .collect();
        State {
            height: 0,
            zc_tip: 0,
            ids,
            ncommits: BTreeMap::new(),
            names: BTreeMap::new(),
            id_name: BTreeMap::new(),
            balances: BTreeMap::new(),
            zc_pool: BTreeMap::new(),
            props: BTreeMap::new(),
            ballots: BTreeMap::new(),
            pending: BTreeMap::new(),
            treasury: Treasury::default(),
            seen: BTreeMap::new(),
            escrows: BTreeMap::new(),
            arbs: BTreeMap::new(),
            seal_wait: BTreeMap::new(),
            seat_keys: BTreeMap::new(),
            zkrep: Default::default(),
            censor: Default::default(),
            logs: BTreeMap::new(),
            prev_hash: g.chain_id(),
            open: None,
        }
    }

    /// `canonical(State)` as a CBOR value (§4.6).
    pub fn to_value(&self) -> Value {
        let b = |x: &[u8]| Value::bytes(x);
        let map = |entries: Vec<(Value, Value)>| Value::Map(entries);
        let mut fields = vec![
            (0, Value::Uint(self.height)),
            (1, Value::Uint(self.zc_tip)),
            (
                2,
                map(self
                    .ids
                    .iter()
                    .map(|(k, (e, m))| (b(k), Value::Array(vec![b(e), b(m)])))
                    .collect()),
            ),
            (
                3,
                map(self
                    .ncommits
                    .iter()
                    .map(|(k, c)| {
                        (
                            b(k),
                            Value::Array(vec![b(&c.author), Value::Uint(c.h), b(&c.c)]),
                        )
                    })
                    .collect()),
            ),
            (
                4,
                map(self
                    .names
                    .iter()
                    .map(|(k, n)| {
                        (
                            b(k),
                            Value::Array(vec![
                                b(&n.owner),
                                Value::Uint(n.since),
                                Value::text(&n.name),
                            ]),
                        )
                    })
                    .collect()),
            ),
            (
                5,
                map(self.id_name.iter().map(|(k, v)| (b(k), b(v))).collect()),
            ),
            (
                6,
                map(self
                    .balances
                    .iter()
                    .map(|(k, v)| (b(k), Value::Uint(*v)))
                    .collect()),
            ),
            (
                7,
                map(self
                    .zc_pool
                    .iter()
                    .map(|(k, o)| {
                        (
                            b(k),
                            Value::Array(vec![
                                Value::Uint(o.value),
                                Value::opt_bytes(o.memo_hash.as_ref().map(|x| &x[..])),
                                Value::Uint(o.height),
                                Value::Bool(o.used),
                                Value::Bool(o.spent),
                            ]),
                        )
                    })
                    .collect()),
            ),
            (
                8,
                map(self
                    .props
                    .iter()
                    .map(|(k, p)| (b(k), prop_value(p)))
                    .collect()),
            ),
            (
                9,
                map(self
                    .ballots
                    .iter()
                    .map(|(k, bl)| (b(k), ballot_value(bl)))
                    .collect()),
            ),
            (
                10,
                map(self
                    .pending
                    .iter()
                    .map(|(k, p)| (b(k), pending_value(p)))
                    .collect()),
            ),
            (
                11,
                Value::Array(vec![
                    Value::Uint(self.treasury.quarter),
                    Value::Uint(self.treasury.spent_q),
                    Value::Uint(self.treasury.reserved),
                ]),
            ),
            (
                12,
                map(self
                    .seen
                    .iter()
                    .map(|(k, v)| (b(k), Value::Uint(*v)))
                    .collect()),
            ),
        ];
        if !self.escrows.is_empty() {
            fields.push((13, crate::escrow::escrows_value(&self.escrows)));
        }
        if !self.arbs.is_empty() {
            fields.push((14, crate::escrow::arbs_value(&self.arbs)));
        }
        if !self.seal_wait.is_empty() {
            fields.push((15, crate::escrow::seal_wait_value(&self.seal_wait)));
        }
        if !self.seat_keys.is_empty() {
            fields.push((16, crate::escrow::seat_keys_value(&self.seat_keys)));
        }
        if !self.zkrep.is_empty() {
            fields.push((17, self.zkrep.to_value()));
        }
        if !self.censor.is_empty() {
            fields.push((18, crate::censor::faults_value(&self.censor)));
        }
        if !self.logs.is_empty() {
            fields.push((19, crate::log::heads_value(&self.logs)));
        }
        Value::umap(fields)
    }

    pub fn canonical(&self) -> Vec<u8> {
        encode(&self.to_value())
    }

    /// `treasury_balance = Σ value` over unspent pool entries (checked).
    pub fn treasury_balance(&self) -> Result<u64, u16> {
        let mut acc: u64 = 0;
        for o in self.zc_pool.values() {
            if !o.spent {
                acc = acc.checked_add(o.value).ok_or(E_OVERFLOW)?;
            }
        }
        Ok(acc)
    }

    /// `liabilities = Σ balances` (checked).
    pub fn liabilities(&self) -> Result<u64, u16> {
        let mut acc: u64 = 0;
        for v in self.balances.values() {
            acc = acc.checked_add(*v).ok_or(E_OVERFLOW)?;
        }
        Ok(acc)
    }

    /// `eligible_at(s) = |{names : since ≤ s ∧ owner ∉ banned}|`.
    pub fn eligible_at(&self, g: &Genesis, s: u64) -> u64 {
        self.names
            .values()
            .filter(|n| n.since <= s && !g.is_banned(&n.owner))
            .count() as u64
    }
}

fn prop_value(p: &PropState) -> Value {
    Value::umap(vec![
        (0, Value::bytes(&p.author)),
        (1, Value::Uint(p.start)),
        (2, Value::Uint(p.vote_start)),
        (3, Value::Uint(p.end)),
        (4, Value::Uint(p.reveal_end)),
        (5, Value::Uint(p.snapshot)),
        (6, Value::Uint(p.method)),
        (7, Value::Uint(p.eligible)),
        (8, Value::Uint(p.amount)),
        (9, Value::bytes(&p.to)),
        (10, Value::Uint(p.bond)),
        (11, Value::Uint(p.commits)),
        (12, Value::Uint(p.yes)),
        (13, Value::Uint(p.no)),
        (14, Value::Uint(p.abstain)),
        (
            15,
            match &p.sums {
                Some(s) => Value::Array(s.iter().map(|x| Value::bytes(x)).collect()),
                None => Value::Null,
            },
        ),
        (
            16,
            Value::Map(
                p.shares
                    .iter()
                    .map(|(k, d)| {
                        (
                            Value::Uint(*k),
                            Value::Array(vec![Value::bytes(&d[0]), Value::bytes(&d[1])]),
                        )
                    })
                    .collect(),
            ),
        ),
        (17, Value::Uint(p.result)),
    ])
}

fn ballot_value(b: &Ballot) -> Value {
    match b {
        Ballot::Commit { c, n } => {
            Value::Array(vec![Value::Uint(0), Value::bytes(c), Value::Uint(*n)])
        }
        Ballot::Revealed { choice } => Value::Array(vec![Value::Uint(1), Value::Uint(*choice)]),
        Ballot::Enc { ct, n } => Value::Array(vec![
            Value::Uint(2),
            Value::Array(ct.iter().map(|x| Value::bytes(x)).collect()),
            Value::Uint(*n),
        ]),
    }
}

fn pending_value(p: &PendingSpend) -> Value {
    Value::umap(vec![
        (0, Value::Uint(p.not_before)),
        (1, Value::Uint(p.amount)),
        (2, Value::bytes(&p.to)),
        (
            3,
            Value::Array(p.confirms.iter().map(|c| Value::Uint(*c)).collect()),
        ),
        (4, Value::Uint(p.status)),
        (5, Value::opt_bytes(p.exec_ref.as_ref().map(|x| &x[..]))),
    ])
}

/// `state_root = H("ZKF_SliceRoot_v1", canonical(State))`.
pub fn state_root(s: &State) -> [u8; 32] {
    h("ZKF_SliceRoot_v1", &s.canonical())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn combinations_cover_all() {
        // sanity check of binom helper
        assert_eq!(binom_capped(5, 3, 1000), 10);
        assert_eq!(binom_capped(60, 30, 1000), 1001);
    }

    #[test]
    fn empty_state_maps_are_a0() {
        let enc = encode(&Value::Map(vec![]));
        assert_eq!(enc, vec![0xA0]);
    }
}
