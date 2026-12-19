//! Devnet block (spec §4.2): `Block = {0: header, 1: msgs, 2: cert}`, canonical CBOR; the block log
//! is the concatenation of canonical CBOR blocks; certificate = hybrid signatures of devnet
//! validators over `block_hash`.

use zbond_gov_core::cbor::{decode, encode, umap_fields, Value};
use zbond_gov_core::codes::{E_DECODE, E_RANGE};
use zbond_gov_core::sig::{verify_ed25519, verify_mldsa87, HybridKey, ED_SIG_LEN, MLDSA_SIG_LEN};
use zbond_gov_core::stf::{block_hash, Header, ZcIn};
use zbond_gov_core::Genesis;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CertSig {
    pub seat: u64,
    pub ed_sig: Vec<u8>,
    pub mldsa_sig: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    pub header: Header,
    /// Canonical CBOR of each envelope.
    pub msgs: Vec<Vec<u8>>,
    pub cert: Vec<CertSig>,
}

/// `need = ⌈2n/3⌉` (§4.2, §8.2).
pub fn need(n: u64) -> u64 {
    (2 * n).div_ceil(3)
}

/// What a validator signs for the certificate.
// SPEC-AMBIGUITY: §4.2 says "signatures of ≥ need validators over block_hash" without a signing
// domain. Signed: `H("ZKF_BlockCert_v1", block_hash)` with Ed25519 and ML-DSA-87 (pure, empty context).
/// Domain-separated certificate message (А-15.3): validator keys also sign envelopes and payout
/// digests, so the certificate gets its own personalization instead of the raw `block_hash`.
pub fn cert_message(bh: &[u8; 32]) -> [u8; 32] {
    zbond_gov_core::hash::h("ZKF_BlockCert_v1", bh)
}

pub fn sign_cert(key: &HybridKey, seat: u64, bh: &[u8; 32]) -> CertSig {
    use ed25519_dalek::Signer as _;
    use ml_dsa::signature::Signer as _;
    let m = cert_message(bh);
    CertSig {
        seat,
        ed_sig: key.ed.sign(&m).to_bytes().to_vec(),
        mldsa_sig: key.ml.sign(&m).encode().to_vec(),
    }
}

/// А-99 (`37` §5.2): what a validator signs when it takes a message into its mempool, so it cannot later say
/// "never saw it". Bound to the chain, the message and the height it was taken at.
pub fn receipt_message(cid: &[u8; 32], msg_id: &[u8; 32], height: u64) -> [u8; 32] {
    zbond_gov_core::censor::receipt_message(cid, msg_id, height) // one definition: the chain checks the same bytes
}

pub fn sign_receipt(
    key: &HybridKey,
    seat: u64,
    cid: &[u8; 32],
    msg_id: &[u8; 32],
    height: u64,
) -> CertSig {
    use ed25519_dalek::Signer as _;
    use ml_dsa::signature::Signer as _;
    let m = receipt_message(cid, msg_id, height);
    CertSig {
        seat,
        ed_sig: key.ed.sign(&m).to_bytes().to_vec(),
        mldsa_sig: key.ml.sign(&m).encode().to_vec(),
    }
}

/// A receipt verifies under the genesis keys of the validator in its seat.
pub fn verify_receipt(
    g: &Genesis,
    cid: &[u8; 32],
    msg_id: &[u8; 32],
    height: u64,
    r: &CertSig,
) -> bool {
    let Some(vid) = g.validators.get(r.seat as usize) else {
        return false;
    };
    let Some(k) = g
        .ids
        .iter()
        .find(|k| zbond_gov_core::state::identity_id(&k.0, &k.1) == *vid)
    else {
        return false;
    };
    let m = receipt_message(cid, msg_id, height);
    r.ed_sig.len() == ED_SIG_LEN
        && r.mldsa_sig.len() == MLDSA_SIG_LEN
        && verify_ed25519(&k.0, &m, &r.ed_sig)
        && verify_mldsa87(&k.1, &m, &r.mldsa_sig)
}

/// Certificate check: seats strictly ascending, each `< n`, each signature valid under the
/// validator's genesis keys, and at least `need` of them. Returns the number of valid seats.
pub fn verify_cert(g: &Genesis, b: &Block) -> Result<u64, String> {
    let bh = block_hash(&b.header);
    let m = cert_message(&bh);
    let n = g.n_validators();
    let keys: std::collections::BTreeMap<[u8; 32], &([u8; 32], Vec<u8>)> = g
        .ids
        .iter()
        .map(|k| (zbond_gov_core::state::identity_id(&k.0, &k.1), k))
        .collect();
    let mut last: Option<u64> = None;
    for c in &b.cert {
        if c.seat >= n || last.is_some_and(|l| c.seat <= l) {
            return Err(format!("cert: bad seat order/range {}", c.seat));
        }
        last = Some(c.seat);
        let vid = g.validators[c.seat as usize];
        let (ed, ml) = keys.get(&vid).ok_or("cert: validator not in genesis ids")?;
        if c.ed_sig.len() != ED_SIG_LEN
            || c.mldsa_sig.len() != MLDSA_SIG_LEN
            || !verify_ed25519(ed, &m, &c.ed_sig)
            || !verify_mldsa87(ml, &m, &c.mldsa_sig)
        {
            return Err(format!("cert: invalid signature of seat {}", c.seat));
        }
    }
    let k = b.cert.len() as u64;
    if k < need(n) {
        return Err(format!("cert: {k} signatures < need {}", need(n)));
    }
    Ok(k)
}

fn b32(v: &Value) -> Result<[u8; 32], u16> {
    v.as_bytes_n::<32>().ok_or(E_DECODE)
}
fn uint(v: &Value) -> Result<u64, u16> {
    v.as_uint().ok_or(E_DECODE)
}

/// Inverse of `Header::to_value` (strict).
pub fn header_from_value(v: &Value) -> Result<Header, u16> {
    let f = umap_fields(v, &[0, 1, 2, 3, 4, 5, 6], &[])?;
    let mut zc_in = vec![];
    for z in f[&3].as_array().ok_or(E_DECODE)? {
        let a = z.as_array().ok_or(E_DECODE)?;
        if a.len() != 5 {
            return Err(E_DECODE);
        }
        let memo_hash = match &a[4] {
            Value::Null => None,
            x => Some(b32(x)?),
        };
        zc_in.push(ZcIn {
            txid: b32(&a[0])?,
            action_idx: uint(&a[1])?,
            height: uint(&a[2])?,
            value: uint(&a[3])?,
            memo_hash,
        });
    }
    let mut zc_spent = vec![];
    for z in f[&4].as_array().ok_or(E_DECODE)? {
        let a = z.as_array().ok_or(E_DECODE)?;
        if a.len() != 2 {
            return Err(E_DECODE);
        }
        let idx = uint(&a[1])?;
        if idx > 0xFFFF {
            return Err(E_RANGE);
        }
        zc_spent.push((b32(&a[0])?, idx as u16));
    }
    Ok(Header {
        height: uint(f[&0])?,
        prev: b32(f[&1])?,
        zc_tip: uint(f[&2])?,
        zc_in,
        zc_spent,
        msgs_root: b32(f[&5])?,
        state_root: b32(f[&6])?,
    })
}

impl Block {
    pub fn to_value(&self) -> Value {
        Value::umap(vec![
            (0, self.header.to_value()),
            (
                1,
                Value::Array(
                    self.msgs
                        .iter()
                        .map(|m| decode(m).expect("stored envelopes are canonical"))
                        .collect(),
                ),
            ),
            (
                2,
                Value::Array(
                    self.cert
                        .iter()
                        .map(|c| {
                            Value::Array(vec![
                                Value::Uint(c.seat),
                                Value::Array(vec![
                                    Value::bytes(&c.ed_sig),
                                    Value::bytes(&c.mldsa_sig),
                                ]),
                            ])
                        })
                        .collect(),
                ),
            ),
        ])
    }

    pub fn to_cbor(&self) -> Vec<u8> {
        encode(&self.to_value())
    }

    pub fn from_cbor(b: &[u8]) -> Result<Block, u16> {
        let v = decode(b)?;
        let f = umap_fields(&v, &[0, 1, 2], &[])?;
        let header = header_from_value(f[&0])?;
        let msgs = f[&1]
            .as_array()
            .ok_or(E_DECODE)?
            .iter()
            .map(encode)
            .collect();
        let mut cert = vec![];
        for c in f[&2].as_array().ok_or(E_DECODE)? {
            let a = c.as_array().ok_or(E_DECODE)?;
            if a.len() != 2 {
                return Err(E_DECODE);
            }
            let s = a[1].as_array().ok_or(E_DECODE)?;
            if s.len() != 2 {
                return Err(E_DECODE);
            }
            cert.push(CertSig {
                seat: uint(&a[0])?,
                ed_sig: s[0].as_bytes().ok_or(E_DECODE)?.to_vec(),
                mldsa_sig: s[1].as_bytes().ok_or(E_DECODE)?.to_vec(),
            });
        }
        Ok(Block { header, msgs, cert })
    }

    pub fn hash(&self) -> [u8; 32] {
        block_hash(&self.header)
    }
}

/// Length of the CBOR item at the start of `b` (definite lengths only; tags/floats rejected).
/// Used to split the block log, which is a plain concatenation of canonical CBOR blocks.
pub fn item_len(b: &[u8]) -> Option<usize> {
    fn arg(b: &[u8], pos: &mut usize, ai: u8) -> Option<u64> {
        let n = match ai {
            0..=23 => return Some(ai as u64),
            24 => 1,
            25 => 2,
            26 => 4,
            27 => 8,
            _ => return None,
        };
        let s = b.get(*pos..*pos + n)?;
        *pos += n;
        Some(s.iter().fold(0u64, |a, &x| (a << 8) | x as u64))
    }
    fn item(b: &[u8], pos: &mut usize, depth: usize) -> Option<()> {
        if depth > 64 {
            return None;
        }
        let ib = *b.get(*pos)?;
        *pos += 1;
        let (major, ai) = (ib >> 5, ib & 0x1F);
        match major {
            0 => {
                arg(b, pos, ai)?;
            }
            2 | 3 => {
                let n = usize::try_from(arg(b, pos, ai)?).ok()?;
                if b.len() < pos.checked_add(n)? {
                    return None;
                }
                *pos += n;
            }
            4 | 5 => {
                let n = arg(b, pos, ai)?;
                let k = if major == 5 { n.checked_mul(2)? } else { n };
                if k > (b.len() - *pos) as u64 {
                    return None;
                }
                for _ in 0..k {
                    item(b, pos, depth + 1)?;
                }
            }
            7 if matches!(ib, 0xF4..=0xF6) => {}
            _ => return None,
        }
        Some(())
    }
    let mut pos = 0;
    item(b, &mut pos, 0)?;
    Some(pos)
}

/// Splits a block log into blocks. Errors name the first bad offset.
pub fn split_log(bytes: &[u8]) -> Result<Vec<Block>, String> {
    let mut out = vec![];
    let mut pos = 0;
    while pos < bytes.len() {
        let n = item_len(&bytes[pos..])
            .ok_or_else(|| format!("block log: unparsable CBOR at byte {pos}"))?;
        let b = Block::from_cbor(&bytes[pos..pos + n]).map_err(|c| {
            format!(
                "block log: block #{} at byte {pos}: decode error 0x{c:04X}",
                out.len() + 1
            )
        })?;
        out.push(b);
        pos += n;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn need_values() {
        assert_eq!(
            (need(1), need(2), need(3), need(4), need(64)),
            (1, 2, 2, 3, 43)
        );
    }

    #[test]
    fn roundtrip_and_split() {
        let hd = Header {
            height: 1,
            prev: [1; 32],
            zc_tip: 5,
            zc_in: vec![ZcIn {
                txid: [2; 32],
                action_idx: 1,
                height: 3,
                value: 7,
                memo_hash: None,
            }],
            zc_spent: vec![([3; 32], 300)],
            msgs_root: [4; 32],
            state_root: [5; 32],
        };
        let b = Block {
            header: hd,
            msgs: vec![],
            cert: vec![CertSig {
                seat: 0,
                ed_sig: vec![1; 64],
                mldsa_sig: vec![2; 10],
            }],
        };
        let enc = b.to_cbor();
        assert_eq!(Block::from_cbor(&enc).unwrap(), b);
        let mut log = enc.clone();
        log.extend_from_slice(&enc);
        assert_eq!(split_log(&log).unwrap().len(), 2);
        assert!(split_log(&log[..log.len() - 1]).is_err());
    }
}
