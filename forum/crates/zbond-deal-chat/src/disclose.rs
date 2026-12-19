//! Disclosure to a juror after a finalized dispute (§6): building, verification by the juror and
//! merging of two disclosures (§6.5).

use crate::cbor::{self, Value};
use crate::error::*;
use crate::keys::{
    check_addr, kem_combine, kem_encaps, Party, PartyPublic, SigKeys, CT_M_LEN, MLDSA_PK_LEN,
};
use crate::prim::{aead_open, aead_seal, ct_eq, h, kdf, key_commit};
use crate::session::{
    anchor_head, anchor_msg, check_bind, head_init, head_next, msg_sig_digest, open_body,
    parse_env, AnchorInfo, Head, ParsedAnchor, Session,
};
use zeroize::Zeroizing;

/// `kem_ct = ct_m ‖ epk ‖ kc`.
pub const KEM_CT_LEN: usize = CT_M_LEN + 32 + 32;

/// Decides whether a disclosure may be built (§6.1): `DisputeOpen(deal32)` is finalized, the panel
/// is computed by the rules and `juror_id` is on it. In the product this is `zbondd`'s light client.
pub trait DisputeGate {
    fn allowed(&self, deal32: &[u8; 32], juror_id: &[u8; 32]) -> bool;
}

/// Mock gate: an explicit list of `(deal32, juror_id)` pairs with a finalized dispute.
#[derive(Clone, Debug, Default)]
pub struct MockGate {
    pub allowed: Vec<([u8; 32], [u8; 32])>,
}

impl DisputeGate for MockGate {
    fn allowed(&self, deal32: &[u8; 32], juror_id: &[u8; 32]) -> bool {
        self.allowed
            .iter()
            .any(|(d, j)| d == deal32 && j == juror_id)
    }
}

fn t_d(
    chain_id: &[u8; 32],
    deal32: &[u8; 32],
    id_j: &[u8; 32],
    ct_m: &[u8],
    epk: &[u8],
) -> [u8; 32] {
    h("ZKF_DcDiscl_v1", &[chain_id, deal32, id_j, ct_m, epk])
}

fn ds_ad(t: &[u8; 32], kc: &[u8]) -> Vec<u8> {
    let mut ad = Vec::with_capacity(10 + 64);
    ad.extend_from_slice(b"ZKF-DC1-DS");
    ad.extend_from_slice(t);
    ad.extend_from_slice(kc);
    ad
}

/// Builds a `Disclosure` (§6.2–6.3) of every message of both directions held by this session.
/// `juror` must be a verified address (`AddrCert` / `KeyBundle`).
pub fn disclose(
    session: &Session,
    gate: &impl DisputeGate,
    juror: &PartyPublic,
    rseed: &[u8; 32],
) -> Result<Vec<u8>> {
    let id_j = juror.id();
    if !gate.allowed(&session.deal32, &id_j) {
        return err(E_DC_NOT_DISPUTED);
    }
    check_addr(juror)?;
    let dir = |d: u8| {
        Value::Array(
            session.envs[d as usize]
                .iter()
                .enumerate()
                .map(|(i, e)| {
                    Value::Array(vec![
                        Value::bytes(e),
                        Value::bytes(&session.msg_key(d, i as u64)[..]),
                    ])
                })
                .collect(),
        )
    };
    let anchor = match &session.anchor {
        Some((_, a)) => a.to_value(),
        None => Value::Null,
    };
    let pkg = Zeroizing::new(cbor::encode(&Value::umap(vec![
        (0, Value::bytes(&session.deal32)),
        (1, Value::Uint(session.role as u64)),
        (2, anchor),
        (3, dir(0)),
        (4, dir(1)),
        (
            5,
            Value::Array(vec![
                Value::bytes(&session.keys[0].ed_pk),
                Value::bytes(&session.keys[0].mldsa_pk),
                Value::bytes(&session.keys[1].ed_pk),
                Value::bytes(&session.keys[1].mldsa_pk),
            ]),
        ),
    ])));
    let kem = kem_encaps(&juror.ek, &juror.x_pk, rseed)?;
    let t = t_d(
        &session.chain_id,
        &session.deal32,
        &id_j,
        &kem.ct_m,
        &kem.epk,
    );
    let k_d = Zeroizing::new(kdf("ZKF v1 deal disclosure", &[&kem.k[..], &t]));
    let blob = aead_seal(&k_d, &ds_ad(&t, &kem.kc), &pkg);
    let mut kem_ct = Vec::with_capacity(KEM_CT_LEN);
    kem_ct.extend_from_slice(&kem.ct_m);
    kem_ct.extend_from_slice(&kem.epk);
    kem_ct.extend_from_slice(&kem.kc);
    Ok(cbor::encode(&Value::umap(vec![
        (0, Value::bytes(&session.deal32)),
        (1, Value::bytes(&id_j)),
        (2, Value::bytes(&kem_ct)),
        (3, Value::bytes(&blob)),
    ])))
}

/// One verified message of a disclosed transcript.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TranscriptMsg {
    pub d: u8,
    pub i: u64,
    pub kind: u64,
    pub time: u64,
    pub body: Vec<u8>,
    /// `ack = [n, h]`: how many messages of the other direction the author had seen.
    pub ack_n: u64,
    pub ack_h: Head,
}

/// Result of [`juror_open`] / [`merge`]: verified transcript, ordered by direction.
#[derive(Clone, Debug)]
pub struct Transcript {
    pub deal32: [u8; 32],
    /// Role of the discloser; `None` for a merged transcript.
    pub discloser: Option<u8>,
    pub keys: [SigKeys; 2],
    /// `h_{d,0..=n_d}` recomputed from the disclosed envelopes.
    pub heads: [Vec<Head>; 2],
    pub messages: [Vec<TranscriptMsg>; 2],
    pub anchor: Option<AnchorInfo>,
    /// Canonical bytes of the anchor, if any.
    pub anchor_bytes: Option<Vec<u8>>,
}

impl Transcript {
    pub fn n(&self, d: u8) -> u64 {
        self.messages[(d & 1) as usize].len() as u64
    }
    pub fn head(&self, d: u8) -> &Head {
        let v = &self.heads[(d & 1) as usize];
        &v[v.len() - 1]
    }
    /// `true` if message `(d, i)` is covered by the anchor ("до якоря k"), `false` if it is after
    /// the last anchor (or there is none).
    pub fn before_anchor(&self, d: u8, i: u64) -> bool {
        match &self.anchor {
            Some(a) => i < if d == 0 { a.n0 } else { a.n1 },
            None => false,
        }
    }
    /// `[(d, i, body)]` in direction order.
    pub fn texts(&self) -> Vec<(u8, u64, &[u8])> {
        self.messages
            .iter()
            .flatten()
            .map(|m| (m.d, m.i, m.body.as_slice()))
            .collect()
    }
}

/// §6.4 step 4: every ack points into the (disclosed) other chain.
fn check_acks(messages: &[Vec<TranscriptMsg>; 2], heads: &[Vec<Head>; 2]) -> Result<()> {
    for (d, msgs) in messages.iter().enumerate() {
        let o = 1 - d;
        for m in msgs {
            let Some(hh) = usize::try_from(m.ack_n).ok().and_then(|n| heads[o].get(n)) else {
                return Err(DcError::at(E_DC_INCOMPLETE, d as u8, m.i));
            };
            // SPEC-AMBIGUITY: §6.4 names no code for an ack whose count is inside the disclosed
            // chain but whose head differs (impossible for honest receivers, which reject such
            // messages with E_DC_ACK). We report E_DC_ACK with the message position.
            if *hh != m.ack_h {
                return Err(DcError::at(E_DC_ACK, d as u8, m.i));
            }
        }
    }
    Ok(())
}

/// §6.4 step 5 for an anchor against recomputed chains.
fn check_anchor(
    chain_id: &[u8; 32],
    deal32: &[u8; 32],
    keys: &[SigKeys; 2],
    heads: &[Vec<Head>; 2],
    a: &ParsedAnchor,
) -> Result<()> {
    let bad = || DcError::new(E_DC_ANCHOR);
    if a.deal32 != *deal32 {
        return Err(bad());
    }
    let h0 = usize::try_from(a.n[0])
        .ok()
        .and_then(|n| heads[0].get(n))
        .ok_or_else(bad)?;
    let h1 = usize::try_from(a.n[1])
        .ok()
        .and_then(|n| heads[1].get(n))
        .ok_or_else(bad)?;
    if anchor_head(deal32, a.n[0], h0, a.n[1], h1) != a.head {
        return Err(bad());
    }
    let am = anchor_msg(chain_id, deal32, a.k, &a.head);
    for (key, sig) in keys.iter().zip(a.sigs.iter()) {
        match sig {
            Some(s) if key.verify(&am, s) => {}
            _ => return Err(bad()),
        }
    }
    Ok(())
}

/// Juror side (§6.4). `deal32` is the disputed deal and `parties = [buyer_id, seller_id]` come from
/// the chain.
pub fn juror_open(
    chain_id: &[u8; 32],
    deal32: &[u8; 32],
    juror: &Party,
    bytes: &[u8],
    parties: [[u8; 32]; 2],
) -> Result<Transcript> {
    let fmt = || DcError::new(E_DC_FORMAT);
    // 1. outer structure, "deal32 and ID_J are mine"
    let v = cbor::decode(bytes)?;
    let f = cbor::umap_fields(&v, &[0, 1, 2, 3], &[])?;
    let d32 = f[&0].as_bytes_n::<32>().ok_or_else(fmt)?;
    let id_j = f[&1].as_bytes_n::<32>().ok_or_else(fmt)?;
    let kem_ct = f[&2]
        .as_bytes()
        .filter(|b| b.len() == KEM_CT_LEN)
        .ok_or_else(fmt)?;
    let blob = f[&3].as_bytes().ok_or_else(fmt)?;
    // SPEC-AMBIGUITY: §6.4.1 names no code for "deal32 / ID_J not mine"; the vectors use E_DC_PEER.
    if d32 != *deal32 || id_j != juror.id() {
        return err(E_DC_PEER);
    }
    let ct_m = &kem_ct[..CT_M_LEN];
    let mut epk = [0u8; 32];
    epk.copy_from_slice(&kem_ct[CT_M_LEN..CT_M_LEN + 32]);
    let kc = &kem_ct[CT_M_LEN + 32..];
    let jp = juror.public();
    let (ss_m, ss_x) = juror.kem_shared(ct_m, &epk)?;
    let k = kem_combine(&ss_m, &ss_x, ct_m, &epk, &jp.ek, &jp.x_pk);
    if !ct_eq(&key_commit(&k), kc) {
        return err(E_DC_KEM);
    }
    let t = t_d(chain_id, deal32, &id_j, ct_m, &epk);
    let k_d = Zeroizing::new(kdf("ZKF v1 deal disclosure", &[&k[..], &t]));
    let pkg = Zeroizing::new(aead_open(&k_d, &ds_ad(&t, kc), blob)?);
    let pv = cbor::decode(&pkg)?;
    let p = cbor::umap_fields(&pv, &[0, 1, 2, 3, 4, 5], &[])?;
    let pdeal = p[&0].as_bytes_n::<32>().ok_or_else(fmt)?;
    let discloser = p[&1].as_uint().filter(|r| *r <= 1).ok_or_else(fmt)? as u8;
    let anchor = match p[&2] {
        Value::Null => None,
        other => Some(ParsedAnchor::from_value(other)?),
    };
    let mut items: [Vec<(&[u8], [u8; 32])>; 2] = [Vec::new(), Vec::new()];
    for d in 0..2usize {
        for it in p[&(3 + d as u64)].as_array().ok_or_else(fmt)? {
            let a = it.as_array().filter(|a| a.len() == 2).ok_or_else(fmt)?;
            items[d].push((
                a[0].as_bytes().ok_or_else(fmt)?,
                a[1].as_bytes_n::<32>().ok_or_else(fmt)?,
            ));
        }
    }
    let ks = p[&5].as_array().filter(|a| a.len() == 4).ok_or_else(fmt)?;
    let sk = |e: &Value, m: &Value| -> Result<SigKeys> {
        Ok(SigKeys {
            ed_pk: e.as_bytes_n::<32>().ok_or_else(fmt)?,
            mldsa_pk: m
                .as_bytes()
                .filter(|b| b.len() == MLDSA_PK_LEN)
                .ok_or_else(fmt)?
                .to_vec(),
        })
    };
    let keys = [sk(&ks[0], &ks[1])?, sk(&ks[2], &ks[3])?];
    // 2. parties
    if keys[0].id() != parties[0] || keys[1].id() != parties[1] {
        return err(E_DC_PEER);
    }
    // SPEC-AMBIGUITY: a pkg whose inner deal32 differs from the outer one is reported as E_DC_BIND.
    if pdeal != *deal32 {
        return err(E_DC_BIND);
    }
    // 3. every message
    let mut heads: [Vec<Head>; 2] = [vec![head_init(deal32, 0)], vec![head_init(deal32, 1)]];
    let mut messages: [Vec<TranscriptMsg>; 2] = [Vec::new(), Vec::new()];
    for d in 0..2u8 {
        for (i, (env, mk)) in items[d as usize].iter().enumerate() {
            let i = i as u64;
            let bad = || DcError::at(E_DC_DISCLOSE, d, i);
            let hdr = parse_env(env).map_err(|_| bad())?;
            if !ct_eq(&key_commit(mk), &hdr.kc) {
                return Err(bad());
            }
            let b = open_body(mk, env, &hdr).map_err(|_| bad())?;
            check_bind(&b, deal32, d, i).map_err(|_| bad())?;
            let prev = &heads[d as usize][i as usize];
            if b.prev != *prev
                || !keys[d as usize].verify(&msg_sig_digest(chain_id, &b.map_bytes), &b.sig)
            {
                return Err(bad());
            }
            let nh = head_next(prev, env);
            heads[d as usize].push(nh);
            messages[d as usize].push(TranscriptMsg {
                d,
                i,
                kind: b.kind,
                time: b.time,
                body: b.body,
                ack_n: b.ack_n,
                ack_h: b.ack_h,
            });
        }
    }
    // 4. acks
    check_acks(&messages, &heads)?;
    // 5. anchor
    if let Some(a) = &anchor {
        check_anchor(chain_id, deal32, &keys, &heads, a)?;
    }
    Ok(Transcript {
        deal32: *deal32,
        discloser: Some(discloser),
        keys,
        heads,
        messages,
        anchor_bytes: anchor.as_ref().map(ParsedAnchor::encode),
        anchor: anchor.map(|a| AnchorInfo {
            k: a.k,
            n0: a.n[0],
            n1: a.n[1],
        }),
    })
}

/// Merges two verified transcripts of the same deal (§6.5). Divergent chains of direction `d` →
/// `E_DC_EQUIVOCATION` with `party = d` and the first diverging index.
pub fn merge(a: &Transcript, b: &Transcript) -> Result<Transcript> {
    // SPEC-AMBIGUITY: §6.5 assumes both inputs belong to the same deal and parties; a mismatch is
    // reported as E_DC_PEER.
    if a.deal32 != b.deal32 || a.keys != b.keys {
        return err(E_DC_PEER);
    }
    let mut heads: [Vec<Head>; 2] = [Vec::new(), Vec::new()];
    let mut messages: [Vec<TranscriptMsg>; 2] = [Vec::new(), Vec::new()];
    for d in 0..2usize {
        let m = a.messages[d].len().min(b.messages[d].len());
        if a.heads[d][m] != b.heads[d][m] {
            let i = (0..m)
                .find(|&i| a.heads[d][i + 1] != b.heads[d][i + 1])
                .unwrap_or(0);
            return Err(DcError::at(E_DC_EQUIVOCATION, d as u8, i as u64));
        }
        let src = if b.messages[d].len() > a.messages[d].len() {
            b
        } else {
            a
        };
        heads[d] = src.heads[d].clone();
        messages[d] = src.messages[d].clone();
    }
    let (anchor, anchor_bytes) = match (&a.anchor, &b.anchor) {
        (Some(x), Some(y)) if y.k > x.k => (b.anchor.clone(), b.anchor_bytes.clone()),
        (None, Some(_)) => (b.anchor.clone(), b.anchor_bytes.clone()),
        _ => (a.anchor.clone(), a.anchor_bytes.clone()),
    };
    check_acks(&messages, &heads)?;
    Ok(Transcript {
        deal32: a.deal32,
        discloser: None,
        keys: a.keys.clone(),
        heads,
        messages,
        anchor,
        anchor_bytes,
    })
}
