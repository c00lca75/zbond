//! Hashes (spec §1.2): `H` = BLAKE2b-256, `H_q` = BLAKE2b-512 reduced mod q; personalization = domain
//! string in ASCII, zero-padded to 16 bytes.

use crate::group::Scalar;
use ff::FromUniformBytes;

fn personal(dom: &str) -> [u8; 16] {
    let d = dom.as_bytes();
    assert!(d.len() <= 16, "domain longer than 16 bytes is forbidden");
    let mut p = [0u8; 16];
    p[..d.len()].copy_from_slice(d);
    p
}

/// `H(dom, x)` over a list of input pieces (concatenated).
pub fn h_parts(dom: &str, parts: &[&[u8]]) -> [u8; 32] {
    let mut st = blake2b_simd::Params::new()
        .hash_length(32)
        .personal(&personal(dom))
        .to_state();
    for p in parts {
        st.update(p);
    }
    let mut out = [0u8; 32];
    out.copy_from_slice(st.finalize().as_bytes());
    out
}

/// `H(dom, x)`.
pub fn h(dom: &str, x: &[u8]) -> [u8; 32] {
    h_parts(dom, &[x])
}

/// Raw 64-byte BLAKE2b-512 output used by `H_q`.
pub fn h512_parts(dom: &str, parts: &[&[u8]]) -> [u8; 64] {
    let mut st = blake2b_simd::Params::new()
        .hash_length(64)
        .personal(&personal(dom))
        .to_state();
    for p in parts {
        st.update(p);
    }
    let mut out = [0u8; 64];
    out.copy_from_slice(st.finalize().as_bytes());
    out
}

/// `H_q(dom, x)`: 64 bytes read as a little-endian integer, reduced mod q.
pub fn hq_parts(dom: &str, parts: &[&[u8]]) -> Scalar {
    Scalar::from_uniform_bytes(&h512_parts(dom, parts))
}

pub fn hq(dom: &str, x: &[u8]) -> Scalar {
    hq_parts(dom, &[x])
}

#[cfg(test)]
mod tests {
    use super::*;
    use ff::{Field, PrimeField};

    #[test]
    fn personalization_matters() {
        assert_ne!(h("ZKF_A", b"x"), h("ZKF_B", b"x"));
        assert_eq!(h_parts("ZKF_A", &[b"ab", b"c"]), h("ZKF_A", b"abc"));
    }

    #[test]
    fn hq_is_le_mod_q() {
        // Independent reduction: Horner from the most significant byte.
        for input in [&b""[..], b"abc", &[0xFFu8; 100]] {
            let raw = h512_parts("ZKF_TestRand_v1", &[input]);
            let mut acc = Scalar::ZERO;
            let b256 = Scalar::from(256u64);
            for &b in raw.iter().rev() {
                acc = acc * b256 + Scalar::from(b as u64);
            }
            assert_eq!(acc, hq("ZKF_TestRand_v1", input));
            let _ = acc.to_repr();
        }
    }

    #[test]
    #[should_panic]
    fn long_domain_forbidden() {
        h("ZKF_0123456789abc", b"");
    }
}
