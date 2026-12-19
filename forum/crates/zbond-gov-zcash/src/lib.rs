//! Связка среза управления форума с Zcash-слоем агента эскроу.
//!
//! Функция перехода (`zbond-gov-core`) сети не видит: данные Zcash приходят в заголовке блока devnet
//! (`zc_tip`, `zc_in`, `zc_spent`, STF-50G §4.2). Этот крейт:
//! - [`TreasuryView`] — нейтральный интерфейс наблюдения адреса казны (скан IVK + множество nullifier);
//! - [`MockView`] — детерминированная реализация для devnet и тестов (без сети);
//! - `EscrowView` (фича `escrow`) — адаптер к `zbond_zcash_tx::scan::Scanner` + `ChainSource` агента эскроу;
//! - [`Observer`] — лидер строит поля заголовка; валидатор сверяет чужой заголовок своим сканом (аудит А-9.1).

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};
use zbond_gov_core::ZcIn;

#[cfg(feature = "escrow")]
pub mod escrow;
pub mod journal;
#[cfg(feature = "escrow")]
pub mod policy;

/// Выход на адрес казны, найденный сканом IVK.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Observed {
    pub txid: [u8; 32],
    pub action_idx: u16,
    pub height: u64,
    pub value: u64,
    /// `Some(h)` только для memo вида `h ‖ 0^480` (контракт `zcash-tx-api.md` §2).
    pub memo_hash: Option<[u8; 32]>,
    pub nullifier: [u8; 32],
}

impl Observed {
    pub fn zk(&self) -> [u8; 34] {
        zbond_gov_core::stf::zk(&self.txid, self.action_idx)
    }
    pub fn to_zc_in(&self) -> ZcIn {
        ZcIn {
            txid: self.txid,
            action_idx: self.action_idx as u64,
            height: self.height,
            value: self.value,
            memo_hash: self.memo_hash,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ViewError {
    /// Источник ещё не дошёл до нужной высоты / дырка / reorg — повторить позже.
    NotReady,
    /// Ошибка источника (сеть, разбор).
    Source(String),
}

/// Наблюдение адреса казны.
pub trait TreasuryView {
    /// Высота Zcash, до которой источник видит цепочку.
    fn tip(&self) -> Result<u64, ViewError>;
    /// Наименьшее число подтверждений, которое требует сам источник (у `zbond-zcash-tx` — `ZC_CONF` = 24).
    fn min_conf(&self) -> u64;
    /// Выходы на казну в блоках `[from, to]` включительно.
    fn outputs(&self, from: u64, to: u64) -> Result<Vec<Observed>, ViewError>;
    /// Потрачен ли выход (nullifier в цепочке).
    fn is_spent(&self, nullifier: &[u8; 32]) -> Result<bool, ViewError>;
}

/// Ссылка и `Box` на наблюдение — тоже наблюдение (devnet выбирает мок или настоящий источник во время работы:
/// `&dyn TreasuryView`).
impl<T: TreasuryView + ?Sized> TreasuryView for &T {
    fn tip(&self) -> Result<u64, ViewError> {
        (**self).tip()
    }
    fn min_conf(&self) -> u64 {
        (**self).min_conf()
    }
    fn outputs(&self, from: u64, to: u64) -> Result<Vec<Observed>, ViewError> {
        (**self).outputs(from, to)
    }
    fn is_spent(&self, nullifier: &[u8; 32]) -> Result<bool, ViewError> {
        (**self).is_spent(nullifier)
    }
}

impl<T: TreasuryView + ?Sized> TreasuryView for Box<T> {
    fn tip(&self) -> Result<u64, ViewError> {
        (**self).tip()
    }
    fn min_conf(&self) -> u64 {
        (**self).min_conf()
    }
    fn outputs(&self, from: u64, to: u64) -> Result<Vec<Observed>, ViewError> {
        (**self).outputs(from, to)
    }
    fn is_spent(&self, nullifier: &[u8; 32]) -> Result<bool, ViewError> {
        (**self).is_spent(nullifier)
    }
}

/// Поля заголовка блока devnet, относящиеся к Zcash.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ZcFields {
    pub zc_tip: u64,
    pub zc_in: Vec<ZcIn>,
    pub zc_spent: Vec<([u8; 32], u16)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HeaderMismatch {
    View(ViewError),
    TipAhead {
        claimed: u64,
        seen: u64,
    },
    /// Выход в `zc_in`, которого нет в своём скане (выдуман или искажён).
    UnknownOutput([u8; 34]),
    /// Свой скан нашёл выход, которого лидер не включил (цензура платежа).
    Omitted([u8; 34]),
    /// `zc_spent` на выход, который не отслеживается или не потрачен.
    NotSpent([u8; 34]),
}

/// Наблюдатель казны: курсор скана и nullifier отслеживаемых непотраченных выходов.
/// Один на узел; его состояние восстанавливается сканом с высоты genesis devnet.
#[derive(Clone, Debug, Default)]
pub struct Observer {
    /// Следующая высота Zcash для скана.
    pub cursor: u64,
    /// zk → nullifier выходов, принятых в блоки и ещё не помеченных потраченными.
    pub unspent: BTreeMap<[u8; 34], [u8; 32]>,
}

impl Observer {
    pub fn new(start_height: u64) -> Self {
        Self {
            cursor: start_height,
            unspent: BTreeMap::new(),
        }
    }

    fn range(&self, view: &impl TreasuryView, zc_tip: u64, conf: u64) -> Option<(u64, u64)> {
        let conf = conf.max(view.min_conf());
        let to = zc_tip.checked_sub(conf)?;
        (to >= self.cursor).then_some((self.cursor, to))
    }

    fn scan(
        &self,
        view: &impl TreasuryView,
        zc_tip: u64,
        conf: u64,
    ) -> Result<Vec<Observed>, ViewError> {
        let mut out = match self.range(view, zc_tip, conf) {
            Some((a, b)) => view.outputs(a, b)?,
            None => vec![],
        };
        out.sort_by_key(|o| o.zk());
        out.dedup_by_key(|o| o.zk());
        Ok(out)
    }

    /// Лидер: поля заголовка следующего блока. Состояние не меняется — см. [`Observer::accept`].
    pub fn propose(
        &self,
        view: &impl TreasuryView,
        conf: u64,
    ) -> Result<(ZcFields, Vec<Observed>), ViewError> {
        let zc_tip = view.tip()?;
        let found = self.scan(view, zc_tip, conf)?;
        let mut zc_spent = Vec::new();
        let fresh: BTreeMap<_, _> = found.iter().map(|o| (o.zk(), o.nullifier)).collect();
        for (zk, nf) in self.unspent.iter().chain(fresh.iter()) {
            if view.is_spent(nf)? {
                let mut txid = [0u8; 32];
                txid.copy_from_slice(&zk[..32]);
                zc_spent.push((txid, u16::from_le_bytes([zk[32], zk[33]])));
            }
        }
        zc_spent.sort_by_key(|(t, i)| zbond_gov_core::stf::zk(t, *i));
        Ok((
            ZcFields {
                zc_tip,
                zc_in: found.iter().map(Observed::to_zc_in).collect(),
                zc_spent,
            },
            found,
        ))
    }

    /// Валидатор: сверить заголовок лидера со своим сканом (правило узла STF-50G §4.2, аудит А-9.1).
    /// `zc_in` — точное совпадение со своим сканом того же диапазона (ни выдумки, ни пропуска);
    /// `zc_spent` — каждый действительно потрачен.
    pub fn check(
        &self,
        view: &impl TreasuryView,
        conf: u64,
        f: &ZcFields,
    ) -> Result<Vec<Observed>, HeaderMismatch> {
        let seen = view.tip().map_err(HeaderMismatch::View)?;
        if f.zc_tip > seen {
            return Err(HeaderMismatch::TipAhead {
                claimed: f.zc_tip,
                seen,
            });
        }
        let found = self
            .scan(view, f.zc_tip, conf)
            .map_err(HeaderMismatch::View)?;
        let mine: BTreeMap<_, _> = found.iter().map(|o| (o.zk(), o.to_zc_in())).collect();
        let mut theirs = BTreeSet::new();
        for z in &f.zc_in {
            let k =
                zbond_gov_core::stf::zk(&z.txid, u16::try_from(z.action_idx).unwrap_or(u16::MAX));
            if mine.get(&k) != Some(z) {
                return Err(HeaderMismatch::UnknownOutput(k));
            }
            theirs.insert(k);
        }
        if let Some(k) = mine.keys().find(|k| !theirs.contains(*k)) {
            return Err(HeaderMismatch::Omitted(*k));
        }
        let fresh: BTreeMap<_, _> = found.iter().map(|o| (o.zk(), o.nullifier)).collect();
        for (t, i) in &f.zc_spent {
            let k = zbond_gov_core::stf::zk(t, *i);
            let nf = self
                .unspent
                .get(&k)
                .or_else(|| fresh.get(&k))
                .ok_or(HeaderMismatch::NotSpent(k))?;
            if !view.is_spent(nf).map_err(HeaderMismatch::View)? {
                return Err(HeaderMismatch::NotSpent(k));
            }
        }
        Ok(found)
    }

    /// После принятия блока: сдвинуть курсор, запомнить новые выходы, забыть потраченные.
    pub fn accept(
        &mut self,
        view: &impl TreasuryView,
        conf: u64,
        f: &ZcFields,
        found: &[Observed],
    ) {
        if let Some((_, to)) = self.range(view, f.zc_tip, conf) {
            self.cursor = to + 1;
        }
        for o in found {
            self.unspent.insert(o.zk(), o.nullifier);
        }
        for (t, i) in &f.zc_spent {
            self.unspent.remove(&zbond_gov_core::stf::zk(t, *i));
        }
    }
}

/// Детерминированная казна без сети: devnet-демо на моке и тесты.
#[derive(Clone, Debug, Default)]
pub struct MockView {
    pub tip: u64,
    pub outs: Vec<Observed>,
    pub spent: BTreeSet<[u8; 32]>,
    counter: u64,
}

impl MockView {
    pub fn new(tip: u64) -> Self {
        Self {
            tip,
            ..Default::default()
        }
    }
    /// Платёж на казну в текущем блоке `tip`. Возвращает выход (txid детерминирован счётчиком).
    pub fn pay(&mut self, value: u64, memo_hash: Option<[u8; 32]>) -> Observed {
        self.counter += 1;
        let mut txid = [0u8; 32];
        txid[..8].copy_from_slice(&self.counter.to_le_bytes());
        txid[8..16].copy_from_slice(b"zbondmock!");
        let mut nf = txid;
        nf[31] = 0xAA;
        let o = Observed {
            txid,
            action_idx: 0,
            height: self.tip,
            value,
            memo_hash,
            nullifier: nf,
        };
        self.outs.push(o.clone());
        o
    }
    pub fn mine(&mut self, n: u64) {
        self.tip += n;
    }
    pub fn spend(&mut self, o: &Observed) {
        self.spent.insert(o.nullifier);
    }
}

impl TreasuryView for MockView {
    fn tip(&self) -> Result<u64, ViewError> {
        Ok(self.tip)
    }
    fn min_conf(&self) -> u64 {
        0
    }
    fn outputs(&self, from: u64, to: u64) -> Result<Vec<Observed>, ViewError> {
        if to > self.tip {
            return Err(ViewError::NotReady);
        }
        Ok(self
            .outs
            .iter()
            .filter(|o| o.height >= from && o.height <= to)
            .cloned()
            .collect())
    }
    fn is_spent(&self, nf: &[u8; 32]) -> Result<bool, ViewError> {
        Ok(self.spent.contains(nf))
    }
}
