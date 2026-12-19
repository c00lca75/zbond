//! Pallas group (spec §1.3): point encoding/decoding and scalar decoding.

use crate::codes::E_BALLOT_FORM;
use ff::{Field, PrimeField};
use group::{Curve, Group, GroupEncoding};
use pasta_curves::arithmetic::CurveAffine;
pub use pasta_curves::pallas::{Affine, Base, Point, Scalar};

/// Generator `G = (p − 1, 2)`.
pub fn gen() -> Point {
    Point::generator()
}

/// 32 zero bytes: encoding of the identity `O`.
pub const IDENTITY_ENC: [u8; 32] = [0u8; 32];

/// Point encoding (as `pasta_curves` `to_bytes`): identity → 32 zero bytes; else x LE, top bit of
/// byte 31 = y mod 2.
pub fn encode_point(p: &Point) -> [u8; 32] {
    p.to_bytes()
}

/// `decode_point`, implemented step by step as in §1.3. Failure → `E_BALLOT_FORM`.
pub fn decode_point(bytes: &[u8; 32]) -> Result<Point, u16> {
    let mut b = *bytes;
    // 1. sign bit, x < p
    let s = b[31] >> 7;
    b[31] &= 0x7F;
    let x: Option<Base> = Base::from_repr(b).into();
    let x = x.ok_or(E_BALLOT_FORM)?;
    // 2. x = 0, s = 0 → identity
    if x.is_zero_vartime() && s == 0 {
        return Ok(Point::identity());
    }
    // 3. y² = x³ + 5
    let rhs = x.square() * x + Base::from(5u64);
    let y: Option<Base> = rhs.sqrt().into();
    let mut y = y.ok_or(E_BALLOT_FORM)?;
    let parity = y.to_repr()[0] & 1;
    if parity != s {
        y = -y;
    }
    // 4. y = 0 and s = 1 → reject (no such points on Pallas; for completeness)
    if y.is_zero_vartime() && s == 1 {
        return Err(E_BALLOT_FORM);
    }
    let a: Option<Affine> = Affine::from_xy(x, y).into();
    Ok(Point::from(a.ok_or(E_BALLOT_FORM)?))
}

/// Scalar: 32 bytes LE, value < q (zero allowed). Failure → `E_BALLOT_FORM`.
pub fn decode_scalar(bytes: &[u8; 32]) -> Result<Scalar, u16> {
    let s: Option<Scalar> = Scalar::from_repr(*bytes).into();
    s.ok_or(E_BALLOT_FORM)
}

pub fn encode_scalar(s: &Scalar) -> [u8; 32] {
    s.to_repr()
}

pub fn scalar_from_u64(v: u64) -> Scalar {
    Scalar::from(v)
}

/// Affine x-coordinate helper (tests).
pub fn is_identity(p: &Point) -> bool {
    bool::from(p.is_identity())
}

#[allow(dead_code)]
pub(crate) fn to_affine(p: &Point) -> Affine {
    p.to_affine()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn le(hex_be: &str) -> [u8; 32] {
        let mut v = hex::decode(hex_be).unwrap();
        v.reverse();
        let mut out = [0u8; 32];
        out.copy_from_slice(&v);
        out
    }
    const P: &str = "40000000000000000000000000000000224698fc094cf91b992d30ed00000001";
    const Q: &str = "40000000000000000000000000000000224698fc0994a8dd8c46eb2100000001";

    #[test]
    fn generator_is_p_minus_1_2() {
        let enc = encode_point(&gen());
        let mut x = le(P);
        x[0] -= 1; // p - 1
        assert_eq!(enc, x); // y = 2 is even: top bit 0
        assert_eq!(decode_point(&enc).unwrap(), gen());
    }

    #[test]
    fn identity() {
        assert_eq!(encode_point(&Point::identity()), IDENTITY_ENC);
        assert!(is_identity(&decode_point(&IDENTITY_ENC).unwrap()));
    }

    #[test]
    fn x_ge_p_rejected() {
        let x = le(P);
        assert_eq!(decode_point(&x), Err(E_BALLOT_FORM));
        let mut x1 = x;
        x1[31] |= 0x80;
        assert_eq!(decode_point(&x1), Err(E_BALLOT_FORM));
        // p - 1 + p is out of range too (all ones in low 255 bits)
        let mut m = [0xFFu8; 32];
        m[31] = 0x7F;
        assert_eq!(decode_point(&m), Err(E_BALLOT_FORM));
    }

    #[test]
    fn non_residue_rejected() {
        let mut found = 0;
        for i in 1u8..60 {
            let mut b = [0u8; 32];
            b[0] = i;
            let x = Base::from(i as u64);
            let rhs = x.square() * x + Base::from(5u64);
            let is_sq: bool = rhs.sqrt().is_some().into();
            let r = decode_point(&b);
            assert_eq!(r.is_ok(), is_sq);
            if !is_sq {
                found += 1;
            }
        }
        assert!(found > 0);
    }

    #[test]
    fn x_zero_sign_one() {
        // x = 0, s = 1: decodes iff 5 is a square; agrees with pasta.
        let mut b = [0u8; 32];
        b[31] = 0x80;
        let ours = decode_point(&b).ok();
        let theirs: Option<Point> = Point::from_bytes(&b).into();
        assert_eq!(ours, theirs);
    }

    #[test]
    fn matches_pasta_on_random() {
        use rand::RngCore;
        let mut rng = rand::thread_rng();
        for _ in 0..2000 {
            let mut b = [0u8; 32];
            rng.fill_bytes(&mut b);
            b[31] &= 0xBF; // keep most x < p
            let ours = decode_point(&b).ok();
            let theirs: Option<Point> = Point::from_bytes(&b).into();
            assert_eq!(ours, theirs);
            if let Some(p) = ours {
                assert_eq!(encode_point(&p), b);
            }
        }
    }

    #[test]
    fn scalars() {
        assert!(decode_scalar(&[0u8; 32]).is_ok());
        assert_eq!(decode_scalar(&le(Q)), Err(E_BALLOT_FORM));
        let mut qm1 = le(Q);
        qm1[0] -= 1;
        assert_eq!(decode_scalar(&qm1).unwrap(), -Scalar::ONE);
        assert_eq!(decode_scalar(&[0xFF; 32]), Err(E_BALLOT_FORM));
    }
}
