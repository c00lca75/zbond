//! Группа Pallas для `SpendAuthSig^Orchard`: генератор, кодировки, `H*`, секретные скаляры.
//!
//! Всё здесь — побайтно то же, что в RedPallas (спецификация Zcash v2026.9.1 §5.4.7, §5.4.7.1,
//! §5.4.1.2) и в `reddsa::orchard::SpendAuth`. Совпадение проверяется тестами этого модуля.

use ff::{FromUniformBytes, PrimeField};
use group::GroupEncoding;
use pasta_curves::pallas;
use zeroize::{Zeroize, ZeroizeOnDrop};

use crate::{Error, Result};

/// Скаляр группы Pallas (`F_q`, `q = r_P`).
pub type Scalar = pallas::Scalar;
/// Точка группы Pallas.
pub type Point = pallas::Point;

/// `repr_P(G)` для `G = GroupHash^P("z.cash:Orchard", "G")` — генератор `SpendAuthSig^Orchard`
/// (§5.4.7.1). Те же байты, что `ORCHARD_SPENDAUTHSIG_BASEPOINT_BYTES` в `reddsa`; тест
/// [`tests::generator_matches_group_hash`] пересчитывает их через hash-to-curve.
pub const SPEND_AUTH_G_BYTES: [u8; 32] = [
    99, 201, 117, 184, 132, 114, 26, 141, 12, 161, 112, 123, 227, 12, 127, 12, 95, 68, 95, 62, 124,
    24, 141, 59, 6, 214, 241, 40, 179, 35, 85, 183,
];

/// Personalization BLAKE2b-512 для `H*` RedPallas (§5.4.7, p.101).
pub const REDPALLAS_H_PERSONALIZATION: &[u8; 16] = b"Zcash_RedPallasH";

/// Генератор `G` для `SpendAuthSig^Orchard` (он же у Ironwood: те же ActionDescription и RedPallas).
pub fn generator() -> Point {
    // Константа заведомо корректна (проверяется тестом), поэтому `expect` не может сработать.
    Option::from(Point::from_bytes(&SPEND_AUTH_G_BYTES)).expect("valid SpendAuth basepoint")
}

/// `[s]G`.
pub fn mul_g(s: &Scalar) -> Point {
    generator() * s
}

/// `H*_p(parts) = LEOS2IP_512(BLAKE2b-512(p, parts₀ ‖ parts₁ ‖ …)) mod q`.
///
/// При `p = "Zcash_RedPallasH"` это ровно `H*` RedPallas.
pub fn hstar_with(personalization: &[u8; 16], parts: &[&[u8]]) -> Scalar {
    let mut st = blake2b_simd::Params::new()
        .hash_length(64)
        .personal(personalization)
        .to_state();
    for p in parts {
        st.update(p);
    }
    let out = st.finalize();
    Scalar::from_uniform_bytes(out.as_array())
}

/// `H*` RedPallas: personalization `"Zcash_RedPallasH"`.
pub fn hstar(parts: &[&[u8]]) -> Scalar {
    hstar_with(REDPALLAS_H_PERSONALIZATION, parts)
}

/// Челлендж RedPallas: `c = H*(enc(R) ‖ enc(vk) ‖ M)` (§5.4.7 `Sign`/`Validate`).
///
/// `r_enc` берётся **ровно как закодирован** в подписи.
pub fn challenge(r_enc: &[u8; 32], vk_enc: &[u8; 32], msg: &[u8]) -> Scalar {
    hstar(&[r_enc, vk_enc, msg])
}

/// `repr_P(P)`: 32 байта, каноническая кодировка.
pub fn encode_point(p: &Point) -> [u8; 32] {
    p.to_bytes()
}

/// `abst_P` с требованием канонической кодировки (ZIP-216): `repr_P(abst_P(b)) = b`.
pub fn decode_point(b: &[u8; 32]) -> Result<Point> {
    let p: Point = Option::from(Point::from_bytes(b)).ok_or(Error::InvalidPoint)?;
    if p.to_bytes() != *b {
        return Err(Error::InvalidPoint);
    }
    Ok(p)
}

/// Как [`decode_point`], но запрещает нейтральный элемент.
pub fn decode_nonidentity(b: &[u8; 32]) -> Result<Point> {
    let p = decode_point(b)?;
    if bool::from(group::Group::is_identity(&p)) {
        return Err(Error::IdentityPoint);
    }
    Ok(p)
}

/// `I2LEOSP_256(s)`.
pub fn encode_scalar(s: &Scalar) -> [u8; 32] {
    s.to_repr()
}

/// `LEOS2IP_256(b)` с требованием `s < q`.
pub fn decode_scalar(b: &[u8; 32]) -> Result<Scalar> {
    Option::from(Scalar::from_repr(*b)).ok_or(Error::InvalidScalar)
}

/// Секретный скаляр, хранимый как байты и затираемый при удалении.
///
/// `pasta_curves 0.5` не реализует `Zeroize` для `pallas::Scalar`, поэтому секрет хранится в
/// `[u8; 32]` и разворачивается в `Scalar` только на время вычисления. Временные копии `Scalar`
/// на стеке **не** затираются (см. `SECURITY.md`).
#[derive(Clone, Zeroize, ZeroizeOnDrop)]
pub struct SecretScalar([u8; 32]);

impl SecretScalar {
    /// Обернуть скаляр.
    pub fn new(s: Scalar) -> Self {
        Self(s.to_repr())
    }

    /// Случайный ненулевой скаляр.
    pub fn random<R: rand_core::RngCore + rand_core::CryptoRng>(rng: &mut R) -> Self {
        loop {
            let mut wide = zeroize::Zeroizing::new([0u8; 64]);
            rng.fill_bytes(wide.as_mut());
            let s = Scalar::from_uniform_bytes(&wide);
            if !bool::from(ff::Field::is_zero(&s)) {
                return Self::new(s);
            }
        }
    }

    /// Из канонической кодировки.
    pub fn from_bytes(b: &[u8; 32]) -> Result<Self> {
        Ok(Self::new(decode_scalar(b)?))
    }

    /// Значение скаляра (временная копия).
    pub fn expose(&self) -> Scalar {
        // Байты получены из `to_repr`, поэтому канонические.
        Option::from(Scalar::from_repr(self.0)).expect("canonical by construction")
    }

    /// Публичная точка `[s]G`.
    pub fn public(&self) -> Point {
        mul_g(&self.expose())
    }
}

impl core::fmt::Debug for SecretScalar {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("SecretScalar(<redacted>)")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pasta_curves::arithmetic::CurveExt;
    use reddsa::orchard::SpendAuth;

    #[test]
    fn generator_matches_group_hash() {
        let g = pallas::Point::hash_to_curve("z.cash:Orchard")(b"G");
        assert_eq!(g.to_bytes(), SPEND_AUTH_G_BYTES);
    }

    #[test]
    fn hstar_and_keys_match_reddsa() {
        let mut rng = rand::thread_rng();
        let sk = reddsa::SigningKey::<SpendAuth>::new(&mut rng);
        let vk = reddsa::VerificationKey::from(&sk);
        let sk_bytes: [u8; 32] = sk.into();
        let vk_bytes: [u8; 32] = vk.into();
        // Публичный ключ: тот же генератор и кодировка.
        let s = decode_scalar(&sk_bytes).unwrap();
        assert_eq!(encode_point(&mul_g(&s)), vk_bytes);
        // Подпись reddsa проверяется нашим уравнением с нашим H* → H* совпадает.
        let msg = b"zbond hstar check";
        let sig: [u8; 64] = sk.sign(&mut rng, msg).into();
        let r_enc: [u8; 32] = sig[..32].try_into().unwrap();
        let s_enc: [u8; 32] = sig[32..].try_into().unwrap();
        let r = decode_point(&r_enc).unwrap();
        let ss = decode_scalar(&s_enc).unwrap();
        let c = challenge(&r_enc, &vk_bytes, msg);
        assert_eq!(mul_g(&ss), r + mul_g(&s) * c);
    }

    #[test]
    fn noncanonical_point_rejected() {
        // x = p (не канонично): байты модуля p Pallas.
        let p_bytes: [u8; 32] = [
            0x01, 0x00, 0x00, 0x00, 0xed, 0x30, 0x2d, 0x99, 0x1b, 0xf9, 0x4c, 0x09, 0xfc, 0x98,
            0x46, 0x22, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x40,
        ];
        assert!(decode_point(&p_bytes).is_err());
        // Скаляр q не каноничен.
        let mut q_bytes = (-Scalar::one()).to_repr();
        q_bytes[0] = q_bytes[0].wrapping_add(1);
        assert_eq!(decode_scalar(&q_bytes), Err(Error::InvalidScalar));
    }
}
