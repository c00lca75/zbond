//! Приём платежей: скан диапазона блоков по IVK казны/сделки.
//!
//! Trial decryption Ironwood-Actions (`orchard`, домен `IronwoodDomain`, note plaintext V3
//! / ZIP-2005, lead byte `0x03`): компакт-действие несёт 52 Б шифротекста — достаточно для
//! нахождения «своего» платежа (значение, получатель, nullifier). **Memo приходит только с
//! полной транзакцией** (`ChainSource::full_tx`): компакта для memo не хватает по ZIP-307 —
//! поправка к контракту §3 (v0.1.1, на утверждении оператора).
//!
//! Правила вокруг расшифровки: подтверждённость (`zc_conf`), reorg-детект, проверка
//! «не потрачено», сверка по `cmx` (partitioning oracle — спец. §8 п. 3) — orchard-расшифровка
//! сверяет cmx внутри.

use crate::Zat;
use crate::chain::{ChainSource, Nullifier, Txid};
use crate::error::TxError;
use crate::keys::Ivk;
use crate::memo::{MemoHash, memo_hash};

use zcash_note_encryption::{EphemeralKeyBytes, try_compact_note_decryption, try_note_decryption};

/// Подтверждений ждём для зачёта платежа (GP §2 `zc_conf`; func-B).
pub const ZC_CONF: u64 = 24;

pub struct Scanner {
    /// Подготовленный IVK казны/сделки (trial decryption).
    pub ivk: Ivk,
}

impl Scanner {
    pub fn new(ivk: Ivk) -> Self {
        Self { ivk }
    }

    /// Скан диапазона `[from, to]` **подтверждённых** блоков:
    /// `to + ZC_CONF ≤ tip`, иначе платежи ещё не подтверждены → [`TxError::Reorg`]
    /// (потребитель сдвигает курсор).
    ///
    /// Идемпотентно: потребитель ведёт курсор. Каждый Ironwood-Action пробуется одним IVK;
    /// чужие действия отбрасываются внутри `try_compact_note_decryption` (constant-time).
    pub fn scan_confirmed<S: ChainSource>(
        &self,
        source: &S,
        from: u64,
        to: u64,
        conf: u64,
    ) -> Result<Vec<ConfirmedPayment>, TxError> {
        let tip = source.tip()?;
        let confirmed_to = tip.checked_sub(conf).ok_or(TxError::ScanSource)?;
        if to > confirmed_to {
            return Err(TxError::Reorg);
        }
        let mut out = Vec::new();
        for b in source.compact_blocks(from, to)? {
            for (action_idx, a) in b.ironwood_actions.iter().enumerate() {
                // Неканонические поля → действие «нет» (расшифровка всё равно не удастся).
                let Some(nf) = orchard::note::Nullifier::from_bytes(&a.nullifier).into() else {
                    continue;
                };
                let Some(cmx) = orchard::note::ExtractedNoteCommitment::from_bytes(&a.cmx).into()
                else {
                    continue;
                };
                let action = orchard::note_encryption::CompactAction::from_parts(
                    nf,
                    cmx,
                    EphemeralKeyBytes(a.ephemeral_key),
                    a.enc_ciphertext,
                );
                let domain = orchard::note_encryption::IronwoodDomain::for_compact_action(&action);
                if let Some((note, _recipient)) =
                    try_compact_note_decryption(&domain, &self.ivk.0.prepare(), &action)
                {
                    let mut payment = ConfirmedPayment {
                        txid: a.txid,
                        action_idx: u16::try_from(action_idx).map_err(|_| TxError::Decode)?,
                        height: b.height,
                        value: u64::from(note.value().inner()),
                        nullifier: a.nullifier,
                        memo_hash: None,
                    };
                    // memo из полной транзакции, если источник её отдаёт (запрос v0.3 п. 1)
                    if let Some(tx_bytes) = source.full_tx(&a.txid)? {
                        payment.memo_hash = self.parse_and_decrypt_memo(&tx_bytes, &payment)?;
                    }
                    out.push(payment);
                }
            }
        }
        Ok(out)
    }

    /// Не потрачена ли заметка платежа (защита от двойного зачёта платы).
    pub fn is_spent<S: ChainSource>(
        &self,
        source: &S,
        p: &ConfirmedPayment,
    ) -> Result<bool, TxError> {
        source.nullifier_spent(&p.nullifier)
    }

    /// Расшифровать memo из **полного** действия транзакции (после `full_tx`).
    ///
    /// memo по конвенции — 32-байтный хэш + нули (инв. 9); чужой memo-формат (хвост не
    /// нулевой) даёт `None`, а не ошибку: это не наш платёж с хэшем.
    pub fn decrypt_memo_in_action<T>(
        &self,
        action: &orchard::Action<T>,
    ) -> Result<Option<MemoHash>, TxError> {
        let domain = orchard::note_encryption::IronwoodDomain::for_action(action);
        match try_note_decryption(&domain, &self.ivk.0.prepare(), action) {
            Some((_note, _recipient, memo)) => Ok(memo_hash(&memo).unwrap_or(None)),
            None => Ok(None),
        }
    }

    /// Парсинг полной транзакции tx v6 (branch NU7) и расшифровка memo действия
    /// [`ConfirmedPayment`] (по txid, индексу и nullifier — защита от рассинхрона).
    pub fn parse_and_decrypt_memo(
        &self,
        tx_bytes: &[u8],
        payment: &ConfirmedPayment,
    ) -> Result<Option<MemoHash>, TxError> {
        use zcash_primitives::transaction::Transaction;
        let tx = Transaction::read(tx_bytes, zcash_protocol::consensus::BranchId::Nu7)
            .map_err(|_| TxError::Decode)?;
        if tx.txid().as_ref() != &payment.txid {
            return Err(TxError::Decode);
        }
        let bundle = tx.ironwood_bundle().ok_or(TxError::Decode)?;
        let action = bundle
            .actions()
            .get(usize::from(payment.action_idx))
            .ok_or(TxError::Decode)?;
        if action.nullifier().to_bytes() != payment.nullifier {
            return Err(TxError::Decode);
        }
        self.decrypt_memo_in_action(action)
    }
}

/// Платёж, зачтённый потребителем (форум/эскроу) после сверки memo.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ConfirmedPayment {
    pub txid: Txid,
    pub action_idx: u16,
    pub height: u64,
    pub value: Zat,
    pub nullifier: Nullifier,
    /// `None` — memo ещё не извлечено (нужна полная транзакция) или платёж без memo.
    pub memo_hash: Option<MemoHash>,
}

impl ConfirmedPayment {
    /// Сверка memo с ожидаемым хэшем (плата за конкретное сообщение/предложение).
    /// Потребитель сам считает ожидаемый хэш — по своему канону (инв. 9).
    pub fn memo_matches(&self, expected: &MemoHash) -> bool {
        self.memo_hash.as_ref() == Some(expected)
    }
}
