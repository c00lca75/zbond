//! Источники данных цепочки: трейт + реализации.
//!
//! Основной путь демо — [`LightwalletdSource`] (gRPC testnet, к 15.12); запасной —
//! `ZebradRpcSource` (к 18.12, запасная подача). Для unit-тестов — [`MockSource`].

use crate::BRANCH_ID_NU7;
use crate::error::TxError;

/// txid (SHA-256d в Bitcoin-кодировке; здесь — непрозрачные 32 байта).
pub type Txid = [u8; 32];
/// Nullifier заметки (32 байта) — ключ проверки «не потрачено».
pub type Nullifier = [u8; 32];

/// Пул, в котором лежит заметка/выход.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pool {
    /// Ironwood (ZIP-2005, lead byte `0x03`) — целевой пул EP-1 и казны.
    Ironwood,
    /// Orchard — только для чтения истории; новые платежи с NU6.3 идут в Ironwood.
    Orchard,
}

/// Сырое Ironwood-действие в компактной форме — ровно то, что отдаёт lightwalletd
/// (ZIP-307): nullifier, cmx, ephemeralKey и первые 52 Б шифротекста. Расшифровка —
/// задача [`crate::scan::Scanner`] (trial decryption по IVK).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct RawCompactAction {
    /// txid транзакции, содержащей действие (lightwalletd отдаёт по транзакциям) —
    /// запрос форума v0.3 п. 2: настоящий txid, не заглушка.
    pub txid: Txid,
    pub nullifier: Nullifier,
    pub cmx: [u8; 32],
    pub ephemeral_key: [u8; 32],
    pub enc_ciphertext: [u8; 52],
}

/// Компактный блок — то, что отдаёт источник скану (lightwalletd: ZIP-307/CompactBlock;
/// Mock: действия, зашифрованные тестовым шифровальщиком orchard).
#[derive(Clone, Debug, Default)]
pub struct CompactBlock {
    pub height: u64,
    pub ironwood_actions: Vec<RawCompactAction>,
    /// Хэш ветки (для детекта reorg): хэш блока Zcash.
    pub branch_hash: [u8; 32],
}

/// Источник данных цепочки (`spec/zcash-tx-api.md` §7).
pub trait ChainSource {
    /// Текущая высота (tip).
    fn tip(&self) -> Result<u64, TxError>;
    /// Диапазон включительно; `from..=to`.
    fn compact_blocks(&self, from: u64, to: u64) -> Result<Vec<CompactBlock>, TxError>;
    /// Вещание tx v6 (байты после `finalize`).
    fn broadcast(&self, tx: &[u8]) -> Result<Txid, TxError>;
    /// Корень дерева заметок Ironwood на высоте (для witness/anchor при сборке).
    fn anchor_at(&self, height: u64) -> Result<[u8; 32], TxError>;
    /// Отмечен ли nullifier как потраченный (nullifier set цепочки).
    fn nullifier_spent(&self, nf: &Nullifier) -> Result<bool, TxError>;
    /// Полные байты транзакции (для расшифровки memo: компакт-скан несёт только 52 Б).
    fn full_tx(&self, txid: &Txid) -> Result<Option<Vec<u8>>, TxError>;
}

/// Замоканный источник для unit-тестов: блоки и потраченные nullifier задаются вручную.
///
/// `branch_hash` блоков — байты `height` в LE; reorg моделируется заменой блока с тем же
/// `height`, но другим хэшем (тест `scan_reorg`).
#[derive(Default)]
pub struct MockSource {
    blocks: std::collections::BTreeMap<u64, CompactBlock>,
    spent: std::collections::HashSet<Nullifier>,
    full_txs: std::collections::BTreeMap<Txid, Vec<u8>>,
    tip_override: Option<u64>,
    pub broadcast_log: std::cell::RefCell<Vec<Vec<u8>>>,
}

impl MockSource {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push_block(&mut self, b: CompactBlock) {
        self.blocks.insert(b.height, b);
    }

    pub fn put_full_tx(&mut self, txid: Txid, raw: Vec<u8>) {
        self.full_txs.insert(txid, raw);
    }

    pub fn mark_spent(&mut self, nf: Nullifier) {
        self.spent.insert(nf);
    }

    pub fn set_tip(&mut self, tip: u64) {
        self.tip_override = Some(tip);
    }
}

impl ChainSource for MockSource {
    fn tip(&self) -> Result<u64, TxError> {
        Ok(self
            .tip_override
            .unwrap_or_else(|| self.blocks.keys().next_back().copied().unwrap_or(0)))
    }

    fn compact_blocks(&self, from: u64, to: u64) -> Result<Vec<CompactBlock>, TxError> {
        if from > to {
            return Err(TxError::ScanSource);
        }
        // reorg-детект: в диапазоне есть «дырка» — источник неполон, скан обязан остановиться.
        let mut out = Vec::new();
        for h in from..=to {
            match self.blocks.get(&h) {
                Some(b) => out.push(b.clone()),
                None => return Err(TxError::ScanSource),
            }
        }
        Ok(out)
    }

    fn broadcast(&self, tx: &[u8]) -> Result<Txid, TxError> {
        // Mock «принимает всё»: txid = BLAKE2b-подобный суррогат — первые 32 байта tx.
        let mut txid = [0u8; 32];
        let n = tx.len().min(32);
        txid[..n].copy_from_slice(&tx[..n]);
        self.broadcast_log.borrow_mut().push(tx.to_vec());
        Ok(txid)
    }

    fn anchor_at(&self, height: u64) -> Result<[u8; 32], TxError> {
        self.blocks
            .get(&height)
            .map(|b| b.branch_hash)
            .ok_or(TxError::ScanSource)
    }

    fn nullifier_spent(&self, nf: &Nullifier) -> Result<bool, TxError> {
        Ok(self.spent.contains(nf))
    }

    fn full_tx(&self, txid: &Txid) -> Result<Option<Vec<u8>>, TxError> {
        Ok(self.full_txs.get(txid).cloned())
    }
}

/// Константа для проверок ветки: транзакцииMust быть под branch NU7 (см. [`crate::BRANCH_ID_NU7`]).
pub const EXPECTED_BRANCH: u32 = BRANCH_ID_NU7;
