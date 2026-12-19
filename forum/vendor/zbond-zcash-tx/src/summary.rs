//! Сводка PCZT для политики подписанта (запрос форума v0.3 п. 5).
//!
//! Подписант казны (правило «одна подпись на решение», А-9.2) сверяет PCZT байт в байт
//! с исполнимым `PendingSpend`: получатели, суммы, memo. Сводка — то, что видит политика;
//! сырой PCZT политике не отдаётся.

use crate::Zat;
use crate::error::TxError;
use crate::memo::MemoHash;

use pczt::Pczt;

/// Одна трата: nullifier входа и его сумма (если раскрыта участнику).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SummarySpend {
    pub nullifier: [u8; 32],
    pub value: Option<Zat>,
}

/// Один выход: сырой адрес (43 Б UA), сумма, memo по конвенции.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SummaryOutput {
    /// Сырой Orchard-адрес (43 Б) — потребитель сравнивает с адресом `PendingSpend`.
    pub recipient: Option<[u8; 43]>,
    pub value: Option<Zat>,
    /// memo из `user_address`/шифротекста не восстанавливается на этом уровне:
    /// `Some` — если билдер положил хэш в `proprietary["zbond_memo_hash"]`
    /// (делает [`crate::plan`] при сборке), иначе `None` (memo видит только получатель).
    pub memo_hash: Option<MemoHash>,
}

/// Сводка PCZT для политики подписанта.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PcztSummary {
    pub spends: Vec<SummarySpend>,
    pub outputs: Vec<SummaryOutput>,
    /// `valueBalance` Ironwood-компоненты: траты − выходы = комиссия (+ сдача уходит
    /// отдельным выходом, поэтому остаток здесь — только комиссия).
    pub fee: Zat,
}

/// Собрать сводку из Ironwood-компоненты PCZT.
pub fn summarize(pczt: &Pczt) -> Result<PcztSummary, TxError> {
    let bundle = pczt.ironwood();
    let mut spends = Vec::new();
    let mut outputs = Vec::new();
    for a in bundle.actions().iter() {
        let spend = a.spend();
        // value у Spend — redactable-поле (раскрывает сумму казны всем подписантам);
        // для политики достаточно nullifier (совпадение с PendingSpend по nullifier'ам).
        let _ = spend;
        spends.push(SummarySpend {
            nullifier: *a.spend().nullifier(),
            value: None, // [ограничение pczt]: value в Spend не раскрывается Signer'у
        });
        let out = a.output();
        // memo_hash билдер кладёт в proprietary (zbond_memo_hash) — политика сверяет
        // без расшифровки (расшифровку memo делает получатель своим сканом).
        let memo_hash = out
            .proprietary()
            .get("zbond_memo_hash")
            .and_then(|b| b.first_chunk::<32>().map(|h| MemoHash(*h)));
        outputs.push(SummaryOutput {
            recipient: *out.recipient(),
            value: *out.value(),
            memo_hash,
        });
    }
    // value_sum: (абсолютное значение, знак positive) — траты − выходы; для казны = комиссия.
    let (sum, positive) = bundle.value_sum();
    let fee = if *positive { 0 } else { *sum };
    Ok(PcztSummary {
        spends,
        outputs,
        fee,
    })
}
