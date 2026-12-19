//! Сквозные тесты P-1: DKG 2 из 2 → объявление оракула → предподписи всех CET →
//! аттестация → достройка → штатная проверка `reddsa`.

use group::Group;
use rand::thread_rng;
use zbond_escrow_adaptor::adaptor::{
    self, PreSignature, Signature, adapt, adapt_checked, extract, pre_verify, verify_with_reddsa,
};
use zbond_escrow_adaptor::curve::{Point, Scalar, SecretScalar, encode_point, mul_g};
use zbond_escrow_adaptor::frost2::{
    self, AdaptorSigningPackage, ExpectedPayout, KeyShare, Round1Message, SignatureShare,
    aggregate, commit, sign_cet,
};
use zbond_escrow_adaptor::oracle::{
    Announcement, CompositeAnnouncement, DealOracleSecret, DealRef, EquivocationProof, LocalOracle,
    Oracle,
};
use zbond_escrow_adaptor::{Error, Sighash};
use zbond_escrow_grid::{DealParams, Outcome, OutcomeIdx, Side, Zat, payout};

/// Сетка EP-1 при `max_level = 0`.
const N_OUTCOMES: u32 = 57;

/// Параметры сделки для эталонных выплат в тестах (V = 1 ZEC, категория 0, без пыли).
fn deal_params() -> DealParams {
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

/// Эталонные выплаты CET `idx` — то, что в рабочей версии SDK считает
/// `zbond_escrow_grid::payout(params, i)` на стороне до вызова `sign_cet`.
fn expected_for(idx: u32) -> ExpectedPayout {
    let params = deal_params();
    let o = Outcome::from_idx(OutcomeIdx(idx), params.max_level).unwrap();
    let p = payout(&params, o).unwrap();
    ExpectedPayout {
        buyer: p.buyer.0,
        seller: p.seller.0,
        treasury: p.treasury.0,
        court_pool: p.court_pool.0,
        fee: p.fee.0,
    }
}

/// Заглушка sighash CET `i` (в рабочей версии — ZIP-244/229 sighash tx v6).
fn stub_sighash(i: u32) -> Sighash {
    let h = blake2b_simd::Params::new()
        .hash_length(32)
        .personal(b"ZKF_TEST_Sighash")
        .hash(&i.to_le_bytes());
    h.as_bytes().try_into().unwrap()
}

fn deal() -> DealRef {
    DealRef {
        deal_id: [0x42; 32],
        version: 1,
        grid_v: 1,
    }
}

/// Одна CET: результат совместной предподписи.
struct Cet {
    msg: Sighash,
    t_point: Point,
    rk: Point,
    alpha: Scalar,
    pre: PreSignature,
}

/// Полная сессия FROST 2 из 2 с адаптором (обе стороны локально).
fn frost_presign(a: &KeyShare, b: &KeyShare, msg: Sighash, t_point: Point, idx: u32) -> Cet {
    let mut rng = thread_rng();
    let (na, ma) = commit(a, &mut rng);
    let (nb, mb) = commit(b, &mut rng);
    let r1 = [ma, mb];
    let pkg_a = AdaptorSigningPackage::new(a, &r1, msg, t_point).unwrap();
    let pkg_b = AdaptorSigningPackage::new(b, &[mb, ma], msg, t_point).unwrap();
    // Обе стороны независимо получают одинаковые α и rk.
    assert_eq!(pkg_a.alpha(), pkg_b.alpha());
    assert_eq!(pkg_a.rk(), pkg_b.rk());
    // Политика подписанта (А-1.3): точка — локально пересчитанная, выплаты — из сетки.
    let expected = expected_for(idx);
    let za = sign_cet(a, na, &pkg_a, t_point, expected, expected).unwrap();
    let zb = sign_cet(b, nb, &pkg_b, t_point, expected, expected).unwrap();
    // Агрегировать может любая сторона; результаты совпадают.
    let pre_a = aggregate(a, &pkg_a, &[za, zb]).unwrap();
    let pre_b = aggregate(b, &pkg_b, &[zb, za]).unwrap();
    assert_eq!(pre_a, pre_b);
    Cet {
        msg,
        t_point,
        rk: pkg_a.rk(),
        alpha: pkg_a.alpha(),
        pre: pre_a,
    }
}

#[test]
fn dkg_gives_even_ak_and_consistent_shares() {
    let (a, b) = frost2::dkg_local_2of2(&mut thread_rng()).unwrap();
    assert_eq!(a.ak(), b.ak());
    assert_eq!(encode_point(&a.ak())[31] & 0x80, 0, "ak must have ỹ = 0");
    assert_ne!(a.identifier(), b.identifier());
    assert_eq!(a.verifying_shares(), b.verifying_shares());
}

#[test]
fn full_escrow_flow_57_outcomes() {
    let mut rng = thread_rng();
    let (buyer, seller) = frost2::dkg_local_2of2(&mut rng).unwrap();
    let mut oracle = LocalOracle::new();
    let ann = oracle.announce(deal(), N_OUTCOMES, &mut rng).unwrap();

    // Стороны сами пересчитывают T_i из объявления и предподписывают все 57 CET.
    let cets: Vec<Cet> = (0..N_OUTCOMES)
        .map(|i| {
            frost_presign(
                &buyer,
                &seller,
                stub_sighash(i),
                ann.outcome_point(i).unwrap(),
                i,
            )
        })
        .collect();
    for c in &cets {
        pre_verify(&c.rk, &c.msg, &c.t_point, &c.pre).unwrap();
        // rk = ak + [α]G
        assert_eq!(c.rk, adaptor::randomize_public(&buyer.ak(), &c.alpha));
    }
    // α (и rk) у каждой CET свои.
    assert_ne!(cets[0].rk, cets[1].rk);

    // Решение: исход 17.
    let i = 17u32;
    let att = oracle.attest(&deal(), i).unwrap();
    ann.verify_attestation(&att).unwrap();
    assert_eq!(oracle.attest(&deal(), 3), Err(Error::AlreadyAttested));

    // Любая сторона достраивает CET i; нода проверяет штатным reddsa.
    let c = &cets[i as usize];
    let sig = adapt_checked(&c.rk, &c.msg, &c.t_point, &c.pre, &att.s).unwrap();
    verify_with_reddsa(&c.rk, &c.msg, &sig).unwrap();
    let vk = reddsa::VerificationKey::<reddsa::orchard::SpendAuth>::try_from(encode_point(&c.rk))
        .unwrap();
    vk.verify(&c.msg, &sig.to_reddsa()).unwrap();

    // Извлечение: из опубликованной подписи вторая сторона получает s_i.
    assert_eq!(extract(&c.pre, &sig).unwrap(), att.s);

    // Никакую другую CET j ≠ i достроить нельзя.
    for (j, cj) in cets.iter().enumerate() {
        if j as u32 == i {
            continue;
        }
        assert_eq!(
            adapt_checked(&cj.rk, &cj.msg, &cj.t_point, &cj.pre, &att.s),
            Err(Error::AdaptorSecretMismatch)
        );
        let forged = adapt(&cj.pre, &att.s);
        assert!(verify_with_reddsa(&cj.rk, &cj.msg, &forged).is_err());
    }
}

#[test]
fn composite_oracle_delinearized_flow() {
    let mut rng = thread_rng();
    let (a, b) = frost2::dkg_local_2of2(&mut rng).unwrap();
    let mut committee = LocalOracle::new();
    let mut validators = LocalOracle::new();
    let comp = CompositeAnnouncement::new(
        committee.announce(deal(), 5, &mut rng).unwrap(),
        validators.announce(deal(), 5, &mut rng).unwrap(),
    )
    .unwrap();
    let i = 2;
    let cet = frost_presign(&a, &b, stub_sighash(i), comp.outcome_point(i).unwrap(), i);
    let ac = committee.attest(&deal(), i).unwrap();
    let av = validators.attest(&deal(), i).unwrap();
    // Одной части недостаточно.
    assert!(adapt_checked(&cet.rk, &cet.msg, &cet.t_point, &cet.pre, &ac.s).is_err());
    assert!(adapt_checked(&cet.rk, &cet.msg, &cet.t_point, &cet.pre, &(ac.s + av.s)).is_err());
    let t = comp.combine(&ac, &av).unwrap();
    let sig = adapt_checked(&cet.rk, &cet.msg, &cet.t_point, &cet.pre, &t).unwrap();
    verify_with_reddsa(&cet.rk, &cet.msg, &sig).unwrap();
}

#[test]
fn oracle_nonce_reuse_reveals_deal_key() {
    let mut rng = thread_rng();
    let sec = DealOracleSecret::random(&mut rng);
    let ann = sec.announcement(deal(), N_OUTCOMES);
    // Нечестный оракул подписывает два исхода одним nonce.
    let a = sec.sign_outcome(&ann, 3).unwrap();
    let b = sec.sign_outcome(&ann, 40).unwrap();
    let proof = EquivocationProof {
        announcement: ann,
        a,
        b,
    };
    let (x, k) = proof.verify_and_extract().unwrap();
    assert_eq!(mul_g(&x), ann.p);
    assert_eq!(mul_g(&k), ann.r);
    // С x и k любой может аттестовать любой исход: ключ сделки сгорел.
    let c9 = ann.outcome_challenge(9).unwrap();
    assert_eq!(mul_g(&(k + c9 * x)), ann.outcome_point(9).unwrap());
    // Одна и та же аттестация дважды — не доказательство.
    let same = EquivocationProof {
        announcement: ann,
        a,
        b: a,
    };
    assert_eq!(same.verify_and_extract(), Err(Error::NotEquivocation));
    // Поддельная аттестация отвергается.
    let mut bad = b;
    bad.s += Scalar::one();
    let forged = EquivocationProof {
        announcement: ann,
        a,
        b: bad,
    };
    assert_eq!(forged.verify_and_extract(), Err(Error::InvalidAttestation));
}

#[test]
fn oracle_rejects_out_of_range_and_unknown() {
    let mut rng = thread_rng();
    let mut o = LocalOracle::new();
    let ann = o.announce(deal(), 3, &mut rng).unwrap();
    assert_eq!(
        o.announce(deal(), 3, &mut rng),
        Err(Error::AlreadyAnnounced)
    );
    assert_eq!(ann.outcome_point(3), Err(Error::OutcomeOutOfRange));
    assert_eq!(o.attest(&deal(), 3), Err(Error::OutcomeOutOfRange));
    let other = DealRef {
        deal_id: [0x42; 32],
        version: 2,
        grid_v: 1,
    };
    assert_eq!(o.attest(&other, 0), Err(Error::UnknownDeal));
    // Версия контракта входит в точки исходов.
    let ann_v2 = Announcement { deal: other, ..ann };
    assert_ne!(
        ann.outcome_point(0).unwrap(),
        ann_v2.outcome_point(0).unwrap()
    );
    // Версия сетки входит в точки исходов (LR-02).
    let other_grid = DealRef {
        grid_v: 2,
        ..deal()
    };
    let ann_g2 = Announcement {
        deal: other_grid,
        ..ann
    };
    assert_ne!(
        ann.outcome_point(0).unwrap(),
        ann_g2.outcome_point(0).unwrap()
    );
    // Точки исходов различны.
    let pts = ann.outcome_points().unwrap();
    assert!(pts[0] != pts[1] && pts[1] != pts[2] && pts[0] != pts[2]);
}

#[test]
fn negative_substitutions_frost() {
    let mut rng = thread_rng();
    let (a, b) = frost2::dkg_local_2of2(&mut rng).unwrap();
    let t = SecretScalar::random(&mut rng);
    let c = frost_presign(&a, &b, stub_sighash(0), t.public(), 0);
    pre_verify(&c.rk, &c.msg, &c.t_point, &c.pre).unwrap();
    // Подмена сообщения.
    assert_eq!(
        pre_verify(&c.rk, &stub_sighash(1), &c.t_point, &c.pre),
        Err(Error::InvalidPreSignature)
    );
    // Подмена rk: ak без рандомизации, другой α.
    assert_eq!(
        pre_verify(&a.ak(), &c.msg, &c.t_point, &c.pre),
        Err(Error::InvalidPreSignature)
    );
    let rk2 = c.rk + mul_g(&Scalar::one());
    assert_eq!(
        pre_verify(&rk2, &c.msg, &c.t_point, &c.pre),
        Err(Error::InvalidPreSignature)
    );
    // Подмена T.
    let t2 = SecretScalar::random(&mut rng).public();
    assert_eq!(
        pre_verify(&c.rk, &c.msg, &t2, &c.pre),
        Err(Error::InvalidPreSignature)
    );
    // Подмена ŝ.
    let mut bad = c.pre;
    bad.s_hat += Scalar::one();
    assert_eq!(
        pre_verify(&c.rk, &c.msg, &c.t_point, &bad),
        Err(Error::InvalidPreSignature)
    );
    // Достроенная подпись не проходит под другим сообщением или ключом.
    let sig = adapt_checked(&c.rk, &c.msg, &c.t_point, &c.pre, &t.expose()).unwrap();
    assert!(verify_with_reddsa(&c.rk, &stub_sighash(1), &sig).is_err());
    assert!(verify_with_reddsa(&a.ak(), &c.msg, &sig).is_err());
    // Извлечение из чужой подписи невозможно.
    let other = frost_presign(&a, &b, stub_sighash(0), t.public(), 0);
    assert_eq!(extract(&other.pre, &sig), Err(Error::NonceMismatch));
}

#[test]
fn bad_share_is_detected_and_attributed() {
    let mut rng = thread_rng();
    let (a, b) = frost2::dkg_local_2of2(&mut rng).unwrap();
    let t = SecretScalar::random(&mut rng).public();
    let (na, ma) = commit(&a, &mut rng);
    let (nb, mb) = commit(&b, &mut rng);
    let pkg = AdaptorSigningPackage::new(&a, &[ma, mb], stub_sighash(0), t).unwrap();
    let exp = expected_for(0);
    let za = sign_cet(&a, na, &pkg, t, exp, exp).unwrap();
    let zb = sign_cet(&b, nb, &pkg, t, exp, exp).unwrap();
    let zb_bad = SignatureShare {
        z: zb.z + Scalar::one(),
        ..zb
    };
    match aggregate(&a, &pkg, &[za, zb_bad]) {
        Err(Error::InvalidSignatureShare(id)) => assert_eq!(id, b.identifier().serialize()),
        other => panic!("expected InvalidSignatureShare, got {other:?}"),
    }
    assert_eq!(
        aggregate(&a, &pkg, &[za, za]),
        Err(Error::InvalidParticipants)
    );
}

#[test]
fn share_for_other_t_is_rejected() {
    // Сторона подписала свою долю под T₁; доля не годится для пакета с T₂ (ρ и c зависят от T).
    let mut rng = thread_rng();
    let (a, b) = frost2::dkg_local_2of2(&mut rng).unwrap();
    let t1 = SecretScalar::random(&mut rng).public();
    let t2 = SecretScalar::random(&mut rng).public();
    let (na, ma) = commit(&a, &mut rng);
    let (nb, mb) = commit(&b, &mut rng);
    let r1: [Round1Message; 2] = [ma, mb];
    let pkg1 = AdaptorSigningPackage::new(&a, &r1, stub_sighash(0), t1).unwrap();
    let pkg2 = AdaptorSigningPackage::new(&a, &r1, stub_sighash(0), t2).unwrap();
    let za = sign_cet(&a, na, &pkg1, t1, expected_for(0), expected_for(0)).unwrap();
    let zb = sign_cet(&b, nb, &pkg2, t2, expected_for(0), expected_for(0)).unwrap();
    assert!(aggregate(&a, &pkg1, &[za, zb]).is_err());
    assert!(aggregate(&a, &pkg2, &[za, zb]).is_err());
}

#[test]
fn nonces_must_match_package() {
    let mut rng = thread_rng();
    let (a, b) = frost2::dkg_local_2of2(&mut rng).unwrap();
    let t = SecretScalar::random(&mut rng).public();
    let (_na, ma) = commit(&a, &mut rng);
    let (na2, _ma2) = commit(&a, &mut rng);
    let (_nb, mb) = commit(&b, &mut rng);
    let pkg = AdaptorSigningPackage::new(&a, &[ma, mb], stub_sighash(0), t).unwrap();
    // Nonce из другой сессии раунда 1 не подходят (политика пропускает, сырой раунд 2 — нет).
    assert_eq!(
        sign_cet(&a, na2, &pkg, t, expected_for(0), expected_for(0)).unwrap_err(),
        Error::InvalidParticipants
    );
    // T = O запрещена.
    assert_eq!(
        AdaptorSigningPackage::new(&a, &[ma, mb], stub_sighash(0), Point::identity()).unwrap_err(),
        Error::IdentityPoint
    );
    // Один участник дважды — ошибка.
    assert_eq!(
        AdaptorSigningPackage::new(&a, &[ma, ma], stub_sighash(0), t).unwrap_err(),
        Error::InvalidParticipants
    );
}

#[test]
fn signer_policy_rejects_mismatches() {
    // Аудит А-1.3: сырой раунд 2 не в публичном API; через sign_cet нельзя подписать
    // CET с чужими выходами или под точку, не пересчитанную из объявления оракула.
    let mut rng = thread_rng();
    let (a, b) = frost2::dkg_local_2of2(&mut rng).unwrap();
    let mut oracle = LocalOracle::new();
    let ann = oracle.announce(deal(), N_OUTCOMES, &mut rng).unwrap();
    let t1 = ann.outcome_point(0).unwrap();
    let t2 = ann.outcome_point(1).unwrap();
    let (na, ma) = commit(&a, &mut rng);
    let (nb, mb) = commit(&b, &mut rng);
    let r1: [Round1Message; 2] = [ma, mb];
    let pkg1 = AdaptorSigningPackage::new(&a, &r1, stub_sighash(0), t1).unwrap();
    let exp0 = expected_for(0);

    // Подменённые выплаты (пакет просит подписать tx с другой суммой продавцу).
    let mut claimed = exp0;
    claimed.seller += 1;
    let (na, ma2) = commit(&a, &mut rng);
    assert_eq!(
        sign_cet(&a, na, &pkg1, t1, exp0, claimed).unwrap_err(),
        Error::PolicyMismatch
    );
    // Чужая точка: t_local пересчитан от исхода 0, а пакет собран под исходом 1.
    let (na, ma3) = commit(&a, &mut rng);
    assert_eq!(
        sign_cet(&a, na, &pkg1, t2, exp0, exp0).unwrap_err(),
        Error::PolicyMismatch
    );
    // Корректный путь проходит и даёт агрегируемую предподпись.
    let (na, ma_f) = commit(&a, &mut rng);
    let (nb, mb_f) = commit(&b, &mut rng);
    let pkg_ok = AdaptorSigningPackage::new(&a, &[ma_f, mb_f], stub_sighash(0), t1).unwrap();
    let za = sign_cet(&a, na, &pkg_ok, t1, exp0, exp0).unwrap();
    let zb = sign_cet(&b, nb, &pkg_ok, t1, exp0, exp0).unwrap();
    aggregate(&a, &pkg_ok, &[za, zb]).unwrap();
}

#[test]
fn single_signer_adaptor_negative() {
    let mut rng = thread_rng();
    let ask = SecretScalar::random(&mut rng);
    let alpha = SecretScalar::random(&mut rng).expose();
    let rk = adaptor::randomize_public(&ask.public(), &alpha);
    let t = SecretScalar::random(&mut rng);
    let msg = stub_sighash(5);
    let pre = adaptor::pre_sign(&ask, &alpha, &msg, &t.public(), &mut rng).unwrap();
    pre_verify(&rk, &msg, &t.public(), &pre).unwrap();
    assert!(pre_verify(&rk, &stub_sighash(6), &t.public(), &pre).is_err());
    assert!(pre_verify(&ask.public(), &msg, &t.public(), &pre).is_err());
    assert!(pre_verify(&rk, &msg, &mul_g(&Scalar::one()), &pre).is_err());
    assert_eq!(
        pre_verify(&rk, &msg, &Point::identity(), &pre),
        Err(Error::IdentityPoint)
    );
    let wrong_t = SecretScalar::random(&mut rng).expose();
    assert_eq!(
        adapt_checked(&rk, &msg, &t.public(), &pre, &wrong_t),
        Err(Error::AdaptorSecretMismatch)
    );
    // Неканонический S в подписи отвергается и нами, и reddsa.
    let sig = adapt(&pre, &t.expose());
    let mut raw = sig.0;
    raw[63] = 0xff;
    assert!(adaptor::verify(&rk, &msg, &Signature(raw)).is_err());
    assert!(verify_with_reddsa(&rk, &msg, &Signature(raw)).is_err());
    // Байтовая форма предподписи: неканонический R' отвергается.
    let mut pb = pre.to_bytes();
    pb[..32].copy_from_slice(&[0xff; 32]);
    assert!(PreSignature::from_bytes(&pb).is_err());
}
