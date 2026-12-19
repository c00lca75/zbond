//! Сумма в зат (1 ZEC = 10⁸ зат) с checked-арифметикой.

use crate::{Error, Result};

/// `MAX_MONEY` Zcash: 21 000 000 ZEC в зат. Любая сумма и вход эскроу — не больше.
pub const MAX_MONEY: u64 = 21_000_000 * 100_000_000;

/// Сумма в зат. Арифметика только checked: переполнение → [`Error::Overflow`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(transparent)
)]
pub struct Zat(pub u64);

impl Zat {
    /// Ноль.
    pub const ZERO: Zat = Zat(0);

    /// Значение в зат.
    #[inline]
    pub const fn get(self) -> u64 {
        self.0
    }

    /// `self + rhs`.
    #[inline]
    pub fn checked_add(self, rhs: Zat) -> Result<Zat> {
        self.0.checked_add(rhs.0).map(Zat).ok_or(Error::Overflow)
    }

    /// `self − rhs`; отрицательный результат → [`Error::Overflow`].
    #[inline]
    pub fn checked_sub(self, rhs: Zat) -> Result<Zat> {
        self.0.checked_sub(rhs.0).map(Zat).ok_or(Error::Overflow)
    }

    /// `self · k`.
    #[inline]
    pub fn checked_mul(self, k: u64) -> Result<Zat> {
        self.0.checked_mul(k).map(Zat).ok_or(Error::Overflow)
    }

    /// `⌈self · num / den⌉` в u128.
    pub fn mul_div_ceil(self, num: u64, den: u64) -> Result<Zat> {
        if den == 0 {
            return Err(Error::Overflow);
        }
        let p = u128::from(self.0) * u128::from(num);
        let q = p.div_ceil(u128::from(den));
        u64::try_from(q).map(Zat).map_err(|_| Error::Overflow)
    }

    /// `⌊self · num / den⌋` в u128.
    pub fn mul_div_floor(self, num: u64, den: u64) -> Result<Zat> {
        if den == 0 {
            return Err(Error::Overflow);
        }
        let q = u128::from(self.0) * u128::from(num) / u128::from(den);
        u64::try_from(q).map(Zat).map_err(|_| Error::Overflow)
    }

    /// Проверка `self ≤ MAX_MONEY`.
    #[inline]
    pub fn money_range(self) -> Result<Zat> {
        if self.0 <= MAX_MONEY {
            Ok(self)
        } else {
            Err(Error::MoneyRange(self.0))
        }
    }

    /// Сумма последовательности с проверкой переполнения.
    pub fn sum<I: IntoIterator<Item = Zat>>(it: I) -> Result<Zat> {
        it.into_iter().try_fold(Zat::ZERO, Zat::checked_add)
    }
}

impl From<u64> for Zat {
    fn from(v: u64) -> Self {
        Zat(v)
    }
}

impl core::fmt::Display for Zat {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{} zat", self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checked_ops() {
        assert_eq!(Zat(u64::MAX).checked_add(Zat(1)), Err(Error::Overflow));
        assert_eq!(Zat(0).checked_sub(Zat(1)), Err(Error::Overflow));
        assert_eq!(Zat(u64::MAX).checked_mul(2), Err(Error::Overflow));
        assert_eq!(Zat(10).mul_div_ceil(1, 3), Ok(Zat(4)));
        assert_eq!(Zat(10).mul_div_floor(1, 3), Ok(Zat(3)));
        assert_eq!(
            Zat(u64::MAX).mul_div_ceil(u64::MAX, 1),
            Err(Error::Overflow)
        );
        assert_eq!(Zat(1).mul_div_ceil(1, 0), Err(Error::Overflow));
        assert_eq!(
            Zat(MAX_MONEY + 1).money_range(),
            Err(Error::MoneyRange(MAX_MONEY + 1))
        );
    }
}
