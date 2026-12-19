//! FROST t-из-n: DKG, пороговое подписание и проверка (демо казны 2 из 3).

use std::collections::BTreeMap;

use rand::thread_rng;
use zbond_zcash_tx::frost::{
    Threshold, aggregate, dkg_local, participant, round1_commit, round2_sign, sig_to_bytes, verify,
    verifying_key,
};

fn msg(tag: u8) -> [u8; 32] {
    [tag; 32]
}

#[test]
fn dkg_2_of_3_produces_even_key_and_consistent_views() {
    let mut rng = thread_rng();
    let ids = vec![
        participant(1).unwrap(),
        participant(2).unwrap(),
        participant(3).unwrap(),
    ];
    let (shares, pkp) = dkg_local(Threshold::demo_2_of_3(), &ids, &mut rng).unwrap();
    assert_eq!(shares.len(), 3);
    let vk = verifying_key(&pkp).unwrap();
    assert_eq!(vk[31] & 0x80, 0, " групповой ключ обязан иметь чётный ỹ");
    // Все пакеты публики согласованы: один и тот же vk.
    for _ in &shares {
        assert_eq!(verifying_key(&pkp).unwrap(), vk);
    }
}

#[test]
fn two_of_three_signs_and_verifies() {
    let mut rng = thread_rng();
    let ids = vec![
        participant(1).unwrap(),
        participant(2).unwrap(),
        participant(3).unwrap(),
    ];
    let (shares, pkp) = dkg_local(Threshold::demo_2_of_3(), &ids, &mut rng).unwrap();
    let m = msg(0xAA);

    // Подписывают участники 1 и 3 (любые t из n).
    let subset = vec![shares[0].clone(), shares[2].clone()];
    let mut commitments = BTreeMap::new();
    let mut nonces = BTreeMap::new();
    for kp in &subset {
        let (n, c) = round1_commit(kp, &mut rng);
        nonces.insert(*kp.identifier(), n);
        commitments.insert(*kp.identifier(), c);
    }
    let mut sig_shares = BTreeMap::new();
    for kp in &subset {
        let n = nonces.remove(&kp.identifier()).unwrap();
        let s = round2_sign(&m, &commitments, n, kp).unwrap();
        sig_shares.insert(*kp.identifier(), s);
    }
    let sig = aggregate(&m, &commitments, &sig_shares, &pkp, 2).unwrap();
    let sig64 = sig_to_bytes(&sig).unwrap();
    assert_eq!(sig64.len(), 64);
    verify(verifying_key(&pkp).unwrap(), &m, &sig64).unwrap();

    // Подпись не проходит под другим сообщением.
    assert!(verify(verifying_key(&pkp).unwrap(), &msg(0xBB), &sig64).is_err());
}

#[test]
fn other_subset_also_works_and_single_share_is_not_enough() {
    let mut rng = thread_rng();
    let ids = vec![
        participant(1).unwrap(),
        participant(2).unwrap(),
        participant(3).unwrap(),
    ];
    let (shares, pkp) = dkg_local(Threshold::demo_2_of_3(), &ids, &mut rng).unwrap();
    let m = msg(1);

    // Другое подмножество {2, 3}.
    let subset = vec![shares[1].clone(), shares[2].clone()];
    let mut commitments = BTreeMap::new();
    let mut nonces = BTreeMap::new();
    for kp in &subset {
        let (n, c) = round1_commit(kp, &mut rng);
        nonces.insert(*kp.identifier(), n);
        commitments.insert(*kp.identifier(), c);
    }
    let mut one_share = None;
    let mut sig_shares = BTreeMap::new();
    for kp in &subset {
        let n = nonces.remove(&kp.identifier()).unwrap();
        let s = round2_sign(&m, &commitments, n, kp).unwrap();
        if one_share.is_none() {
            one_share = Some((*kp.identifier(), s.clone()));
        }
        sig_shares.insert(*kp.identifier(), s);
    }
    let sig = aggregate(&m, &commitments, &sig_shares, &pkp, 2).unwrap();
    verify(
        verifying_key(&pkp).unwrap(),
        &m,
        &sig_to_bytes(&sig).unwrap(),
    )
    .unwrap();

    // Одна доля — ниже порога: агрегация отказывает, доля не «дотягивает» до подписи.
    let (id, s) = one_share.unwrap(); // id — Identifier
    let mut short = BTreeMap::new();
    short.insert(id, s);
    assert_eq!(
        aggregate(&m, &commitments, &short, &pkp, 2),
        Err(zbond_zcash_tx::TxError::Threshold)
    );
}

#[test]
fn missing_commitment_of_signer_is_rejected() {
    let mut rng = thread_rng();
    let ids = vec![
        participant(1).unwrap(),
        participant(2).unwrap(),
        participant(3).unwrap(),
    ];
    let (shares, _pkp) = dkg_local(Threshold::demo_2_of_3(), &ids, &mut rng).unwrap();
    let m = msg(2);

    // Раунд 1 только у участника 1; участник 2 пытается подписать без своего коммитмента.
    let (_n1, c1) = round1_commit(&shares[0], &mut rng);
    let commitments: BTreeMap<_, _> = [(*shares[0].identifier(), c1)].into_iter().collect();
    let (n2, _c2) = round1_commit(&shares[1], &mut rng);
    let err = round2_sign(&m, &commitments, n2, &shares[1]).unwrap_err();
    assert!(matches!(err, zbond_zcash_tx::TxError::Frost(_)));
}

#[test]
fn threshold_validation() {
    assert!(Threshold::new(0, 3).is_err());
    assert!(Threshold::new(4, 3).is_err());
    assert_eq!(Threshold::new(2, 3).unwrap(), Threshold::demo_2_of_3());
}
