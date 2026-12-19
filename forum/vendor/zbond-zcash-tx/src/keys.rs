//! Ключи казны/сделки. Реальные типы orchard; граница владения — инвариант 1:
//! ключи лежат только у владельца (zbondd/оператор ноды), в сеть уходят лишь подписи и доли.

use orchard::keys::{FullViewingKey, IncomingViewingKey, Scope};

/// Подготовленный IVK казны/сделки для trial decryption (Ironwood + Orchard домены).
/// Держится в `zbondd`/операторе ноды; в сканер передаётся по ссылке.
/// Тип — [`orchard::keys::IncomingViewingKey`]; подготовленная форма — `prepare()`.
#[derive(Clone)]
pub struct Ivk(pub IncomingViewingKey);

impl Ivk {
    /// Из полного ключа просмотра (внешняя сфера — адреса приёма казны).
    pub fn from_fvk(fvk: &FullViewingKey) -> Self {
        Ivk(fvk.to_ivk(Scope::External))
    }

    /// Подготовленная форма для скана (PreparedIncomingViewingKey из orchard::keys).
    pub fn prepare(&self) -> orchard::keys::PreparedIncomingViewingKey {
        self.0.prepare()
    }
}

/// Outgoing viewing key: восстановление исходящих (для сверки отправленных выплат).
#[derive(Clone)]
pub struct Ovk(pub orchard::keys::OutgoingViewingKey);

/// Доля порогового ключа FROST t-из-n (казна: демо 2 из 3; основная сеть — D-74).
/// Хранится только у держателя; в `sign_threshold` передаётся по ссылке и не логируется.
/// Реальный тип доли — `reddsa::frost::redpallas::keys::KeyPackage` (модуль [`crate::frost`]).
#[derive(Clone, Debug)]
pub struct KeySharePlaceholder {
    pub participant: u16,
    /// Непрозрачные байты доли; реальный тип — KeyPackage из `crate::frost`.
    pub raw: Vec<u8>,
}

/// Адрес казны/получателя (unified address, testnet). Валидация сети — при интеграции
/// `zcash_address` (отказ от mainnet-адресов в testnet-режиме — обязанность сборщика).
#[derive(Clone, Debug)]
pub struct TreasuryAddress(pub String);
