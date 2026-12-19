//! `log2_q16.json`: векторы DS §14.14 и граничные значения.

use serde_json::{Value, json};
use zbond_escrow_grid::{MAX_MONEY, Zat, deal_weight_milli, log2_q16};

use crate::header;

/// Векторы `log2_q16` из DS §14.14: `(x, y)`.
pub const DS_LOG2: [(u64, u64); 12] = [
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

/// Векторы `deal_weight_milli` из DS §14.14: `(V, k, w)`.
pub const DS_WEIGHT: [(u64, u64, u64); 7] = [
    (0, 1, 0),
    (1_000_000, 1, 137),
    (10_000_000, 1, 1_000),
    (100_000_000, 1, 3_459),
    (100_000_000, 2, 1_729),
    (150_000_000, 1, 4_000),
    (10_000_000_000, 3, 1_333),
];

/// 50 граничных аргументов `log2_q16`.
pub fn boundary_x() -> Vec<u64> {
    let mut v = vec![
        0u64, 1, 65_535, 65_536, 65_537, 92_681, 92_683, 655_359, 655_361,
    ];
    for k in [17u32, 18, 20, 24, 31, 32, 33, 40, 47, 48, 55, 62, 63] {
        let p = 1u64 << k;
        v.extend([p - 1, p, p + 1]);
    }
    v.push(u64::MAX - 1);
    v.push(u64::MAX);
    assert_eq!(v.len(), 50);
    v
}

/// Граничные `(V, k)` для `deal_weight_milli`.
pub fn boundary_weight() -> Vec<(u64, u64)> {
    vec![
        (1, 1),
        (9_999_999, 1),
        (149_999_999, 1),
        (150_000_001, 1),
        (MAX_MONEY, 1),
        (MAX_MONEY, 64),
        (u64::MAX, 1),
        (10_000_000, 1_000),
        (10_000_000, 1_001),
        (1_000_000, 0),
    ]
}

fn log2_json(x: u64) -> Value {
    match log2_q16(x) {
        Ok(y) => json!({"x": x.to_string(), "y": y.to_string()}),
        Err(e) => json!({"x": x.to_string(), "error": format!("{e:?}")}),
    }
}

fn weight_json(v: u64, k: u64) -> Value {
    match deal_weight_milli(Zat(v), k) {
        Ok(w) => json!({"v": v.to_string(), "k": k.to_string(), "w": w.to_string()}),
        Err(e) => json!({"v": v.to_string(), "k": k.to_string(), "error": format!("{e:?}")}),
    }
}

/// Сгенерировать `log2_q16.json`.
pub fn generate() -> Value {
    let mut h = header(
        "log2_q16.json",
        "log2_q16",
        "Consensus log2_q16 (DS §14.14, zbond-escrow-grid::log2_q16) and deal_weight_milli. Integers are decimal strings \
         (u64 does not fit a JSON double). x < 2^16 → error Log2Domain; k = 0 → error InvalidParam. No randomness.",
    );
    for (x, y) in DS_LOG2 {
        assert_eq!(log2_q16(x), Ok(y), "DS §14.14 log2_q16({x})");
    }
    for (v, k, w) in DS_WEIGHT {
        assert_eq!(deal_weight_milli(Zat(v), k), Ok(w), "DS §14.14 w({v}, {k})");
    }
    h.insert(
        "ds_log2".into(),
        json!(
            DS_LOG2
                .iter()
                .map(|(x, _)| log2_json(*x))
                .collect::<Vec<_>>()
        ),
    );
    h.insert(
        "ds_weight".into(),
        json!(
            DS_WEIGHT
                .iter()
                .map(|(v, k, _)| weight_json(*v, *k))
                .collect::<Vec<_>>()
        ),
    );
    h.insert(
        "boundary_log2".into(),
        json!(boundary_x().into_iter().map(log2_json).collect::<Vec<_>>()),
    );
    h.insert(
        "boundary_weight".into(),
        json!(
            boundary_weight()
                .into_iter()
                .map(|(v, k)| weight_json(v, k))
                .collect::<Vec<_>>()
        ),
    );
    Value::Object(h)
}
