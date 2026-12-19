//! Исходы сделки и их индексы в сетке (FB §2.3, DS §14.9).
//!
//! Индекс (DS §14.9, входит в сообщение исхода оракула `m`): `outcome_idx = 55·L + 5·xi + di` для решений суда,
//! `release = 55·(max_level + 1)`, `default = 55·(max_level + 1) + 1`.

use crate::median::{DI_MAX, XI_MAX};
use crate::{Error, Result};

/// Наибольший допустимый `max_level` (DS `DealRegister.max_level: 0..2`).
pub const LEVEL_MAX: u8 = 2;

/// Решений суда на один уровень: 11 × 5.
pub const RULINGS_PER_LEVEL: u32 = (XI_MAX as u32 + 1) * (DI_MAX as u32 + 1);

/// Индекс исхода в сетке (`outcome_idx`, LE32 в `m`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(transparent)
)]
pub struct OutcomeIdx(pub u32);

/// Исход сделки (FB §2.3). Сторона пути `default` — параметр контракта ([`crate::DealParams::default_to`]),
/// а не часть исхода: в сетке один исход `default` (DS `DealRegister.default_to`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Outcome {
    /// Сделка выполнена (`DealRelease`).
    Release,
    /// Срок истёк без спора: путь по умолчанию контракта.
    Default,
    /// Решение суда: доля цены покупателю `xi/10`, ущерб `di/4` залога продавца, уровень окончательного решения `level`.
    Ruling {
        /// `0..=10`.
        xi: u8,
        /// `0..=4`.
        di: u8,
        /// `0..=max_level`.
        level: u8,
    },
    /// Мировая после начала суда: исполняется CET `Ruling` того же узла (НФ-10).
    Settle {
        /// `0..=10`.
        xi: u8,
        /// `0..=4`.
        di: u8,
        /// Достигнутый уровень.
        level: u8,
    },
}

/// Число исходов: `2 + 55·(max_level + 1)` = 57 / 112 / 167.
pub fn grid_len(max_level: u8) -> Result<u32> {
    if max_level > LEVEL_MAX {
        return Err(Error::InvalidParam("max_level > 2"));
    }
    Ok(2 + RULINGS_PER_LEVEL * (u32::from(max_level) + 1))
}

impl Outcome {
    /// Индекс исхода в сетке `max_level`; исход вне сетки → `OutcomeOutOfGrid`.
    /// `Settle` получает индекс `Ruling` того же узла.
    pub fn idx(self, max_level: u8) -> Result<OutcomeIdx> {
        let rulings = grid_len(max_level)? - 2;
        match self {
            Outcome::Release => Ok(OutcomeIdx(rulings)),
            Outcome::Default => Ok(OutcomeIdx(rulings + 1)),
            Outcome::Ruling { xi, di, level } | Outcome::Settle { xi, di, level } => {
                if xi > XI_MAX || di > DI_MAX || level > max_level {
                    return Err(Error::OutcomeOutOfGrid);
                }
                Ok(OutcomeIdx(
                    RULINGS_PER_LEVEL * u32::from(level) + 5 * u32::from(xi) + u32::from(di),
                ))
            }
        }
    }

    /// Исход по индексу (решения суда возвращаются как `Ruling`).
    pub fn from_idx(idx: OutcomeIdx, max_level: u8) -> Result<Outcome> {
        let rulings = grid_len(max_level)? - 2;
        let i = idx.0;
        if i == rulings {
            return Ok(Outcome::Release);
        }
        if i == rulings + 1 {
            return Ok(Outcome::Default);
        }
        if i > rulings {
            return Err(Error::OutcomeOutOfGrid);
        }
        let level = i / RULINGS_PER_LEVEL;
        let r = i % RULINGS_PER_LEVEL;
        // Все значения малы (≤ 166) — приведения без потерь.
        let to_u8 = |v: u32| u8::try_from(v).map_err(|_| Error::OutcomeOutOfGrid);
        Ok(Outcome::Ruling {
            xi: to_u8(r / 5)?,
            di: to_u8(r % 5)?,
            level: to_u8(level)?,
        })
    }

    /// Узел сетки `(xi, di, level)` для решений суда и мировой.
    pub fn node(self) -> Option<(u8, u8, u8)> {
        match self {
            Outcome::Ruling { xi, di, level } | Outcome::Settle { xi, di, level } => {
                Some((xi, di, level))
            }
            _ => None,
        }
    }
}

/// Все исходы сетки в порядке возрастания `outcome_idx` (DS §14.9).
///
/// EP-1 ОТКРЫТО: FB §2.3 `grid()` ставит `Release`, `Default` в начало (индексы 0, 1), DS §14.9 — в конец.
/// Индекс входит в сообщение оракула `m`, поэтому следуем DS (источник истины по форматам).
pub fn grid_outcomes(max_level: u8) -> Result<Vec<Outcome>> {
    let n = grid_len(max_level)?;
    (0..n)
        .map(|i| Outcome::from_idx(OutcomeIdx(i), max_level))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lens() {
        assert_eq!(grid_len(0), Ok(57));
        assert_eq!(grid_len(1), Ok(112));
        assert_eq!(grid_len(2), Ok(167));
        assert!(grid_len(3).is_err());
    }

    #[test]
    fn ds_indices() {
        assert_eq!(
            Outcome::Ruling {
                xi: 0,
                di: 0,
                level: 0
            }
            .idx(0),
            Ok(OutcomeIdx(0))
        );
        assert_eq!(
            Outcome::Ruling {
                xi: 10,
                di: 4,
                level: 0
            }
            .idx(0),
            Ok(OutcomeIdx(54))
        );
        assert_eq!(Outcome::Release.idx(0), Ok(OutcomeIdx(55)));
        assert_eq!(Outcome::Default.idx(0), Ok(OutcomeIdx(56)));
        assert_eq!(
            Outcome::Ruling {
                xi: 3,
                di: 2,
                level: 2
            }
            .idx(2),
            Ok(OutcomeIdx(110 + 17))
        );
        assert_eq!(Outcome::Release.idx(2), Ok(OutcomeIdx(165)));
        assert_eq!(
            Outcome::Settle {
                xi: 3,
                di: 2,
                level: 1
            }
            .idx(2),
            Ok(OutcomeIdx(72))
        );
        assert_eq!(
            Outcome::Ruling {
                xi: 0,
                di: 0,
                level: 1
            }
            .idx(0),
            Err(Error::OutcomeOutOfGrid)
        );
        assert_eq!(
            Outcome::Ruling {
                xi: 11,
                di: 0,
                level: 0
            }
            .idx(0),
            Err(Error::OutcomeOutOfGrid)
        );
        assert_eq!(
            Outcome::Ruling {
                xi: 0,
                di: 5,
                level: 0
            }
            .idx(0),
            Err(Error::OutcomeOutOfGrid)
        );
        assert_eq!(
            Outcome::from_idx(OutcomeIdx(57), 0),
            Err(Error::OutcomeOutOfGrid)
        );
    }

    #[test]
    fn roundtrip() {
        for ml in 0..=LEVEL_MAX {
            let g = grid_outcomes(ml).unwrap();
            assert_eq!(g.len() as u32, grid_len(ml).unwrap());
            for (i, o) in g.iter().enumerate() {
                assert_eq!(o.idx(ml), Ok(OutcomeIdx(i as u32)));
            }
        }
    }
}
