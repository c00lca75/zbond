//! Сквозная связка с Zcash-слоем агента эскроу: настоящая заметка Ironwood (V3) → MockSource слоя →
//! Scanner по IVK казны → наблюдатель форума → заголовок devnet → функция перехода форума.
#![cfg(feature = "escrow")]

use orchard::keys::{FullViewingKey, Scope, SpendingKey};
use orchard::note::{Note, NoteVersion, RandomSeed};
use orchard::note_encryption::IronwoodNoteEncryption;
use orchard::value::NoteValue;
use zbond_gov_core::{begin_block, finish_block, Genesis, State};
use zbond_gov_zcash::escrow::{hash_of, memo_for, EscrowView};
use zbond_gov_zcash::{Observer, TreasuryView};
use zbond_zcash_tx::chain::{CompactBlock, MockSource, RawCompactAction};
use zbond_zcash_tx::keys::Ivk;
use zbond_zcash_tx::scan::{Scanner, ZC_CONF};
use zcash_note_encryption::Domain as _;

/// Заметка V3 на адрес `fvk` (по образцу теста слоя `scan_ironwood.rs`, только публичный API orchard).
fn payment(fvk: &FullViewingKey, value: u64, rho0: u8, memo: [u8; 512]) -> RawCompactAction {
    let recipient = fvk.address_at(0u32, Scope::External);
    let mut rho_bytes = [0u8; 32];
    rho_bytes[0] = rho0;
    let rho = orchard::note::Rho::from_bytes(&rho_bytes).unwrap();
    let rseed = RandomSeed::from_bytes([0x5A; 32], &rho).unwrap();
    let note = Note::from_parts(
        recipient,
        NoteValue::from_raw(value),
        rho,
        rseed,
        NoteVersion::V3,
    )
    .unwrap();
    let cmx = orchard::note::ExtractedNoteCommitment::from(note.commitment());
    let enc = IronwoodNoteEncryption::new(Some(fvk.to_ovk(Scope::External)), note, memo);
    let epk = orchard::note_encryption::IronwoodDomain::epk_bytes(enc.epk());
    let ct = enc.encrypt_note_plaintext();
    RawCompactAction {
        txid: [0xA0 ^ rho0; 32],
        nullifier: rho.to_bytes(),
        cmx: cmx.to_bytes(),
        ephemeral_key: epk.0,
        enc_ciphertext: ct.0[..52].try_into().unwrap(),
    }
}

const DEVNET_CONF: u64 = 2;
const _: () = assert!(DEVNET_CONF < ZC_CONF);

fn genesis() -> Genesis {
    let p = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../docs/spec/test-vectors/50-governance/stf-01-method1.json"
    );
    let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap();
    Genesis::from_cbor(&hex::decode(v["genesis"].as_str().unwrap()).unwrap()).unwrap()
}

#[test]
fn ironwood_payment_reaches_forum_state() {
    let treasury = FullViewingKey::from(&SpendingKey::from_bytes([1; 32]).unwrap());
    let stranger = FullViewingKey::from(&SpendingKey::from_bytes([2; 32]).unwrap());

    let mut src = MockSource::new();
    for h in 100..=110 {
        src.push_block(CompactBlock {
            height: h,
            ironwood_actions: vec![],
            branch_hash: [0; 32],
        });
    }
    let fee_hash = zbond_gov_core::memo::fee_pay(&[1; 32], &[2; 32], 0x0036, &[3; 32], &[4; 32]);
    src.push_block(CompactBlock {
        height: 111,
        ironwood_actions: vec![
            payment(&treasury, 1_000_000_000, 1, [0; 512]), // пожертвование без memo
            payment(&stranger, 777, 2, [0; 512]),           // чужой платёж — не наш
            payment(&treasury, 10_000, 3, memo_for(fee_hash)), // плата за VoteEnc
        ],
        branch_hash: [0; 32],
    });
    src.set_tip(111 + DEVNET_CONF);

    // Слой v0.3: conf — параметр скана; devnet — 2 (основная сеть — ZC_CONF = 24).
    let view = EscrowView {
        scanner: Scanner::new(Ivk::from_fvk(&treasury)),
        source: src,
        conf: DEVNET_CONF,
    };
    assert_eq!(view.min_conf(), DEVNET_CONF);
    let obs = Observer::new(100);
    let (f, found) = obs.propose(&view, 2).unwrap();
    assert_eq!(found.len(), 2, "только два выхода казны");
    assert_eq!(f.zc_tip, 111 + DEVNET_CONF);
    // Слой v0.3 п. 2: txid — настоящий, от источника, а не заглушка из высоты.
    let mut txids: Vec<_> = found.iter().map(|o| o.txid).collect();
    txids.sort();
    assert_eq!(txids, vec![[0xA0 ^ 1; 32], [0xA0 ^ 3; 32]]);
    obs.check(&view, 2, &f)
        .expect("валидатор со своим сканом согласен");

    let g = genesis();
    let mut st = State::genesis(&g);
    let prev = st.prev_hash;
    begin_block(&mut st, &g, 1, prev, f.zc_tip, &f.zc_in, &f.zc_spent).unwrap();
    finish_block(&mut st);
    assert_eq!(st.treasury_balance().unwrap(), 1_000_010_000);
    // В MockSource нет полной транзакции → memo неизвестен → платёж не засчитан ни одному сообщению
    // (остаётся доходом казны). С `put_full_tx` слой v0.3 расшифрует memo прямо в скане.
    assert!(found.iter().all(|o| o.memo_hash.is_none()));
}

#[test]
fn memo_convention_roundtrip() {
    let h = zbond_gov_core::memo::change(&[1; 32], &[5; 32]);
    assert_eq!(hash_of(&memo_for(h)), Some(h));
    assert_eq!(hash_of(&[0; 512]), None, "пустое memo — платёж без хэша");
    let mut text = [0u8; 512];
    text[..11].copy_from_slice(b"hello world");
    text[40] = b'!';
    assert_eq!(
        hash_of(&text),
        None,
        "чужой формат memo не выглядит как наш хэш"
    );
}
