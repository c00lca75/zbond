//! DC-1 §1 primitives: `H`, `KDF`, `KDF48`, `MAC`, `AEAD`, padding classes.

use crate::error::{err, Result, E_DC_AEAD, E_DC_PAD, E_DC_TOO_LONG};
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::ChaCha20Poly1305;

/// `H(dom, x)`: BLAKE2b-256 with `dom` (ASCII, ≤ 16 bytes) zero-padded to 16 bytes as personalization.
///
/// All domains used by this crate are compile-time constants of ≤ 16 bytes; a longer one is a
/// programming error (debug assertion) and is truncated in release builds rather than panicking.
pub fn h(dom: &str, parts: &[&[u8]]) -> [u8; 32] {
    let d = dom.as_bytes();
    debug_assert!(d.len() <= 16, "domain longer than 16 bytes");
    let mut p = [0u8; 16];
    let n = d.len().min(16);
    p[..n].copy_from_slice(&d[..n]);
    let mut st = blake2b_simd::Params::new()
        .hash_length(32)
        .personal(&p)
        .to_state();
    for x in parts {
        st.update(x);
    }
    let mut out = [0u8; 32];
    out.copy_from_slice(st.finalize().as_bytes());
    out
}

/// `KDF(ctx, x)` = `BLAKE3.derive_key(ctx, x)`, 32 bytes.
pub fn kdf(ctx: &str, parts: &[&[u8]]) -> [u8; 32] {
    let mut st = blake3::Hasher::new_derive_key(ctx);
    for x in parts {
        st.update(x);
    }
    *st.finalize().as_bytes()
}

/// `KDF48(ctx, x)`: `BLAKE3.derive_key(ctx, x)` with 48 bytes of XOF output.
pub fn kdf48(ctx: &str, parts: &[&[u8]]) -> [u8; 48] {
    let mut st = blake3::Hasher::new_derive_key(ctx);
    for x in parts {
        st.update(x);
    }
    let mut out = [0u8; 48];
    st.finalize_xof().fill(&mut out);
    out
}

/// `MAC(k, x)` = `BLAKE3.keyed_hash(k, x)`.
pub fn mac(key: &[u8; 32], parts: &[&[u8]]) -> [u8; 32] {
    let mut st = blake3::Hasher::new_keyed(key);
    for x in parts {
        st.update(x);
    }
    *st.finalize().as_bytes()
}

/// Plain `BLAKE3(x)`, 32 bytes.
pub fn blake3_32(x: &[u8]) -> [u8; 32] {
    *blake3::hash(x).as_bytes()
}

/// `kc = MAC(k, "ZKF v2 key commit")`.
pub fn key_commit(k: &[u8; 32]) -> [u8; 32] {
    mac(k, &[b"ZKF v2 key commit"])
}

const NONCE: [u8; 12] = [0u8; 12];

/// ChaCha20-Poly1305 with the all-zero nonce (keys are single-use).
pub fn aead_seal(key: &[u8; 32], ad: &[u8], pt: &[u8]) -> Vec<u8> {
    let c = ChaCha20Poly1305::new(key.into());
    // Encryption only fails for plaintexts beyond 2^38 bytes, which DC-1 never produces.
    c.encrypt(&NONCE.into(), Payload { msg: pt, aad: ad })
        .unwrap_or_default()
}

pub fn aead_open(key: &[u8; 32], ad: &[u8], ct: &[u8]) -> Result<Vec<u8>> {
    let c = ChaCha20Poly1305::new(key.into());
    match c.decrypt(&NONCE.into(), Payload { msg: ct, aad: ad }) {
        Ok(pt) => Ok(pt),
        Err(_) => err(E_DC_AEAD),
    }
}

/// Size classes (GP §6): class id → padded length.
pub const CLASSES: [(u8, usize); 4] = [(1, 256), (2, 1024), (3, 4096), (4, 16384)];

pub fn class_len(class: u8) -> Option<usize> {
    CLASSES.iter().find(|(c, _)| *c == class).map(|(_, l)| *l)
}

/// Smallest class with `len + 1 ≤ c`, or `E_DC_TOO_LONG`.
pub fn pick_class(len: usize) -> Result<u8> {
    for (c, l) in CLASSES {
        if len < l {
            return Ok(c);
        }
    }
    err(E_DC_TOO_LONG)
}

/// `pad(x, c) = x ‖ 0x80 ‖ 0x00…` up to `c` bytes.
pub fn pad(x: &[u8], class: u8) -> Result<Vec<u8>> {
    let Some(c) = class_len(class) else {
        return err(E_DC_TOO_LONG);
    };
    if x.len() + 1 > c {
        return err(E_DC_TOO_LONG);
    }
    let mut out = Vec::with_capacity(c);
    out.extend_from_slice(x);
    out.push(0x80);
    out.resize(c, 0);
    Ok(out)
}

/// Inverse of [`pad`]: the last non-zero byte must be 0x80.
pub fn unpad(p: &[u8]) -> Result<&[u8]> {
    match p.iter().rposition(|&b| b != 0) {
        Some(pos) if p[pos] == 0x80 => Ok(&p[..pos]),
        _ => err(E_DC_PAD),
    }
}

/// Constant-time equality (used for key commitments).
pub fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    use subtle::ConstantTimeEq;
    a.len() == b.len() && bool::from(a.ct_eq(b))
}
