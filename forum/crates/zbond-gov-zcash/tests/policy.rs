//! `policy_check` (§7.3) на настоящих Ironwood PCZT: сборка `DeferredPcztBuilder` (якорь отложен,
//! дерево Меркла не нужно), I/O-финализация, затем проверка подписантом. Успех и каждый отказ P1–P10.
#![cfg(feature = "escrow")]

use orchard::keys::{FullViewingKey, Scope, SpendingKey};
use orchard::note::{Note, NoteVersion, RandomSeed, Rho};
use orchard::value::NoteValue;
use orchard::Address;
use pczt::roles::creator::Creator;
use pczt::roles::io_finalizer::IoFinalizer;
use pczt::roles::redactor::Redactor;
use pczt::Pczt;
use rand_chacha_010::rand_core::SeedableRng;
use rand_chacha_010::ChaCha20Rng;
use zbond_gov_core::state::PendingSpend;
use zbond_gov_core::{Genesis, State};
use zbond_gov_zcash::escrow::memo_for;
use zbond_gov_zcash::policy::{policy_check, PolicyCtx, PolicyError, SignerJournal};
use zcash_primitives::transaction::builder::{BundlePadding, DeferredPcztBuilder, PcztResult};
use zcash_primitives::transaction::fees::{fixed, zip317};
use zcash_protocol::consensus::BlockHeight;
use zcash_protocol::local_consensus::LocalNetwork;
use zcash_protocol::memo::MemoBytes;
use zcash_protocol::value::Zatoshis;

const BALANCE: u64 = 1_000_000;
const AMOUNT: u64 = 400_000;
/// ZIP-317: 5000 · max(2, max(1 трата, 2 выхода)).
const FEE: u64 = 10_000;
const PID: [u8; 32] = [0x77; 32];
/// Цель сборки — высота 1000 (`expiry = 1000 + 40` по умолчанию билдера); подписант видит вершину 999.
const TIP: u64 = 999;

fn net() -> LocalNetwork {
    let h = |x| Some(BlockHeight::from_u32(x));
    LocalNetwork {
        overwinter: h(1),
        sapling: h(2),
        blossom: h(3),
        heartwood: h(4),
        canopy: h(5),
        nu5: h(6),
        nu6: h(7),
        nu6_1: h(8),
        nu6_2: h(9),
        nu6_3: h(10),
        nu7: None,
        nu8: None,
    }
}

struct Fx {
    g: Genesis,
    st: State,
    treasury: FullViewingKey,
    recipient: Address,
    stranger: Address,
    note: Note,
}

fn fx() -> Fx {
    let p = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../docs/spec/test-vectors/50-governance/stf-01-method1.json"
    );
    let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap();
    let g = Genesis::from_cbor(&hex::decode(v["genesis"].as_str().unwrap()).unwrap()).unwrap();
    let treasury = FullViewingKey::from(&SpendingKey::from_bytes([1; 32]).unwrap());
    let recipient = FullViewingKey::from(&SpendingKey::from_bytes([2; 32]).unwrap())
        .address_at(0u32, Scope::External);
    let stranger = FullViewingKey::from(&SpendingKey::from_bytes([3; 32]).unwrap())
        .address_at(0u32, Scope::External);
    // Заметка казны V3 (получена ранее), которую тратит выплата.
    let rho = Rho::from_bytes(&[9; 32]).unwrap();
    let rseed = RandomSeed::from_bytes([0x5A; 32], &rho).unwrap();
    let note = Note::from_parts(
        treasury.address_at(0u32, Scope::External),
        NoteValue::from_raw(BALANCE),
        rho,
        rseed,
        NoteVersion::V3,
    )
    .unwrap();
    let mut st = State::genesis(&g);
    st.pending.insert(
        PID,
        PendingSpend {
            not_before: 5,
            amount: AMOUNT,
            to: recipient.to_raw_address_bytes().to_vec(),
            confirms: vec![0, 1],
            status: 1,
            exec_ref: None,
        },
    );
    Fx {
        g,
        st,
        treasury,
        recipient,
        stranger,
        note,
    }
}

fn memo(h: [u8; 32]) -> MemoBytes {
    MemoBytes::from_bytes(&memo_for(h)).unwrap()
}

/// Описание выплаты, которую собирает (возможно, злонамеренный) сборщик.
struct Plan {
    outs: Vec<(Address, u64, MemoBytes)>,
    seed: u64,
}

impl Plan {
    /// Комиссия, которую выставит сборщик: всё, что не ушло в выходы (злонамеренный сборщик
    /// не обязан соблюдать ZIP-317 — правило `fixed` позволяет любую).
    fn fee(&self) -> u64 {
        BALANCE - self.outs.iter().map(|o| o.1).sum::<u64>()
    }
}

impl Fx {
    fn cid(&self) -> [u8; 32] {
        self.g.chain_id()
    }
    fn payout_memo(&self) -> MemoBytes {
        memo(zbond_gov_core::memo::payout_to(
            &self.cid(),
            &PID,
            AMOUNT,
            &self.recipient.to_raw_address_bytes(),
        ))
    }
    fn change_memo(&self) -> MemoBytes {
        memo(zbond_gov_core::memo::change(&self.cid(), &PID))
    }
    fn change_addr(&self) -> Address {
        self.treasury.address_at(0u32, Scope::Internal)
    }
    /// Честная выплата: получателю `AMOUNT` с memo Payout, сдача на казну с memo Change.
    fn honest(&self, seed: u64) -> Plan {
        Plan {
            outs: vec![
                (self.recipient, AMOUNT, self.payout_memo()),
                (
                    self.change_addr(),
                    BALANCE - AMOUNT - FEE,
                    self.change_memo(),
                ),
            ],
            seed,
        }
    }
    fn build(&self, plan: Plan) -> Pczt {
        self.build_full(plan, 1_000, self.note)
    }
    /// Сборка с целевой высотой `target` (`expiry = target + 40`) и тратой заметки `note`.
    fn build_full(&self, plan: Plan, target: u32, note: Note) -> Pczt {
        let mut b = DeferredPcztBuilder::new::<zip317::FeeRule>(
            net(),
            target.into(),
            BundlePadding::DEFAULT,
            BundlePadding::DEFAULT,
        )
        .unwrap();
        b.add_ironwood_spend::<zip317::FeeRule>(self.treasury.clone(), note)
            .unwrap();
        let fee = plan.fee();
        for (to, v, m) in plan.outs {
            b.add_ironwood_output::<zip317::FeeRule>(None, to, Zatoshis::const_from_u64(v), m)
                .unwrap();
        }
        let rng = ChaCha20Rng::seed_from_u64(plan.seed);
        let rule = fixed::FeeRule::non_standard(Zatoshis::const_from_u64(fee));
        let PcztResult { pczt_parts, .. } = b.build_for_pczt(rng, &rule).unwrap();
        let pczt = Creator::build_from_parts(pczt_parts).unwrap();
        IoFinalizer::new(pczt)
            .finalize_io(ChaCha20Rng::seed_from_u64(plan.seed ^ 1))
            .unwrap()
    }
    fn check(
        &self,
        pczt: &Pczt,
        j: &mut SignerJournal,
    ) -> Result<zbond_gov_zcash::policy::Approved, PolicyError> {
        self.check_at(pczt, j, TIP)
    }
    fn check_at(
        &self,
        pczt: &Pczt,
        j: &mut SignerJournal,
        tip: u64,
    ) -> Result<zbond_gov_zcash::policy::Approved, PolicyError> {
        let ctx = PolicyCtx {
            chain_id: self.cid(),
            st: &self.st,
            treasury: &self.treasury,
            fee_max: 15_000,
            zc_tip: tip,
            branch_id: u32::from(zcash_protocol::consensus::BranchId::Nu6_3),
            max_expiry_delta: 40,
        };
        policy_check(&ctx, &PID, pczt, j)
    }
}

#[test]
fn honest_payout_is_approved_and_journaled() {
    let f = fx();
    let pczt = f.build(f.honest(1));
    let mut j = SignerJournal::in_memory();
    let a = f.check(&pczt, &mut j).expect("честная выплата");
    assert_eq!(a.fee, FEE);
    assert_eq!(j.get(&PID), Some(a.sighash));
    // Та же PCZT повторно (перезапуск подписи) — разрешена, sighash тот же.
    assert_eq!(f.check(&pczt, &mut j).unwrap().sighash, a.sighash);
}

#[test]
fn p10_second_different_pczt_is_refused() {
    let f = fx();
    let mut j = SignerJournal::in_memory();
    f.check(&f.build(f.honest(1)), &mut j).unwrap();
    // Вторая выплата того же решения (другая случайность → другой sighash) — двойная выплата (А-9.2).
    assert_eq!(
        f.check(&f.build(f.honest(2)), &mut j),
        Err(PolicyError::AlreadySigned)
    );
}

/// P10′ (А-16.2, А-17.6): решение, чья подписанная транзакция истекла не попав в цепочку, подписывается заново —
/// только после срока старой и только с теми же входами (тот же nullifier: в цепочку попадёт не больше одной).
#[test]
fn p10_resign_after_expiry_with_the_same_inputs() {
    let f = fx();
    let dir = std::env::temp_dir().join(format!("zbond-policy-resign-{}", std::process::id()));
    let _ = std::fs::remove_file(&dir);
    let mut j = SignerJournal::open(&dir).unwrap();
    let a = f.check(&f.build(f.honest(1)), &mut j).unwrap(); // expiry 1040
                                                             // новая сборка на высоту 1040 (expiry 1080), те же входы
    let again = f.build_full(f.honest(2), 1_040, f.note);
    assert_eq!(
        f.check_at(&again, &mut j, 1_039),
        Err(PolicyError::AlreadySigned),
        "старая ещё может попасть в блок 1040"
    );
    // другая заметка казны — другие входы: запрещено и после срока (иначе две выплаты)
    let rho = Rho::from_bytes(&[8; 32]).unwrap();
    let other = Note::from_parts(
        f.treasury.address_at(0u32, Scope::External),
        NoteValue::from_raw(BALANCE),
        rho,
        RandomSeed::from_bytes([0x5B; 32], &rho).unwrap(),
        NoteVersion::V3,
    )
    .unwrap();
    assert_eq!(
        f.check_at(&f.build_full(f.honest(3), 1_040, other), &mut j, 1_040),
        Err(PolicyError::AlreadySigned),
        "другие входы"
    );
    let b = f
        .check_at(&again, &mut j, 1_040)
        .expect("срок старой прошёл, входы те же");
    assert_ne!(a.sighash, b.sighash);
    assert_eq!(j.get(&PID), Some(b.sighash));
    // журнал после перезапуска помнит новую запись и снова держит правило
    drop(j);
    let mut j = SignerJournal::open(&dir).unwrap();
    assert_eq!(j.get(&PID), Some(b.sighash));
    assert_eq!(
        f.check_at(&f.build_full(f.honest(4), 1_041, f.note), &mut j, 1_041),
        Err(PolicyError::AlreadySigned),
        "вторая новая — до срока первой новой (1080)"
    );
    // старая строка журнала без метаданных (формат до P10′) повторной подписи не даёт
    let line = format!("{} {}\n", hex::encode(PID), hex::encode([0xAB; 32]));
    std::fs::write(&dir, line).unwrap();
    let mut j = SignerJournal::open(&dir).unwrap();
    assert_eq!(
        f.check_at(&again, &mut j, 1_040),
        Err(PolicyError::AlreadySigned)
    );
    // две строки с разными входами для одного решения — битый журнал
    let txt = std::fs::read_to_string(&dir).unwrap();
    std::fs::write(
        &dir,
        txt + &format!(
            "{} {} 1080 {}\n",
            hex::encode(PID),
            hex::encode([0xCD; 32]),
            hex::encode([1; 32])
        ),
    )
    .unwrap();
    assert!(SignerJournal::open(&dir).is_err());
    let _ = std::fs::remove_file(&dir);
}

#[test]
fn p10_journal_survives_restart() {
    let dir = std::env::temp_dir().join(format!("zbond-policy-{}", std::process::id()));
    let _ = std::fs::remove_file(&dir);
    let f = fx();
    let mut j = SignerJournal::open(&dir).unwrap();
    f.check(&f.build(f.honest(1)), &mut j).unwrap();
    drop(j);
    let mut j = SignerJournal::open(&dir).unwrap();
    assert_eq!(
        f.check(&f.build(f.honest(2)), &mut j),
        Err(PolicyError::AlreadySigned)
    );
    // Битый журнал — отказ открыть, а не «пустой журнал».
    std::fs::write(&dir, "zz\n").unwrap();
    assert!(SignerJournal::open(&dir).is_err());
    let _ = std::fs::remove_file(&dir);
}

#[test]
fn p1_not_approved_or_already_executed() {
    let mut f = fx();
    let pczt = f.build(f.honest(1));
    f.st.pending.get_mut(&PID).unwrap().status = 0;
    assert_eq!(
        f.check(&pczt, &mut SignerJournal::in_memory()),
        Err(PolicyError::NotApproved)
    );
    let ps = f.st.pending.get_mut(&PID).unwrap();
    ps.status = 1;
    ps.exec_ref = Some([0; 34]);
    assert_eq!(
        f.check(&pczt, &mut SignerJournal::in_memory()),
        Err(PolicyError::NotApproved)
    );
    f.st.pending.clear();
    assert_eq!(
        f.check(&pczt, &mut SignerJournal::in_memory()),
        Err(PolicyError::NotApproved)
    );
}

#[test]
fn p2_bad_recipient_encoding_or_treasury_itself() {
    let mut f = fx();
    let pczt = f.build(f.honest(1));
    f.st.pending.get_mut(&PID).unwrap().to = b"u1-bugbounty-recipient-MOCK".to_vec();
    assert_eq!(
        f.check(&pczt, &mut SignerJournal::in_memory()),
        Err(PolicyError::BadTo)
    );
    f.st.pending.get_mut(&PID).unwrap().to = f.change_addr().to_raw_address_bytes().to_vec();
    assert_eq!(
        f.check(&pczt, &mut SignerJournal::in_memory()),
        Err(PolicyError::BadTo)
    );
}

#[test]
fn p4_redacted_output_fields_are_refused() {
    // А-14.1: без recipient/value/rseed поля нельзя сверить с cmx — подписант не верит «на слово».
    let f = fx();
    let pczt = Redactor::new(f.build(f.honest(1)))
        .redact_ironwood_with(|mut r| r.redact_actions(|mut a| a.clear_output_recipient()))
        .finish();
    assert!(matches!(
        f.check(&pczt, &mut SignerJournal::in_memory()),
        Err(PolicyError::OutputUnverified(_))
    ));
}

#[test]
fn p5_extra_output_to_stranger() {
    let f = fx();
    let plan = Plan {
        outs: vec![
            (f.recipient, AMOUNT, f.payout_memo()),
            (f.stranger, 50_000, MemoBytes::empty()),
            (
                f.change_addr(),
                BALANCE - AMOUNT - 50_000 - 15_000,
                f.change_memo(),
            ),
        ],
        seed: 3,
    };
    assert!(matches!(
        f.check(&f.build(plan), &mut SignerJournal::in_memory()),
        Err(PolicyError::ForeignOutput(_))
    ));
}

#[test]
fn p6_wrong_amount_or_split_payout() {
    let f = fx();
    let plan = Plan {
        outs: vec![
            (f.recipient, AMOUNT + 1, f.payout_memo()),
            (f.change_addr(), BALANCE - AMOUNT - 1 - FEE, f.change_memo()),
        ],
        seed: 4,
    };
    assert_eq!(
        f.check(&f.build(plan), &mut SignerJournal::in_memory()),
        Err(PolicyError::Payout)
    );
    let plan = Plan {
        outs: vec![
            (f.recipient, AMOUNT, f.payout_memo()),
            (f.recipient, AMOUNT, f.payout_memo()),
            (
                f.change_addr(),
                BALANCE - 2 * AMOUNT - 15_000,
                f.change_memo(),
            ),
        ],
        seed: 5,
    };
    assert_eq!(
        f.check(&f.build(plan), &mut SignerJournal::in_memory()),
        Err(PolicyError::Payout)
    );
}

#[test]
fn p7_missing_change() {
    // Без сдачи `SpendExecuted` не по чему отметить → решение останется исполнимым (повторная выплата).
    let f = fx();
    let plan = Plan {
        outs: vec![(f.recipient, AMOUNT, f.payout_memo())],
        seed: 6,
    };
    // Остаток уходит в «комиссию» — но раньше срабатывает P7.
    let pczt = f.build(plan);
    assert_eq!(
        f.check(&pczt, &mut SignerJournal::in_memory()),
        Err(PolicyError::Change)
    );
}

#[test]
fn p8_wrong_memos_are_detected_by_re_encryption() {
    // А-14.2: memo не из proprietary, а из шифротекста.
    let f = fx();
    let plan = Plan {
        outs: vec![
            (f.recipient, AMOUNT, MemoBytes::empty()),
            (f.change_addr(), BALANCE - AMOUNT - FEE, f.change_memo()),
        ],
        seed: 7,
    };
    assert!(matches!(
        f.check(&f.build(plan), &mut SignerJournal::in_memory()),
        Err(PolicyError::Memo(_))
    ));
    let plan = Plan {
        outs: vec![
            (f.recipient, AMOUNT, f.payout_memo()),
            (f.change_addr(), BALANCE - AMOUNT - FEE, f.payout_memo()),
        ],
        seed: 8,
    };
    assert!(matches!(
        f.check(&f.build(plan), &mut SignerJournal::in_memory()),
        Err(PolicyError::Memo(_))
    ));
    // Подмена шифротекста на открытый memo (роль Redactor) тоже не проходит.
    let pczt = Redactor::new(f.build(f.honest(9)))
        .redact_ironwood_with(|mut r| {
            r.redact_actions(|mut a| a.replace_enc_ciphertext_with_memo_plaintext([0; 512]))
        })
        .finish();
    assert!(f.check(&pczt, &mut SignerJournal::in_memory()).is_err());
}

#[test]
fn p9_fee_above_fee_max() {
    let f = fx();
    let plan = Plan {
        outs: vec![
            (f.recipient, AMOUNT, f.payout_memo()),
            (f.change_addr(), BALANCE - AMOUNT - 100_000, f.change_memo()),
        ],
        seed: 10,
    };
    // Сборщик «съел» 100 000 зат в комиссию — выше fee_max = 15 000.
    let pczt = f.build(plan);
    assert_eq!(
        f.check(&pczt, &mut SignerJournal::in_memory()),
        Err(PolicyError::Fee)
    );
}

#[test]
fn p4_recipient_field_swapped_against_cmx() {
    // А-14.1: сборщик платит постороннему (cmx — на его адрес), а в поле `recipient` PCZT пишет адрес
    // получателя из решения. Sighash покрывает cmx, не поле — без P4 подписант одобрил бы кражу.
    let f = fx();
    let plan = Plan {
        outs: vec![
            (f.stranger, AMOUNT, f.payout_memo()),
            (f.change_addr(), BALANCE - AMOUNT - FEE, f.change_memo()),
        ],
        seed: 11,
    };
    let mut bytes = f.build(plan).serialize().unwrap();
    let (from, to) = (
        f.stranger.to_raw_address_bytes(),
        f.recipient.to_raw_address_bytes(),
    );
    let pos: Vec<usize> = bytes
        .windows(43)
        .enumerate()
        .filter(|(_, w)| *w == from)
        .map(|(i, _)| i)
        .collect();
    assert_eq!(
        pos.len(),
        1,
        "адрес постороннего встречается в PCZT ровно один раз (поле recipient выхода)"
    );
    bytes[pos[0]..pos[0] + 43].copy_from_slice(&to);
    let forged = Pczt::parse(&bytes).expect("подделка разбирается");
    assert!(matches!(
        f.check(&forged, &mut SignerJournal::in_memory()),
        Err(PolicyError::OutputUnverified(_))
    ));
}

#[test]
fn p11_expiry_and_branch() {
    let f = fx();
    let pczt = f.build(f.honest(12));
    let exp = u64::from(*pczt.global().expiry_height());
    let ctx = |tip: u64, branch: u32| PolicyCtx {
        chain_id: f.cid(),
        st: &f.st,
        treasury: &f.treasury,
        fee_max: 15_000,
        zc_tip: tip,
        branch_id: branch,
        max_expiry_delta: 40,
    };
    let nu = u32::from(zcash_protocol::consensus::BranchId::Nu6_3);
    let nu7 = u32::from(zcash_protocol::consensus::BranchId::Nu7);
    let chk = |c: PolicyCtx<'_>| policy_check(&c, &PID, &pczt, &mut SignerJournal::in_memory());
    assert!(
        chk(ctx(exp - 41, nu)).is_ok(),
        "срок ровно на пределе (цель = вершина + 1, +40)"
    );
    assert_eq!(
        chk(ctx(exp - 42, nu)),
        Err(PolicyError::Expiry),
        "слишком долгий срок жизни"
    );
    assert_eq!(chk(ctx(exp, nu)), Err(PolicyError::Expiry), "уже истекла");
    assert_eq!(
        chk(ctx(TIP, nu7)),
        Err(PolicyError::Expiry),
        "чужой branch ID"
    );
}
