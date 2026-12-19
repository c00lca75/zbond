//! `frost2-adaptor.json`: FROST 2 из 2 с адаптором (`zbond-escrow-adaptor::frost2`), фиксированные доли ключа.

use std::collections::BTreeMap;

use ff::Field;
use reddsa::frost::redpallas as rp;
use serde_json::{Value, json};
use zbond_escrow_adaptor::adaptor::{adapt_checked, extract, verify, verify_with_reddsa};
use zbond_escrow_adaptor::curve::{
    Point, Scalar, SecretScalar, challenge, encode_point, encode_scalar, hstar_with, mul_g,
};
use zbond_escrow_adaptor::frost2::{
    AdaptorSigningPackage, ExpectedPayout, Identifier, KeyShare, aggregate, commit, sign_cet,
    verify_share,
};
use zbond_escrow_grid::{DealParams, Outcome, OutcomeIdx, Side, Zat, payout};

use crate::{header, hex, pt, rng_for, sc, wide_scalar};

/// Personalization binding factor (копия приватной константы `frost2.rs`; совпадение проверяется через `R`).
pub const RHO_PERSONALIZATION: &[u8; 16] = b"ZKF_EP1_AdaptRho";
/// Personalization рандомизатора `α` (копия; совпадение проверяется через `pkg.alpha()`).
pub const ALPHA_PERSONALIZATION: &[u8; 16] = b"ZKF_EP1_AlphaRnd";

/// Число сессий в файле.
pub const SESSIONS: usize = 5;

/// Фиксированные параметры сделки для эталонных выплат политики подписанта (А-1.3).
/// Не тянет ГСЧ: значения байт-в-байт не меняют записи сессий.
pub fn policy_params() -> DealParams {
    DealParams {
        v: Zat(100_000_000),
        c: Zat(2_000_000),
        category: 0,
        phi0_bp: 200,
        f_min: Zat(100_000),
        max_level: 0,
        gamma_bp: 50,
        payout_fee: Zat(20_000),
        default_to: Side::Buyer,
        dust_threshold: Zat(0),
    }
}

/// Эталон выплат исхода `idx` (`OutcomeIdx`, `max_level = 0`) для `sign_cet`.
///
/// Векторы FROST проверяют криптографию сессии, точка `T` — произвольная (не из оракула),
/// поэтому эталон используется как фиксированный «заявлено == эталон».
pub fn policy_payout(idx: u32) -> ExpectedPayout {
    let p = policy_params();
    let o = Outcome::from_idx(OutcomeIdx(idx), p.max_level).expect("idx");
    let pay = payout(&p, o).expect("payout");
    ExpectedPayout {
        buyer: pay.buyer.0,
        seller: pay.seller.0,
        treasury: pay.treasury.0,
        court_pool: pay.court_pool.0,
        fee: pay.fee.0,
    }
}

/// Идентификатор FROST `n` (32 байта LE).
pub fn ident(n: u16) -> Identifier {
    Identifier::try_from(n).expect("nonzero id")
}

fn id_bytes(id: &Identifier) -> [u8; 32] {
    id.serialize().try_into().expect("32")
}

/// Коэффициенты Лагранжа в нуле для {1, 2}: `λ₁ = 2`, `λ₂ = −1`.
pub fn lambdas() -> (Scalar, Scalar) {
    (Scalar::from(2u64), -Scalar::ONE)
}

/// Две доли `KeyShare` из скаляров `s₁ = f(1)`, `s₂ = f(2)` без DKG: пакеты `reddsa`/`frost-core`
/// собираются публичными конструкторами и проходят штатный [`KeyShare::from_frost`].
pub fn key_shares_from_parts(s1: &Scalar, s2: &Scalar) -> (KeyShare, KeyShare) {
    let (l1, l2) = lambdas();
    let y1 = mul_g(s1);
    let y2 = mul_g(s2);
    let ak = y1 * l1 + y2 * l2;
    let vk = rp::VerifyingKey::deserialize(&encode_point(&ak)).expect("vk");
    let vs = |p: &Point| rp::keys::VerifyingShare::deserialize(&encode_point(p)).expect("vs");
    let ss = |s: &Scalar| rp::keys::SigningShare::deserialize(&encode_scalar(s)).expect("ss");
    let shares = BTreeMap::from([(ident(1), vs(&y1)), (ident(2), vs(&y2))]);
    let pkp = rp::keys::PublicKeyPackage::new(shares, vk, Some(2));
    let kp1 = rp::keys::KeyPackage::new(ident(1), ss(s1), vs(&y1), vk, 2);
    let kp2 = rp::keys::KeyPackage::new(ident(2), ss(s2), vs(&y2), vk, 2);
    (
        KeyShare::from_frost(&kp1, &pkp).expect("share 1"),
        KeyShare::from_frost(&kp2, &pkp).expect("share 2"),
    )
}

fn party(id: u16, randomness: &[u8], z: &Scalar, rho: &Scalar) -> Value {
    assert_eq!(randomness.len(), 160);
    let d = wide_scalar(&randomness[..64]);
    let e = wide_scalar(&randomness[64..128]);
    json!({
        "identifier": hex(&id_bytes(&ident(id))),
        "randomness": hex(randomness),
        "d": sc(&d),
        "e": sc(&e),
        "D": pt(&mul_g(&d)),
        "E": pt(&mul_g(&e)),
        "randomizer_seed": hex(&randomness[128..]),
        "rho": sc(rho),
        "z": sc(z),
    })
}

/// Сгенерировать `frost2-adaptor.json`.
pub fn generate() -> Value {
    let mut rng = rng_for("frost2-adaptor");
    let mut h = header(
        "frost2-adaptor.json",
        "frost2-adaptor",
        "2-of-2 FROST over RedPallas with adaptor (zbond-escrow-adaptor::frost2). Round 1: d, e ← LEOS2IP_512(64 rng bytes) mod q each, \
         seed ← 32 rng bytes (randomness = d_wide ‖ e_wide ‖ seed, 160 bytes). \
         α = H*_{\"ZKF_EP1_AlphaRnd\"}(enc(ak) ‖ for id ascending: id ‖ seed ‖ enc(D) ‖ enc(E)); rk = ak + [α]G; \
         L = for id ascending: id ‖ enc(D) ‖ enc(E); ρ_j = H*_{\"ZKF_EP1_AdaptRho\"}(enc(rk) ‖ enc(T) ‖ msg ‖ L ‖ id_j); \
         R = Σ(D_j + [ρ_j]E_j); R' = R + T; c = H*(enc(R') ‖ enc(rk) ‖ msg); z_j = d_j + e_j·ρ_j + λ_j·s_j·c; \
         share check [z_j]G = D_j + [ρ_j]E_j + [c·λ_j]Y_j; ŝ = z_1 + z_2 + c·α; presig = enc(R') ‖ ŝ; sig = enc(R') ‖ (ŝ + t).",
    );

    // Фиксированные доли: s₁, s₂ из ГСЧ; ak должен иметь ỹ = 0 (иначе обе доли меняют знак).
    let mut s1 = SecretScalar::random(&mut rng).expose();
    let mut s2 = SecretScalar::random(&mut rng).expose();
    rng.take();
    let (l1, l2) = lambdas();
    let mut ak = mul_g(&s1) * l1 + mul_g(&s2) * l2;
    let negated = encode_point(&ak)[31] & 0x80 != 0;
    if negated {
        s1 = -s1;
        s2 = -s2;
        ak = -ak;
    }
    let (a, b) = key_shares_from_parts(&s1, &s2);
    assert_eq!(a.ak(), ak);
    let a0 = s1 * l1 + s2 * l2;
    let a1 = s2 - s1;
    h.insert(
        "key".into(),
        json!({
            "note": "DKG is skipped: the shares are substituted directly. s_1 = f(1), s_2 = f(2) for f(x) = a0 + a1·x \
                     (any pair (s_1, s_2) defines such a degree-1 polynomial). KeyPackage/PublicKeyPackage of reddsa \
                     (frost-core 3.0) are built with their public constructors and accepted by KeyShare::from_frost, \
                     which checks Y_i = [s_i]G, ak = λ_1·Y_1 + λ_2·Y_2 and ỹ(ak) = 0. a0 (= ask of the group) is shown \
                     ONLY because these are test vectors.",
            "negated_for_even_y": negated,
            "identifiers": [hex(&id_bytes(&ident(1))), hex(&id_bytes(&ident(2)))],
            "s1": sc(&s1),
            "s2": sc(&s2),
            "Y1": pt(&mul_g(&s1)),
            "Y2": pt(&mul_g(&s2)),
            "lambda1": sc(&l1),
            "lambda2": sc(&l2),
            "a0": sc(&a0),
            "a1": sc(&a1),
            "ak": pt(&ak),
        }),
    );

    let mut sessions = Vec::new();
    for j in 0..SESSIONS {
        let msg: [u8; 32] = rng.bytes32();
        let t = SecretScalar::random(&mut rng);
        rng.take();
        let tp = t.public();
        let (na, ma) = commit(&a, &mut rng);
        let rand_a = rng.take();
        let (nb, mb) = commit(&b, &mut rng);
        let rand_b = rng.take();
        let r1 = [ma, mb];
        let pkg_a = AdaptorSigningPackage::new(&a, &r1, msg, tp).expect("pkg a");
        let pkg_b = AdaptorSigningPackage::new(&b, &[mb, ma], msg, tp).expect("pkg b");
        assert_eq!(pkg_a.alpha(), pkg_b.alpha());
        // Политика подписанта (А-1.3): заявленные выплаты = эталону сетки.
        let exp = policy_payout(0);
        let alpha = pkg_a.alpha();
        let rk = pkg_a.rk();
        // Независимый пересчёт α, ρ, R, c (формулы модуля frost2).
        let mut abuf = encode_point(&ak).to_vec();
        let mut list = Vec::new();
        for m in &r1 {
            abuf.extend_from_slice(&id_bytes(&m.identifier));
            abuf.extend_from_slice(&m.randomizer_seed);
            abuf.extend_from_slice(&encode_point(&m.commitments.hiding));
            abuf.extend_from_slice(&encode_point(&m.commitments.binding));
            list.extend_from_slice(&id_bytes(&m.identifier));
            list.extend_from_slice(&encode_point(&m.commitments.hiding));
            list.extend_from_slice(&encode_point(&m.commitments.binding));
        }
        assert_eq!(hstar_with(ALPHA_PERSONALIZATION, &[&abuf]), alpha);
        let rk_enc = encode_point(&rk);
        let t_enc = encode_point(&tp);
        let rho: Vec<Scalar> = r1
            .iter()
            .map(|m| {
                hstar_with(
                    RHO_PERSONALIZATION,
                    &[&rk_enc, &t_enc, &msg, &list, &id_bytes(&m.identifier)],
                )
            })
            .collect();
        let big_r = r1
            .iter()
            .zip(&rho)
            .fold(<Point as group::Group>::identity(), |acc, (m, r)| {
                acc + m.commitments.hiding + m.commitments.binding * r
            });
        assert_eq!(big_r, pkg_a.group_commitment());
        let r_prime = big_r + tp;
        let c = challenge(&encode_point(&r_prime), &rk_enc, &msg);
        let za = sign_cet(&a, na, &pkg_a, tp, exp, exp).expect("sign a");
        let zb = sign_cet(&b, nb, &pkg_b, tp, exp, exp).expect("sign b");
        verify_share(&a, &pkg_a, &zb).expect("share b");
        verify_share(&b, &pkg_b, &za).expect("share a");
        let pre = aggregate(&a, &pkg_a, &[za, zb]).expect("aggregate");
        assert_eq!(pre, aggregate(&b, &pkg_b, &[zb, za]).expect("aggregate b"));
        assert_eq!(pre.r_enc, encode_point(&r_prime));
        let sig = adapt_checked(&rk, &msg, &tp, &pre, &t.expose()).expect("adapt");
        verify(&rk, &msg, &sig).expect("verify");
        verify_with_reddsa(&rk, &msg, &sig).expect("reddsa");
        let ex = extract(&pre, &sig).expect("extract");
        assert_eq!(ex, t.expose());
        sessions.push(json!({
            "id": j,
            "msg": hex(&msg),
            "t": sc(&t.expose()),
            "T": pt(&tp),
            "party1": party(1, &rand_a, &za.z, &rho[0]),
            "party2": party(2, &rand_b, &zb.z, &rho[1]),
            "alpha": sc(&alpha),
            "rk": pt(&rk),
            "binding_list": hex(&list),
            "R": pt(&big_r),
            "R_prime": pt(&r_prime),
            "c": sc(&c),
            "s_hat": sc(&pre.s_hat),
            "presig": hex(&pre.to_bytes()),
            "sig": hex(&sig.0),
            "extract": sc(&ex),
            "checks": {
                "share_verify": "ok",
                "pre_verify": "ok",
                "verify": "ok",
                "reddsa_verify": "ok",
            },
        }));
    }
    h.insert("sessions".into(), json!(sessions));
    Value::Object(h)
}
