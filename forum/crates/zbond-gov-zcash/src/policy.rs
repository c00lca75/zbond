//! `policy_check` — проверка PCZT выплаты казны подписантом перед подписью
//! (`docs/spec/state-transition/50-governance.md` §7.3; аудит А-9.2, А-14, А-15.8).
//!
//! Подписант не доверяет ни сборщику PCZT, ни статусу чужой ноды: состояние `st` он получает сам
//! воспроизведением журнала блоков. Поля выходов PCZT сверяются с `cmx` (его покрывает sighash),
//! memo — пересборкой шифротекста (ZIP-212: `esk` из `rseed`), `proprietary` не читается.

use orchard::keys::FullViewingKey;
use orchard::note::{Note, RandomSeed, Rho};
use orchard::note_encryption::{IronwoodDomain, IronwoodNoteEncryption};
use orchard::value::Sign;
use orchard::{Address, ValuePool};
use pczt::roles::signer::Signer;
use pczt::roles::verifier::{OrchardError, Verifier};
use pczt::Pczt;
use zbond_gov_core::memo;
use zbond_gov_core::State;
use zcash_note_encryption::Domain as _;
use zcash_protocol::PoolType;

use crate::escrow::memo_for;
pub use crate::journal::SignerJournal;

/// Причина отказа (коды §7.3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PolicyError {
    /// P1: нет `PendingSpend`, `status ≠ 1` или уже исполнено.
    NotApproved,
    /// P2: `to` — не 43-байтовый адрес Orchard/Ironwood либо адрес самой казны.
    BadTo,
    /// P3: в PCZT есть другие пулы или нет Ironwood-действий.
    Pool,
    /// P4: поля выхода отсутствуют или не дают `cmx` (индекс действия).
    OutputUnverified(usize),
    /// P5: выход с ненулевой суммой постороннему адресу.
    ForeignOutput(usize),
    /// P6: не ровно один выход получателю на `amount`.
    Payout,
    /// P7: не ровно один выход сдачи на адрес казны.
    Change,
    /// P8: memo выхода не совпало с ожидаемым (индекс действия).
    Memo(usize),
    /// P9: `value_sum` отрицателен или больше `fee_max`.
    Fee,
    /// P11: branch ID не текущий или `expiry_height` вне `(zc_tip, zc_tip + 1 + max_expiry_delta]` (А-16.2;
    /// срок ZIP-203 считается от целевой высоты `zc_tip + 1`).
    Expiry,
    /// P10: по предложению уже подписана другая PCZT.
    AlreadySigned,
    /// PCZT не разбирается / sighash не вычисляется.
    Malformed(String),
    /// Журнал подписанта не записан — подпись не выдаётся.
    Journal(String),
}

/// Контекст подписанта.
pub struct PolicyCtx<'a> {
    pub chain_id: [u8; 32],
    /// Состояние, воспроизведённое самим подписантом (А-15.8).
    pub st: &'a State,
    pub treasury: &'a FullViewingKey,
    pub fee_max: u64,
    /// Вершина Zcash, которую видит сам подписант, и branch ID действующего NU на ней.
    pub zc_tip: u64,
    pub branch_id: u32,
    /// Наибольший допустимый срок жизни транзакции от целевой высоты (ZIP-203); по умолчанию 40 блоков.
    pub max_expiry_delta: u64,
}

/// Одобренная PCZT: sighash для подписи (уже записан в журнал).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Approved {
    pub sighash: [u8; 32],
    pub payout_action: usize,
    pub change_action: usize,
    pub fee: u64,
}

/// Пересборка шифротекста выхода с ожидаемым memo (P8).
fn memo_matches(
    out: &orchard::pczt::Output,
    spend_nf: &orchard::note::Nullifier,
    memo: [u8; 512],
) -> bool {
    let (Some(recipient), Some(value), Some(rseed)) = (out.recipient(), out.value(), out.rseed())
    else {
        return false;
    };
    let rho = Rho::from_bytes(&spend_nf.to_bytes());
    let Some(rho) = Option::<Rho>::from(rho) else {
        return false;
    };
    let Some(rseed) = Option::<RandomSeed>::from(RandomSeed::from_bytes(*rseed.as_bytes(), &rho))
    else {
        return false;
    };
    let Some(note) = Option::<Note>::from(Note::from_parts(
        *recipient,
        *value,
        rho,
        rseed,
        *out.note_version(),
    )) else {
        return false;
    };
    let enc = IronwoodNoteEncryption::new(None, note, memo);
    let epk = IronwoodDomain::epk_bytes(enc.epk());
    let ct = enc.encrypt_note_plaintext();
    let tx = out.encrypted_note();
    epk.0 == tx.epk_bytes && ct.0[..] == tx.enc_ciphertext.0[..]
}

/// Проверка PCZT по §7.3. Успех — sighash, уже записанный в журнал.
pub fn policy_check(
    ctx: &PolicyCtx<'_>,
    proposal: &[u8; 32],
    pczt: &Pczt,
    journal: &mut SignerJournal,
) -> Result<Approved, PolicyError> {
    // P1
    let ps = ctx
        .st
        .pending
        .get(proposal)
        .ok_or(PolicyError::NotApproved)?;
    if ps.status != 1 || ps.exec_ref.is_some() {
        return Err(PolicyError::NotApproved);
    }
    // P2
    let to_raw: [u8; 43] = ps
        .to
        .as_slice()
        .try_into()
        .map_err(|_| PolicyError::BadTo)?;
    let to = Option::<Address>::from(Address::from_raw_address_bytes(&to_raw))
        .ok_or(PolicyError::BadTo)?;
    if ctx.treasury.scope_for_address(&to).is_some() {
        return Err(PolicyError::BadTo);
    }
    // P3
    if pczt.has_data_in_pool(PoolType::TRANSPARENT)
        || pczt.has_data_in_pool(PoolType::SAPLING)
        || pczt.has_data_in_pool(PoolType::ORCHARD)
        || !pczt.has_data_in_pool(PoolType::IRONWOOD)
    {
        return Err(PolicyError::Pool);
    }

    // P11 (А-16.2): удержанная или «вечная» PCZT не должна навсегда блокировать решение через P10.
    let gl = pczt.global();
    let exp = u64::from(*gl.expiry_height());
    if *gl.consensus_branch_id() != ctx.branch_id
        || exp <= ctx.zc_tip
        || exp > ctx.zc_tip + 1 + ctx.max_expiry_delta
    {
        return Err(PolicyError::Expiry);
    }

    let payout_memo = memo_for(memo::payout_to(&ctx.chain_id, proposal, ps.amount, &ps.to));
    let change_memo = memo_for(memo::change(&ctx.chain_id, proposal));
    let mut found: Result<(usize, usize, u64), PolicyError> = Err(PolicyError::Pool);
    let mut nf = [0u8; 32];
    Verifier::new(pczt.clone())
        .with_ironwood::<PolicyError, _>(|b| {
            found = check_bundle(ctx, b, &to, ps.amount, payout_memo, change_memo);
            nf = real_nullifiers(b);
            Ok(())
        })
        .map_err(|e: OrchardError<PolicyError>| PolicyError::Malformed(format!("{e:?}")))?;
    let (payout_action, change_action, fee) = found?;

    // v6 (NU7/NU8) has one shared shielded sighash; a v7 PCZT has none and is refused here (fail closed).
    let sighash = Signer::new(pczt.clone())
        .and_then(|s| s.shielded_sighash())
        .map_err(|e| PolicyError::Malformed(format!("{e:?}")))?;
    // P10, P10′ (А-16.2): другой sighash — только после истечения старой транзакции и с теми же входами
    let meta = crate::journal::SpendMeta { expiry: exp, nf };
    if !journal.may_sign(proposal, &sighash, &meta, ctx.zc_tip) {
        return Err(PolicyError::AlreadySigned);
    }
    journal
        .record_spend(*proposal, sighash, meta)
        .map_err(PolicyError::Journal)?;
    Ok(Approved {
        sighash,
        payout_action,
        change_action,
        fee,
    })
}

/// Хэш отсортированного множества nullifier'ов настоящих трат Ironwood (значение ≠ 0; нулевые — фиктивные траты,
/// у каждой сборки новые). Sighash покрывает nullifier'ы, а неверный nullifier не пройдёт доказательство, так что две
/// транзакции с одним `nf` не могут обе попасть в цепочку. Трата без значения считается настоящей (строже).
fn real_nullifiers(b: &orchard::pczt::Bundle) -> [u8; 32] {
    let mut nfs: Vec<[u8; 32]> = b
        .actions()
        .iter()
        .map(|a| a.spend())
        .filter(|sp| sp.value().is_none_or(|v| v.inner() != 0))
        .map(|sp| sp.nullifier().to_bytes())
        .collect();
    nfs.sort();
    let parts: Vec<&[u8]> = nfs.iter().map(|x| &x[..]).collect();
    zbond_gov_core::hash::h_parts("ZKF_SignerNf_v1", &parts)
}

fn check_bundle(
    ctx: &PolicyCtx<'_>,
    b: &orchard::pczt::Bundle,
    to: &Address,
    amount: u64,
    payout_memo: [u8; 512],
    change_memo: [u8; 512],
) -> Result<(usize, usize, u64), PolicyError> {
    if b.bundle_version().value_pool() != ValuePool::Ironwood {
        return Err(PolicyError::Pool);
    }
    let (mut payout, mut change) = (vec![], vec![]);
    for (i, a) in b.actions().iter().enumerate() {
        let out = a.output();
        // P4
        out.verify_note_commitment(a.spend())
            .map_err(|_| PolicyError::OutputUnverified(i))?;
        let (Some(rcpt), Some(value)) = (out.recipient(), out.value()) else {
            return Err(PolicyError::OutputUnverified(i));
        };
        if rcpt == to {
            payout.push((i, value.inner()));
        } else if ctx.treasury.scope_for_address(rcpt).is_some() {
            change.push(i);
        } else if value.inner() != 0 {
            return Err(PolicyError::ForeignOutput(i)); // P5
        }
    }
    // P6, P7
    let [(p, pv)] = payout[..] else {
        return Err(PolicyError::Payout);
    };
    if pv != amount {
        return Err(PolicyError::Payout);
    }
    let [c] = change[..] else {
        return Err(PolicyError::Change);
    };
    // P8
    let acts = b.actions();
    if !memo_matches(acts[p].output(), acts[p].spend().nullifier(), payout_memo) {
        return Err(PolicyError::Memo(p));
    }
    if !memo_matches(acts[c].output(), acts[c].spend().nullifier(), change_memo) {
        return Err(PolicyError::Memo(c));
    }
    // P9
    let (fee, sign) = b.value_sum().magnitude_sign();
    if matches!(sign, Sign::Negative) || fee > ctx.fee_max {
        return Err(PolicyError::Fee);
    }
    Ok((p, c, fee))
}
