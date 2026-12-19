//! Скан с настоящей trial decryption Ironwood (orchard, note plaintext V3 / ZIP-2005).
//!
//! Тест полный: SpendingKey → FVK → IVK → адрес → заметка V3 → IronwoodNoteEncryption →
//! компакт-действие (52 Б) в MockSource → Scanner находит платёж; чужой ключ — не находит.
//! Только публичный API orchard (без test-dependencies): Rho::from_bytes, Note::from_parts.

use orchard::keys::{FullViewingKey, Scope, SpendingKey};
use orchard::note::{Note, NoteVersion, Nullifier, RandomSeed};
use orchard::note_encryption::{CompactAction, IronwoodNoteEncryption};
use orchard::primitives::redpallas as o_redpallas;
use orchard::value::NoteValue;
use rand_chacha_010::ChaChaRng;
use rand_core_010::SeedableRng;
use zbond_zcash_tx::chain::{ChainSource, CompactBlock, MockSource, RawCompactAction};
use zbond_zcash_tx::keys::Ivk;
use zbond_zcash_tx::memo::MemoHash;
use zbond_zcash_tx::scan::{Scanner, ZC_CONF};
use zcash_note_encryption::Domain as _;

/// Детерминированный ГСЧ для тестов (rand 0.10 / rand_core 0.10 — стек orchard).
fn rng() -> ChaChaRng {
    ChaChaRng::from_seed([42u8; 32])
}

/// Детерминированный валидный SpendingKey (SpendingKey::random — pub(crate)).
fn spending_key(b: u8) -> SpendingKey {
    let sk = orchard::keys::SpendingKey::from_bytes([b; 32]).unwrap();
    FullViewingKey::from(&sk);
    sk
}

/// Зашифровать V3-заметку и вернуть компакт-действие + memo + nullifier заметки.
fn encrypt_test_payment(
    rng: &mut ChaChaRng,
    fvk: &FullViewingKey,
    value: u64,
    memo_byte: u8,
    txid: [u8; 32],
) -> (RawCompactAction, [u8; 512], [u8; 32]) {
    let recipient = fvk.address_at(0u32, Scope::External);
    // ρ произвольного канонического значения (в реальности — nullifier входа пополнения;
    // для теста достаточно каноничности — см. p1-pczt-spike.md).
    let mut rho_bytes = [0u8; 32];
    rho_bytes[0] = 1;
    let rho = orchard::note::Rho::from_bytes(&rho_bytes).unwrap();
    let rseed = [0x5Au8; 32];
    let rseed_obj = RandomSeed::from_bytes(rseed, &rho).unwrap();
    let note = Note::from_parts(
        recipient,
        NoteValue::from_raw(value),
        rho,
        rseed_obj,
        NoteVersion::V3,
    )
    .unwrap();
    let memo = [memo_byte; 512];
    // Nullifier-поле действия = ρ заметки (спайк: ρ выхода = nullifier входа того же Action).
    let nf: [u8; 32] = rho.to_bytes();
    let _ = fvk;

    let cmx = orchard::note::ExtractedNoteCommitment::from(note.commitment());
    let encryptor = IronwoodNoteEncryption::new(Some(fvk.to_ovk(Scope::External)), note, memo);
    let epk = orchard::note_encryption::IronwoodDomain::epk_bytes(encryptor.epk());
    let enc = encryptor.encrypt_note_plaintext();

    let raw = RawCompactAction {
        txid,
        nullifier: nf,
        cmx: cmx.to_bytes(),
        ephemeral_key: epk.0,
        enc_ciphertext: enc.0[..52].try_into().unwrap(),
    };
    (raw, memo, cmx.to_bytes())
}

fn block(height: u64, actions: Vec<RawCompactAction>) -> CompactBlock {
    CompactBlock {
        height,
        ironwood_actions: actions,
        branch_hash: [0; 32],
    }
}

#[test]
fn scan_finds_own_payment_by_ivk() {
    let mut rng = rng();
    let fvk = FullViewingKey::from(&spending_key(1));
    let ivk = Ivk::from_fvk(&fvk);

    let txid = [0xEEu8; 32];
    let (raw, _, _) = encrypt_test_payment(&mut rng, &fvk, 50_000, 7, txid);
    let mut src = MockSource::new();
    for h in 100..=110 {
        src.push_block(block(h, vec![]));
    }
    src.push_block(block(111, vec![raw]));
    src.set_tip(111 + ZC_CONF);

    let scanner = Scanner::new(ivk);
    let found = scanner.scan_confirmed(&src, 100, 111, ZC_CONF).unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].value, 50_000);
    assert_eq!(
        found[0].txid, txid,
        "настоящий txid из источника (запрос v0.3 п. 2)"
    );
    assert_eq!(found[0].height, 111);
    assert_eq!(found[0].nullifier, raw.nullifier);

    // memo по конвенции: полный memo придёт с полной транзакцией (16.12);
    // компакт-скан 52 Б memo не несёт — memo_hash пока None.
    assert!(!found[0].memo_matches(&MemoHash([7u8; 32])));
}

#[test]
fn scan_with_foreign_ivk_finds_nothing() {
    let mut rng = rng();
    let fvk_a = FullViewingKey::from(&spending_key(1));
    let raw = encrypt_test_payment(&mut rng, &fvk_a, 50_000, 7, [0x22u8; 32]).0;

    let ivk_b = Ivk::from_fvk(&FullViewingKey::from(&spending_key(2)));

    let mut src = MockSource::new();
    for h in 100..=111 {
        src.push_block(block(h, vec![]));
    }
    src.push_block(block(111, vec![raw]));
    src.set_tip(111 + ZC_CONF);

    let scanner = Scanner::new(ivk_b);
    assert!(
        scanner
            .scan_confirmed(&src, 100, 111, ZC_CONF)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn compact_action_from_real_parts_is_consistent() {
    let mut rng = rng();
    let fvk = FullViewingKey::from(&spending_key(1));
    let (raw, _, cmx) = encrypt_test_payment(&mut rng, &fvk, 50_000, 7, [0x11u8; 32]);

    let nf = Nullifier::from_bytes(&raw.nullifier).unwrap().into();
    let c = orchard::note::ExtractedNoteCommitment::from_bytes(&raw.cmx)
        .unwrap()
        .into();
    let compact = CompactAction::from_parts(
        nf,
        c,
        zcash_note_encryption::EphemeralKeyBytes(raw.ephemeral_key),
        raw.enc_ciphertext,
    );
    assert_eq!(compact.cmx().to_bytes(), cmx, "cmx согласован с заметкой");
}

// ------------------------------------------------------ memo из полного действия (16.12)

use orchard::Action;
use orchard::value::{ValueCommitTrapdoor, ValueCommitment};
use zcash_note_encryption::OutgoingCipherKey as _OCK; // трейт-методы Domain уже импортированы выше

/// Полное действие с нашей зашифрованной заметкой (как после парсинга tx v6).
fn full_action(
    rng: &mut ChaChaRng,
    fvk: &FullViewingKey,
    value: u64,
    memo_byte: u8,
) -> (Action<()>, [u8; 32]) {
    let recipient = fvk.address_at(0u32, Scope::External);
    let mut rho_bytes = [0u8; 32];
    rho_bytes[0] = 1;
    let rho = orchard::note::Rho::from_bytes(&rho_bytes).unwrap();
    let rseed = [0x5Au8; 32];
    let rseed_obj = RandomSeed::from_bytes(rseed, &rho).unwrap();
    let note = Note::from_parts(
        recipient,
        NoteValue::from_raw(value),
        rho,
        rseed_obj,
        NoteVersion::V3,
    )
    .unwrap();
    let memo = [memo_byte; 512];
    // Action-домен берёт ρ из nullifier-поля действия; у зашифрованной заметки ρ = rho_bytes.
    let nf = Nullifier::from_bytes(&rho_bytes).unwrap();

    let cmx = orchard::note::ExtractedNoteCommitment::from(note.commitment());
    let encryptor = IronwoodNoteEncryption::new(Some(fvk.to_ovk(Scope::External)), note, memo);
    let epk = orchard::note_encryption::IronwoodDomain::epk_bytes(encryptor.epk());
    let enc = encryptor.encrypt_note_plaintext();
    let out_ct = encryptor.encrypt_outgoing_plaintext(&cv(), &cmx, rng);

    // rk — валидный ключ (подписант фиктивного действия; расшифровке не нужен).
    let sk = o_redpallas::SigningKey::<o_redpallas::SpendAuth>::try_from([9u8; 32]).unwrap();
    let rk = o_redpallas::VerificationKey::<o_redpallas::SpendAuth>::from(&sk);

    let action = Action::from_parts(
        nf,
        rk,
        cmx,
        orchard::note::TransmittedNoteCiphertext {
            epk_bytes: epk.0,
            enc_ciphertext: enc,
            out_ciphertext: out_ct,
        },
        cv(),
        (),
    )
    .unwrap();
    (action, nf.to_bytes())
}

fn cv() -> ValueCommitment {
    // rcv — каноничный скаляр; значение коммитмента в расшифровке не участвует
    // (Action::from_parts не проверяет баланс), хватает Default = 0.
    ValueCommitment::derive(
        orchard::value::ValueSum::default(),
        ValueCommitTrapdoor::from_bytes([2u8; 32]).unwrap(),
    )
}

#[test]
fn memo_decrypts_from_full_action() {
    let mut rng = rng();
    let fvk = FullViewingKey::from(&spending_key(1));
    let (action, _nf) = full_action(&mut rng, &fvk, 50_000, 7);

    let scanner = Scanner::new(Ivk::from_fvk(&fvk));
    // memo = [7; 512] — по конвенции (32 Б хэша + нули невозможны при 7… но MemoHash
    // берёт первые 32 Б; хвост ненулевой → None). Проверяем оба правила:
    // (а) расшифровка удаётся (значение не None-из-за-«не наш»),
    // (б) конвенция: memo с ненулевым хвостом не превращается в MemoHash.
    let res = scanner.decrypt_memo_in_action(&action).unwrap();
    assert_eq!(
        res, None,
        "memo с ненулевым хвостом — не наш формат (инв. 9)"
    );
}

#[test]
fn memo_decrypts_from_full_action_convention_hash() {
    let mut rng = rng();
    let fvk = FullViewingKey::from(&spending_key(1));
    // memo по конвенции: 32 Б хэша + нули
    let recipient = fvk.address_at(0u32, Scope::External);
    let mut rho_bytes = [0u8; 32];
    rho_bytes[0] = 1;
    let rho = orchard::note::Rho::from_bytes(&rho_bytes).unwrap();
    let rseed_obj = RandomSeed::from_bytes([0x5Au8; 32], &rho).unwrap();
    let note = Note::from_parts(
        recipient,
        NoteValue::from_raw(50_000),
        rho,
        rseed_obj,
        NoteVersion::V3,
    )
    .unwrap();
    let expected = MemoHash([0xABu8; 32]);
    let memo = {
        let mut m = [0u8; 512];
        m[..32].copy_from_slice(&expected.0);
        m
    };
    let cmx = orchard::note::ExtractedNoteCommitment::from(note.commitment());
    let encryptor = IronwoodNoteEncryption::new(Some(fvk.to_ovk(Scope::External)), note, memo);
    let epk = orchard::note_encryption::IronwoodDomain::epk_bytes(encryptor.epk());
    let enc = encryptor.encrypt_note_plaintext();
    let out_ct = encryptor.encrypt_outgoing_plaintext(&cv(), &cmx, &mut rng);
    let sk = o_redpallas::SigningKey::<o_redpallas::SpendAuth>::try_from([9u8; 32]).unwrap();
    let rk = o_redpallas::VerificationKey::<o_redpallas::SpendAuth>::from(&sk);
    let action = Action::from_parts(
        Nullifier::from_bytes(&rho_bytes).unwrap(),
        rk,
        cmx,
        orchard::note::TransmittedNoteCiphertext {
            epk_bytes: epk.0,
            enc_ciphertext: enc,
            out_ciphertext: out_ct,
        },
        cv(),
        (),
    )
    .unwrap();

    let scanner = Scanner::new(Ivk::from_fvk(&fvk));
    assert_eq!(
        scanner.decrypt_memo_in_action(&action).unwrap(),
        Some(expected)
    );
}
