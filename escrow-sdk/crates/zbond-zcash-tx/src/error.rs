//! Ошибки слоя транзакций. Тексты не содержат секретов (аналог `zbond-escrow-adaptor::Error`).

use thiserror::Error;

/// Коды соответствуют `spec/zcash-tx-api.md` §4.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum TxError {
    /// Источник данных недоступен (lightwalletd/zebra) или вернул мусор.
    #[error("chain source unavailable or malformed")]
    ScanSource,
    /// Ветку Zcash сменили под курсором скана — курсор сбрасывается, скан перезапускается.
    #[error("reorg under scan cursor")]
    Reorg,
    /// Баланса казны/сделки не хватает на платежи + комиссию.
    #[error("insufficient funds")]
    Funds,
    /// Комиссия меньше ZIP-317 для числа Actions.
    #[error("fee below ZIP-317 minimum")]
    Fee,
    /// Долей подписей меньше порога t.
    #[error("not enough signature shares for threshold")]
    Threshold,
    /// Повторное использование nonce подписи (А-1.4: nonce только в памяти).
    #[error("signing nonce reuse")]
    NonceReuse,
    /// memo не по конвенции (хвост не нулевой или длина ≠ 512).
    #[error("memo does not follow the hash convention")]
    MemoTail,
    /// `nExpiryHeight` уже в прошлом — транзакция не будет mined (ZIP-203).
    #[error("expiry height in the past")]
    ExpiryPast,
    /// Транзакция не под branch NU7 (sighash привязан к branch ID).
    #[error("transaction is not bound to the NU7 consensus branch")]
    Branch,
    /// Расхождение PCZT между подписантами (sighash разошёлся).
    #[error("PCZT mismatch between signers")]
    PcztMismatch,
    /// Крейт доказательств недоступен/ошибка Halo2.
    #[error("prover unavailable or failed")]
    Prover,
    /// Каноническое декодирование не удалось.
    #[error("decode failed")]
    Decode,
    /// Целочисленное переполнение или выход за MAX_MONEY.
    #[error("integer overflow or out of range")]
    Overflow,
    /// Ошибка FROST (DKG/раунды/агрегация).
    #[error("FROST: {0}")]
    Frost(String),
}
