//! State transition function (§4–§8).

use crate::ballot::{
    decode_ballot, lagrange_at_zero, small_dlog, verify_decoded_ballot, verify_dleq,
};
use crate::cbor::{decode, encode, umap_fields, Value};
use crate::codes::*;
use crate::group::{decode_point, decode_scalar, encode_point, Point};
use crate::hash::{h, h_parts};
use crate::memo;
use crate::state::*;
use group::Group;

// ---- message types (§0) ----
pub const T_ID_REGISTER: u64 = 0x0002;
pub const T_NAME_COMMIT: u64 = 0x0100;
pub const T_NAME_REVEAL: u64 = 0x0101;
pub const T_PROPOSAL: u64 = 0x0030;
pub const T_VOTE_COMMIT: u64 = 0x0033;
pub const T_VOTE_REVEAL: u64 = 0x0034;
pub const T_VOTE_ENC: u64 = 0x0036;
pub const T_TALLY_SHARE: u64 = 0x0037;
pub const T_VALIDATOR_CONFIRM: u64 = 0x0113;
pub const T_SPEND_EXECUTED: u64 = 0x0038;

pub const KNOWN_TYPES: [u64; 12] = [
    crate::censor::T_CENSOR_PROOF,
    crate::log::T_LOG_BATCH,
    T_ID_REGISTER,
    T_NAME_COMMIT,
    T_NAME_REVEAL,
    T_PROPOSAL,
    T_VOTE_COMMIT,
    T_VOTE_REVEAL,
    T_VOTE_ENC,
    T_TALLY_SHARE,
    T_VALIDATOR_CONFIRM,
    T_SPEND_EXECUTED,
];

/// Treasury output seen by the scan (§4.2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ZcIn {
    pub txid: [u8; 32],
    pub action_idx: u64,
    pub height: u64,
    pub value: u64,
    pub memo_hash: Option<[u8; 32]>,
}

/// Block header (§4.2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Header {
    pub height: u64,
    pub prev: [u8; 32],
    pub zc_tip: u64,
    pub zc_in: Vec<ZcIn>,
    pub zc_spent: Vec<([u8; 32], u16)>,
    pub msgs_root: [u8; 32],
    pub state_root: [u8; 32],
}

impl Header {
    pub fn to_value(&self) -> Value {
        Value::umap(vec![
            (0, Value::Uint(self.height)),
            (1, Value::bytes(&self.prev)),
            (2, Value::Uint(self.zc_tip)),
            (
                3,
                Value::Array(
                    self.zc_in
                        .iter()
                        .map(|z| {
                            Value::Array(vec![
                                Value::bytes(&z.txid),
                                Value::Uint(z.action_idx),
                                Value::Uint(z.height),
                                Value::Uint(z.value),
                                Value::opt_bytes(z.memo_hash.as_ref().map(|x| &x[..])),
                            ])
                        })
                        .collect(),
                ),
            ),
            (
                4,
                Value::Array(
                    self.zc_spent
                        .iter()
                        .map(|(t, i)| Value::Array(vec![Value::bytes(t), Value::Uint(*i as u64)]))
                        .collect(),
                ),
            ),
            (5, Value::bytes(&self.msgs_root)),
            (6, Value::bytes(&self.state_root)),
        ])
    }
}

/// `block_hash = H("ZKF_SliceBlk_v1", canonical(Header))`.
pub fn block_hash(hd: &Header) -> [u8; 32] {
    h("ZKF_SliceBlk_v1", &encode(&hd.to_value()))
}

/// `msgs_root = H("ZKF_MsgList_v1", canonical([MsgId…]))`.
pub fn msgs_root(ids: &[[u8; 32]]) -> [u8; 32] {
    h(
        "ZKF_MsgList_v1",
        &encode(&Value::Array(ids.iter().map(|x| Value::bytes(x)).collect())),
    )
}

/// `zk = txid ‖ LE16(action_idx)`.
pub fn zk(txid: &[u8; 32], idx: u16) -> [u8; 34] {
    let mut k = [0u8; 34];
    k[..32].copy_from_slice(txid);
    k[32..].copy_from_slice(&idx.to_le_bytes());
    k
}

fn zk_checked(txid: &[u8; 32], idx: u64) -> Result<[u8; 34], u16> {
    if idx > 0xFFFF {
        return Err(E_RANGE);
    }
    Ok(zk(txid, idx as u16))
}

// ---------------------------------------------------------------------------------------------
// Envelope (§4.1)

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Envelope {
    pub typ: u64,
    pub author: Id,
    pub body: Value,
    pub ed_sig: Vec<u8>,
    pub mldsa_sig: Vec<u8>,
}

impl Envelope {
    pub fn to_cbor(&self) -> Vec<u8> {
        encode(&Value::Array(vec![
            Value::Uint(self.typ),
            Value::bytes(&self.author),
            self.body.clone(),
            Value::Array(vec![
                Value::bytes(&self.ed_sig),
                Value::bytes(&self.mldsa_sig),
            ]),
        ]))
    }

    /// Step 1 of the parse order: canonical CBOR of shape `[uint, bytes32, map, [bstr, bstr]]`.
    /// Signature lengths are not checked here.
    pub fn from_cbor(b: &[u8]) -> Result<Envelope, u16> {
        let v = decode(b)?;
        let a = v.as_array().ok_or(E_DECODE)?;
        if a.len() != 4 {
            return Err(E_DECODE);
        }
        let typ = a[0].as_uint().ok_or(E_DECODE)?;
        let author = a[1].as_bytes_n::<32>().ok_or(E_DECODE)?;
        if a[2].as_map().is_none() {
            return Err(E_DECODE);
        }
        let s = a[3].as_array().ok_or(E_DECODE)?;
        if s.len() != 2 {
            return Err(E_DECODE);
        }
        let ed_sig = s[0].as_bytes().ok_or(E_DECODE)?.to_vec();
        let mldsa_sig = s[1].as_bytes().ok_or(E_DECODE)?.to_vec();
        Ok(Envelope {
            typ,
            author,
            body: a[2].clone(),
            ed_sig,
            mldsa_sig,
        })
    }

    /// `MsgId = H("ZKF_MsgId_v2", canonical([type, chain_id, author, body]))`.
    pub fn msg_id(&self, chain_id: &[u8; 32]) -> MsgId {
        msg_id(chain_id, self.typ, &self.author, &self.body)
    }
}

pub fn msg_id(chain_id: &[u8; 32], typ: u64, author: &Id, body: &Value) -> MsgId {
    h(
        "ZKF_MsgId_v2",
        &encode(&Value::Array(vec![
            Value::Uint(typ),
            Value::bytes(chain_id),
            Value::bytes(author),
            body.clone(),
        ])),
    )
}

/// Envelope with the test-vector dummy signature `[64 zero bytes, empty bstr]`.
pub fn unsigned_envelope(typ: u64, author: Id, body: Value) -> Envelope {
    Envelope {
        typ,
        author,
        body,
        ed_sig: vec![0u8; 64],
        mldsa_sig: vec![],
    }
}

// ---------------------------------------------------------------------------------------------
// Body schemas (parse step 4)

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FeeRef {
    pub txid: [u8; 32],
    pub action_idx: u64,
    pub nonce: [u8; 32],
}

impl FeeRef {
    pub fn to_value(&self) -> Value {
        Value::Array(vec![
            Value::bytes(&self.txid),
            Value::Uint(self.action_idx),
            Value::bytes(&self.nonce),
        ])
    }
}

fn b32(v: &Value) -> Result<[u8; 32], u16> {
    v.as_bytes_n::<32>().ok_or(E_DECODE)
}
fn uint(v: &Value) -> Result<u64, u16> {
    v.as_uint().ok_or(E_DECODE)
}
fn tstr(v: &Value) -> Result<String, u16> {
    v.as_text().map(|s| s.to_string()).ok_or(E_DECODE)
}
fn bstr(v: &Value) -> Result<Vec<u8>, u16> {
    v.as_bytes().map(|s| s.to_vec()).ok_or(E_DECODE)
}
fn fee_ref(v: Option<&&Value>) -> Result<Option<FeeRef>, u16> {
    match v {
        None => Ok(None),
        Some(v) => {
            let a = v.as_array().ok_or(E_DECODE)?;
            if a.len() != 3 {
                return Err(E_DECODE);
            }
            Ok(Some(FeeRef {
                txid: b32(&a[0])?,
                action_idx: uint(&a[1])?,
                nonce: b32(&a[2])?,
            }))
        }
    }
}

enum Body {
    IdRegister {
        ed_pk: [u8; 32],
        mldsa_pk: Vec<u8>,
    },
    NameCommit {
        c: [u8; 32],
    },
    CensorProof(crate::censor::Proof),
    LogBatch(crate::log::Batch),
    NameReveal {
        name: String,
        salt: [u8; 32],
        commit: MsgId,
    },
    Proposal {
        kind: Value,
        title: String,
        body: String,
        bond: u64,
        method: u64,
        fee_ref: Option<FeeRef>,
        watch: Option<String>,
    },
    VoteCommit {
        proposal: MsgId,
        c: [u8; 32],
        name_key: [u8; 32],
        fee_ref: Option<FeeRef>,
    },
    VoteReveal {
        proposal: MsgId,
        choice: u64,
        salt: [u8; 32],
        name_key: [u8; 32],
    },
    VoteEnc {
        proposal: MsgId,
        name_key: [u8; 32],
        ct: [[u8; 32]; 4],
        proof: Vec<u8>,
        fee_ref: Option<FeeRef>,
    },
    TallyShare {
        proposal: MsgId,
        member: u64,
        d: [[u8; 32]; 2],
        proof: Vec<u8>,
    },
    ValidatorConfirm {
        proposal: MsgId,
        seat: u64,
    },
    SpendExecuted {
        proposal: MsgId,
        change_txid: [u8; 32],
        change_idx: u64,
    },
    Escrow(crate::escrow::EscBody),
}

fn parse_body(typ: u64, v: &Value) -> Result<Body, u16> {
    Ok(match typ {
        T_ID_REGISTER => {
            let f = umap_fields(v, &[0, 1], &[])?;
            let mldsa_pk = bstr(f[&1])?;
            if mldsa_pk.len() != MLDSA_PK_LEN {
                return Err(E_DECODE);
            }
            Body::IdRegister {
                ed_pk: b32(f[&0])?,
                mldsa_pk,
            }
        }
        crate::censor::T_CENSOR_PROOF => {
            let f = umap_fields(v, &[0, 1, 2, 3, 4], &[])?;
            Body::CensorProof(crate::censor::Proof {
                env: bstr(f[&0])?,
                height: uint(f[&1])?,
                seat: uint(f[&2])?,
                ed_sig: bstr(f[&3])?,
                mldsa_sig: bstr(f[&4])?,
            })
        }
        crate::log::T_LOG_BATCH => Body::LogBatch(crate::log::Batch::parse(v)?),
        T_NAME_COMMIT => {
            let f = umap_fields(v, &[0], &[])?;
            Body::NameCommit { c: b32(f[&0])? }
        }
        T_NAME_REVEAL => {
            let f = umap_fields(v, &[0, 1, 2], &[])?;
            Body::NameReveal {
                name: tstr(f[&0])?,
                salt: b32(f[&1])?,
                commit: b32(f[&2])?,
            }
        }
        T_PROPOSAL => {
            let f = umap_fields(v, &[0, 1, 2, 3, 4], &[5, 6])?;
            Body::Proposal {
                kind: f[&0].clone(), // shape checked in rule 3 (E_PROP_KIND)
                title: tstr(f[&1])?,
                body: tstr(f[&2])?,
                bond: uint(f[&3])?,
                method: uint(f[&4])?,
                fee_ref: fee_ref(f.get(&5))?,
                watch: match f.get(&6) {
                    Some(w) => Some(tstr(w)?),
                    None => None,
                },
            }
        }
        T_VOTE_COMMIT => {
            let f = umap_fields(v, &[0, 1, 2], &[3])?;
            Body::VoteCommit {
                proposal: b32(f[&0])?,
                c: b32(f[&1])?,
                name_key: b32(f[&2])?,
                fee_ref: fee_ref(f.get(&3))?,
            }
        }
        T_VOTE_REVEAL => {
            let f = umap_fields(v, &[0, 1, 2, 3], &[])?;
            Body::VoteReveal {
                proposal: b32(f[&0])?,
                choice: uint(f[&1])?,
                salt: b32(f[&2])?,
                name_key: b32(f[&3])?,
            }
        }
        T_VOTE_ENC => {
            let f = umap_fields(v, &[0, 1, 2, 3], &[4])?;
            let cta = f[&2].as_array().ok_or(E_DECODE)?;
            if cta.len() != 4 {
                return Err(E_DECODE);
            }
            let ct = [b32(&cta[0])?, b32(&cta[1])?, b32(&cta[2])?, b32(&cta[3])?];
            let proof = bstr(f[&3])?;
            if proof.len() != 384 {
                return Err(E_DECODE);
            }
            Body::VoteEnc {
                proposal: b32(f[&0])?,
                name_key: b32(f[&1])?,
                ct,
                proof,
                fee_ref: fee_ref(f.get(&4))?,
            }
        }
        T_TALLY_SHARE => {
            let f = umap_fields(v, &[0, 1, 2, 3], &[])?;
            let da = f[&2].as_array().ok_or(E_DECODE)?;
            if da.len() != 2 {
                return Err(E_DECODE);
            }
            let proof = bstr(f[&3])?;
            if proof.len() != 64 {
                return Err(E_DECODE);
            }
            Body::TallyShare {
                proposal: b32(f[&0])?,
                member: uint(f[&1])?,
                d: [b32(&da[0])?, b32(&da[1])?],
                proof,
            }
        }
        T_VALIDATOR_CONFIRM => {
            let f = umap_fields(v, &[0, 1], &[])?;
            Body::ValidatorConfirm {
                proposal: b32(f[&0])?,
                seat: uint(f[&1])?,
            }
        }
        T_SPEND_EXECUTED => {
            let f = umap_fields(v, &[0, 1], &[])?;
            let ca = f[&1].as_array().ok_or(E_DECODE)?;
            if ca.len() != 2 {
                return Err(E_DECODE);
            }
            Body::SpendExecuted {
                proposal: b32(f[&0])?,
                change_txid: b32(&ca[0])?,
                change_idx: uint(&ca[1])?,
            }
        }
        t if crate::escrow::ESCROW_TYPES.contains(&t) => {
            Body::Escrow(crate::escrow::EscBody::parse(t, v)?)
        }
        _ => return Err(E_UNKNOWN_TYPE),
    })
}

// ---------------------------------------------------------------------------------------------
// helpers

fn add(a: u64, b: u64) -> Result<u64, u16> {
    a.checked_add(b).ok_or(E_OVERFLOW)
}
fn sub(a: u64, b: u64) -> Result<u64, u16> {
    a.checked_sub(b).ok_or(E_OVERFLOW)
}
fn mul(a: u64, b: u64) -> Result<u64, u16> {
    a.checked_mul(b).ok_or(E_OVERFLOW)
}
/// `ceil(a / b) = (a + b − 1) / b`.
fn ceil_div(a: u64, b: u64) -> Result<u64, u16> {
    Ok(add(a, b - 1)? / b)
}

fn credit(s: &mut State, id: &Id, amount: u64) -> Result<(), u16> {
    if amount == 0 {
        return Ok(());
    }
    let cur = s.balances.get(id).copied().unwrap_or(0);
    s.balances.insert(*id, add(cur, amount)?);
    Ok(())
}

fn ballot_key(proposal: &MsgId, name_key: &[u8; 32]) -> [u8; 64] {
    let mut k = [0u8; 64];
    k[..32].copy_from_slice(proposal);
    k[32..].copy_from_slice(name_key);
    k
}

/// Printable-text rule of Proposal rule 2: UTF-8 byte length in `[min, max]`, every code point
/// ≥ 0x20, ≠ 0x7F, outside 0x80…0x9F.
fn text_ok(s: &str, min: usize, max: usize) -> bool {
    let l = s.len();
    l >= min
        && l <= max
        && s.chars().all(|c| {
            let u = c as u32;
            u >= 0x20 && u != 0x7F && !(0x80..=0x9F).contains(&u)
        })
}

/// `pay(author, msg_type, context, fee_ref?, required)` (§4.3).
fn pay(
    s: &mut State,
    g: &Genesis,
    author: &Id,
    msg_type: u16,
    context: &[u8; 32],
    fr: &Option<FeeRef>,
    required: u64,
) -> Result<(), u16> {
    match fr {
        Some(fr) => {
            let k = zk_checked(&fr.txid, fr.action_idx)?;
            let out = s.zc_pool.get(&k).ok_or(E_ZC_TX_UNKNOWN)?.clone();
            // SPEC-AMBIGUITY: §4.3 does not check `spent`; an output already reported spent by the
            // treasury scan is still accepted as a fee (literal reading). Same for SpendExecuted.
            if out.used {
                return Err(E_DUP_ZC);
            }
            let expect = memo::fee_pay(&g.chain_id(), author, msg_type, context, &fr.nonce);
            if out.memo_hash != Some(expect) {
                return Err(E_ZC_MEMO);
            }
            if out.value < required {
                return Err(E_FEE_FUNDS);
            }
            s.zc_pool.get_mut(&k).expect("present").used = true;
            credit(s, author, out.value - required)
        }
        None => {
            let bal = s.balances.get(author).copied().unwrap_or(0);
            if bal < required {
                return Err(E_FEE_FUNDS);
            }
            let nb = bal - required;
            if nb == 0 {
                s.balances.remove(author);
            } else {
                s.balances.insert(*author, nb);
            }
            Ok(())
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Win {
    Vote,
    Reveal,
}

/// `vote_check` (§6.2).
fn vote_check(
    s: &State,
    author: &Id,
    proposal: &MsgId,
    name_key: &[u8; 32],
    want: u64,
    win: Win,
) -> Result<(), u16> {
    let h = s.height;
    let p = s.props.get(proposal).ok_or(E_PROPOSAL_UNKNOWN)?;
    if p.method != want {
        return Err(E_VOTE_METHOD);
    }
    let in_win = match win {
        Win::Vote => p.vote_start <= h && h < p.end,
        Win::Reveal => p.end <= h && h < p.reveal_end,
    };
    if !in_win {
        return Err(E_WINDOW);
    }
    let n = s.names.get(name_key).ok_or(E_NO_NICK)?;
    if n.owner != *author {
        return Err(E_NO_NICK);
    }
    if n.since > p.snapshot {
        return Err(E_NOT_ELIGIBLE);
    }
    Ok(())
}

fn add_points(a: &[u8; 32], b: &Point, neg: bool) -> [u8; 32] {
    let pa = decode_point(a).expect("stored points are valid");
    encode_point(&if neg { pa - b } else { pa + b })
}

// ---------------------------------------------------------------------------------------------
// apply

/// Applies one message atomically. Signatures are NOT verified here (see `crate::sig`).
pub fn apply_msg(state: &mut State, g: &Genesis, env_cbor: &[u8]) -> Result<MsgId, u16> {
    // 1. envelope
    let env = Envelope::from_cbor(env_cbor)?;
    // 2. MsgId, replay
    let cid = g.chain_id();
    let id = env.msg_id(&cid);
    if state.seen.contains_key(&id) {
        return Err(E_REPLAY);
    }
    // 3. type
    if !KNOWN_TYPES.contains(&env.typ)
        && !crate::escrow::ESCROW_TYPES.contains(&env.typ)
        && !crate::log::LOG_TYPES.contains(&env.typ)
    {
        return Err(E_UNKNOWN_TYPE);
    }
    // 4. body schema
    let body = parse_body(env.typ, &env.body)?;
    // 5. common preconditions (not for IdRegister)
    if env.typ != T_ID_REGISTER {
        if !state.ids.contains_key(&env.author) {
            return Err(E_NOT_REGISTERED);
        }
        if g.is_banned(&env.author) {
            return Err(E_BANNED);
        }
    }
    // 6. type rules, on a copy
    let mut s = state.clone();
    apply_body(&mut s, g, &env.author, &id, body)?;
    // SPEC-AMBIGUITY: §4.4 adds accepted MsgIds to `seen` at step 4 (after all messages); we add
    // each MsgId immediately on acceptance. Identical at block end; differs only for an exact
    // duplicate inside one block, which we reject with E_REPLAY.
    let h = s.height;
    s.seen.insert(id, h);
    if let Some(ob) = s.open.as_mut() {
        ob.msg_ids.push(id);
    }
    *state = s;
    Ok(id)
}

fn apply_body(s: &mut State, g: &Genesis, author: &Id, id: &MsgId, body: Body) -> Result<(), u16> {
    let h = s.height;
    let p = &g.params;
    let cid = g.chain_id();
    match body {
        Body::IdRegister { ed_pk, mldsa_pk } => {
            if *author != identity_id(&ed_pk, &mldsa_pk) {
                return Err(E_ID_MISMATCH);
            }
            if s.ids.contains_key(author) {
                return Err(E_ID_EXISTS);
            }
            s.ids.insert(*author, (ed_pk, mldsa_pk));
        }
        Body::CensorProof(pr) => {
            crate::censor::apply(s, g, pr)?;
        }
        Body::LogBatch(b) => crate::log::apply(s, author, &b)?,
        Body::NameCommit { c } => {
            s.ncommits.insert(
                *id,
                NCommit {
                    author: *author,
                    h,
                    c,
                },
            );
        }
        Body::NameReveal { name, salt, commit } => {
            let nc = match s.ncommits.get(&commit) {
                Some(nc) if nc.author == *author => nc.clone(),
                _ => return Err(E_COMMIT_UNKNOWN),
            };
            if h < add(nc.h, p.name_min_age)? {
                return Err(E_REVEAL_EARLY);
            }
            if h > add(nc.h, p.name_ttl)? {
                return Err(E_REVEAL_LATE);
            }
            let nb = name.as_bytes();
            if nb.len() < 3
                || nb.len() > 24
                || !nb
                    .iter()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'_')
            {
                return Err(E_NAME_CHARSET);
            }
            let name_key = h_parts("ZKF_NameKey_v1", &[nb]);
            let expect = h_parts("ZKF_NameCommit", &[&cid, &name_key, author, &salt]);
            if expect != nc.c {
                return Err(E_COMMIT_MISMATCH);
            }
            if s.names.contains_key(&name_key) {
                return Err(E_NAME_TAKEN);
            }
            if s.id_name.contains_key(author) {
                return Err(E_NAME_LIMIT);
            }
            s.names.insert(
                name_key,
                NameRec {
                    owner: *author,
                    since: h,
                    name,
                },
            );
            s.id_name.insert(*author, name_key);
            s.ncommits.remove(&commit);
        }
        Body::Proposal {
            kind,
            title,
            body,
            bond,
            method,
            fee_ref,
            watch,
        } => {
            if !s.id_name.contains_key(author) {
                return Err(E_NO_NICK);
            }
            if !text_ok(&title, 1, 140)
                || !text_ok(&body, 1, 2000)
                || !watch.as_deref().map(|w| text_ok(w, 0, 512)).unwrap_or(true)
            {
                return Err(E_RANGE);
            }
            let (amount, to) = match kind.as_array() {
                Some([Value::Uint(6), Value::Uint(a), Value::Bytes(t)]) => (*a, t.clone()),
                _ => return Err(E_PROP_KIND),
            };
            if method != 1 && method != 3 {
                return Err(E_PROP_METHOD);
            }
            if bond != p.b_p {
                return Err(E_PROP_BOND);
            }
            if amount == 0 || to.is_empty() || to.len() > 256 {
                return Err(E_BUDGET);
            }
            pay(s, g, author, T_PROPOSAL as u16, &[0u8; 32], &fee_ref, p.b_p)?;
            let vote_start = add(h, p.t_d)?;
            let end = add(vote_start, p.t_v)?;
            let reveal_end = add(end, p.t_r)?;
            let snapshot = h.saturating_sub(p.snap_d);
            let eligible = s.eligible_at(g, snapshot);
            s.props.insert(
                *id,
                PropState {
                    author: *author,
                    start: h,
                    vote_start,
                    end,
                    reveal_end,
                    snapshot,
                    method,
                    eligible,
                    amount,
                    to,
                    bond: p.b_p,
                    commits: 0,
                    yes: 0,
                    no: 0,
                    abstain: 0,
                    sums: if method == 3 {
                        Some([[0u8; 32]; 4])
                    } else {
                        None
                    },
                    shares: Default::default(),
                    result: 0,
                },
            );
        }
        Body::VoteCommit {
            proposal,
            c,
            name_key,
            fee_ref,
        } => {
            vote_check(s, author, &proposal, &name_key, 1, Win::Vote)?;
            let key = ballot_key(&proposal, &name_key);
            match s.ballots.get(&key).cloned() {
                None => {
                    pay(
                        s,
                        g,
                        author,
                        T_VOTE_COMMIT as u16,
                        &proposal,
                        &fee_ref,
                        p.f_v,
                    )?;
                    s.ballots.insert(key, Ballot::Commit { c, n: 0 });
                    let pr = s.props.get_mut(&proposal).expect("checked");
                    pr.commits = add(pr.commits, 1)?;
                }
                Some(Ballot::Commit { n, .. }) => {
                    if fee_ref.is_some() {
                        return Err(E_FEE_KIND);
                    }
                    if n >= p.r_max {
                        return Err(E_REVOTE_LIMIT);
                    }
                    s.ballots.insert(key, Ballot::Commit { c, n: add(n, 1)? });
                }
                // Unreachable for method 1 inside the voting window.
                Some(_) => return Err(E_NO_COMMIT),
            }
        }
        Body::VoteReveal {
            proposal,
            choice,
            salt,
            name_key,
        } => {
            vote_check(s, author, &proposal, &name_key, 1, Win::Reveal)?;
            let key = ballot_key(&proposal, &name_key);
            let c = match s.ballots.get(&key) {
                Some(Ballot::Commit { c, .. }) => *c,
                _ => return Err(E_NO_COMMIT),
            };
            if choice > 2 {
                return Err(E_CHOICE);
            }
            let expect = h_parts(
                "ZKF_VoteCmt_v1",
                &[&cid, &proposal, &name_key, &choice.to_le_bytes(), &salt],
            );
            if expect != c {
                return Err(E_COMMIT_MISMATCH);
            }
            s.ballots.insert(key, Ballot::Revealed { choice });
            let pr = s.props.get_mut(&proposal).expect("checked");
            match choice {
                0 => pr.no = add(pr.no, 1)?,
                1 => pr.yes = add(pr.yes, 1)?,
                _ => pr.abstain = add(pr.abstain, 1)?,
            }
        }
        Body::VoteEnc {
            proposal,
            name_key,
            ct,
            proof,
            fee_ref,
        } => {
            vote_check(s, author, &proposal, &name_key, 3, Win::Vote)?;
            let d = decode_ballot(&ct, &proof)?;
            verify_decoded_ballot(g.committee_pk(), &cid, &proposal, &name_key, &d)?;
            let key = ballot_key(&proposal, &name_key);
            let n_new = match s.ballots.get(&key).cloned() {
                None => {
                    pay(s, g, author, T_VOTE_ENC as u16, &proposal, &fee_ref, p.f_v)?;
                    let pr = s.props.get_mut(&proposal).expect("checked");
                    pr.commits = add(pr.commits, 1)?;
                    0
                }
                Some(Ballot::Enc { ct: old, n }) => {
                    if fee_ref.is_some() {
                        return Err(E_FEE_KIND);
                    }
                    if n >= p.r_max {
                        return Err(E_REVOTE_LIMIT);
                    }
                    let pr = s.props.get_mut(&proposal).expect("checked");
                    let sums = pr.sums.as_mut().expect("method 3");
                    for i in 0..4 {
                        let po = decode_point(&old[i]).expect("stored");
                        sums[i] = add_points(&sums[i], &po, true);
                    }
                    add(n, 1)?
                }
                Some(_) => return Err(E_NO_COMMIT),
            };
            let pr = s.props.get_mut(&proposal).expect("checked");
            let sums = pr.sums.as_mut().expect("method 3");
            for (sum, pt) in sums.iter_mut().zip(d.pts.iter()) {
                *sum = add_points(sum, pt, false);
            }
            s.ballots.insert(key, Ballot::Enc { ct, n: n_new });
        }
        Body::TallyShare {
            proposal,
            member,
            d,
            proof,
        } => {
            let pr = s.props.get(&proposal).ok_or(E_PROPOSAL_UNKNOWN)?;
            if pr.method != 3 {
                return Err(E_VOTE_METHOD);
            }
            if !(pr.end <= h && h < pr.reveal_end) {
                return Err(E_WINDOW);
            }
            let (mid, pk_i) = g.member(member).ok_or(E_TALLY_MEMBER)?;
            if mid != author {
                return Err(E_TALLY_MEMBER);
            }
            if pr.shares.contains_key(&member) {
                return Err(E_TALLY_DUP);
            }
            let dy = decode_point(&d[0])?;
            let dn = decode_point(&d[1])?;
            let c = decode_scalar(&proof[..32].try_into().expect("64"))?;
            let z = decode_scalar(&proof[32..].try_into().expect("64"))?;
            let sums = pr.sums.expect("method 3");
            let sa_y = decode_point(&sums[0]).expect("stored");
            let sa_n = decode_point(&sums[2]).expect("stored");
            if !verify_dleq(
                &cid, &proposal, member, pk_i, &sa_y, &sa_n, &dy, &dn, &c, &z,
            ) {
                return Err(E_TALLY_PROOF);
            }
            s.props
                .get_mut(&proposal)
                .expect("checked")
                .shares
                .insert(member, d);
        }
        Body::ValidatorConfirm { proposal, seat } => {
            if seat >= g.n_validators() || g.validators[seat as usize] != *author {
                return Err(E_CONFIRM_SEAT);
            }
            let ps = match s.pending.get_mut(&proposal) {
                Some(ps) if ps.status == 0 && h < ps.not_before => ps,
                _ => return Err(E_CONFIRM_STATE),
            };
            match ps.confirms.binary_search(&seat) {
                Ok(_) => return Err(E_CONFIRM_DUP),
                Err(pos) => ps.confirms.insert(pos, seat),
            }
        }
        Body::SpendExecuted {
            proposal,
            change_txid,
            change_idx,
        } => {
            if !g.validators.contains(author) {
                return Err(E_CONFIRM_SEAT);
            }
            let amount = match s.pending.get(&proposal) {
                Some(ps) if ps.status == 1 => ps.amount,
                _ => return Err(E_SPEND_STATE),
            };
            // SPEC-AMBIGUITY: §7.2 does not say what happens for action_idx > 65535; we apply the
            // general rule of §4.2/§4.3 (E_RANGE) before the pool lookup.
            let k = zk_checked(&change_txid, change_idx)?;
            let out = s.zc_pool.get(&k).ok_or(E_ZC_TX_UNKNOWN)?;
            if out.used {
                return Err(E_DUP_ZC);
            }
            if out.memo_hash != Some(memo::change(&cid, &proposal)) {
                return Err(E_ZC_MEMO);
            }
            s.zc_pool.get_mut(&k).expect("present").used = true;
            let ps = s.pending.get_mut(&proposal).expect("present");
            ps.status = 2;
            ps.exec_ref = Some(k);
            s.treasury.reserved = sub(s.treasury.reserved, amount)?;
        }
        Body::Escrow(b) => crate::escrow::apply(s, g, author, id, b)?,
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// block

/// Header checks 1–4 (§4.2), ingestion (§4.4 step 1) and hooks (§8). Atomic: on `Err` the state is
/// unchanged. `prev` is checked against the hash of the last block finished with `finish_block`
/// (or `chain_id` for block 1).
pub fn begin_block(
    state: &mut State,
    g: &Genesis,
    height: u64,
    prev: [u8; 32],
    zc_tip: u64,
    zc_in: &[ZcIn],
    zc_spent: &[([u8; 32], u16)],
) -> Result<(), u16> {
    // 1.
    if Some(height) != state.height.checked_add(1) || prev != state.prev_hash {
        return Err(E_BLOCK_LINK);
    }
    // 2.
    if zc_tip < state.zc_tip {
        return Err(E_ZC_VIEW);
    }
    // 3.
    let mut last: Option<[u8; 34]> = None;
    let mut new_keys = Vec::with_capacity(zc_in.len());
    for z in zc_in {
        let k = zk_checked(&z.txid, z.action_idx)?;
        match z.height.checked_add(g.params.zc_conf) {
            Some(x) if x <= zc_tip => {}
            _ => return Err(E_ZC_VIEW),
        }
        if state.zc_pool.contains_key(&k) {
            return Err(E_ZC_VIEW);
        }
        // SPEC-AMBIGUITY: the header comment says "ascending (txid, action_idx)", check 3 says
        // "strictly ascending by zk = txid ‖ LE16(action_idx)". These differ for equal txid with
        // indices ≥ 256 (LE16 byte order). We follow check 3 (order by zk bytes).
        if let Some(l) = last {
            if k <= l {
                return Err(E_ZC_VIEW);
            }
        }
        last = Some(k);
        new_keys.push(k);
    }
    // 4.
    // Spec §4.2 п. 4 (v0.1.1): checked after this block's zc_in are ingested (§4.4 step 1), so an
    // output received and spent within one scan window may appear in zc_in and zc_spent of one block.
    let mut last: Option<[u8; 34]> = None;
    for (t, i) in zc_spent {
        let k = zk(t, *i);
        let fresh = new_keys.contains(&k);
        match state.zc_pool.get(&k) {
            Some(o) if !o.spent => {}
            None if fresh => {}
            _ => return Err(E_ZC_VIEW),
        }
        if let Some(l) = last {
            if k <= l {
                return Err(E_ZC_VIEW);
            }
        }
        last = Some(k);
    }

    let mut s = state.clone();
    s.height = height;
    s.zc_tip = zc_tip;
    for (z, k) in zc_in.iter().zip(new_keys) {
        s.zc_pool.insert(
            k,
            ZcOut {
                value: z.value,
                memo_hash: z.memo_hash,
                height: z.height,
                used: false,
                spent: false,
            },
        );
    }
    for (t, i) in zc_spent {
        s.zc_pool.get_mut(&zk(t, *i)).expect("checked").spent = true;
    }
    hook_tally(&mut s, g)?;
    hook_exec(&mut s, g)?;
    crate::escrow::hook_assign(&mut s, g, &prev);
    s.open = Some(OpenBlock {
        height,
        prev,
        zc_tip,
        zc_in: zc_in.to_vec(),
        zc_spent: zc_spent.to_vec(),
        msg_ids: vec![],
    });
    *state = s;
    Ok(())
}

/// Closes the block opened by `begin_block`: computes `msgs_root` over the accepted MsgIds,
/// `state_root`, the header and its hash (remembered as `prev` for the next block).
pub fn finish_block(state: &mut State) -> Header {
    let ob = state.open.take().expect("finish_block without begin_block");
    let hd = Header {
        height: ob.height,
        prev: ob.prev,
        zc_tip: ob.zc_tip,
        zc_in: ob.zc_in,
        zc_spent: ob.zc_spent,
        msgs_root: msgs_root(&ob.msg_ids),
        state_root: state_root(state),
    };
    state.prev_hash = block_hash(&hd);
    hd
}

/// Full block application with check 5 (`E_ROOT`) and "a block with a failing message is invalid".
/// Atomic.
pub fn apply_block(
    state: &mut State,
    g: &Genesis,
    hd: &Header,
    msgs: &[Vec<u8>],
) -> Result<[u8; 32], u16> {
    let mut s = state.clone();
    begin_block(
        &mut s,
        g,
        hd.height,
        hd.prev,
        hd.zc_tip,
        &hd.zc_in,
        &hd.zc_spent,
    )?;
    for m in msgs {
        apply_msg(&mut s, g, m)?;
    }
    let got = finish_block(&mut s);
    if got.msgs_root != hd.msgs_root || got.state_root != hd.state_root {
        return Err(E_ROOT);
    }
    *state = s;
    Ok(state.prev_hash)
}

/// Whether ballots are deleted when the threshold tally fails (result 4).
// SPEC-AMBIGUITY: §8.1 says "result = 4, bond returned, END" before the final line "delete all
// ballots with prefix MsgId", which literally means ballots are kept on result 4. §4.6 says
// unconditionally "ballots of a proposal are deleted after the tally (§8.1)". We delete them
// (this also matches the shared vector stf-03-failures block 12). `false` = the literal §8.1 reading.
pub const DELETE_BALLOTS_ON_RESULT4: bool = true;

/// Tally hook (§8.1).
fn hook_tally(s: &mut State, g: &Genesis) -> Result<(), u16> {
    let h = s.height;
    let p = &g.params;
    let mut due: Vec<(u64, MsgId)> = s
        .props
        .iter()
        .filter(|(_, pr)| pr.reveal_end <= h && pr.result == 0)
        .map(|(id, pr)| (pr.reveal_end, *id))
        .collect();
    due.sort();
    for (_, pid) in due {
        let mut pr = s.props[&pid].clone();
        let quorum = p.q_min.max(ceil_div(mul(p.q_frac, pr.eligible)?, 10_000)?);
        let mut delete = true;
        // SPEC-AMBIGUITY: for commits < quorum the pseudo-code's trailing lines ("result = pass ? 1 : 2")
        // cannot apply (Y, N undefined); we read it as: result = 3, bond burned, ballots deleted.
        if pr.commits < quorum {
            pr.result = 3;
        } else {
            let tallied: Option<(u64, u64)> = if pr.method == 1 {
                pr.abstain = sub(sub(pr.commits, pr.yes)?, pr.no)?;
                Some((pr.yes, pr.no))
            } else {
                tally_method3(&pr, g)
            };
            match tallied {
                None => {
                    pr.result = 4;
                    credit(s, &pr.author, pr.bond)?;
                    delete = DELETE_BALLOTS_ON_RESULT4;
                }
                Some((y, n)) => {
                    if pr.method == 3 {
                        pr.yes = y;
                        pr.no = n;
                        pr.abstain = pr.commits - y - n; // y + n ≤ commits checked in tally_method3
                    }
                    let yn = add(y, n)?;
                    let pass = yn > 0 && mul(3, y)? >= mul(2, yn)?;
                    let spam = yn > 0 && mul(10, y)? < yn;
                    pr.result = if pass { 1 } else { 2 };
                    if !spam {
                        credit(s, &pr.author, pr.bond)?;
                    }
                    if pass {
                        s.pending.insert(
                            pid,
                            PendingSpend {
                                not_before: add(h, p.exec_delay)?,
                                amount: pr.amount,
                                to: pr.to.clone(),
                                confirms: vec![],
                                status: 0,
                                exec_ref: None,
                            },
                        );
                    }
                }
            }
        }
        if delete {
            let lo = ballot_key(&pid, &[0u8; 32]);
            let hi = ballot_key(&pid, &[0xFFu8; 32]);
            let keys: Vec<[u8; 64]> = s.ballots.range(lo..=hi).map(|(k, _)| *k).collect();
            for k in keys {
                s.ballots.remove(&k);
            }
        }
        s.props.insert(pid, pr);
    }
    Ok(())
}

/// Threshold decryption of the sums; `None` → result 4.
fn tally_method3(pr: &PropState, g: &Genesis) -> Option<(u64, u64)> {
    let t = g.committee.t as usize;
    if pr.shares.len() < t {
        return None;
    }
    let set: Vec<u64> = pr.shares.keys().take(t).copied().collect();
    let sums = pr.sums.as_ref()?;
    let mut out = [0u64; 2];
    for (vi, (sb_idx, d_idx)) in [(1usize, 0usize), (3, 1)].iter().enumerate() {
        let sb = decode_point(&sums[*sb_idx]).ok()?;
        let mut comb = Point::identity();
        for &i in &set {
            let d = decode_point(&pr.shares[&i][*d_idx]).ok()?;
            comb += d * lagrange_at_zero(i, &set);
        }
        out[vi] = small_dlog(&(sb - comb), pr.commits)?;
    }
    // SPEC-AMBIGUITY: "abstain < 0 → result = 4": we treat it like the other result-4 branches
    // (bond returned, yes/no/abstain left unchanged). Unreachable with valid proofs.
    if out[0].checked_add(out[1])? > pr.commits {
        return None;
    }
    Some((out[0], out[1]))
}

/// Execution-decision hook (§8.2).
fn hook_exec(s: &mut State, g: &Genesis) -> Result<(), u16> {
    let h = s.height;
    let p = &g.params;
    let mut due: Vec<(u64, MsgId)> = s
        .pending
        .iter()
        .filter(|(_, ps)| ps.not_before <= h && ps.status == 0)
        .map(|(id, ps)| (ps.not_before, *id))
        .collect();
    due.sort();
    let need = ceil_div(mul(2, g.n_validators())?, 3)?;
    for (_, pid) in due {
        // SPEC-AMBIGUITY: the quarter rollover is part of the per-PendingSpend procedure, so it only
        // happens in blocks where some decision is taken (literal reading); `ok` is evaluated with
        // short-circuit `and`, so later u64 overflows are not reached once an earlier term is false.
        let q = h / p.quarter;
        if q != s.treasury.quarter {
            s.treasury.quarter = q;
            s.treasury.spent_q = 0;
        }
        let tb = s.treasury_balance()? as i128;
        let li = s.liabilities()? as i128;
        let base_i = tb - li - s.treasury.reserved as i128;
        let base = if base_i < 0 { 0u64 } else { base_i as u64 };
        let ps = s.pending[&pid].clone();
        let ok = ps.confirms.len() as u64 >= need
            && ps.amount <= base
            // Spec §8.2 (v0.1.1): the cap comparison is evaluated in u128 (no overflow, no node halt).
            && 10_000u128 * (s.treasury.spent_q as u128 + ps.amount as u128)
                <= p.cap_bp as u128 * (base as u128 + s.treasury.spent_q as u128);
        let e = s.pending.get_mut(&pid).expect("present");
        if ok {
            e.status = 1;
            s.treasury.spent_q = add(s.treasury.spent_q, ps.amount)?;
            s.treasury.reserved = add(s.treasury.reserved, ps.amount)?;
        } else {
            e.status = 3;
        }
    }
    Ok(())
}

/// Encrypted-sum helper for clients: `(SA_y, SA_n)` of a method-3 proposal.
pub fn proposal_sums(s: &State, pid: &MsgId) -> Option<(Point, Point)> {
    let sums = s.props.get(pid)?.sums?;
    Some((decode_point(&sums[0]).ok()?, decode_point(&sums[2]).ok()?))
}
