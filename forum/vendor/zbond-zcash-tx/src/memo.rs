//! Memo-конвенция: в memo-поле заметки кладётся **только 32-байтный хэш**, остальное — нули.
//!
//! Инвариант 9 (HNDL/приватность) и D-64: в memo Zcash — только хэши и указатели, никакого
//! открытого текста. Потребитель (форум) сам считает хэш — от `canonical(state_root)` (якорь)
//! или `canonical(сообщения)` (плата за голос); крейт хэши не считает и не проверяет содержание.

use crate::error::TxError;

/// Длина memo-поля заметки (ZIP-2005 / Ironwood note plaintext).
pub const MEMO_LEN: usize = 512;

/// BLAKE2b-256 хэш, который потребитель кладёт в memo.
///
/// *Планируется*: заменить на тип из `blake2b_simd` с персонализацией потребителя — крейт
/// намеренно не фиксирует функцию хэширования, чтобы форум и эскроу считали по своим правилам.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub struct MemoHash(pub [u8; 32]);

impl MemoHash {
    pub fn from_bytes(b: &[u8]) -> Result<Self, TxError> {
        let arr: [u8; 32] = b.try_into().map_err(|_| TxError::Decode)?;
        Ok(MemoHash(arr))
    }
}

/// Собрать memo: `hash ‖ 0x00 × (512 − 32)`.
pub fn memo_from_hash(h: &MemoHash) -> [u8; MEMO_LEN] {
    let mut memo = [0u8; MEMO_LEN];
    memo[..32].copy_from_slice(&h.0);
    memo
}

/// Разобрать memo по конвенции.
///
/// * `None` — memo пустое (все нули): платёж «без хэша» (например, faucet без memo).
/// * `Some(hash)` — первые 32 байта; **хвост обязан быть нулевым**, иначе [`TxError::MemoTail`]
///   на стороне вызывающего: чужой memo-формат не должен молча выглядеть как наш хэш.
pub fn memo_hash(memo: &[u8; MEMO_LEN]) -> Result<Option<MemoHash>, TxError> {
    if memo.iter().all(|b| *b == 0) {
        return Ok(None);
    }
    if memo[32..].iter().any(|b| *b != 0) {
        return Err(TxError::MemoTail);
    }
    Ok(Some(MemoHash(memo[..32].try_into().expect("32 bytes"))))
}

/// Проверить, что пользовательский memo удовлетворяет конвенции (для `plan`/`Payment`).
pub fn validate_memo(memo: &[u8]) -> Result<(), TxError> {
    if memo.len() > MEMO_LEN {
        return Err(TxError::MemoTail);
    }
    if memo.len() > 32 && memo[32..].iter().any(|b| *b != 0) {
        return Err(TxError::MemoTail);
    }
    Ok(())
}
