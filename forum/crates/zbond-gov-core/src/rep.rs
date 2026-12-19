//! Deal reputation by the formula of `docs/architecture/36` §1.1 and `data-structures.md` §14.14 (B-9):
//! `w(d) = min(4, log2(1 + V / 0.1 ZEC)) / k` milli-points, `k` = the deal's number with the same counterparty.
//! Pluses halve every 12 × `Period30` (`36` §2). Used to weight secret arbiter-election ballots (§15.16, А-82).

/// 0.1 ZEC, zat.
pub const V_REF: u64 = 10_000_000;
/// `Period30` = 30 days of 3 s blocks.
pub const PERIOD30: u64 = 864_000;
/// Half-life of pluses: 12 periods.
pub const HALF_LIFE: u64 = 12 * PERIOD30;

/// `log2` in Q16 of `x` in Q16, `x ≥ 2^16` (§14.14).
pub fn log2_q16(mut x: u64) -> u64 {
    assert!(x >= 1 << 16, "log2_q16: x < 1.0");
    let ip = 63 - x.leading_zeros() as u64 - 16;
    x >>= ip;
    let mut y = ip << 16;
    let mut b = 1u64 << 15;
    for _ in 0..16 {
        x = (x * x) >> 16;
        if x >= 2 << 16 {
            x >>= 1;
            y += b;
        }
        b >>= 1;
    }
    y
}

/// `w(d)` in milli-points (§14.14).
pub fn deal_weight_milli(v: u64, k: u64) -> u64 {
    let ratio_q16 =
        (((v as u128 + V_REF as u128) << 16) / V_REF as u128).min(u64::MAX as u128) as u64;
    4_000u64.min((log2_q16(ratio_q16) * 1_000) >> 16) / k.max(1)
}

/// Decay of a plus earned at `h0`, seen at `h`: halved for every full half-life.
pub fn decayed(w: u64, h0: u64, h: u64) -> u64 {
    let n = h.saturating_sub(h0) / HALF_LIFE;
    if n >= 64 {
        0
    } else {
        w >> n
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vectors_14_14() {
        for (x, y) in [
            (65_536u64, 0u64),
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
        ] {
            assert_eq!(log2_q16(x), y, "log2_q16({x})");
        }
        for (v, k, w) in [
            (0u64, 1u64, 0u64),
            (1_000_000, 1, 137),
            (10_000_000, 1, 1_000),
            (100_000_000, 1, 3_459),
            (100_000_000, 2, 1_729),
            (150_000_000, 1, 4_000),
            (10_000_000_000, 3, 1_333),
        ] {
            assert_eq!(deal_weight_milli(v, k), w, "w({v}, {k})");
        }
        assert_eq!(decayed(1000, 0, HALF_LIFE - 1), 1000);
        assert_eq!(decayed(1000, 0, HALF_LIFE), 500);
        assert_eq!(decayed(1000, 5, 5 + 3 * HALF_LIFE), 125);
    }
}
