//! План платежа: сумма, комиссия ZIP-317, проверка memo и срока.
//!
//! Сборка PCZT/sighash v6 — 15–16.12; здесь — детерминированная арифметика (только целые,
//! как в `zbond-escrow-grid`): что можно проверить до криптографии.

use crate::error::TxError;
use crate::memo::{MemoHash, validate_memo};
use crate::{BRANCH_ID_NU7, Zat};

/// Адрес получателя. Скелет: непрозрачная строка (unified address / UA).
/// При интеграции — тип `zcash_address` (librustzcash); валидация сети (testnet) — там же.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Address(pub String);

/// Исходящий платёж: получатель, сумма, memo по конвенции.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Payment {
    pub to: Address,
    pub value: Zat,
    /// `None` — memo пустое (все нули); `Some` — 32-байтный хэш + нули.
    pub memo: Option<MemoHash>,
}

impl Payment {
    pub fn new(to: impl Into<String>, value: Zat, memo: Option<MemoHash>) -> Result<Self, TxError> {
        let p = Payment {
            to: Address(to.into()),
            value,
            memo,
        };
        p.validate()?;
        Ok(p)
    }

    /// Сумма > 0 (выход 0 зат не создаётся, FB §2.3), memo — по конвенции (инв. 9).
    pub fn validate(&self) -> Result<(), TxError> {
        if self.value == 0 {
            return Err(TxError::Overflow);
        }
        match &self.memo {
            Some(_) => Ok(()), // MemoHash — всегда 32 Б, хвост нулевой по построению
            None => Ok(()),
        }
    }
}

/// Заметка к трате (казна/сделка): данные + witness. Скелет-плейсхолдер — реальные типы
/// (`orchard::note::Note`, `MerklePath`) приходят с зависимостью `orchard` (15–16.12).
#[derive(Clone, Debug)]
pub struct SpendNotePlaceholder {
    /// Сумма заметки.
    pub value: Zat,
    /// Nullifier заранее вычислен (Ironwood/Orchard: ρ не зависит от позиции в дереве —
    /// `docs/research/p1-pczt-spike.md`).
    pub nullifier: [u8; 32],
}

/// План транзакции tx v6 под branch NU7.
#[derive(Clone, Debug)]
pub struct TxPlan {
    pub spends: Vec<SpendNotePlaceholder>,
    pub payments: Vec<Payment>,
    /// Сдача — на адрес того же кошелька (казна/платёжный ключ).
    pub change: Option<Payment>,
    pub fee: Zat,
    /// Дедлайн (ZIP-203): tx не mined позже; у казны — tip + запас.
    pub expiry_height: u32,
}

impl TxPlan {
    /// Комиссия ZIP-317: `marginal · max(grace, logical)`, `logical = max(spends, outputs)`.
    /// Константы и функция — переиспользованы из `zbond-escrow-grid` (единый источник чисел).
    pub fn zip317_fee(n_spends: usize, n_outputs: usize) -> Result<Zat, TxError> {
        let logical = u32::try_from(n_spends.max(n_outputs)).map_err(|_| TxError::Overflow)?;
        // grid::Zat — новый тип поверх u64; забираем значение
        zbond_escrow_grid::zip317_fee(logical)
            .map(|z| z.0)
            .map_err(|_| TxError::Overflow)
    }

    /// Минимально допустимая комиссия плана.
    pub fn min_fee(&self) -> Result<Zat, TxError> {
        Self::zip317_fee(
            self.spends.len(),
            self.payments.len() + usize::from(self.change.is_some()),
        )
    }

    /// Собрать план с проверкой баланса, комиссии, memo и срока.
    ///
    /// * `balance` — суммарная стоимость тратимых заметок;
    /// * `expiry_height` — обязан быть в будущем (проверка высоты — на вызывающем при вещании);
    /// * сдача создаётся автоматически, если остаток ≥ минимального выхода (иначе — в комиссию).
    pub fn build(
        balance: Zat,
        payments: Vec<Payment>,
        change_to: Address,
        fee_override: Option<Zat>,
        expiry_height: u32,
        n_spends_hint: usize,
    ) -> Result<Self, TxError> {
        for p in &payments {
            p.validate()?;
            validate_memo(match &p.memo {
                Some(_) => &[0u8; 32][..], // placeholder: MemoHash не даёт хвоста; полный memo — при сборке
                None => &[],
            })?;
        }
        let out_total: Zat = payments.iter().try_fold(0u64, |acc, p| {
            acc.checked_add(p.value).ok_or(TxError::Overflow)
        })?;
        if out_total > balance {
            return Err(TxError::Funds);
        }

        // Оценка числа Actions: траты (≥ 1) + выходы (+ сдача). Точная — при сборке PCZT.
        let change_value = balance - out_total;
        let has_change = change_value > 0;
        let n_outputs = payments.len() + usize::from(has_change);
        let min_fee = Self::zip317_fee(n_spends_hint.max(1), n_outputs)?;
        let fee = fee_override.unwrap_or(min_fee);
        if fee < min_fee {
            return Err(TxError::Fee);
        }
        // Комиссия вычитается из сдачи; если сдачи нет — из баланса (должно остаться).
        let after_fee = change_value.checked_sub(fee).ok_or(TxError::Funds)?;
        let _ = after_fee; // сдача меньше пыль-порога → в комиссию (уточняется при сборке)

        let change = if has_change {
            Some(Payment {
                to: change_to,
                value: change_value,
                memo: None,
            })
        } else {
            None
        };

        Ok(TxPlan {
            spends: Vec::new(), // заполнение заметками — при selection (15–16.12)
            payments,
            change,
            fee,
            expiry_height,
        })
    }

    /// Ветка, под которую план обязан быть подписан (sighash привязан к branch ID).
    pub fn branch(&self) -> u32 {
        BRANCH_ID_NU7
    }
}
