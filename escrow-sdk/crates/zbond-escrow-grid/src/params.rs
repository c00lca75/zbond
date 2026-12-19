//! Параметры сделки и залоги (FB §2.2, `05` §3.2–3.4).
//!
//! ```text
//! F₀'      = max(f_min, ⌈φ₀·V⌉)                F₀ = F₀' + fee_half,  fee_half = ⌈fee_payout / 2⌉
//! F_k      = max(f_min, ⌈φ₀·(2k+1)·V⌉)         R_app = Σ_{k=1..max_level} F_k
//! L_b      = V + F₀' + fee_half + R_app         L_s = C + F₀' + fee_half + R_app,  C = ⌈V·r_s⌉
//! ```

use crate::fee::{CET_ACTIONS, zip317_fee};
use crate::outcome::LEVEL_MAX;
use crate::{Error, Result, Zat};

/// Знаменатель базисных пунктов.
pub const BP_DENOM: u64 = 10_000;

/// `⌈v · bp / 10 000⌉` (FB `ceil_bp`).
pub fn ceil_bp(v: Zat, bp: u64) -> Result<Zat> {
    v.mul_div_ceil(bp, BP_DENOM)
}

/// Залог исполнения продавца `C = ⌈V · r_s⌉`, `r_s` в Q32 (FB `ceil_mul_q32`).
///
/// EP-1 ОТКРЫТО: сам `r_s` требует `exp_neg_q32` (FB §2.2, G-28), его таблица не определена — крейт её не реализует,
/// `C` передаётся в [`DealParams::c`] готовым.
pub fn seller_bond_q32(v: Zat, r_s_q32: u64) -> Result<Zat> {
    v.mul_div_ceil(r_s_q32, 1u64 << 32)
}

/// Сторона сделки.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Side {
    /// Покупатель (`default_to = 1`, возврат).
    Buyer,
    /// Продавец (`default_to = 0`, как `release`; по умолчанию).
    Seller,
}

/// Параметры сделки, от которых зависят суммы всех CET.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct DealParams {
    /// Цена сделки `V`.
    pub v: Zat,
    /// Залог исполнения продавца `C = ⌈V·r_s⌉` (без `F₀`, `R_app`).
    pub c: Zat,
    /// Категория `0..=3` (D-43): цифровые, физические, услуги, высокий риск. На суммы влияет только через `phi0_bp`, `f_min`, `c`.
    pub category: u8,
    /// `φ₀` в б.п. (genesis: 200 = 2 %).
    pub phi0_bp: u64,
    /// `f_min` (genesis: 100 000 зат).
    pub f_min: Zat,
    /// Максимальный уровень апелляции `0..=2`.
    pub max_level: u8,
    /// `γ` в б.п. (genesis: 50 = 0,5 %).
    pub gamma_bp: u64,
    /// Комиссия ZIP-317 транзакции выплаты (CET, 4 Actions); `fee_half = ⌈fee/2⌉`. Не меньше `zip317_fee(4)`.
    pub payout_fee: Zat,
    /// Путь `default` контракта (DS `DealRegister.default_to`).
    pub default_to: Side,
    /// Порог пыли: ненулевой выход меньше него — `Err(Dust)`. `0` — проверка выключена.
    ///
    /// EP-1 ОТКРЫТО: в документах порога нет (только «выход 0 зат не создаётся», FB §2.3); значение — решение сторон/SDK.
    pub dust_threshold: Zat,
}

/// Вклады сторон в эскроу.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Locks {
    /// `L_b = V + F₀ + R_app`.
    pub buyer: Zat,
    /// `L_s = C + F₀ + R_app`.
    pub seller: Zat,
    /// Вход эскроу `L_b + L_s`.
    pub total: Zat,
}

impl DealParams {
    /// Параметры genesis (`φ₀ = 2 %`, `f_min = 100 000`, `γ = 50 б.п.`, `fee = zip317_fee(4)`, `default_to = продавцу`,
    /// порог пыли выключен).
    pub fn genesis(v: Zat, c: Zat, max_level: u8) -> Result<DealParams> {
        let p = DealParams {
            v,
            c,
            category: 0,
            phi0_bp: 200,
            f_min: Zat(100_000),
            max_level,
            gamma_bp: 50,
            payout_fee: zip317_fee(CET_ACTIONS)?,
            default_to: Side::Seller,
            dust_threshold: Zat::ZERO,
        };
        p.validate()?;
        Ok(p)
    }

    /// Проверка границ. Консервативно: всё, что может дать отрицательный или неисполнимый выход, отвергается.
    pub fn validate(&self) -> Result<()> {
        self.v.money_range()?;
        self.c.money_range()?;
        self.f_min.money_range()?;
        self.dust_threshold.money_range()?;
        if self.v.0 == 0 {
            // EP-1 ОТКРЫТО: минимум V в документах не задан; сделка с V = 0 не имеет смысла.
            return Err(Error::InvalidParam("V = 0"));
        }
        if self.category > 3 {
            return Err(Error::InvalidParam("category > 3"));
        }
        if self.max_level > LEVEL_MAX {
            return Err(Error::InvalidParam("max_level > 2"));
        }
        if self.gamma_bp > BP_DENOM {
            return Err(Error::InvalidParam("gamma_bp > 10000"));
        }
        if self.phi0_bp > BP_DENOM {
            return Err(Error::InvalidParam("phi0_bp > 10000"));
        }
        if self.payout_fee < zip317_fee(CET_ACTIONS)? {
            // Консервативно: CET дешевле ZIP-317 для 4 Actions не ретранслируется.
            return Err(Error::InvalidParam("payout_fee < zip317_fee(4)"));
        }
        self.payout_fee.money_range()?;
        self.locks()?.total.money_range()?;
        Ok(())
    }

    /// `fee_half = ⌈payout_fee / 2⌉`.
    pub fn fee_half(&self) -> Result<Zat> {
        self.payout_fee.mul_div_ceil(1, 2)
    }

    /// Комиссия, которую реально платит каждая CET: `2·fee_half` (≥ `payout_fee`).
    pub fn fee(&self) -> Result<Zat> {
        self.fee_half()?.checked_mul(2)
    }

    /// `F₀' = max(f_min, ⌈φ₀·V⌉)` — резерв на суд уровня 0.
    pub fn f0_prime(&self) -> Result<Zat> {
        Ok(core::cmp::max(self.f_min, ceil_bp(self.v, self.phi0_bp)?))
    }

    /// `F₀ = F₀' + fee_half`.
    pub fn f0(&self) -> Result<Zat> {
        self.f0_prime()?.checked_add(self.fee_half()?)
    }

    /// `F_k = max(f_min, ⌈φ₀·(2k+1)·V⌉)`, `k ≥ 1`.
    pub fn f_k(&self, k: u8) -> Result<Zat> {
        if k == 0 {
            return Err(Error::InvalidParam("F_k: k = 0 (уровень 0 — F₀')"));
        }
        let mult = 2 * u64::from(k) + 1;
        let bp = self.phi0_bp.checked_mul(mult).ok_or(Error::Overflow)?;
        Ok(core::cmp::max(self.f_min, ceil_bp(self.v, bp)?))
    }

    /// `Σ_{k=1..level} F_k`.
    pub fn f_sum(&self, level: u8) -> Result<Zat> {
        Zat::sum(
            (1..=level)
                .map(|k| self.f_k(k))
                .collect::<Result<Vec<_>>>()?,
        )
    }

    /// `R_app = Σ_{k=1..max_level} F_k` — резерв каждой стороны на апелляции.
    ///
    /// EP-1 ОТКРЫТО: FB §0 пишет `Σ_{k≤max_level}`, FB §2.2 и `05` §3.4 — `k = 1..max_level`. Берём `1..`:
    /// уровень 0 оплачивается `F₀'`, «`F_0`» с множителем `2·0+1 = 1` совпал бы с `F₀'` и был бы внесён дважды.
    pub fn r_app(&self) -> Result<Zat> {
        self.f_sum(self.max_level)
    }

    /// `Court(L) = F₀' + Σ_{k=1..L} F_k` — оплата суда всех пройденных уровней.
    pub fn court(&self, level: u8) -> Result<Zat> {
        if level > self.max_level {
            return Err(Error::OutcomeOutOfGrid);
        }
        self.f0_prime()?.checked_add(self.f_sum(level)?)
    }

    /// «Судебная» часть вклада каждой стороны: `own = F₀' + R_app = Court(max_level)`.
    pub fn own(&self) -> Result<Zat> {
        self.f0_prime()?.checked_add(self.r_app()?)
    }

    /// Вклады сторон и вход эскроу.
    pub fn locks(&self) -> Result<Locks> {
        let common = self.own()?.checked_add(self.fee_half()?)?;
        let buyer = self.v.checked_add(common)?;
        let seller = self.c.checked_add(common)?;
        Ok(Locks {
            buyer,
            seller,
            total: buyer.checked_add(seller)?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn genesis_numbers() {
        // V = 1 ZEC: F₀' = 2 000 000, F₁ = 6 000 000, F₂ = 10 000 000; fee_half = 10 000.
        let p = DealParams::genesis(Zat(100_000_000), Zat(100_000_000), 2).unwrap();
        assert_eq!(p.fee_half(), Ok(Zat(10_000)));
        assert_eq!(p.f0_prime(), Ok(Zat(2_000_000)));
        assert_eq!(p.f0(), Ok(Zat(2_010_000)));
        assert_eq!(p.f_k(1), Ok(Zat(6_000_000)));
        assert_eq!(p.f_k(2), Ok(Zat(10_000_000)));
        assert_eq!(p.r_app(), Ok(Zat(16_000_000)));
        assert_eq!(p.court(1), Ok(Zat(8_000_000)));
        let l = p.locks().unwrap();
        assert_eq!(l.buyer, Zat(100_000_000 + 2_010_000 + 16_000_000));
        assert_eq!(l.total, Zat(2 * 118_010_000));
    }

    #[test]
    fn f_min_floor_and_ceil() {
        // V = 1 000 зат: φ₀·V = 20 → f_min.
        let p = DealParams::genesis(Zat(1_000), Zat(1_000), 1).unwrap();
        assert_eq!(p.f0_prime(), Ok(Zat(100_000)));
        assert_eq!(p.f_k(1), Ok(Zat(100_000)));
        // ⌈0,005·199⌉ = 1.
        assert_eq!(ceil_bp(Zat(199), 50), Ok(Zat(1)));
        assert_eq!(ceil_bp(Zat(200), 50), Ok(Zat(1)));
        assert_eq!(ceil_bp(Zat(201), 50), Ok(Zat(2)));
        assert_eq!(seller_bond_q32(Zat(100), 1u64 << 31), Ok(Zat(50)));
        assert_eq!(seller_bond_q32(Zat(101), 1u64 << 31), Ok(Zat(51)));
    }

    #[test]
    fn rejects() {
        let ok = DealParams::genesis(Zat(1_000_000), Zat(1_000_000), 0).unwrap();
        let bad = |f: fn(&mut DealParams)| {
            let mut p = ok;
            f(&mut p);
            p.validate().is_err()
        };
        assert!(bad(|p| p.v = Zat(0)));
        assert!(bad(|p| p.v = Zat(crate::MAX_MONEY + 1)));
        assert!(bad(|p| p.v = Zat(crate::MAX_MONEY)));
        assert!(bad(|p| p.max_level = 3));
        assert!(bad(|p| p.gamma_bp = 10_001));
        assert!(bad(|p| p.phi0_bp = 10_001));
        assert!(bad(|p| p.category = 4));
        assert!(bad(|p| p.payout_fee = Zat(19_999)));
        assert!(ok.f_k(0).is_err());
        assert_eq!(ok.court(1), Err(Error::OutcomeOutOfGrid));
    }
}
