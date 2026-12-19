use core::fmt;

/// Ошибки крейта. Тексты не содержат секретов.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// 32 байта не являются канонической кодировкой точки Pallas.
    InvalidPoint,
    /// Точка — нейтральный элемент там, где он запрещён (`R + T`, `T`, ключ).
    IdentityPoint,
    /// 32 байта не являются канонической кодировкой скаляра (`S ≥ q`).
    InvalidScalar,
    /// Скаляр равен нулю там, где это запрещено.
    ZeroScalar,
    /// Предподпись не прошла проверку `[ŝ]G = (R' − T) + [c]rk`.
    InvalidPreSignature,
    /// Достроенная подпись не проходит проверку RedPallas.
    InvalidSignature,
    /// Секрет адаптора не соответствует точке: `[t]G ≠ T`.
    AdaptorSecretMismatch,
    /// Подпись и предподпись относятся к разным `R'`: извлечение невозможно.
    NonceMismatch,
    /// Доля подписи участника не прошла проверку (идентификатор FROST, сериализованный).
    InvalidSignatureShare(Vec<u8>),
    /// Некорректный набор участников (нужно ровно 2 различных, известных ключу).
    InvalidParticipants,
    /// Ошибка библиотеки FROST (DKG).
    Frost(String),
    /// Ключ сделки после DKG не годится для Orchard/Ironwood (`ak` с нечётным `ỹ`).
    OddAk,
    /// Номер исхода вне сетки объявления.
    OutcomeOutOfRange,
    /// Неизвестная оракулу сделка.
    UnknownDeal,
    /// Сделка уже объявлена этим оракулом.
    AlreadyAnnounced,
    /// Оракул уже аттестовал исход этой сделки (повторная аттестация запрещена).
    AlreadyAttested,
    /// Аттестация не соответствует объявлению: `[s_i]G ≠ T_i`.
    InvalidAttestation,
    /// Две аттестации не образуют доказательства вины (один и тот же исход или разные объявления).
    NotEquivocation,
    /// Нарушена политика подписанта (А-1.3, EP-1 §5.2): точка адаптора пакета не совпадает с
    /// локально пересчитанной точкой исхода или выплаты tx не совпадают с эталоном сетки.
    PolicyMismatch,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let s = match self {
            Error::InvalidPoint => "invalid Pallas point encoding",
            Error::IdentityPoint => "identity point not allowed",
            Error::InvalidScalar => "non-canonical scalar encoding",
            Error::ZeroScalar => "zero scalar not allowed",
            Error::InvalidPreSignature => "pre-signature verification failed",
            Error::InvalidSignature => "RedPallas signature verification failed",
            Error::AdaptorSecretMismatch => "adaptor secret does not match adaptor point",
            Error::NonceMismatch => "signature nonce does not match pre-signature",
            Error::InvalidSignatureShare(_) => "invalid signature share",
            Error::InvalidParticipants => "invalid participant set (need exactly 2)",
            Error::Frost(_) => "FROST error",
            Error::OddAk => "group key ak has odd y (not usable as Orchard ak)",
            Error::OutcomeOutOfRange => "outcome index out of range",
            Error::UnknownDeal => "unknown deal",
            Error::AlreadyAnnounced => "deal already announced",
            Error::AlreadyAttested => "deal already attested",
            Error::InvalidAttestation => "attestation does not match announcement",
            Error::NotEquivocation => "attestations do not prove equivocation",
            Error::PolicyMismatch => "signer policy mismatch (adaptor point or payouts)",
        };
        match self {
            Error::Frost(e) => write!(f, "{s}: {e}"),
            _ => f.write_str(s),
        }
    }
}

impl std::error::Error for Error {}
