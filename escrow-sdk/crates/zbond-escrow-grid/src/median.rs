//! Решение коллегии: медиана индексов и округление к узлу сетки half-to-even (FB §2.6, `19` §4).

use crate::{Error, Result};

/// Максимальный индекс доли цены `xi` (шаг 10 %).
pub const XI_MAX: u8 = 10;
/// Максимальный индекс ущерба `di` (шаг 25 %).
pub const DI_MAX: u8 = 4;

/// Масштаб медианы в FB §2.6: индекс × 1000.
const MILLI: u32 = 1_000;

/// `round_half_even(m, unit)`: `m / unit` с округлением к ближайшему, ровно половина — к чётному.
/// `unit = 0` → `InvalidParam`.
pub fn round_half_even(m: u32, unit: u32) -> Result<u32> {
    if unit == 0 {
        return Err(Error::InvalidParam("unit = 0"));
    }
    let q = m / unit;
    let r = m % unit;
    // r < unit ≤ u32::MAX → 2r помещается в u64.
    let twice = u64::from(r) * 2;
    let up = match twice.cmp(&u64::from(unit)) {
        core::cmp::Ordering::Greater => true,
        core::cmp::Ordering::Equal => q % 2 == 1,
        core::cmp::Ordering::Less => false,
    };
    if up {
        q.checked_add(1).ok_or(Error::Overflow)
    } else {
        Ok(q)
    }
}

/// Округлить медиану в милли-индексах (`индекс × 1000`) к узлу сетки `0..=max_idx`, half-to-even.
pub fn round_to_grid(median_milli: u32, max_idx: u8) -> Result<u8> {
    let i = round_half_even(median_milli, MILLI)?;
    if i > u32::from(max_idx) {
        return Err(Error::OutcomeOutOfGrid);
    }
    u8::try_from(i).map_err(|_| Error::OutcomeOutOfGrid)
}

/// Медиана раскрытых индексов (`xi` при `max_idx = 10`, `di` при `max_idx = 4`) по FB §2.6 `median_idx`:
/// нечётное `n` — средний; чётное — среднее двух средних, затем half-to-even к узлу.
/// Пустой набор → `EmptyMedian`; индекс вне `0..=max_idx` → `OutcomeOutOfGrid`.
pub fn median_idx(votes: &[u8], max_idx: u8) -> Result<u8> {
    if votes.is_empty() {
        return Err(Error::EmptyMedian);
    }
    if votes.iter().any(|&x| x > max_idx) {
        return Err(Error::OutcomeOutOfGrid);
    }
    let mut v: Vec<u32> = votes.iter().map(|&x| u32::from(x) * MILLI).collect();
    v.sort_unstable();
    let n = v.len();
    let m = if n % 2 == 1 {
        v[n / 2]
    } else {
        // Оба ≤ 10 000 — сумма без переполнения.
        (v[n / 2 - 1] + v[n / 2]) / 2
    };
    round_to_grid(m, max_idx)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn half_even() {
        assert_eq!(round_half_even(500, 1000), Ok(0));
        assert_eq!(round_half_even(1500, 1000), Ok(2));
        assert_eq!(round_half_even(2500, 1000), Ok(2));
        assert_eq!(round_half_even(3500, 1000), Ok(4));
        assert_eq!(round_half_even(3499, 1000), Ok(3));
        assert_eq!(round_half_even(3501, 1000), Ok(4));
        assert_eq!(round_half_even(u32::MAX, 1), Ok(u32::MAX));
        assert!(round_half_even(1, 0).is_err());
    }

    #[test]
    fn medians() {
        assert_eq!(median_idx(&[3], XI_MAX), Ok(3));
        assert_eq!(median_idx(&[1, 9, 5], XI_MAX), Ok(5));
        assert_eq!(median_idx(&[3, 4], XI_MAX), Ok(4)); // 3,5 → 4
        assert_eq!(median_idx(&[4, 5], XI_MAX), Ok(4)); // 4,5 → 4
        assert_eq!(median_idx(&[0, 0, 10, 10], XI_MAX), Ok(5));
        assert_eq!(median_idx(&[0, 1, 2, 3], XI_MAX), Ok(2)); // 1,5 → 2
        assert_eq!(median_idx(&[1, 2], DI_MAX), Ok(2));
        assert_eq!(median_idx(&[0, 1], DI_MAX), Ok(0));
        assert_eq!(median_idx(&[], XI_MAX), Err(Error::EmptyMedian));
        assert_eq!(median_idx(&[5], DI_MAX), Err(Error::OutcomeOutOfGrid));
        assert_eq!(round_to_grid(10_400, XI_MAX), Ok(10));
        assert_eq!(round_to_grid(10_600, XI_MAX), Err(Error::OutcomeOutOfGrid));
    }
}
