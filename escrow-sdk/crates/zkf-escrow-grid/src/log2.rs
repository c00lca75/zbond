//! Единый `log2_q16` консенсуса и вес сделки `w(d)` (DS §14.14, FB §2.8, FE P-11).

use crate::{Error, Result, Zat};

/// `V_REF` = 0,1 ZEC.
pub const V_REF: u64 = 10_000_000;

/// `log2(x)` в Q16 для `x` в Q16, `x ≥ 2^16` (1,0). Алгоритм DS §14.14: нормализация в `[1, 2)` и 16 возведений в квадрат.
/// Результат — нижняя оценка (отбрасывание дробных битов). `x < 2^16` → [`Error::Log2Domain`].
pub fn log2_q16(x: u64) -> Result<u64> {
    const ONE: u64 = 1 << 16;
    if x < ONE {
        return Err(Error::Log2Domain);
    }
    // x ≥ 2^16 → leading_zeros ≤ 47 → ip ∈ 0..=47.
    let ip = 63 - u64::from(x.leading_zeros()) - 16;
    let mut x = x >> ip; // x ∈ [2^16, 2^17)
    let mut y = ip << 16;
    let mut b = 1u64 << 15;
    for _ in 0..16 {
        x = (x * x) >> 16; // x < 2^17 → x² < 2^34
        if x >= 2 << 16 {
            x >>= 1;
            y += b;
        }
        b >>= 1;
    }
    Ok(y)
}

/// `w(d) = min(4, log2(1 + V/0,1 ZEC)) / k` в милли-очках (DS §14.14 `deal_weight_milli`). `k = 0` → `InvalidParam`.
pub fn deal_weight_milli(v: Zat, k: u64) -> Result<u64> {
    if k == 0 {
        return Err(Error::InvalidParam("k_pair = 0"));
    }
    let ratio = ((u128::from(v.0) + u128::from(V_REF)) << 16) / u128::from(V_REF);
    let ratio_q16 = u64::try_from(ratio).map_err(|_| Error::Overflow)?;
    let l = u128::from(log2_q16(ratio_q16)?);
    let w = core::cmp::min(4_000u128, (l * 1_000) >> 16);
    // w ≤ 4000 — приведение без потерь.
    Ok(u64::try_from(w).map_err(|_| Error::Overflow)? / k)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Тест-векторы DS §14.14 (обязательны для обеих реализаций, G-28).
    #[test]
    fn ds_14_14_log2_vectors() {
        let v: &[(u64, u64)] = &[
            (65_536, 0),
            (65_537, 1),
            (92_682, 32_768),
            (98_304, 38_336),
            (131_072, 65_536),
            (196_608, 103_872),
            (655_360, 217_705),
            (720_896, 226_717),
            (1_048_576, 262_144),
            (1_114_112, 267_875),
            (9_895_936, 474_375),
            (4_294_967_295, 1_048_575),
        ];
        for &(x, y) in v {
            assert_eq!(log2_q16(x), Ok(y), "log2_q16({x})");
        }
    }

    #[test]
    fn ds_14_14_weight_vectors() {
        assert_eq!(deal_weight_milli(Zat(0), 1), Ok(0));
        assert_eq!(deal_weight_milli(Zat(1_000_000), 1), Ok(137));
        assert_eq!(deal_weight_milli(Zat(10_000_000), 1), Ok(1_000));
        assert_eq!(deal_weight_milli(Zat(100_000_000), 1), Ok(3_459));
    }

    #[test]
    fn domain_and_extremes() {
        assert_eq!(log2_q16(0), Err(Error::Log2Domain));
        assert_eq!(log2_q16(65_535), Err(Error::Log2Domain));
        // 2^64 − 1 ≈ 2^48 в Q16: целая часть 47.
        let y = log2_q16(u64::MAX).unwrap();
        assert_eq!(y >> 16, 47);
        assert_eq!(deal_weight_milli(Zat(u64::MAX), 1), Ok(4_000));
        assert_eq!(
            deal_weight_milli(Zat(1), 0),
            Err(Error::InvalidParam("k_pair = 0"))
        );
    }
}
