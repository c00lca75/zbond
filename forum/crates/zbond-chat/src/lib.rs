//! Deal messenger core over DC-1 (`docs/spec/deal-chat/DC-1.md`), shared by the `zbond-chat` CLI and `zbondd`.
//!
//! Transport: a relay directory standing in for the node network. The relay stores only opaque blobs
//! named by their BLAKE3 hash: handshakes (`hs/`), envelopes (`env/`), disclosures (`disclosures/`),
//! plus signed KEM addresses (`certs/`, stands in for `KeyBundle` on chain) and a mock of the chain's
//! finalized `DisputeOpen` with its panel (`chain/disputes/<deal>`).
//!
//! Local state (`home`): `seed` (secret), `deals.json`, `sessions/<deal>.bin` (secret: k_root and all
//! envelopes), `log/<deal>.jsonl` (decrypted messages), `anchors_in/<deal>.bin` (peer anchor proposal
//! awaiting confirmation), `processed` (relay files already handled).
//! Relay `dir/` holds signed directory profiles (DC-1 §11, demo stand-in for the nick registry).
//! Demo only: local files are not encrypted at rest (the product keeps them in the zbondd vault).

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use zbond_deal_chat::error::{
    E_DC_AEAD, E_DC_ANCHOR, E_DC_FORMAT, E_DC_GAP, E_DC_KEM, E_DC_PEER, E_DC_REPLAY,
    E_DC_UNKNOWN_TAG,
};
use zbond_deal_chat::{
    addr_cert, disclose, handshake_recv, handshake_send, juror_open, merge, verify_addr_cert,
    DcError, DisputeGate, Party, PartyPublic, Session, Transcript,
};

pub mod platform;
pub mod secrets;
pub mod ub;

/// А-54.6, UB-1 (doc 56): every envelope is class 4 (16 KiB of plaintext room). A short text, a long one and the
/// safe's protocol messages are one size (21 141 bytes, one UB-1 unit), so a copy of the relay cannot tell them apart.
pub const MIN_CLASS: u8 = 4;

/// А-54.1: a disclosure on the relay drops its cleartext `deal32` (0) and `ID_J` (1). Anyone who lists the relay
/// saw which deal went to a dispute and who judges it; the juror knows both and puts them back to open it
/// (`full_form`). The KEM ciphertext and the AEAD box are DC-1 §6 unchanged, so the vectors still hold.
pub fn relay_form(d: &[u8]) -> R<Vec<u8>> {
    use zbond_deal_chat::cbor::{decode, encode, Value};
    let v = decode(d).map_err(|c| format!("disclosure: cbor {c:#x}"))?;
    let m = v.as_map().ok_or("disclosure: not a map")?;
    let keep: Vec<(Value, Value)> = m
        .iter()
        .filter(|(k, _)| !matches!(k.as_uint(), Some(0 | 1)))
        .cloned()
        .collect();
    Ok(encode(&Value::Map(keep)))
}

/// The DC-1 form of a relay-form disclosure for `deal` and juror `me`; `None` for a blob already in DC-1 form.
pub fn full_form(b: &[u8], deal: &[u8; 32], me: &[u8; 32]) -> Option<Vec<u8>> {
    use zbond_deal_chat::cbor::{decode, encode, Value};
    let v = decode(b).ok()?;
    let m = v.as_map()?;
    if m.iter().any(|(k, _)| k.as_uint() == Some(0)) {
        return None;
    }
    let mut e = vec![(0u64, Value::bytes(deal)), (1, Value::bytes(me))];
    for (k, x) in m {
        e.push((k.as_uint()?, x.clone()));
    }
    Some(encode(&Value::umap(e)))
}
mod typed;
pub use typed::{fmt_zec, parse_zec, DirRecord, History, HistoryItem, SeenCard};

pub const KIND_TEXT: u64 = 0;
pub const KIND_SYSTEM: u64 = 4;
pub use zbond_deal_chat::escrow::KIND_ESCROW;
pub use zbond_deal_chat::typed::{KIND_REP, KIND_TERMS};

pub type R<T> = Result<T, String>;

/// А-110: the public juror of appeals. Its seed is a constant, so its "secret" keys are known to everyone: a
/// disclosure to it is a publication that anyone can verify, not a secret.
pub fn public_juror() -> zbond_deal_chat::Party {
    zbond_deal_chat::Party::from_seed(&zbond_deal_chat::prim::h("ZKF_PubJuror_v1", &[b"appeal"]))
}

pub fn chain_id() -> [u8; 32] {
    zbond_deal_chat::prim::h("ZKF_DcDemo_v1", &[b"zbond-devnet-demo"])
}

pub fn hex32(s: &str) -> R<[u8; 32]> {
    let v = hex::decode(s.trim()).map_err(|e| format!("bad hex: {e}"))?;
    v.try_into()
        .map_err(|_| "expected 32 bytes of hex".to_string())
}

/// Atomic write with fsync: a session must be durable before its envelope leaves (DC-1 §3, А-12.5).
pub fn write_atomic(path: &Path, data: &[u8]) -> R<()> {
    if let Some(d) = path.parent() {
        fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    let tmp = path.with_extension("tmp");
    {
        let mut f = fs::File::create(&tmp).map_err(|e| e.to_string())?;
        f.write_all(data).map_err(|e| e.to_string())?;
        // А-75: no write time on disk. A native node may write straight into a shared relay folder, and a file's
        // mtime there says who talked when; the gateway already forgets it (`zbond-webgate` `forget_time`).
        #[cfg(not(target_os = "wasi"))]
        {
            let t = std::time::UNIX_EPOCH;
            let _ = f.set_times(fs::FileTimes::new().set_modified(t).set_accessed(t));
        }
        f.sync_all().map_err(|e| e.to_string())?;
    }
    fs::rename(&tmp, path).map_err(|e| e.to_string())
}

/// Publishes `data` (a record of the kind `dir` named) as one UB-1 blob in `b/` (doc 56 §3в); returns its name.
/// Like [`put_blob`], and the exact blob (same name, same bytes) is also kept in `outbox` (А-101): a relay that loses
/// it (wiped, replaced) gets it back on the next sync. The blob is already sealed for the peer: nothing new leaks.
/// А-102: zero bits a chat request's blob name (its BLAKE3 hash) must start with before the person it is for even
/// opens it: about 2^18 short hashes (a fraction of a second natively, about a second in the browser) per request.
/// Each request is its own blob, processed once by name, so the work cannot be reused. Spam costs work, and a
/// request without it costs the receiver nothing (no decapsulation).
pub const HS_WORK_BITS: u32 = 18;

/// Folder (in the home) of the blobs I sent, kept for [`Home::republish_outbox`].
const OUTBOX: &str = "outbox";

fn put_blob_kept(relay: &Path, dir: &str, data: &[u8], outbox: &Path) -> R<String> {
    let kind = ub::Kind::of_dir(dir).ok_or_else(|| format!("no record kind for {dir}"))?;
    // А-102: a chat request (handshake) carries proof of work in its name; nothing else needs it
    let blob = if dir == "hs" {
        ub::wrap_work(kind, data, HS_WORK_BITS)
    } else {
        ub::wrap(kind, data)
    };
    let name = format!("{}.bin", blake3::hash(&blob).to_hex());
    let _ = std::fs::create_dir_all(outbox);
    let _ = write_atomic(&outbox.join(&name), &blob);
    write_atomic(&relay.join(ub::DIR).join(&name), &blob)?;
    ub::learn(&name, Some(kind), None);
    #[cfg(target_os = "wasi")]
    listing::added(relay, &name);
    Ok(name)
}

fn put_blob(relay: &Path, dir: &str, data: &[u8]) -> R<String> {
    let kind = ub::Kind::of_dir(dir).ok_or_else(|| format!("no record kind for {dir}"))?;
    let blob = ub::wrap(kind, data);
    let name = format!("{}.bin", blake3::hash(&blob).to_hex());
    write_atomic(&relay.join(ub::DIR).join(&name), &blob)?;
    ub::learn(&name, Some(kind), None);
    #[cfg(target_os = "wasi")]
    listing::added(relay, &name);
    Ok(name)
}

/// The names in `b/`. In the browser a directory listing is two HTTP round trips over the whole folder and one sync
/// asks for it once per record kind and deal, so within one [`Home::sync`] pass the listing is read once and shared
/// (А-77.17); outside a pass (a lookup the person asked for, such as a nick) it is always read afresh. Blobs are never
/// changed in place, and this client's own new blob is added to the shared listing at once.
fn blob_names(relay: &Path) -> Vec<String> {
    #[cfg(target_os = "wasi")]
    if let Some(v) = listing::get(relay) {
        return v;
    }
    let v: Vec<String> = fs::read_dir(relay.join(ub::DIR))
        .map(|rd| {
            rd.flatten()
                .map(|e| e.file_name().to_string_lossy().to_string())
                .filter(|n| n.ends_with(".bin"))
                .collect()
        })
        .unwrap_or_default();
    #[cfg(target_os = "wasi")]
    listing::put(relay, &v);
    v
}

#[cfg(target_os = "wasi")]
mod listing {
    use std::path::{Path, PathBuf};
    use std::sync::Mutex;

    /// `Some` only while a sync pass runs: the relay it is for and, once read, the listing.
    type Cached = Option<(PathBuf, Option<Vec<String>>)>;
    static CACHE: Mutex<Cached> = Mutex::new(None);

    fn lock() -> std::sync::MutexGuard<'static, Cached> {
        CACHE.lock().unwrap_or_else(|e| e.into_inner())
    }
    /// Marks one sync pass; the shared listing is dropped when it ends, however it ends.
    pub(crate) struct Pass;
    impl Pass {
        pub(crate) fn begin(relay: &Path) -> Pass {
            *lock() = Some((relay.to_path_buf(), None));
            Pass
        }
    }
    impl Drop for Pass {
        fn drop(&mut self) {
            *lock() = None;
        }
    }
    pub(crate) fn get(relay: &Path) -> Option<Vec<String>> {
        match lock().as_ref() {
            Some((p, Some(v))) if p == relay => Some(v.clone()),
            _ => None,
        }
    }
    pub(crate) fn put(relay: &Path, v: &[String]) {
        if let Some((p, slot)) = lock().as_mut() {
            if p == relay {
                *slot = Some(v.to_vec());
            }
        }
    }
    pub(crate) fn added(relay: &Path, name: &str) {
        if let Some((p, Some(v))) = lock().as_mut() {
            if p == relay && !v.iter().any(|n| n == name) {
                v.push(name.to_string());
            }
        }
    }
}

/// Names of the blobs holding records of the kind `dir` named, sorted. The relay has one folder (UB-1), so a blob
/// is read once to learn its kind; its inner bytes are kept for the [`read_blob`] that follows (А-59: after that a
/// client reads only what is new to it). А-113: the kinds learned are kept in the home, so a reload (a new browser
/// tab, a restarted app) reads only the blobs the relay gained since — none of the old ones — to sort them. A blob
/// whose bytes do not hash to its name came corrupted: read it again next time.
pub(crate) fn list_names(relay: &Path, dir: &str) -> Vec<String> {
    let Some(want) = ub::Kind::of_dir(dir) else {
        return vec![];
    };
    let mut v = blob_names(relay);
    // what the folder holds now: the index is saved against this, so removed blobs do not stay in it forever
    ub::observe(&v);
    v.retain(|n| {
        let k = match ub::kind_of(n) {
            Some(k) => k,
            None => {
                count_blob_read();
                let Some(b) = read_relay(&relay.join(ub::DIR).join(n)) else {
                    return false;
                };
                if *n != format!("{}.bin", blake3::hash(&b).to_hex()) {
                    return false;
                }
                match ub::unwrap(&b) {
                    Some((k, _)) => {
                        ub::learn(n, Some(k), Some(b));
                        Some(k)
                    }
                    None => {
                        ub::learn(n, None, None);
                        None
                    }
                }
            }
        };
        k == Some(want)
    });
    v.sort();
    v
}

/// A directory record's verification result, cached by file name (А-74).
pub(crate) type DirVerdict = Result<
    zbond_deal_chat::profile::Profile,
    (zbond_deal_chat::DcError, zbond_deal_chat::profile::Claimed),
>;

/// The largest relay file a client reads (the gateway refuses larger writes too: `zbond_webgate::MAX_FILE`).
pub const RELAY_MAX: u64 = 4 << 20;

/// Relay blob files this process read (or tried to): in the browser every one is an HTTP round trip, so this is what
/// a reload costs. It must not grow with the size of the relay when nothing on it is new (А-113). Diagnostics, tests.
static BLOB_READS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

pub fn blob_reads() -> u64 {
    BLOB_READS.load(std::sync::atomic::Ordering::Relaxed)
}

fn count_blob_read() {
    BLOB_READS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

/// A relay file, read only if it is a regular file of at most [`RELAY_MAX`] bytes (А-74: a huge file, `/dev/zero`
/// behind a link or a named pipe on a shared relay must not exhaust memory or hang the reader).
pub(crate) fn read_relay(p: &Path) -> Option<Vec<u8>> {
    use std::io::Read;
    let ok = |m: fs::Metadata| m.is_file() && m.len() <= RELAY_MAX;
    // native: look before opening (opening a named pipe would block); in the browser a path stat is one more HTTP
    // round trip, so the open file's own stat is used there (the browser relay has no pipes or devices)
    #[cfg(not(target_os = "wasi"))]
    if !fs::metadata(p).is_ok_and(ok) {
        return None;
    }
    let f = fs::File::open(p).ok()?;
    #[cfg(target_os = "wasi")]
    if !f.metadata().is_ok_and(ok) {
        return None;
    }
    let mut b = Vec::new();
    f.take(RELAY_MAX + 1).read_to_end(&mut b).ok()?;
    (b.len() as u64 <= RELAY_MAX).then_some(b)
}

/// The record inside one UB-1 blob of the kind `dir` names, or `None` if it is gone, its bytes do not hash to its
/// name (read again later) or it holds another kind.
pub(crate) fn read_blob(relay: &Path, dir: &str, name: &str) -> Option<Vec<u8>> {
    read_blob_both(relay, dir, name).map(|(_, inner)| inner)
}

/// [`read_blob`] with the blob itself (header and fill), whose name is its hash: a certificate or a disclosure is
/// read once, and the record inside it can go into the home in the same pass (А-113).
pub(crate) fn read_blob_both(relay: &Path, dir: &str, name: &str) -> Option<(Vec<u8>, Vec<u8>)> {
    let want = ub::Kind::of_dir(dir)?;
    let blob = match ub::take(name) {
        Some(b) if ub::kind_of(name) == Some(Some(want)) => b,
        _ => {
            let b = read_relay(&relay.join(ub::DIR).join(name))?;
            count_blob_read();
            if *name != format!("{}.bin", blake3::hash(&b).to_hex()) {
                return None;
            }
            b
        }
    };
    let (k, inner) = ub::unwrap(&blob)?;
    if k != want {
        return None;
    }
    let inner = inner.to_vec();
    Some((blob, inner))
}

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn random32() -> [u8; 32] {
    let mut b = [0u8; 32];
    getrandom::getrandom(&mut b).expect("OS RNG");
    b
}

pub fn role_name(d: u8) -> &'static str {
    if d == 0 {
        "buyer"
    } else {
        "seller"
    }
}

pub fn short(s: &str) -> String {
    s.chars().take(8).collect()
}

pub fn render(kind: u64, body: &[u8]) -> String {
    match kind {
        KIND_SYSTEM => format!("[system: {} bytes]", body.len()),
        KIND_TERMS => "[deal terms]".to_string(),
        KIND_REP => "[verifiable deal history]".to_string(),
        KIND_ESCROW => match zbond_deal_chat::escrow::EscMsg::parse(body) {
            Ok(m) => format!("[escrow: {}]", m.name()),
            Err(_) => "[escrow: invalid message]".to_string(),
        },
        _ => String::from_utf8_lossy(body).to_string(),
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Deal {
    pub deal: String,
    pub role: String,
    pub peer: String,
    #[serde(default)]
    pub title: String,
}

impl Deal {
    pub fn my_role(&self) -> u8 {
        if self.role == "buyer" {
            0
        } else {
            1
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct LogLine {
    pub d: u8,
    pub i: u64,
    pub kind: u64,
    pub time: u64,
    pub text: String,
    /// BLAKE3 of the envelope (hex): a per-message fingerprint to compare over a second channel.
    #[serde(default)]
    pub env_hash: String,
    /// Raw body (hex) for typed kinds (`KIND_TERMS`, `KIND_REP`, `KIND_ESCROW`); empty otherwise.
    #[serde(default)]
    pub raw: String,
}

fn raw_of(kind: u64, body: &[u8]) -> String {
    if kind == KIND_TERMS || kind == KIND_REP || kind == KIND_ESCROW {
        hex::encode(body)
    } else {
        String::new()
    }
}

/// What a sync produced, for a CLI or a UI to show.
#[derive(Clone, Debug, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    SessionOpened {
        deal: String,
    },
    HandshakeWaiting {
        name: String,
    },
    HandshakeRejected {
        name: String,
        code: String,
    },
    Message {
        deal: String,
        d: u8,
        i: u64,
        kind: u64,
        text: String,
    },
    Dropped {
        deal: String,
        i: u64,
        code: String,
    },
    Rejected {
        deal: String,
        code: String,
    },
    AnchorAccepted {
        deal: String,
        k: u64,
        n0: u64,
        n1: u64,
    },
    AnchorCosigned {
        deal: String,
        k: u64,
        n0: u64,
        n1: u64,
    },
    AnchorProposed {
        deal: String,
        k: u64,
        n0: u64,
        n1: u64,
    },
    AnchorRejected {
        deal: String,
        code: String,
    },
}

/// Files of `relay/dir` ending in `ext` that `known` does not yet have (by stem), with their bytes, in name order.
fn list_raw_new(
    relay: &Path,
    dir: &str,
    ext: &str,
    known: impl Fn(&str) -> bool,
) -> Vec<(String, Vec<u8>)> {
    let mut names: Vec<String> = fs::read_dir(relay.join(dir))
        .map(|rd| {
            rd.flatten()
                .map(|e| e.file_name().to_string_lossy().to_string())
                .filter_map(|n| n.strip_suffix(ext).map(str::to_string))
                .filter(|n| !known(n))
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
        .into_iter()
        .filter_map(|n| {
            let b = read_relay(&relay.join(dir).join(format!("{n}{ext}")))?;
            Some((n, b))
        })
        .collect()
}

/// MOCK chain: every finalized `DisputeOpen` (deal hex → panel juror IDs). Read whole, like a light client reads
/// whole blocks (А-54.4): asking for one deal by name told the relay which deals each client is in.
pub fn mock_disputes(relay: &Path) -> std::collections::BTreeMap<String, Vec<String>> {
    list_raw_new(&relay.join("chain"), "disputes", "", |n| n.contains('.'))
        .into_iter()
        .map(|(deal, b)| {
            let ids = String::from_utf8_lossy(&b)
                .lines()
                .map(|l| l.trim().to_string())
                .filter(|l| !l.is_empty())
                .collect();
            (deal, ids)
        })
        .collect()
}

/// MOCK of the light client check (DC-1 §6.1): a file `chain/disputes/<deal>` lists the juror IDs of a
/// finalized `DisputeOpen`. In the product zbondd verifies finality and the panel itself.
pub struct FileGate(pub PathBuf);

impl DisputeGate for FileGate {
    fn allowed(&self, deal32: &[u8; 32], juror_id: &[u8; 32]) -> bool {
        mock_disputes(&self.0)
            .get(&hex::encode(deal32))
            .is_some_and(|ids| ids.contains(&hex::encode(juror_id)))
    }
}

/// How a peer's anchor proposal is handled on sync.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum AnchorPolicy {
    /// CLI demo: co-sign immediately (the terminal user ran `sync`).
    AutoCosign,
    /// zbondd (FE-1 §5): park the proposal; it is co-signed only after confirmation in the trusted window.
    Park,
}

pub struct Home {
    pub dir: PathBuf,
    pub relay: PathBuf,
    pub me: Party,
    /// `hs` blob name → peek result (DC-1 §2.2a): each foreign handshake is decapsulated once, not on every poll.
    peeked: std::sync::Mutex<std::collections::HashMap<String, Option<(String, String)>>>,
    /// `env` blob name → bytes: envelopes of other deals are tried on every sync, but fetched once (immutable).
    envs: std::sync::Mutex<std::collections::HashMap<String, std::sync::Arc<Vec<u8>>>>,
    /// `dir` blob name → bytes that hash right (valid or not): each record is fetched once per run.
    /// Directory records by file name with their verification result (А-74: a content-addressed record verifies
    /// the same way every time, so its signatures are checked once, not on every nick lookup).
    pub(crate) dirs:
        std::sync::Mutex<std::collections::HashMap<String, std::sync::Arc<DirVerdict>>>,
    /// `<deal>/<parties>/<blob name>` → what opening that disclosure gave. Blobs are content-addressed, so a result never
    /// goes stale: the arbiter's view polls without decapsulating every disclosure again (А-49.6).
    opened: std::sync::Mutex<std::collections::HashMap<String, Opened>>,
    /// А-54.2: every published `AddrCert` read so far (ID hex → bytes). A peer's cert is never fetched by its name:
    /// the relay would learn whom I look up. On a miss every cert not yet read is fetched, as every client does.
    certs: std::sync::Mutex<std::collections::HashMap<String, Vec<u8>>>,
    /// Certificates that did not verify, with how many times: after [`CERT_TRIES`] they are not read again.
    bad_certs: std::sync::Mutex<std::collections::HashMap<String, u8>>,
    /// UB-1: certificate blobs already taken in (by blob name; `certs` is keyed by the ID inside).
    seen_certs: std::sync::Mutex<std::collections::HashSet<String>>,
    /// А-97: names of the relay's certificate files that are mine, from the last listing (empty = the relay has none
    /// of mine, whatever the cache above remembers, so `republish_cert` puts it back).
    my_certs: std::sync::Mutex<std::collections::HashSet<String>>,
    /// А-54.3: disclosure blobs already fetched. Every client fetches every disclosure once, so the relay cannot
    /// tell the arbiter (who opens them) from anyone else.
    /// The bytes are kept: the juror opens them from here, never with a second fetch of its own.
    seen_disclosures: std::sync::Mutex<std::collections::BTreeMap<String, Vec<u8>>>,
    /// А-113: ID hex → the `blobcache/` record of its verified certificate from the last run, so a reload finds a
    /// peer's keys without reading the relay again.
    cert_by_id: std::sync::Mutex<std::collections::BTreeMap<String, String>>,
    /// А-55.3: the chain's name registry (name → owner ID), when a node is configured. A registered name belongs
    /// to its owner only: directory profiles of other IDs with that nick are impostors (`typed::nick_of`).
    pub registry: std::sync::Mutex<Option<std::collections::BTreeMap<String, [u8; 32]>>>,
    /// А-113: relay disclosure name → the record in `blobcache/` holding it (read from there, not the relay).
    disc_cached: std::sync::Mutex<BTreeMap<String, String>>,
    /// А-113: what [`Self::save_seen`] would write differs from what is on disk.
    seen_dirty: std::sync::atomic::AtomicBool,
}

/// А-63: reads of a certificate that does not verify before it is skipped for good (in this process).
const CERT_TRIES: u8 = 3;

/// А-113: what a reload of the home remembers about the relay, so it reads only what is new. Nothing private: blob
/// names (hashes), the verified public address certificates' bytes, and the names of disclosures already fetched.
/// The home is the client's own state (encrypted at rest by the web runtime, owner-only natively).
#[derive(Serialize, Deserialize, Default)]
struct Seen {
    #[serde(default)]
    relay: String,
    /// ID hex → the record in `blobcache/` holding its verified address certificate (named by the record's hash).
    #[serde(default)]
    certs: BTreeMap<String, String>,
    /// Relay blob names of the certificates already taken in (each has its record in `blobcache/`).
    #[serde(default)]
    seen: Vec<String>,
    /// Relay blob names of my own certificate (a sync that finds none publishes it again).
    #[serde(default)]
    mine: Vec<String>,
    /// Certificates that do not verify, by blob name: never read again.
    #[serde(default)]
    bad: std::collections::HashMap<String, u8>,
    /// Relay blob name → the record in `blobcache/` holding the disclosure already fetched.
    #[serde(default)]
    disclosures: BTreeMap<String, String>,
}

/// The file of the [`Seen`] state, and the folder of the records it points at (each named by its own hash, so a
/// damaged copy is noticed and read again). Only records that are public anyway: signed address certificates and
/// disclosures the relay hands to every client.
const SEEN_FILE: &str = "relay-seen.json";
const BLOB_CACHE: &str = "blobcache";

impl Seen {
    /// The last run's state for this relay, or an empty one (another relay's file is not trusted: the names describe
    /// another folder). A certificate whose bytes are gone from `blobcache/` is forgotten, so it is read again.
    fn load(dir: &Path, relay: &Path) -> Seen {
        let empty = Seen {
            relay: relay.to_string_lossy().to_string(),
            ..Default::default()
        };
        let Ok(b) = fs::read(dir.join(SEEN_FILE)) else {
            return empty;
        };
        let Ok(mut s) = serde_json::from_slice::<Seen>(&b) else {
            return empty;
        };
        if s.relay != empty.relay {
            return empty;
        }
        let have = |h: &str| dir.join(BLOB_CACHE).join(format!("{h}.bin")).is_file();
        s.certs.retain(|_, h| have(h));
        s.disclosures.retain(|_, h| have(h));
        s.bad.retain(|_, k| *k >= CERT_TRIES);
        s
    }
}

/// Overwrites a file with zeros, syncs and removes it (best effort: an SSD may keep old blocks; the product keeps
/// the home encrypted, so erasing its key is what counts).
pub fn wipe_file(p: &Path) {
    if let (Ok(m), Ok(mut f)) = (fs::metadata(p), fs::OpenOptions::new().write(true).open(p)) {
        let _ = f
            .write_all(&vec![0u8; m.len() as usize])
            .and_then(|_| f.sync_all());
    }
    let _ = fs::remove_file(p);
}

/// Creates an identity and publishes its signed KEM address. Returns the ID.
pub fn init(home: &Path, relay: &Path, seed: Option<[u8; 32]>) -> R<[u8; 32]> {
    let p = home.join("seed");
    if p.exists() {
        return Err("identity already exists".into());
    }
    let seed = seed.unwrap_or_else(random32);
    // Owner-only home and seed on every OS (Unix 0700/0600, Windows protected DACL): FE-1 §9.
    platform::ensure_private_dir(home)?;
    platform::write_secret(&p, hex::encode(seed).as_bytes())?;
    let me = Party::from_seed(&seed);
    put_blob(relay, "certs", &addr_cert(&chain_id(), &me))?;
    Ok(me.id())
}

/// MOCK chain: finalize a `DisputeOpen` with a one-juror panel.
pub fn mock_dispute_open(relay: &Path, deal: &[u8; 32], juror: &[u8; 32]) -> R<()> {
    write_atomic(
        &relay.join("chain").join("disputes").join(hex::encode(deal)),
        format!("{}\n", hex::encode(juror)).as_bytes(),
    )
}

impl Home {
    /// The account's money seed for its Zcash wallet: from the identity seed under its own domain (invariant 2:
    /// the wallet's keys are not identity keys and do not reveal them).
    pub fn money_seed(&self) -> R<[u8; 32]> {
        let s = fs::read_to_string(self.dir.join("seed")).map_err(|_| "no identity".to_string())?;
        let mut h = blake3::Hasher::new_derive_key("ZKF_MoneySeed_Zcash_v1");
        h.update(&hex32(s.trim())?);
        Ok(*h.finalize().as_bytes())
    }

    pub fn load(dir: &Path, relay: &Path) -> R<Home> {
        let s = fs::read_to_string(dir.join("seed"))
            .map_err(|_| "no identity: run `init` first".to_string())?;
        // А-113: what the blobs of this relay turned out to hold, from the last run: a reload sorts nothing again
        ub::open(dir, relay);
        let seen = Seen::load(dir, relay);
        Ok(Home {
            dir: dir.to_path_buf(),
            relay: relay.to_path_buf(),
            me: Party::from_seed(&hex32(&s)?),
            peeked: Default::default(),
            envs: Default::default(),
            dirs: Default::default(),
            opened: Default::default(),
            certs: Default::default(),
            bad_certs: std::sync::Mutex::new(seen.bad),
            // a certificate whose record is still in `blobcache/` is not fetched again (А-113)
            seen_certs: std::sync::Mutex::new(seen.seen.into_iter().collect()),
            my_certs: std::sync::Mutex::new(seen.mine.into_iter().collect()),
            seen_disclosures: Default::default(),
            cert_by_id: std::sync::Mutex::new(seen.certs),
            registry: Default::default(),
            disc_cached: std::sync::Mutex::new(seen.disclosures),
            seen_dirty: std::sync::atomic::AtomicBool::new(false),
        })
    }

    pub fn deals(&self) -> Vec<Deal> {
        fs::read(self.dir.join("deals.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    fn save_deals(&self, d: &[Deal]) -> R<()> {
        write_atomic(
            &self.dir.join("deals.json"),
            &serde_json::to_vec_pretty(d).unwrap(),
        )
    }

    pub fn deal(&self, hexid: &str) -> R<Deal> {
        let id = hex::encode(hex32(hexid)?);
        self.deals()
            .into_iter()
            .find(|d| d.deal == id)
            .ok_or_else(|| format!("unknown deal {id}: add it first"))
    }

    fn session_path(&self, deal: &str) -> PathBuf {
        self.dir.join("sessions").join(format!("{deal}.bin"))
    }

    /// А-113: writes back which blobs the relay holds and what kind each turned out to be (best effort). Done at the
    /// end of a pass that listed the relay, so the next run does not read the blobs it already sorted.
    pub(crate) fn save_index(&self) {
        ub::save();
        self.save_seen();
    }

    fn mark_seen(&self) {
        self.seen_dirty
            .store(true, std::sync::atomic::Ordering::Relaxed);
    }

    /// А-113: writes [`Seen`] when it changed (a new certificate, a disclosure, my own cert gone from the relay).
    fn save_seen(&self) {
        use std::sync::atomic::Ordering;
        if !self.seen_dirty.swap(false, Ordering::Relaxed) {
            return;
        }
        let s = Seen {
            relay: self.relay.to_string_lossy().to_string(),
            certs: self
                .cert_by_id
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone(),
            seen: self
                .seen_certs
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .iter()
                .cloned()
                .collect(),
            mine: self
                .my_certs
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .iter()
                .cloned()
                .collect(),
            bad: self
                .bad_certs
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .iter()
                .filter(|(_, k)| **k >= CERT_TRIES)
                .map(|(n, k)| (n.clone(), *k))
                .collect(),
            disclosures: self
                .disc_cached
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone(),
        };
        let ok = serde_json::to_vec(&s)
            .map_err(|e| e.to_string())
            .and_then(|b| write_atomic(&self.dir.join(SEEN_FILE), &b));
        if ok.is_err() {
            self.mark_seen(); // a home that cannot be written costs re-reads, never a message
        }
    }

    /// А-113: a record this home took in earlier, from `blobcache/<hash>` (the file is named by its own hash, so a
    /// damaged copy is dropped like a damaged relay read, and the blob is fetched again).
    fn cached_record(&self, hash: &str) -> Option<Vec<u8>> {
        let b = fs::read(self.dir.join(BLOB_CACHE).join(format!("{hash}.bin"))).ok()?;
        (hash == blake3::hash(&b).to_hex().as_str()).then_some(b)
    }

    /// Keeps a record in the home under its own hash; returns that hash (`None` if the home cannot be written).
    /// The record is what the relay hands out publicly, without the UB-1 padding: 9 KiB instead of a 24 KiB blob
    /// (a page reload in the browser saves the whole home encrypted, so its size is paid on every save too).
    fn cache_record(&self, inner: &[u8]) -> Option<String> {
        let h = blake3::hash(inner).to_hex().to_string();
        let p = self.dir.join(BLOB_CACHE).join(format!("{h}.bin"));
        if !p.is_file() && write_atomic(&p, inner).is_err() {
            return None;
        }
        Some(h)
    }

    pub fn session(&self, deal: &str) -> R<Option<Session>> {
        match fs::read(self.session_path(deal)) {
            Ok(b) => Session::from_bytes(&b)
                .map(Some)
                .map_err(|e| format!("session file: {}", e.name())),
            Err(_) => Ok(None),
        }
    }

    fn save_session(&self, s: &Session) -> R<()> {
        platform::write_secret(&self.session_path(&hex::encode(s.deal32())), &s.to_bytes())
    }

    pub fn log(&self, deal: &str) -> Vec<LogLine> {
        let txt = fs::read_to_string(self.dir.join("log").join(format!("{deal}.jsonl")))
            .unwrap_or_default();
        let mut lines: Vec<LogLine> = txt
            .lines()
            .filter_map(|l| serde_json::from_str(l).ok())
            .collect();
        lines.sort_by_key(|l| (l.time, l.d, l.i));
        lines
    }

    fn log_append(&self, deal: &str, lines: &[LogLine]) -> R<()> {
        let p = self.dir.join("log").join(format!("{deal}.jsonl"));
        fs::create_dir_all(p.parent().unwrap()).map_err(|e| e.to_string())?;
        let mut f = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(p)
            .map_err(|e| e.to_string())?;
        for l in lines {
            writeln!(f, "{}", serde_json::to_string(l).unwrap()).map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    fn processed(&self) -> BTreeSet<String> {
        fs::read_to_string(self.dir.join("processed"))
            .unwrap_or_default()
            .lines()
            .map(str::to_string)
            .collect()
    }

    fn mark_processed(&self, names: &[String]) -> R<()> {
        let mut f = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.dir.join("processed"))
            .map_err(|e| e.to_string())?;
        for n in names {
            writeln!(f, "{n}").map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    /// Deals other people opened with me that I have not added yet (DC-1 §2.2a): `(deal, buyer ID)` in hex. Each one
    /// is a handshake on the relay that is for me and verifies in full for the buyer it names ([`handshake_peek`]).
    /// Accepting one = adding the deal as its seller; the next sync opens the session.
    /// Lines of a small local list file in the home (declined invitations, blocked IDs).
    fn local_list(&self, name: &str) -> BTreeSet<String> {
        fs::read_to_string(self.dir.join(name))
            .unwrap_or_default()
            .lines()
            .map(str::to_string)
            .collect()
    }

    fn local_add(&self, name: &str, v: &str) -> R<()> {
        let mut l = self.local_list(name);
        if l.insert(v.to_string()) {
            let txt: String = l.into_iter().map(|x| x + "\n").collect();
            write_atomic(&self.dir.join(name), txt.as_bytes())?;
        }
        Ok(())
    }

    /// Hide an invitation (local only: nothing is sent; the buyer is not told). With `block`, every
    /// invitation from that ID is hidden from now on.
    pub fn decline_invitation(&self, deal: &str, block: Option<&str>) -> R<()> {
        hex32(deal)?;
        self.local_add("declined", deal)?;
        if let Some(id) = block {
            hex32(id)?;
            self.local_add("blocked", id)?;
        }
        Ok(())
    }

    /// A deal chat I said no to (an arbiter case I declined): hidden from my lists, kept on disk.
    pub fn hide_deal(&self, deal: &str) -> R<()> {
        hex32(deal)?;
        self.local_add("declined", deal)
    }

    /// Clear a chat on this device: its text messages go, the deal's agreements (price, safe) stay, because the
    /// deal still runs on them. Nothing is sent: the other person keeps their copy.
    pub fn clear_chat(&self, deal: &str) -> R<usize> {
        let deal = hex::encode(hex32(deal)?);
        let all = self.log(&deal);
        let keep: Vec<&LogLine> = all.iter().filter(|l| !l.raw.is_empty()).collect();
        let p = self.dir.join("log").join(format!("{deal}.jsonl"));
        let txt: String = keep
            .iter()
            .map(|l| serde_json::to_string(l).unwrap() + "\n")
            .collect();
        if p.exists() {
            wipe_file(&p);
        }
        if !txt.is_empty() {
            write_atomic(&p, txt.as_bytes())?;
        }
        Ok(all.len() - keep.len())
    }

    /// Delete a chat from this device: the deal, its messages and its session keys (overwritten, then removed). Its
    /// request stays hidden. The other person keeps their copy; nothing is sent.
    pub fn delete_chat(&self, deal: &str) -> R<()> {
        let deal = hex::encode(hex32(deal)?);
        let mut ds = self.deals();
        let n = ds.len();
        ds.retain(|d| d.deal != deal);
        if ds.len() == n {
            return Err("no such chat".into());
        }
        self.local_add("declined", &deal)?;
        self.save_deals(&ds)?;
        for p in [
            self.session_path(&deal),
            self.dir.join("log").join(format!("{deal}.jsonl")),
            self.dir.join("anchors_in").join(format!("{deal}.bin")),
        ] {
            wipe_file(&p);
        }
        Ok(())
    }

    /// Panic button: every file of this account on this device is overwritten and removed (seed, wallet, chats,
    /// keys). What is left cannot be read. Copies on the network stay (encrypted for their readers).
    pub fn erase_all(&self) -> R<()> {
        fn walk(d: &Path) {
            if let Ok(rd) = fs::read_dir(d) {
                for e in rd.flatten() {
                    let p = e.path();
                    if p.is_dir() {
                        walk(&p);
                        let _ = fs::remove_dir(&p);
                    } else {
                        wipe_file(&p);
                    }
                }
            }
        }
        walk(&self.dir);
        Ok(())
    }

    /// Invitations and deal chats I said no to.
    pub fn declined(&self) -> BTreeSet<String> {
        self.local_list("declined")
    }

    /// Show invitations from `id` again.
    pub fn unblock(&self, id: &str) -> R<()> {
        let mut l = self.local_list("blocked");
        if l.remove(id) {
            let txt: String = l.into_iter().map(|x| x + "\n").collect();
            write_atomic(&self.dir.join("blocked"), txt.as_bytes())?;
        }
        Ok(())
    }

    /// IDs whose invitations I hide.
    pub fn blocked(&self) -> BTreeSet<String> {
        self.local_list("blocked")
    }

    /// An invitation this app already verified in full (peek cache), even if its blob is gone from the relay right
    /// now (wiped, being put back by the buyer's app): `(deal, buyer)`. Not for declined or blocked ones.
    pub fn known_invitation(&self, deal: &str) -> Option<(String, String)> {
        if let Some(x) = self.invitations().into_iter().find(|(d, _)| d == deal) {
            return Some(x);
        }
        let blocked = self.blocked();
        if self.declined().contains(deal) || self.deals().iter().any(|d| d.deal == deal) {
            return None;
        }
        let me = hex::encode(self.me.id());
        self.peeked
            .lock()
            .unwrap()
            .values()
            .flatten()
            .find(|(d, b)| d == deal && !blocked.contains(b) && *b != me)
            .cloned()
    }

    pub fn invitations(&self) -> Vec<(String, String)> {
        let done = self.processed();
        let declined = self.local_list("declined");
        let blocked = self.blocked();
        let mine: BTreeSet<String> = self.deals().into_iter().map(|d| d.deal).collect();
        let cid = chain_id();
        let mut out: Vec<(String, String)> = vec![];
        for name in list_names(&self.relay, "hs") {
            // А-102: a request without the work is never opened
            if done.contains(&name) || ub::name_bits(&name) < HS_WORK_BITS {
                continue;
            }
            let hit = self.peeked.lock().unwrap().get(&name).cloned();
            let got = match hit {
                Some(r) => r,
                None => {
                    let Some(hs) = read_blob(&self.relay, "hs", &name) else {
                        continue;
                    };
                    let r = zbond_deal_chat::handshake_peek(&cid, &self.me, &hs)
                        .ok()
                        .map(|(d, b)| (hex::encode(d), hex::encode(b)));
                    self.peeked.lock().unwrap().insert(name.clone(), r.clone());
                    r
                }
            };
            if let Some((d, b)) = got {
                if !mine.contains(&d)
                    && !declined.contains(&d)
                    && !blocked.contains(&b)
                    && !out.iter().any(|(x, _)| *x == d)
                {
                    out.push((d, b));
                }
            }
        }
        self.save_index();
        out
    }

    /// The peer's verified public keys from its published `AddrCert` (DC-1 §1.1a).
    pub fn peer_public(&self, id: &[u8; 32]) -> R<PartyPublic> {
        let key = hex::encode(id);
        let hit = self.certs.lock().unwrap().get(&key).cloned();
        let b = match hit {
            Some(b) => b,
            None => {
                // А-113: a certificate this home took in earlier is read from there, not from the relay
                let home_copy = {
                    let ids = self.cert_by_id.lock().unwrap();
                    ids.get(&key).and_then(|h| self.cached_record(h))
                };
                match home_copy {
                    Some(b) => {
                        self.certs.lock().unwrap().insert(key.clone(), b.clone());
                        b
                    }
                    None => {
                        // not there, or its bytes came corrupted: list again, a few times (UB-1: a certificate is
                        // a blob like any other, never fetched by the ID it belongs to)
                        for _ in 0..3 {
                            self.touch_certs();
                            if self.certs.lock().unwrap().contains_key(&key) {
                                break;
                            }
                        }
                        let c = self.certs.lock().unwrap();
                        c.get(&key)
                            .cloned()
                            .ok_or_else(|| format!("no published address for {key}"))?
                    }
                }
            }
        };
        self.save_index();
        verify_addr_cert(&chain_id(), &b, id)
            .map_err(|e| format!("address certificate rejected: {}", e.name()))
    }

    /// А-63: fetch every address certificate not fetched yet, on every sync, whoever I talk to. Fetched only when a
    /// key was needed, the reads showed a relay observer which clients talk to anyone (a drawn arbiter fetched
    /// none). А-59: only a certificate that verifies for the ID in its name is kept; a corrupted one is read again
    /// at most [`CERT_TRIES`] times, so junk planted in `certs/` is not re-read forever.
    fn touch_certs(&self) {
        let mut c = self.certs.lock().unwrap();
        let mut bad = self.bad_certs.lock().unwrap();
        let mut seen = self.seen_certs.lock().unwrap();
        let names = list_names(&self.relay, "certs");
        // the relay's listing is the truth: a name it no longer has is not kept (the records in the home stay, so a
        // peer whose certificate the relay lost is still reachable with the keys already verified)
        let (was_seen, was_bad) = (seen.len(), bad.len());
        seen.retain(|n| names.contains(n));
        bad.retain(|n, _| names.contains(n));
        let mut mine = self.my_certs.lock().unwrap();
        let before = mine.len();
        mine.retain(|n| names.contains(n));
        if mine.len() != before || seen.len() != was_seen || bad.len() != was_bad {
            self.mark_seen();
        }
        for name in names {
            if seen.contains(&name) || bad.get(&name).is_some_and(|k| *k >= CERT_TRIES) {
                continue;
            }
            // bytes that came corrupted (hash mismatch) are read again next time: that is the relay, not the blob
            let Some((_, b)) = read_blob_both(&self.relay, "certs", &name) else {
                continue;
            };
            // the ID is inside (field 0); the certificate must verify for it
            let id = zbond_deal_chat::cbor::decode(&b).ok().and_then(|v| {
                v.as_map()?
                    .iter()
                    .find(|(k, _)| k.as_uint() == Some(0))
                    .and_then(|(_, x)| x.as_bytes_n::<32>())
            });
            match id.filter(|i| verify_addr_cert(&chain_id(), &b, i).is_ok()) {
                Some(i) => {
                    bad.remove(&name);
                    if i == self.me.id() {
                        mine.insert(name.clone());
                    }
                    seen.insert(name.clone());
                    // А-113: kept in the home, so the next run finds this peer's keys without reading the relay
                    if let Some(h) = self.cache_record(&b) {
                        self.cert_by_id.lock().unwrap().insert(hex::encode(i), h);
                    }
                    c.insert(hex::encode(i), b);
                    self.mark_seen();
                }
                // the bytes are the blob's own (the name is their hash): it never verifies, never read again
                None => {
                    bad.insert(name, CERT_TRIES);
                    self.mark_seen();
                }
            }
        }
    }

    /// My own `AddrCert` must be on the relay, or nobody can open a chat with me ("no published address"). It is
    /// published at `init`; a relay that was wiped or replaced since (a fresh `local-up`, another gateway) lost it,
    /// so a sync that does not see it publishes it again (А-97). The certificate holds only public keys.
    /// А-101: what I sent (handshakes, messages) and the relay no longer has goes back, byte for byte, under the same
    /// name, so the peer gets it (and skips it if it had it). Checked against the relay's own listing.
    fn republish_outbox(&self) {
        let dir = self.dir.join(OUTBOX);
        let Ok(rd) = std::fs::read_dir(&dir) else {
            return;
        };
        let mut mine: Vec<String> = rd
            .flatten()
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|n| n.ends_with(".bin"))
            .collect();
        if mine.is_empty() {
            return;
        }
        let have: std::collections::HashSet<String> = blob_names(&self.relay).into_iter().collect();
        mine.retain(|n| !have.contains(n));
        for n in mine {
            if let Ok(b) = std::fs::read(dir.join(&n)) {
                // the file name is the blob's hash: a damaged copy is dropped, never published
                if format!("{}.bin", blake3::hash(&b).to_hex()) != n {
                    let _ = std::fs::remove_file(dir.join(&n));
                    continue;
                }
                if write_atomic(&self.relay.join(ub::DIR).join(&n), &b).is_ok() {
                    #[cfg(target_os = "wasi")]
                    listing::added(&self.relay, &n);
                }
            }
        }
    }

    fn republish_cert(&self) {
        // the relay's listing decides, not the cache: a wiped relay still leaves my certificate in `certs` (А-97)
        if !self.my_certs.lock().unwrap().is_empty() {
            return;
        }
        let b = addr_cert(&chain_id(), &self.me);
        if let Ok(name) = put_blob(&self.relay, "certs", &b) {
            self.seen_certs.lock().unwrap().insert(name.clone());
            self.my_certs.lock().unwrap().insert(name);
            if let Some(h) = self.cache_record(&b) {
                self.cert_by_id
                    .lock()
                    .unwrap()
                    .insert(hex::encode(self.me.id()), h);
            }
            self.certs
                .lock()
                .unwrap()
                .insert(hex::encode(self.me.id()), b);
            self.mark_seen();
        }
    }

    /// А-54.3: fetch every disclosure not fetched yet (what they hold is opened only by `juror`).
    fn touch_disclosures(&self) {
        let mut seen = self.seen_disclosures.lock().unwrap();
        let cached = self.disc_cached.lock().unwrap().clone();
        for name in list_names(&self.relay, "disclosures") {
            let key = name.trim_end_matches(".bin").to_string();
            if seen.contains_key(&key) {
                continue;
            }
            // А-113: a disclosure this home already fetched is read from there, not from the relay
            let b = cached
                .get(&name)
                .and_then(|h| self.cached_record(h))
                .or_else(|| {
                    // read_blob_both checks the hash: bytes that came corrupted are read again next time
                    let (_, inner) = read_blob_both(&self.relay, "disclosures", &name)?;
                    let h = self.cache_record(&inner)?;
                    self.disc_cached.lock().unwrap().insert(name.clone(), h);
                    Some(inner)
                });
            if let Some(b) = b {
                seen.insert(key, b);
                self.mark_seen();
            }
        }
    }

    pub fn add_deal(&self, deal: &[u8; 32], role: &str, peer: &[u8; 32], title: &str) -> R<()> {
        if role != "buyer" && role != "seller" {
            return Err("role must be buyer or seller".into());
        }
        if peer == &self.me.id() {
            return Err("the peer cannot be me".into());
        }
        let mut ds = self.deals();
        let deal = hex::encode(deal);
        if ds.iter().any(|d| d.deal == deal) {
            return Err("deal already added".into());
        }
        ds.push(Deal {
            deal,
            role: role.into(),
            peer: hex::encode(peer),
            title: title.into(),
        });
        self.save_deals(&ds)
    }

    /// Buyer: open the session (handshake). Returns the handshake size.
    pub fn open(&self, deal: &Deal) -> R<usize> {
        if deal.role != "buyer" {
            return Err("only the buyer opens the session (DC-1 §1.2); the seller syncs".into());
        }
        if self.session(&deal.deal)?.is_some() {
            return Err("session already open".into());
        }
        let seller = self.peer_public(&hex32(&deal.peer)?)?;
        let (hs, s) = handshake_send(
            &chain_id(),
            &hex32(&deal.deal)?,
            &self.me,
            &seller,
            &random32(),
        )
        .map_err(|e| e.name().to_string())?;
        self.save_session(&s)?;
        let name = put_blob_kept(&self.relay, "hs", &hs, &self.dir.join(OUTBOX))?;
        self.mark_processed(&[name])?;
        Ok(hs.len())
    }

    /// Sends one message: the session is saved (fsync) BEFORE the envelope reaches the relay.
    pub fn send(&self, deal: &str, kind: u64, body: &[u8]) -> R<()> {
        let mut s = self
            .session(deal)?
            .ok_or("no session: the buyer opens it, the seller syncs")?;
        self.send_in(&mut s, kind, body)
    }

    fn send_in(&self, s: &mut Session, kind: u64, body: &[u8]) -> R<()> {
        let t = now();
        let env = s
            .send_min(&self.me, kind, t, body, MIN_CLASS)
            .map_err(|e| e.name().to_string())?;
        self.save_session(s)?;
        let (n0, n1) = s.counts();
        let d = s.role();
        let i = if d == 0 { n0 - 1 } else { n1 - 1 };
        let line = LogLine {
            d,
            i,
            kind,
            time: t,
            text: render(kind, body),
            env_hash: blake3::hash(&env).to_hex().to_string(),
            raw: raw_of(kind, body),
        };
        self.log_append(&hex::encode(s.deal32()), &[line])?;
        let name = put_blob_kept(&self.relay, "env", &env, &self.dir.join(OUTBOX))?;
        self.mark_processed(&[name])
    }

    /// Fetches handshakes and envelopes from the relay.
    pub fn sync(&self, policy: AnchorPolicy) -> R<Vec<Event>> {
        // a sync sees what is on the relay now: the listing is read once and shared only within this pass (А-77.17)
        #[cfg(target_os = "wasi")]
        let _pass = listing::Pass::begin(&self.relay);
        let done = self.processed();
        let mut newly = vec![];
        let mut ev = vec![];
        let deals = self.deals();
        let cid = chain_id();
        self.touch_disclosures();
        self.touch_certs();
        self.republish_cert();
        self.republish_profile();
        self.republish_outbox();
        // 1. handshakes for deals where I am the seller
        let selling = |d: &str| deals.iter().any(|x| x.role == "seller" && x.deal == d);
        for name in list_names(&self.relay, "hs") {
            // А-102: a request without the work is never opened
            if done.contains(&name) || ub::name_bits(&name) < HS_WORK_BITS {
                continue;
            }
            // А-74.6: a handshake already opened once for a deal I have not added is not decapsulated again on every
            // sync; it is tried again once that deal is mine
            let waiting = self.peeked.lock().unwrap().get(&name).cloned();
            match &waiting {
                Some(Some((d, _))) if !selling(d) => {
                    ev.push(Event::HandshakeWaiting { name });
                    continue;
                }
                // the full check already failed for it (`handshake_peek` is deterministic for my keys and these
                // bytes): it can never open a deal, so it is not tried again
                Some(None) => continue,
                _ => {}
            }
            let Some(hs) = read_blob(&self.relay, "hs", &name) else {
                continue;
            };
            let buyer_of = |d: &[u8; 32]| {
                deals
                    .iter()
                    .find(|x| x.role == "seller" && x.deal == hex::encode(d))
                    .and_then(|x| hex32(&x.peer).ok())
            };
            let has = |d: &[u8; 32]| self.session_path(&hex::encode(d)).exists();
            match handshake_recv(&cid, &self.me, &hs, &buyer_of, &has) {
                Ok(s) => {
                    self.save_session(&s)?;
                    ev.push(Event::SessionOpened {
                        deal: hex::encode(s.deal32()),
                    });
                    newly.push(name);
                }
                Err(e) if e.code == E_DC_KEM => newly.push(name), // not for me
                // А-59: bytes that are not even a handshake are anyone's junk, not a message to show
                Err(e) if e.code == E_DC_FORMAT => newly.push(name),
                Err(e) if e.code == E_DC_PEER => {
                    // deal not added yet: remember which deal it names (one peek), so later syncs skip it until then
                    if waiting.is_none() {
                        let r = zbond_deal_chat::handshake_peek(&cid, &self.me, &hs)
                            .ok()
                            .map(|(d, b)| (hex::encode(d), hex::encode(b)));
                        self.peeked.lock().unwrap().insert(name.clone(), r);
                    }
                    ev.push(Event::HandshakeWaiting { name })
                }
                Err(e) => {
                    ev.push(Event::HandshakeRejected {
                        name: name.clone(),
                        code: e.name().into(),
                    });
                    newly.push(name);
                }
            }
        }
        // 2. envelopes: try each open session; GAP keeps the blob unprocessed (it is buffered in the session)
        let mut envs: Vec<(String, std::sync::Arc<Vec<u8>>)> = vec![];
        for name in list_names(&self.relay, "env") {
            if done.contains(&name) {
                continue;
            }
            let hit = self.envs.lock().unwrap().get(&name).cloned();
            let b = match hit {
                Some(b) => b,
                None => {
                    let Some(b) = read_blob(&self.relay, "env", &name) else {
                        continue;
                    };
                    if !zbond_deal_chat::is_envelope(&b) {
                        newly.push(name); // junk: never read again
                        continue;
                    }
                    let b = std::sync::Arc::new(b);
                    self.envs.lock().unwrap().insert(name.clone(), b.clone());
                    b
                }
            };
            envs.push((name, b));
        }
        for deal in &deals {
            let Some(mut s) = self.session(&deal.deal)? else {
                continue;
            };
            let mut changed = true;
            let mut handled: BTreeSet<String> = BTreeSet::new();
            while changed {
                changed = false;
                for (name, env) in &envs {
                    if done.contains(name) || handled.contains(name) {
                        continue;
                    }
                    match s.receive(env) {
                        Ok(r) => {
                            handled.insert(name.clone());
                            changed = true;
                            self.save_session(&s)?;
                            // released buffered successors carry their own envelopes; we fingerprint the received one
                            let peer = 1 - s.role();
                            let peer_envs = s.envelopes(peer);
                            let lines: Vec<LogLine> = r
                                .delivered
                                .iter()
                                .map(|m| LogLine {
                                    d: peer,
                                    i: m.i,
                                    kind: m.kind,
                                    time: m.time,
                                    text: render(m.kind, &m.body),
                                    env_hash: peer_envs
                                        .get(m.i as usize)
                                        .map(|e| blake3::hash(e).to_hex().to_string())
                                        .unwrap_or_default(),
                                    raw: raw_of(m.kind, &m.body),
                                })
                                .collect();
                            self.log_append(&deal.deal, &lines)?;
                            for m in &r.delivered {
                                ev.push(Event::Message {
                                    deal: deal.deal.clone(),
                                    d: peer,
                                    i: m.i,
                                    kind: m.kind,
                                    text: render(m.kind, &m.body),
                                });
                                if m.kind == KIND_SYSTEM {
                                    self.on_system(&mut s, &m.body, policy, &mut ev)?;
                                }
                            }
                            for (i, e) in &r.dropped {
                                ev.push(Event::Dropped {
                                    deal: deal.deal.clone(),
                                    i: *i,
                                    code: e.name().into(),
                                });
                            }
                        }
                        Err(e) if e.code == E_DC_GAP || e.code == E_DC_UNKNOWN_TAG => {}
                        Err(e) if e.code == E_DC_REPLAY => {
                            handled.insert(name.clone()); // already accepted (e.g. released from the buffer)
                        }
                        // А-59: not even an envelope — anyone can put junk on the relay; it names no deal and
                        // no sender, so it is dropped without a word (a "rejected" notice would be hers to spam)
                        Err(e) if e.code == E_DC_FORMAT => {
                            handled.insert(name.clone());
                        }
                        Err(e) => {
                            handled.insert(name.clone());
                            ev.push(Event::Rejected {
                                deal: deal.deal.clone(),
                                code: e.name().into(),
                            });
                        }
                    }
                }
            }
            newly.extend(handled);
        }
        self.mark_processed(&newly)?;
        self.save_index();
        Ok(ev)
    }

    /// A system message carries an anchor: a full one is accepted; a proposal is co-signed (CLI) or parked (zbondd).
    fn on_system(
        &self,
        s: &mut Session,
        body: &[u8],
        policy: AnchorPolicy,
        ev: &mut Vec<Event>,
    ) -> R<()> {
        let deal = hex::encode(s.deal32());
        match s.anchor_accept(body) {
            Ok(a) => {
                self.save_session(s)?;
                ev.push(Event::AnchorAccepted {
                    deal,
                    k: a.k,
                    n0: a.n0,
                    n1: a.n1,
                });
                return Ok(());
            }
            Err(e) if e.code != E_DC_ANCHOR && e.code != E_DC_FORMAT => {
                ev.push(Event::AnchorRejected {
                    deal,
                    code: e.name().into(),
                });
                return Ok(());
            }
            Err(_) => {}
        }
        match policy {
            AnchorPolicy::AutoCosign => self.cosign_bytes(s, body, ev),
            AnchorPolicy::Park => {
                // А-74: a malformed proposal from the peer is rejected here, not an error that ends the whole sync
                let info = match zbond_deal_chat::session::anchor_info(body) {
                    Ok((info, _)) => info,
                    Err(e) => {
                        ev.push(Event::AnchorRejected {
                            deal,
                            code: e.name().into(),
                        });
                        return Ok(());
                    }
                };
                write_atomic(
                    &self.dir.join("anchors_in").join(format!("{deal}.bin")),
                    body,
                )?;
                ev.push(Event::AnchorProposed {
                    deal,
                    k: info.k,
                    n0: info.n0,
                    n1: info.n1,
                });
                Ok(())
            }
        }
    }

    fn cosign_bytes(&self, s: &mut Session, body: &[u8], ev: &mut Vec<Event>) -> R<()> {
        let deal = hex::encode(s.deal32());
        match s.anchor_cosign(&self.me, body) {
            Ok(full) => {
                self.save_session(s)?;
                let a = s.last_anchor().expect("stored");
                ev.push(Event::AnchorCosigned {
                    deal,
                    k: a.k,
                    n0: a.n0,
                    n1: a.n1,
                });
                self.send_in(s, KIND_SYSTEM, &full)
            }
            Err(e) => {
                ev.push(Event::AnchorRejected {
                    deal,
                    code: e.name().into(),
                });
                Ok(())
            }
        }
    }

    /// The parked peer anchor proposal for a deal, if any.
    pub fn parked_anchor(&self, deal: &str) -> Option<Vec<u8>> {
        fs::read(self.dir.join("anchors_in").join(format!("{deal}.bin"))).ok()
    }

    /// Co-sign the parked proposal (after confirmation in the trusted window).
    pub fn cosign_parked(&self, deal: &str) -> R<Vec<Event>> {
        let body = self
            .parked_anchor(deal)
            .ok_or("no anchor proposal from the peer")?;
        let mut s = self.session(deal)?.ok_or("no session")?;
        let mut ev = vec![];
        self.cosign_bytes(&mut s, &body, &mut ev)?;
        let _ = fs::remove_file(self.dir.join("anchors_in").join(format!("{deal}.bin")));
        Ok(ev)
    }

    /// Propose a `TranscriptAnchor` over my current copy.
    pub fn anchor(&self, deal: &str) -> R<()> {
        let mut s = self.session(deal)?.ok_or("no session")?;
        let prop = s
            .anchor_propose(&self.me)
            .map_err(|e| e.name().to_string())?;
        self.send_in(&mut s, KIND_SYSTEM, &prop)
    }

    /// After a finalized dispute: disclose the transcript to a juror on the panel. Returns (n0, n1, bytes).
    pub fn disclose(&self, deal: &str, juror_id: &[u8; 32]) -> R<(u64, u64, usize)> {
        self.disclose_with(deal, juror_id, &FileGate(self.relay.clone()))
    }

    /// [`Home::disclose`] with the caller's own check that a dispute is open with this juror (zbondd: the arbiter
    /// named in the deal's escrow, after a signed escrow `Dispute`).
    pub fn disclose_with(
        &self,
        deal: &str,
        juror_id: &[u8; 32],
        gate: &impl DisputeGate,
    ) -> R<(u64, u64, usize)> {
        let s = self.session(deal)?.ok_or("no session")?;
        let juror = self.peer_public(juror_id)?;
        let d = disclose(&s, gate, &juror, &random32()).map_err(|e| match e.code {
            zbond_deal_chat::error::E_DC_NOT_DISPUTED => {
                "refused: no finalized DisputeOpen with this juror on the panel".to_string()
            }
            _ => e.name().to_string(),
        })?;
        let (n0, n1) = s.counts();
        let d = relay_form(&d)?;
        put_blob(&self.relay, "disclosures", &d)?;
        self.local_add("disclosed", &format!("{deal}:{}", hex::encode(juror_id)))?;
        Ok((n0, n1, d.len()))
    }

    /// А-110 (§15.20): the appeal's evidence. A disclosure of this deal's whole transcript to the PUBLIC juror, whose
    /// keys everyone derives ([`public_juror`]): anyone can open it and check every message against the two parties'
    /// signatures and hash chains (DC-1 §6), exactly as the arbiter does. Publishing it is the appellant's choice,
    /// made in the trusted window. Returns the blob's name (BLAKE3 hex, without `.bin`).
    pub fn disclose_public(&self, deal: &str) -> R<String> {
        struct Open;
        impl DisputeGate for Open {
            fn allowed(&self, _: &[u8; 32], juror: &[u8; 32]) -> bool {
                *juror == public_juror().public().id()
            }
        }
        let s = self.session(deal)?.ok_or("no session")?;
        let j = public_juror();
        // the full DC-1 form: unlike a disclosure to the arbiter it keeps `deal32`, which the voters need to open it
        let d = disclose(&s, &Open, j.public(), &random32()).map_err(|e| e.name().to_string())?;
        let name = put_blob(&self.relay, "disclosures", &d)?;
        Ok(name.trim_end_matches(".bin").to_string())
    }

    /// А-110: open and verify the public appeal disclosure `name` of a deal between `parties` (buyer, seller):
    /// `(deal32, transcript)`.
    pub fn read_public(&self, parties: [[u8; 32]; 2], name: &str) -> R<([u8; 32], Transcript)> {
        use zbond_deal_chat::cbor::decode;
        let j = public_juror();
        self.touch_disclosures();
        let b = self
            .seen_disclosures
            .lock()
            .unwrap()
            .get(name)
            .cloned()
            .ok_or("the appeal's disclosure is not on this relay (yet)")?;
        let deal: [u8; 32] = decode(&b)
            .ok()
            .and_then(|v| {
                v.as_map()?
                    .iter()
                    .find(|(k, _)| k.as_uint() == Some(0))
                    .and_then(|(_, x)| x.as_bytes()?.try_into().ok())
            })
            .ok_or("the appeal's disclosure names no deal")?;
        let t =
            juror_open(&chain_id(), &deal, &j, &b, parties).map_err(|e| e.name().to_string())?;
        Ok((deal, t))
    }

    /// Have I shown this deal chat to this juror (any earlier copy)?
    pub fn disclosed(&self, deal: &str, juror_id: &[u8; 32]) -> bool {
        self.local_list("disclosed")
            .contains(&format!("{deal}:{}", hex::encode(juror_id)))
    }

    /// Juror: open every disclosure for me on this deal, verify, merge.
    /// Returns the per-disclosure results and the merged transcript (or the merge error).
    pub fn juror(&self, deal: &[u8; 32], parties: [[u8; 32]; 2]) -> R<JurorReport> {
        let mut rep = JurorReport::default();
        let mut ts: Vec<Transcript> = vec![];
        let tag = format!(
            "{}/{}{}/",
            hex::encode(deal),
            hex::encode(parties[0]),
            hex::encode(parties[1])
        );
        self.touch_disclosures();
        let all: Vec<(String, Vec<u8>)> = self
            .seen_disclosures
            .lock()
            .unwrap()
            .iter()
            .map(|(n, b)| (format!("{n}.bin"), b.clone()))
            .collect();
        for (name, b) in all {
            let key = tag.clone() + &name;
            let hit = self.opened.lock().unwrap().get(&key).cloned();
            let res = match hit {
                Some(r) => r,
                None => {
                    // content addressing (А-45): `read_blob` took only a UB-1 blob whose name is its hash
                    // the relay form has no deal32 / ID_J: put mine back and try (a wrong deal fails the AEAD)
                    let (b, blind) = match full_form(&b, deal, &self.me.id()) {
                        Some(f) => (f, true),
                        None => (b, false),
                    };
                    let r = match juror_open(&chain_id(), deal, &self.me, &b, parties) {
                        Ok(t) => Opened::Mine(Box::new(t)),
                        Err(e) if e.code == E_DC_PEER || e.code == E_DC_KEM => Opened::NotMine,
                        Err(e) if blind && e.code == E_DC_AEAD => Opened::NotMine,
                        Err(e) => Opened::Rejected(e),
                    };
                    self.opened.lock().unwrap().insert(key, r.clone());
                    r
                }
            };
            match res {
                Opened::Mine(t) => {
                    rep.opened
                        .push((name, t.discloser.unwrap_or(0), t.n(0), t.n(1)));
                    ts.push(*t);
                }
                Opened::NotMine => {}
                Opened::Rejected(e) => rep.rejected.push((name, e)),
            }
        }
        let Some(mut t) = ts.first().cloned() else {
            return Err("no disclosures for me".into());
        };
        for o in &ts[1..] {
            match merge(&t, o) {
                Ok(m) => t = m,
                Err(e) => {
                    rep.equivocation = Some(e);
                    return Ok(rep);
                }
            }
        }
        rep.merged = Some(t);
        Ok(rep)
    }
}

/// What opening one disclosure blob gave (cached per blob, see `Home::opened`).
#[derive(Clone)]
enum Opened {
    Mine(Box<Transcript>),
    NotMine,
    Rejected(DcError),
}

#[derive(Default)]
pub struct JurorReport {
    pub opened: Vec<(String, u8, u64, u64)>,
    pub rejected: Vec<(String, DcError)>,
    pub equivocation: Option<DcError>,
    pub merged: Option<Transcript>,
}

#[cfg(test)]
mod relay_read_tests {
    /// А-75: a file written by a node keeps no write time.
    #[test]
    fn written_files_keep_no_time() {
        let d = std::env::temp_dir().join(format!("zbond-chat-a75-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let p = d.join("env").join("x.bin");
        crate::write_atomic(&p, b"blob").unwrap();
        let m = std::fs::metadata(&p).unwrap().modified().unwrap();
        assert_eq!(m, std::time::UNIX_EPOCH);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// А-74: only regular files of at most `RELAY_MAX` bytes are read from the relay.
    #[test]
    fn relay_reads_are_capped_and_regular_only() {
        let d = std::env::temp_dir().join(format!("zbond-chat-a74-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("sub")).unwrap();
        std::fs::write(d.join("ok.bin"), b"fine").unwrap();
        assert_eq!(super::read_relay(&d.join("ok.bin")), Some(b"fine".to_vec()));
        let big = std::fs::File::create(d.join("big.bin")).unwrap();
        big.set_len(super::RELAY_MAX + 1).unwrap();
        assert_eq!(super::read_relay(&d.join("big.bin")), None, "too large");
        assert_eq!(super::read_relay(&d.join("sub")), None, "a directory");
        assert_eq!(super::read_relay(&d.join("gone.bin")), None);
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("/dev/zero", d.join("zero.bin")).unwrap();
            assert_eq!(
                super::read_relay(&d.join("zero.bin")),
                None,
                "a device behind a link"
            );
            let fifo = d.join("pipe.bin");
            if std::process::Command::new("mkfifo")
                .arg(&fifo)
                .status()
                .is_ok_and(|s| s.success())
            {
                assert_eq!(super::read_relay(&fifo), None, "a named pipe would block");
            }
        }
        let _ = std::fs::remove_dir_all(&d);
    }
}
