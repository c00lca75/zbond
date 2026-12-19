//! Адаптер к Zcash-слою агента эскроу (`escrow-sdk/crates/zbond-zcash-tx`, контракт `zcash-tx-api.md`).

use crate::{Observed, TreasuryView, ViewError};
use zbond_zcash_tx::chain::ChainSource;
use zbond_zcash_tx::memo::{memo_from_hash, memo_hash, MemoHash, MEMO_LEN};
use zbond_zcash_tx::scan::Scanner;
use zbond_zcash_tx::TxError;

/// Казна, наблюдаемая сканером `zbond-zcash-tx` по IVK из genesis devnet.
pub struct EscrowView<S: ChainSource> {
    pub scanner: Scanner,
    pub source: S,
    /// Подтверждения для скана (слой v0.3: параметр; devnet — 2, основная сеть — `ZC_CONF` = 24).
    pub conf: u64,
}

fn conv(e: TxError) -> ViewError {
    match e {
        TxError::Reorg | TxError::ScanSource => ViewError::NotReady,
        other => ViewError::Source(other.to_string()),
    }
}

impl<S: ChainSource> TreasuryView for EscrowView<S> {
    fn tip(&self) -> Result<u64, ViewError> {
        self.source.tip().map_err(conv)
    }
    fn min_conf(&self) -> u64 {
        // Сканер слоя требует `to + conf ≤ tip`; Observer берёт max(своё conf, это).
        self.conf
    }
    fn outputs(&self, from: u64, to: u64) -> Result<Vec<Observed>, ViewError> {
        let ps = self
            .scanner
            .scan_confirmed(&self.source, from, to, self.conf)
            .map_err(conv)?;
        let mut out = Vec::with_capacity(ps.len());
        for p in ps {
            // Layer v0.3: memo comes from the scan itself (`full_tx(txid)` + decryption with the
            // real txid). No full transaction → `None` → the STF does not match the payment to any
            // message (it stays unused treasury income, never a fake fee).
            let memo_hash = p.memo_hash.map(|m| m.0);
            out.push(Observed {
                txid: p.txid,
                action_idx: p.action_idx,
                height: p.height,
                value: p.value,
                memo_hash,
                nullifier: p.nullifier,
            });
        }
        Ok(out)
    }
    fn is_spent(&self, nf: &[u8; 32]) -> Result<bool, ViewError> {
        self.source.nullifier_spent(nf).map_err(conv)
    }
}

/// memo платежа форума (FeePay/Payout/Change/Anchor) по конвенции слоя: `h ‖ 0^480`.
pub fn memo_for(h: [u8; 32]) -> [u8; MEMO_LEN] {
    memo_from_hash(&MemoHash(h))
}

/// Обратное: хэш форума из memo; чужой формат memo → `None` (не наш платёж).
pub fn hash_of(memo: &[u8; MEMO_LEN]) -> Option<[u8; 32]> {
    memo_hash(memo).ok().flatten().map(|m| m.0)
}
