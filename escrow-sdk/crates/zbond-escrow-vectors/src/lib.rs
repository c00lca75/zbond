//! # `zbond-escrow-vectors` — детерминированные тест-векторы EP-1 (аудит А-1.9)
//!
//! Генератор (`gen-vectors`) пишет JSON в `escrow-sdk/spec/test-vectors/`. Тесты крейта читают эти файлы и
//! (1) сверяют их побайтно с новой генерацией, (2) заново проверяют каждое значение функциями крейтов
//! `zbond-escrow-adaptor` и `zbond-escrow-grid`. Вторая, независимая реализация — `spec/tools/check_vectors.py`.
//!
//! Вся случайность берётся из `ChaCha20Rng::from_seed(seed)` (`rand_chacha` 0.3), seed записан в каждом файле.
//! Байты, которые функции крейтов вытянули из ГСЧ (nonce предподписи, nonce FROST, `x`/`k` оракула),
//! перехватываются [`RecordingRng`] и пишутся в вектор как `randomness`; тесты подают их обратно через
//! [`ReplayRng`]. Поэтому API крейтов для детерминизма менять не пришлось.
//!
//! Формат и соглашения — `spec/test-vectors/README.md`.

#![forbid(unsafe_code)]

use ff::{FromUniformBytes, PrimeField};
use rand_chacha::ChaCha20Rng;
use rand_core::{CryptoRng, RngCore, SeedableRng};
use serde_json::{Map, Value, json};
use zbond_escrow_adaptor::curve::{Point, Scalar, encode_point, encode_scalar};

pub mod gen_adaptor;
pub mod gen_curve;
pub mod gen_frost;
pub mod gen_grid;
pub mod gen_log2;
pub mod gen_oracle;

/// Версия формата файлов.
pub const FORMAT_VERSION: u64 = 1;

/// Имена файлов набора в порядке генерации.
pub const FILES: [&str; 6] = [
    "curve.json",
    "adaptor-single.json",
    "frost2-adaptor.json",
    "oracle.json",
    "grid.json",
    "log2_q16.json",
];

/// `p` (поле координат Pallas, `q_P` в спецификации), I2LEOSP_256.
pub const PALLAS_P_LE: [u8; 32] = [
    0x01, 0x00, 0x00, 0x00, 0xed, 0x30, 0x2d, 0x99, 0x1b, 0xf9, 0x4c, 0x09, 0xfc, 0x98, 0x46, 0x22,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x40,
];

/// Строчный hex.
pub fn hex(b: &[u8]) -> String {
    const D: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(2 * b.len());
    for x in b {
        s.push(D[usize::from(x >> 4)] as char);
        s.push(D[usize::from(x & 15)] as char);
    }
    s
}

/// Разбор hex (паника на мусоре: только для тестов и векторов).
pub fn unhex(s: &str) -> Vec<u8> {
    assert!(s.len() % 2 == 0, "odd hex length");
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).expect("hex"))
        .collect()
}

/// Ровно 32 байта из hex.
pub fn unhex32(s: &str) -> [u8; 32] {
    unhex(s).try_into().expect("32 bytes")
}

/// Ровно 64 байта из hex.
pub fn unhex64(s: &str) -> [u8; 64] {
    unhex(s).try_into().expect("64 bytes")
}

/// Скаляр: `I2LEOSP_256`, hex.
pub fn sc(s: &Scalar) -> String {
    hex(&encode_scalar(s))
}

/// Точка: `repr_P`, hex.
pub fn pt(p: &Point) -> String {
    hex(&encode_point(p))
}

/// `LEOS2IP_512(b) mod q` — так `SecretScalar::random` превращает 64 байта ГСЧ в скаляр.
pub fn wide_scalar(b: &[u8]) -> Scalar {
    let arr: [u8; 64] = b.try_into().expect("64 bytes");
    Scalar::from_uniform_bytes(&arr)
}

/// Seed файла: ASCII `"ZBOND-EP1-TV/" ‖ name`, дополненный нулями до 32 байт.
pub fn seed_for(name: &str) -> [u8; 32] {
    let mut s = [0u8; 32];
    let tag = format!("ZBOND-EP1-TV/{name}");
    assert!(tag.len() <= 32, "seed tag too long");
    s[..tag.len()].copy_from_slice(tag.as_bytes());
    s
}

/// ГСЧ файла: `ChaCha20Rng::from_seed(seed_for(name))` с записью вытянутых байтов.
pub fn rng_for(name: &str) -> RecordingRng<ChaCha20Rng> {
    RecordingRng::new(ChaCha20Rng::from_seed(seed_for(name)))
}

/// Обёртка ГСЧ, запоминающая все выданные байты (чтобы записать их в вектор как `randomness`).
pub struct RecordingRng<R> {
    inner: R,
    log: Vec<u8>,
}

impl<R: RngCore> RecordingRng<R> {
    /// Обернуть.
    pub fn new(inner: R) -> Self {
        Self {
            inner,
            log: Vec::new(),
        }
    }

    /// Забрать записанные байты и очистить журнал.
    pub fn take(&mut self) -> Vec<u8> {
        core::mem::take(&mut self.log)
    }

    /// `n` байт ГСЧ (журнал не трогается: значение и так попадёт в вектор).
    pub fn bytes(&mut self, n: usize) -> Vec<u8> {
        let mut v = vec![0u8; n];
        self.inner.fill_bytes(&mut v);
        v
    }

    /// 32 байта ГСЧ.
    pub fn bytes32(&mut self) -> [u8; 32] {
        self.bytes(32).try_into().expect("32")
    }
}

impl<R: RngCore> RngCore for RecordingRng<R> {
    fn next_u32(&mut self) -> u32 {
        rand_core::impls::next_u32_via_fill(self)
    }
    fn next_u64(&mut self) -> u64 {
        rand_core::impls::next_u64_via_fill(self)
    }
    fn fill_bytes(&mut self, dest: &mut [u8]) {
        self.inner.fill_bytes(dest);
        self.log.extend_from_slice(dest);
    }
    fn try_fill_bytes(&mut self, dest: &mut [u8]) -> Result<(), rand_core::Error> {
        self.fill_bytes(dest);
        Ok(())
    }
}

impl<R: RngCore + CryptoRng> CryptoRng for RecordingRng<R> {}

/// «ГСЧ», выдающий заранее записанные байты. **Только для воспроизведения тест-векторов**:
/// маркер `CryptoRng` здесь ложный по смыслу. Паника, если байтов не хватило.
pub struct ReplayRng {
    data: Vec<u8>,
    pos: usize,
}

impl ReplayRng {
    /// Из записанных байтов.
    pub fn new(data: Vec<u8>) -> Self {
        Self { data, pos: 0 }
    }

    /// Все ли байты израсходованы.
    pub fn exhausted(&self) -> bool {
        self.pos == self.data.len()
    }
}

impl RngCore for ReplayRng {
    fn next_u32(&mut self) -> u32 {
        rand_core::impls::next_u32_via_fill(self)
    }
    fn next_u64(&mut self) -> u64 {
        rand_core::impls::next_u64_via_fill(self)
    }
    fn fill_bytes(&mut self, dest: &mut [u8]) {
        let end = self.pos + dest.len();
        assert!(end <= self.data.len(), "ReplayRng exhausted");
        dest.copy_from_slice(&self.data[self.pos..end]);
        self.pos = end;
    }
    fn try_fill_bytes(&mut self, dest: &mut [u8]) -> Result<(), rand_core::Error> {
        self.fill_bytes(dest);
        Ok(())
    }
}

impl CryptoRng for ReplayRng {}

/// Общий заголовок файла.
pub fn header(file: &str, seed_name: &str, description: &str) -> Map<String, Value> {
    let seed = seed_for(seed_name);
    let mut m = Map::new();
    m.insert("file".into(), json!(file));
    m.insert("format_version".into(), json!(FORMAT_VERSION));
    m.insert(
        "status".into(),
        json!("EP-1 prototype P-1 test vectors. NOT for real money. Unaudited."),
    );
    m.insert("description".into(), json!(description));
    m.insert("seed".into(), json!(hex(&seed)));
    m.insert(
        "seed_ascii".into(),
        json!(String::from_utf8_lossy(
            &seed[..seed.iter().position(|b| *b == 0).unwrap_or(32)]
        )),
    );
    m.insert(
        "rng".into(),
        json!("rand_chacha 0.3 ChaCha20Rng::from_seed(seed); bytes consumed by crate functions are recorded as `randomness`"),
    );
    m.insert(
        "generator".into(),
        json!("escrow-sdk/crates/zbond-escrow-vectors (cargo run -p zbond-escrow-vectors --bin gen-vectors)"),
    );
    m
}

/// Скаляр из hex (канонический).
pub fn scalar_from_hex(s: &str) -> Scalar {
    Option::from(Scalar::from_repr(unhex32(s))).expect("canonical scalar")
}

/// Точка из hex (каноническая).
pub fn point_from_hex(s: &str) -> Point {
    zbond_escrow_adaptor::curve::decode_point(&unhex32(s)).expect("canonical point")
}

/// Все файлы набора: `(имя, содержимое)`.
pub fn generate_all() -> Vec<(&'static str, Value)> {
    vec![
        (FILES[0], gen_curve::generate()),
        (FILES[1], gen_adaptor::generate()),
        (FILES[2], gen_frost::generate()),
        (FILES[3], gen_oracle::generate()),
        (FILES[4], gen_grid::generate()),
        (FILES[5], gen_log2::generate()),
    ]
}

/// Текст файла: JSON с отступом 2 и переводом строки в конце.
pub fn render(v: &Value) -> String {
    let mut s = serde_json::to_string_pretty(v).expect("json");
    s.push('\n');
    s
}

/// Каталог векторов по умолчанию: `escrow-sdk/spec/test-vectors`.
pub fn default_dir() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../spec/test-vectors")
}

/// `x + p` в первых 255 битах кодировки (бит `ỹ` сохраняется). `None`, если не помещается в 255 бит.
/// Даёт неканоническую «псевдокодировку» той же точки (`x + p ≡ x mod p`), которую `abst_P` обязан отвергнуть.
pub fn add_p_to_x(enc: &[u8; 32]) -> Option<[u8; 32]> {
    let sign = enc[31] & 0x80;
    let mut x = *enc;
    x[31] &= 0x7f;
    let mut out = [0u8; 32];
    let mut carry = 0u16;
    for i in 0..32 {
        let s = u16::from(x[i]) + u16::from(PALLAS_P_LE[i]) + carry;
        out[i] = (s & 0xff) as u8;
        carry = s >> 8;
    }
    if carry != 0 || out[31] & 0x80 != 0 {
        return None;
    }
    out[31] |= sign;
    Some(out)
}
