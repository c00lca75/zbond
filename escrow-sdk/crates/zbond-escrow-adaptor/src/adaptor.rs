//! Одиночная адапторная подпись Шнорра для RedPallas `SpendAuthSig` с рерандомизацией ключа.
//!
//! ## Уравнения
//! Ключи (§5.4.7 «RandomizePrivate/RandomizePublic», §4.15):
//! ```text
//! ak  = [ask]G                       ; ключ авторизации траты (у FROST — групповой ключ)
//! rsk = ask + α  (mod q)             ; RandomizePrivate(α, ask)
//! rk  = ak + [α]G                    ; RandomizePublic(α, ak), публикуется в Action
//! ```
//! Точка адаптора `T = [t]G` (у нас — точка исхода оракула `T_i`), `T ≠ O`.
//!
//! Предподпись (`pre_sign`):
//! ```text
//! r  = H*_{"ZKF_EP1_AdaNonce"}(rand₈₀ ‖ enc(rk) ‖ enc(T) ‖ M)   ; хеджированный nonce, как в RedDSA.Sign
//! R  = [r]G
//! R' = R + T                         ; R' ≠ O
//! c  = H*(enc(R') ‖ enc(rk) ‖ M)     ; H* RedPallas, personalization "Zcash_RedPallasH"
//! ŝ  = r + c·rsk  (mod q)
//! presig = (enc(R'), ŝ)
//! ```
//! Проверка предподписи (`pre_verify`): `[ŝ]G == (R' − T) + [c]rk`.
//!
//! Достройка (`adapt`): `σ = enc(R') ‖ I2LEOSP_256(ŝ + t)`. Это обычная подпись RedPallas:
//! `[ŝ + t]G = R + [c]rk + T = R' + [c]rk`, а `c` уже посчитан от `enc(R')` — ровно того `R̲`,
//! который стоит в подписи (§5.4.7 `Validate` требует хэшировать `R̲` как закодирован).
//!
//! Извлечение (`extract`): `t = S − ŝ`, если `R̲` подписи совпадает с `enc(R')` предподписи.
//!
//! ## Кодировки
//! `enc(·)` — `repr_P`, 32 байта LE x-координаты со знаком `ỹ` в старшем бите (§5.4.9.7),
//! `S` — `I2LEOSP_256`. Совпадение с `reddsa` проверяется тестами (`verify` через
//! `reddsa::VerificationKey<orchard::SpendAuth>`).

use rand_core::{CryptoRng, RngCore};
use zeroize::Zeroizing;

use crate::curve::{
    Point, Scalar, SecretScalar, challenge, decode_nonidentity, decode_point, decode_scalar,
    encode_point, encode_scalar, hstar_with, mul_g,
};
use crate::{Error, Result};

/// Personalization хэша nonce одиночной предподписи (разделение доменов с `RedDSA.Sign`).
const NONCE_PERSONALIZATION: &[u8; 16] = b"ZKF_EP1_AdaNonce";

/// `RandomizePublic(α, ak) = ak + [α]G` (§5.4.7).
pub fn randomize_public(ak: &Point, alpha: &Scalar) -> Point {
    ak + mul_g(alpha)
}

/// Предподпись: `(enc(R'), ŝ)`, где `R' = R + T`. 64 байта в той же раскладке, что подпись.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct PreSignature {
    /// `enc(R')`, `R' = R + T` — этот же `R̲` окажется в итоговой подписи.
    pub r_enc: [u8; 32],
    /// `ŝ = r + c·rsk` (у FROST: `Σ z_i + c·α`).
    pub s_hat: Scalar,
}

impl PreSignature {
    /// `enc(R') ‖ I2LEOSP_256(ŝ)`.
    pub fn to_bytes(&self) -> [u8; 64] {
        let mut out = [0u8; 64];
        out[..32].copy_from_slice(&self.r_enc);
        out[32..].copy_from_slice(&encode_scalar(&self.s_hat));
        out
    }

    /// Разбор 64 байт с проверкой канонических кодировок.
    pub fn from_bytes(b: &[u8; 64]) -> Result<Self> {
        let (r, s) = split64(b);
        decode_nonidentity(&r)?;
        Ok(Self {
            r_enc: r,
            s_hat: decode_scalar(&s)?,
        })
    }
}

/// Подпись RedPallas `SpendAuthSig`: `R̲ ‖ S̲`, 64 байта (§5.4.7).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Signature(pub [u8; 64]);

impl Signature {
    /// Как тип `reddsa` (для штатной проверки и сериализации в Action).
    pub fn to_reddsa(&self) -> reddsa::Signature<reddsa::orchard::SpendAuth> {
        reddsa::Signature::from(self.0)
    }
}

fn split64(b: &[u8; 64]) -> ([u8; 32], [u8; 32]) {
    let mut r = [0u8; 32];
    let mut s = [0u8; 32];
    r.copy_from_slice(&b[..32]);
    s.copy_from_slice(&b[32..]);
    (r, s)
}

/// Предподпись одиночным ключом `ask` под рерандомизированным ключом `rk = ak + [α]G`.
///
/// `msg` — сообщение подписи (для CET — sighash). `adaptor_point` — `T`, не `O`.
pub fn pre_sign<R: RngCore + CryptoRng>(
    ask: &SecretScalar,
    alpha: &Scalar,
    msg: &[u8],
    adaptor_point: &Point,
    rng: &mut R,
) -> Result<PreSignature> {
    if bool::from(group::Group::is_identity(adaptor_point)) {
        return Err(Error::IdentityPoint);
    }
    let rsk = SecretScalar::new(ask.expose() + alpha);
    let rk_enc = encode_point(&rsk.public());
    let t_enc = encode_point(adaptor_point);
    loop {
        let mut rand = Zeroizing::new([0u8; 80]);
        rng.fill_bytes(rand.as_mut());
        let r = SecretScalar::new(hstar_with(
            NONCE_PERSONALIZATION,
            &[rand.as_ref(), &rk_enc, &t_enc, msg],
        ));
        let r_prime = r.public() + adaptor_point;
        if bool::from(group::Group::is_identity(&r_prime)) {
            continue; // вероятность пренебрежимо мала
        }
        let r_enc = encode_point(&r_prime);
        let c = challenge(&r_enc, &rk_enc, msg);
        let s_hat = r.expose() + c * rsk.expose();
        return Ok(PreSignature { r_enc, s_hat });
    }
}

/// Проверка предподписи: `[ŝ]G == (R' − T) + [c]rk`, `c = H*(enc(R') ‖ enc(rk) ‖ M)`.
///
/// Также требует канонический `enc(R')`, `R' ≠ O`, `T ≠ O`.
pub fn pre_verify(
    rk: &Point,
    msg: &[u8],
    adaptor_point: &Point,
    presig: &PreSignature,
) -> Result<()> {
    if bool::from(group::Group::is_identity(adaptor_point)) {
        return Err(Error::IdentityPoint);
    }
    let r_prime = decode_nonidentity(&presig.r_enc)?;
    let c = challenge(&presig.r_enc, &encode_point(rk), msg);
    let lhs = mul_g(&presig.s_hat);
    let rhs = (r_prime - adaptor_point) + rk * c;
    if lhs == rhs {
        Ok(())
    } else {
        Err(Error::InvalidPreSignature)
    }
}

/// Достройка: `σ = enc(R') ‖ (ŝ + t)`. Не проверяет `t`; см. [`adapt_checked`].
pub fn adapt(presig: &PreSignature, t: &Scalar) -> Signature {
    let s = presig.s_hat + t;
    let mut out = [0u8; 64];
    out[..32].copy_from_slice(&presig.r_enc);
    out[32..].copy_from_slice(&encode_scalar(&s));
    Signature(out)
}

/// Достройка с проверками: `[t]G == T`, затем итоговая подпись проверяется как RedPallas под `rk`.
pub fn adapt_checked(
    rk: &Point,
    msg: &[u8],
    adaptor_point: &Point,
    presig: &PreSignature,
    t: &Scalar,
) -> Result<Signature> {
    if mul_g(t) != *adaptor_point {
        return Err(Error::AdaptorSecretMismatch);
    }
    pre_verify(rk, msg, adaptor_point, presig)?;
    let sig = adapt(presig, t);
    verify(rk, msg, &sig)?;
    Ok(sig)
}

/// Извлечение секрета адаптора из опубликованной подписи: `t = S − ŝ`.
///
/// Требует, чтобы `R̲` подписи совпадал с `enc(R')` предподписи. Вызывающий проверяет `[t]G == T`.
pub fn extract(presig: &PreSignature, sig: &Signature) -> Result<Scalar> {
    let (r, s) = split64(&sig.0);
    if r != presig.r_enc {
        return Err(Error::NonceMismatch);
    }
    Ok(decode_scalar(&s)? - presig.s_hat)
}

/// Собственная проверка RedPallas (§5.4.7 `Validate`, `h_G = 1`): канонические `R̲`, `S < q`,
/// `[S]G == R + [c]vk`. Эквивалентна `reddsa::VerificationKey::verify` (сверяется тестами).
pub fn verify(vk: &Point, msg: &[u8], sig: &Signature) -> Result<()> {
    let (r_enc, s_enc) = split64(&sig.0);
    let r = decode_point(&r_enc).map_err(|_| Error::InvalidSignature)?;
    let s = decode_scalar(&s_enc).map_err(|_| Error::InvalidSignature)?;
    let c = challenge(&r_enc, &encode_point(vk), msg);
    if mul_g(&s) == r + vk * c {
        Ok(())
    } else {
        Err(Error::InvalidSignature)
    }
}

/// Штатная проверка `reddsa::VerificationKey<orchard::SpendAuth>::verify` (то, что делает нода).
pub fn verify_with_reddsa(rk: &Point, msg: &[u8], sig: &Signature) -> Result<()> {
    let vk = reddsa::VerificationKey::<reddsa::orchard::SpendAuth>::try_from(encode_point(rk))
        .map_err(|_| Error::InvalidPoint)?;
    vk.verify(msg, &sig.to_reddsa())
        .map_err(|_| Error::InvalidSignature)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::curve::SecretScalar;
    use reddsa::orchard::SpendAuth;

    fn setup() -> (SecretScalar, Scalar, Point, SecretScalar, Point) {
        let mut rng = rand::thread_rng();
        let ask = SecretScalar::random(&mut rng);
        let alpha = SecretScalar::random(&mut rng).expose();
        let rk = randomize_public(&ask.public(), &alpha);
        let t = SecretScalar::random(&mut rng);
        let tp = t.public();
        (ask, alpha, rk, t, tp)
    }

    #[test]
    fn rk_matches_reddsa_randomize() {
        let (ask, alpha, rk, _, _) = setup();
        let sk = reddsa::SigningKey::<SpendAuth>::try_from(encode_scalar(&ask.expose())).unwrap();
        let vk = reddsa::VerificationKey::from(&sk).randomize(&alpha);
        let vk_bytes: [u8; 32] = vk.into();
        assert_eq!(vk_bytes, encode_point(&rk));
    }

    #[test]
    fn presign_adapt_verify_with_reddsa() {
        let mut rng = rand::thread_rng();
        let (ask, alpha, rk, t, tp) = setup();
        let msg = [7u8; 32];
        let pre = pre_sign(&ask, &alpha, &msg, &tp, &mut rng).unwrap();
        pre_verify(&rk, &msg, &tp, &pre).unwrap();
        // Предподпись сама по себе не является подписью.
        let not_sig = Signature(pre.to_bytes());
        assert!(verify_with_reddsa(&rk, &msg, &not_sig).is_err());
        let sig = adapt_checked(&rk, &msg, &tp, &pre, &t.expose()).unwrap();
        verify_with_reddsa(&rk, &msg, &sig).unwrap();
        verify(&rk, &msg, &sig).unwrap();
        // Без рандомизации под ak подпись не проходит.
        assert!(verify_with_reddsa(&ask.public(), &msg, &sig).is_err());
        // Извлечение.
        assert_eq!(extract(&pre, &sig).unwrap(), t.expose());
    }

    #[test]
    fn presig_roundtrip_bytes() {
        let mut rng = rand::thread_rng();
        let (ask, alpha, _, _, tp) = setup();
        let pre = pre_sign(&ask, &alpha, b"m", &tp, &mut rng).unwrap();
        assert_eq!(PreSignature::from_bytes(&pre.to_bytes()).unwrap(), pre);
    }

    #[test]
    fn reddsa_signature_passes_our_verify() {
        let mut rng = rand::thread_rng();
        let (ask, alpha, rk, _, _) = setup();
        let sk = reddsa::SigningKey::<SpendAuth>::try_from(encode_scalar(&ask.expose()))
            .unwrap()
            .randomize(&alpha);
        let sig: [u8; 64] = sk.sign(&mut rng, b"hello").into();
        verify(&rk, b"hello", &Signature(sig)).unwrap();
    }
}
