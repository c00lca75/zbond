//! Спайк сборки PCZT с действиями: DeferredPcztBuilder (Ironwood spend + outputs)
//! → PcztParts → Creator::build_from_parts → Pczt с действиями; sighash v6 из Pczt
//! (into_effects → PrecomputedSighashData::new_zip244 → signature_hash(Shielded)).
//! Проб выбрасывается; рабочий код пойдёт в `build_pczt` крейта.

use orchard::keys::{FullViewingKey, Scope, SpendingKey};
use orchard::note::{Note, NoteVersion, RandomSeed};
use orchard::value::NoteValue;
use orchard::value::NoteValue as _NV;
use pczt::roles::creator::Creator;
use rand_chacha_010::ChaChaRng;
use rand_core_010::SeedableRng;
use zcash_primitives::transaction::builder::DeferredPcztBuilder;
use zcash_primitives::transaction::sighash::{PrecomputedSighashData, SignableInput};
use zcash_protocol::consensus::TestNetwork;

fn rng() -> ChaChaRng {
    ChaChaRng::from_seed([42u8; 32])
}

fn main() {
    // Кошелёк казны (демо): spend → FVK; заметка к трате (Ironwood V3).
    let sk = SpendingKey::from_bytes([1u8; 32]).unwrap();
    let fvk = FullViewingKey::from(&sk);

    // Заметка «в эскроу/казне»: value 1 ZEC, ρ каноничный, rseed фиксированный.
    let mut rho_bytes = [0u8; 32];
    rho_bytes[0] = 1;
    let rho = orchard::note::Rho::from_bytes(&rho_bytes).unwrap();
    let rseed = RandomSeed::from_bytes([0x5Au8; 32], &rho).unwrap();
    let recipient = fvk.address_at(0u32, Scope::External);
    let note = Note::from_parts(
        recipient,
        NoteValue::from_raw(100_000_000),
        rho,
        rseed,
        NoteVersion::V3,
    )
    .unwrap();

    // Witness/путь — placeholder (настоящий — от lightwalletd; в v6 anchor в авторизующих
    // данных, но путь нужен билдеру Ironwood). Меркле-путь-depth Orchard = 32.
    let anchor = orchard::tree::MerkleHashOrchard::from_cmx(
        &orchard::note::ExtractedNoteCommitment::from(note.commitment()),
    );

    // Получатель выплаты: другой ключ.
    let sk_out = SpendingKey::from_bytes([2u8; 32]).unwrap();
    let fvk_out = FullViewingKey::from(&sk_out);
    let out_addr = fvk_out.address_at(0u32, Scope::External);

    // Сборка: 1 spend (100 ZEC) + 1 output (60 ZEC, с memo) — сдача вернётся change-выходом
    // только при add_..._change; здесь — без сдачи (остаток уйдёт в fee, demo).
    let builder = DeferredPcztBuilder::<TestNetwork>::new::<()>(
        TestNetwork,
        zcash_protocol::consensus::BlockHeight::from_u32(4_470_000), // ≥ testnet NU7 4_465_026
        zcash_primitives::transaction::builder::BundlePadding::DEFAULT,
        zcash_primitives::transaction::builder::BundlePadding::DEFAULT,
    )
    .unwrap()
    .with_expiry_height(zcash_protocol::consensus::BlockHeight::from_u32(4_490_000));

    let mut b = builder;
    b.add_ironwood_spend::<()>(fvk, note).unwrap(); // unwitnessed: путь/anchor — на Updater'е при proving
    let mut memo = [0u8; 512];
    memo[..32].copy_from_slice(&[0xABu8; 32]); // хэш решения (инв. 9)
    let memo = zcash_protocol::memo::MemoBytes::from_bytes(&memo).unwrap();
    b.add_ironwood_output::<()>(
        None,
        out_addr.clone(),
        zcash_protocol::value::Zatoshis::const_from_u64(60_000_000),
        memo,
    )
    .unwrap();
    // сдача казне: fee считает сам билдер (ZIP-317)
    let fee = b.get_fee(&FeeRule::standard()).unwrap().into_u64();
    println!("fee по ZIP-317: {fee} зат");
    b.add_ironwood_output::<()>(
        None,
        recipient,
        zcash_protocol::value::Zatoshis::const_from_u64(100_000_000 - 60_000_000 - fee),
        zcash_protocol::memo::MemoBytes::from_bytes(&[0u8; 512]).unwrap(),
    )
    .unwrap();

    use zcash_primitives::transaction::fees::zip317::FeeRule;
    use zcash_protocol::value::ZatBalance; // into_u64 через ZatBalance
    let _ = 0u64;
    let result = b.build_for_pczt(&mut rng(), &FeeRule::standard()).unwrap();
    let pczt = Creator::build_from_parts::<TestNetwork>(result.pczt_parts).expect("v6 Pczt");

    // sighash v6: Pczt → effects → PrecomputedSighashData → signature_hash(Shielded).
    let effects = pczt.into_effects().unwrap();
    let pre = PrecomputedSighashData::new_zip244(effects).unwrap();
    let sighash = pre.signature_hash(&SignableInput::Shielded);
    println!(
        "PCZT с действиями собран; sighash v6 = {}",
        hex(&sighash.as_ref()[..])
    );
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}
