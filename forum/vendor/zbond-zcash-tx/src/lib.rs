//! `zbond-zcash-tx` — слой транзакций Zcash testnet для форума (казна, демо Governance) и эскроу EP-1.
//!
//! Контракт: `spec/zcash-tx-api.md` v0.1 (заморожен до 20.12.2026). Стек и sighash v6 —
//! `spec/zcash-integration.md`. Только testnet, прототип: **не для реальных денег**.
//!
//! ## Состав (состояние скелета, 13.12)
//! - [`memo`] — конвенция «32-байтный хэш + нули» (инвариант 9) — **готово, с тестами**.
//! - [`plan`] — план платежа, комиссия ZIP-317 (переиспользована из `zbond-escrow-grid`) — **готово**.
//! - [`chain`] — трейт `ChainSource` + `MockSource` (unit-тесты без сети) — **готово**;
//!   lightwalletd/zebra — к 15–18.12.
//! - [`scan`] — приём по IVK: каркас с MockSource; **настоящая trial decryption** — с подключением
//!   `orchard` (Ironwood), к 15.12.
//! - [`keys`] — непрозрачные обёртки ключей; реальные типы — из `orchard` при интеграции.
//! - Пороговый FROST t-из-n и сборка PCZT/sighash v6 — 15–16.12 (см. план в контракте §9).
//!
//! ## Инварианты, которые держит слой
//! - Инв. 9: в memo — только 32-байтный хэш, остальное поле — нули ([`memo`]).
//! - Инв. 6: отправка из казны — только по порогу независимых ключей (FROST t-из-n; демо 2 из 3,
//!   основная сеть — D-74). Подписание — в отдельном модуле, без «сырых» трат одним ключом.

#![forbid(unsafe_code)]

pub mod chain;
pub mod error;
pub mod frost;
pub mod keys;
pub mod memo;
pub mod plan;
pub mod scan;
pub mod summary;

pub use error::TxError;

/// Затоши (10⁻⁸ ZEC); арифметика — только целые, как в `zbond-escrow-grid`.
pub type Zat = u64;

/// Consensus branch ID NU7 (ZIP-259): один для Testnet и Mainnet.
pub const BRANCH_ID_NU7: u32 = 0x7719_0AD9;

/// Version group ID tx v6 (ZIP-229).
pub const VERSION_GROUP_ID_V6: u32 = 0xD884_B698;

/// Активация NU7 на Testnet (ZIP-259) — нижняя граница валидности для демо.
pub const NU7_TESTNET_ACTIVATION: u64 = 4_465_026;
