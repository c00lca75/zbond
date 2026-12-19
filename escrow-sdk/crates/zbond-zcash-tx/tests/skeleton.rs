//! Юнит-тесты скелета `zbond-zcash-tx`: memo-конвенция, комиссия ZIP-317, план, скан на MockSource.

use zbond_zcash_tx::error::TxError;
use zbond_zcash_tx::memo::{MEMO_LEN, MemoHash, memo_from_hash, memo_hash, validate_memo};
use zbond_zcash_tx::plan::{Address, Payment, TxPlan};
use zbond_zcash_tx::{BRANCH_ID_NU7, NU7_TESTNET_ACTIVATION, VERSION_GROUP_ID_V6};

fn hash(b: u8) -> MemoHash {
    MemoHash([b; 32])
}

// ---------------------------------------------------------------- memo (инвариант 9)

#[test]
fn memo_roundtrip_hash_plus_zeros() {
    let memo = memo_from_hash(&hash(7));
    assert_eq!(memo.len(), MEMO_LEN);
    assert_eq!(memo[..32], [7u8; 32]);
    assert!(memo[32..].iter().all(|b| *b == 0));
    assert_eq!(memo_hash(&memo).unwrap(), Some(hash(7)));
}

#[test]
fn memo_empty_is_none() {
    let memo = [0u8; MEMO_LEN];
    assert_eq!(memo_hash(&memo).unwrap(), None);
}

#[test]
fn memo_nonzero_tail_is_rejected() {
    let mut memo = memo_from_hash(&hash(1));
    memo[100] = 0xFF; // чужой формат / попытка подсунуть текст
    assert_eq!(memo_hash(&memo), Err(TxError::MemoTail));
}

#[test]
fn memo_validate_rejects_long_and_tail() {
    assert_eq!(validate_memo(&[0u8; MEMO_LEN + 1]), Err(TxError::MemoTail));
    let mut ok = vec![1u8; 32];
    ok.extend_from_slice(&[0u8; 100]); // хвост нулевой — допустимо (паддинг пользователя)
    assert_eq!(validate_memo(&ok), Ok(()));
    let mut bad = vec![1u8; 32];
    bad.push(9);
    assert_eq!(validate_memo(&bad), Err(TxError::MemoTail));
}

// ---------------------------------------------------------------- план и комиссия

#[test]
fn zip317_fee_matches_grid_rules() {
    // marginal 5 000, grace 2 (zbond-escrow-grid::fee)
    assert_eq!(TxPlan::zip317_fee(0, 0).unwrap(), 10_000); // grace 2
    assert_eq!(TxPlan::zip317_fee(1, 1).unwrap(), 10_000); // max(1,1)=1 → grace 2
    assert_eq!(TxPlan::zip317_fee(2, 1).unwrap(), 10_000);
    assert_eq!(TxPlan::zip317_fee(3, 1).unwrap(), 15_000); // logical 3
    assert_eq!(TxPlan::zip317_fee(1, 5).unwrap(), 25_000); // logical = outputs 5
    // CET EP-1: 1 spend + 4 outputs → logical = max(1, 4) = 4 → 20 000 (= fee_cet, LR-19)
    assert_eq!(TxPlan::zip317_fee(1, 4).unwrap(), 20_000);
}

#[test]
fn plan_funds_and_fee_errors() {
    // Платёж больше баланса → Funds
    let err = TxPlan::build(
        10_000,
        vec![Payment::new("ztestsapling1x", 20_000, None).unwrap()],
        Address("self".into()),
        None,
        100,
        1,
    )
    .unwrap_err();
    assert_eq!(err, TxError::Funds);

    // Заниженная комиссия → Fee
    let err = TxPlan::build(
        100_000,
        vec![Payment::new("ztestsapling1x", 50_000, None).unwrap()],
        Address("self".into()),
        Some(5_000),
        100,
        1,
    )
    .unwrap_err();
    assert_eq!(err, TxError::Fee);

    // Нулевой выход → Overflow
    let err = Payment::new("ztestsapling1x", 0, None).unwrap_err();
    assert_eq!(err, TxError::Overflow);
}

#[test]
fn plan_ok_with_change_and_branch() {
    let plan = TxPlan::build(
        100_000,
        vec![Payment::new("ztestsapling1x", 50_000, Some(hash(9))).unwrap()],
        Address("treasury-self".into()),
        None,
        200,
        1,
    )
    .unwrap();
    // spend 1 + outputs 2 (платёж + сдача) → logical 2 → grace 2 → fee 10 000
    assert_eq!(plan.fee, 10_000);
    let change = plan.change.as_ref().unwrap();
    assert_eq!(change.value, 100_000 - 50_000); // сдача до вычета комиссии; вычет — при сборке
    assert_eq!(plan.branch(), BRANCH_ID_NU7);
}

// ---------------------------------------------------------------- скан на MockSource

// Скан-тесты перенесены в scan_ironwood.rs (настоящая trial decryption Ironwood).

// ---------------------------------------------------------------- константы сети

#[test]
fn network_constants_match_zips() {
    assert_eq!(BRANCH_ID_NU7, 0x7719_0AD9); // ZIP-259
    assert_eq!(VERSION_GROUP_ID_V6, 0xD884_B698); // ZIP-229
    assert_eq!(NU7_TESTNET_ACTIVATION, 4_465_026);
}
