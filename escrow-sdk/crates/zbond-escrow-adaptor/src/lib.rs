//! # `zbond-escrow-adaptor` — прототип P-1 (криптографическое ядро EP-1)
//!
//! **Прототип. Не для реальных денег. Не проходил аудит.** См. `SECURITY.md` в корне крейта.
//!
//! Что внутри:
//! - [`adaptor`] — одиночная адапторная подпись Шнорра для RedPallas `SpendAuthSig`
//!   (спецификация Zcash v2026.9.1 §5.4.7, §5.4.7.1) с рерандомизацией ключа `rk = ak + [α]G`.
//!   Достроенная подпись проходит штатную `reddsa::VerificationKey<orchard::SpendAuth>::verify`.
//! - [`frost2`] — FROST 2 из 2 (DKG из `reddsa::frost::redpallas`) с адаптором: совместная
//!   предподпись под `rk` с точкой исхода `T`.
//! - [`oracle`] — оракул исходов с ключом и nonce на сделку (`P = [x]G`, `R_o = [k]G`),
//!   точки исходов `T_i`, аттестация `s_i`, доказательство двойной аттестации, делинеаризованная
//!   сумма двух оракулов (комитет + валидаторы), трейт [`oracle::Oracle`].
//!
//! Чего нет (следующий шаг): транзакции Zcash (PCZT, tx v6, ZIP-244/229 sighash). Подписываемое
//! сообщение здесь — 32-байтовая заглушка [`Sighash`].
//!
//! ## Обозначения
//! - `G` — генератор `SpendAuthSig^Orchard`: `GroupHash^P("z.cash:Orchard", "G")` (§5.4.7.1).
//! - `q` — порядок группы Pallas (`r_P` в спецификации).
//! - `H*(B) = LEOS2IP_512(BLAKE2b-512("Zcash_RedPallasH", B)) mod q` (§5.4.7, §5.4.1.2).
//! - `enc(P)` — `repr_P(P)`, 32 байта, каноническая кодировка (ZIP-216).
//! - Подпись RedPallas: `σ = enc(R) ‖ I2LEOSP_256(S)`, проверка `[S]G = R + [c]vk`,
//!   `c = H*(enc(R) ‖ enc(vk) ‖ M)` (`h_G = 1` для Pallas).

#![forbid(unsafe_code)]
#![deny(missing_docs)]

pub mod adaptor;
pub mod curve;
pub mod frost2;
pub mod oracle;

mod error;
pub use error::Error;

/// Подписываемое сообщение: 32-байтовый sighash транзакции.
///
/// **Заглушка прототипа.** В рабочей версии это ZIP-244/ZIP-229 sighash tx v6 (Ironwood), который
/// зависит от `nConsensusBranchId` (каждый network upgrade обнуляет заранее подписанные CET, `p1` §2.3).
pub type Sighash = [u8; 32];

/// Результат операций крейта.
pub type Result<T> = core::result::Result<T, Error>;
