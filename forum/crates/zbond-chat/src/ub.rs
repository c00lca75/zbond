//! UB-1, the one relay record format (doc 56 §3в, D-95). Every record — handshake, envelope, directory profile,
//! address certificate, disclosure — is one blob in one folder, `b/`, named by the BLAKE3 hash of its bytes:
//!
//! `blob = kind (1) ‖ LE32(len) ‖ inner (len) ‖ random bytes`, `|blob| = k · C`, `k = ⌈(5 + len) / C⌉`.
//!
//! The folder no longer says what a record is, every record but a disclosure has the same size, and the random fill
//! makes two equal records two different blobs. `inner` is the DC-1 / typed format unchanged, so the spec vectors
//! still hold. Not hidden: whoever runs this code can read `kind` and `len` (the formats differ anyway); who wrote
//! a record, to whom, and which records belong to one chat stay inside the cryptography.
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

/// The one folder of the relay.
pub const DIR: &str = "b";
/// The blob unit: every record but a disclosure is exactly one unit (an envelope of class 4 is 21 141 bytes).
pub const C: usize = 24 * 1024;
const HDR: usize = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Kind {
    Handshake = 1,
    Envelope = 2,
    Profile = 3,
    Cert = 4,
    Disclosure = 5,
}

impl Kind {
    /// The kind a legacy relay folder held.
    pub fn of_dir(dir: &str) -> Option<Kind> {
        Some(match dir {
            "hs" => Kind::Handshake,
            "env" => Kind::Envelope,
            "dir" => Kind::Profile,
            "certs" => Kind::Cert,
            "disclosures" => Kind::Disclosure,
            _ => return None,
        })
    }
    pub fn from_u8(b: u8) -> Option<Kind> {
        Some(match b {
            1 => Kind::Handshake,
            2 => Kind::Envelope,
            3 => Kind::Profile,
            4 => Kind::Cert,
            5 => Kind::Disclosure,
            _ => return None,
        })
    }
}

/// `inner` as one UB-1 blob (random fill from the OS RNG).
pub fn wrap(kind: Kind, inner: &[u8]) -> Vec<u8> {
    let k = (HDR + inner.len()).div_ceil(C).max(1);
    let mut b = vec![0u8; k * C];
    b[0] = kind as u8;
    b[1..HDR].copy_from_slice(&(inner.len() as u32).to_le_bytes());
    b[HDR..HDR + inner.len()].copy_from_slice(inner);
    getrandom::getrandom(&mut b[HDR + inner.len()..]).expect("OS RNG");
    b
}

/// Leading zero bits of a 32-byte hash.
pub fn zero_bits(x: &[u8; 32]) -> u32 {
    let mut n = 0;
    for b in x {
        if *b == 0 {
            n += 8;
        } else {
            return n + b.leading_zeros();
        }
    }
    n
}

/// Leading zero bits of a blob name (`<blake3 hex>.bin`); 0 for anything else.
pub fn name_bits(name: &str) -> u32 {
    let Some(h) = name.strip_suffix(".bin") else {
        return 0;
    };
    let Ok(v) = hex::decode(h) else { return 0 };
    let Ok(a) = <[u8; 32]>::try_from(v.as_slice()) else {
        return 0;
    };
    zero_bits(&a)
}

/// А-102: [`wrap`] with proof of work: the last 8 bytes of the random fill are counted until the blob's hash (its
/// name) starts with `bits` zero bits. Only the last 1 KiB chunk is hashed again per try (BLAKE3 is a tree; the
/// hasher of the fixed prefix is cloned), so 2^18 tries cost about 256 MiB of hashing. A blob too full to hold the
/// counter in its fill is returned without work.
pub fn wrap_work(kind: Kind, inner: &[u8], bits: u32) -> Vec<u8> {
    let mut b = wrap(kind, inner);
    let n = b.len();
    if HDR + inner.len() + 8 > n {
        return b;
    }
    let start = n - 1024;
    let mut pre = blake3::Hasher::new();
    pre.update(&b[..start]);
    let mut ctr: u64 = u64::from_le_bytes(b[n - 8..].try_into().unwrap());
    loop {
        let mut h = pre.clone();
        h.update(&b[start..]);
        if zero_bits(h.finalize().as_bytes()) >= bits {
            return b;
        }
        ctr = ctr.wrapping_add(1);
        b[n - 8..].copy_from_slice(&ctr.to_le_bytes());
    }
}

/// `(kind, inner)` of a blob, or `None` if it is not a UB-1 blob (wrong size, unknown kind, length past the end).
pub fn unwrap(b: &[u8]) -> Option<(Kind, &[u8])> {
    if b.is_empty() || !b.len().is_multiple_of(C) {
        return None;
    }
    let kind = Kind::from_u8(b[0])?;
    let len = u32::from_le_bytes(b[1..HDR].try_into().ok()?) as usize;
    let inner = b.get(HDR..HDR.checked_add(len)?)?;
    // the fill is less than one unit: a longer blob than needed is not one we wrote
    ((HDR + len).div_ceil(C).max(1) == b.len() / C).then_some((kind, inner))
}

/// What a blob name turned out to be: its kind, or `None` for a blob that is not UB-1 (never read again).
static KINDS: Mutex<Option<HashMap<String, Option<Kind>>>> = Mutex::new(None);
/// Bytes read while sorting blobs by kind, handed to the first [`take`] for that name (one read per blob). А-113: the
/// whole blob is kept (its header too), so a record a client takes in can be copied into the home from this one read.
type Pending = (HashMap<String, Vec<u8>>, usize);
static PENDING: Mutex<Option<Pending>> = Mutex::new(None);
/// Bytes held at most (a browser tab too): past it the cache is dropped and blobs are read again on demand.
const PENDING_MAX: usize = 16 << 20;

/// А-113: the kinds are also kept in the home, so a browser reload does not read the whole relay again (a page reload
/// used to mean one HTTP round trip per blob: 447 blobs, minutes at 430 ms each). Nothing secret is in the file: a
/// blob name is its hash, and the kind is the first byte of a record the relay holds in the clear anyway (whoever runs
/// the relay can read it). It lives in the home all the same, next to the rest of the client's state.
const INDEX_FILE: &str = "relay-kinds.json";
/// The home index: the file, and the relay whose folder it describes.
static HOME_INDEX: Mutex<Option<(PathBuf, String)>> = Mutex::new(None);
/// Blob names the relay's listing showed since the index was opened: names not seen are dropped on [`save`] (the
/// relay removed them), so the file follows the folder instead of growing forever.
static PRESENT: Mutex<Option<HashSet<String>>> = Mutex::new(None);
static DIRTY: AtomicBool = AtomicBool::new(false);

#[derive(Serialize, Deserialize, Default)]
struct IndexFile {
    #[serde(default)]
    relay: String,
    #[serde(default)]
    kinds: BTreeMap<String, u8>,
}

fn lock<T>(m: &'static Mutex<Option<T>>) -> std::sync::MutexGuard<'static, Option<T>> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Reads the home's kind index for `relay` (if any): from now on a blob name it holds is not read to learn its kind.
pub(crate) fn open(home: &Path, relay: &Path) {
    let path = home.join(INDEX_FILE);
    let key = relay.to_string_lossy().to_string();
    let mut loaded = false;
    if let Ok(b) = std::fs::read(&path) {
        if let Ok(f) = serde_json::from_slice::<IndexFile>(&b) {
            // a home moved to another relay is not trusted: its names describe another folder
            if f.relay == key {
                let mut g = lock(&KINDS);
                let k = g.get_or_insert_with(HashMap::new);
                for (name, kind) in f.kinds {
                    k.insert(name, Kind::from_u8(kind));
                }
                loaded = true;
            }
        }
    }
    *lock(&HOME_INDEX) = Some((path, key));
    *lock(&PRESENT) = Some(HashSet::new());
    // a home with no index yet (a fresh account, this relay's first run) records what this process already knows
    DIRTY.store(!loaded, Ordering::SeqCst);
}

/// The relay's listing this pass held: names in it are kept on [`save`], the rest are forgotten.
pub(crate) fn observe(names: &[String]) {
    // the listing is the whole folder (`list_names` reads `b/` once per kind), so the newest one replaces the old:
    // keeping the union would make a blob the relay dropped linger in the index forever
    if let Some(p) = lock(&PRESENT).as_mut() {
        p.clear();
        p.extend(names.iter().cloned());
    }
}

/// Writes the kinds learned since [`open`] back into the home. Best effort: a home that cannot be written costs a
/// re-read next time, never a lost message.
pub(crate) fn save() {
    let present = lock(&PRESENT).clone().unwrap_or_default();
    // something to write: a kind learned, or a blob the folder no longer holds (the index follows the folder)
    let gone = if present.is_empty() {
        false
    } else {
        lock(&KINDS)
            .as_ref()
            .is_some_and(|k| k.keys().any(|n| !present.contains(n)))
    };
    if !DIRTY.swap(false, Ordering::SeqCst) && !gone {
        return;
    }
    let Some((path, relay)) = lock(&HOME_INDEX).clone() else {
        return;
    };
    let mut f = IndexFile {
        relay,
        kinds: BTreeMap::new(),
    };
    if let Some(k) = lock(&KINDS).as_ref() {
        for (name, kind) in k {
            if present.is_empty() || present.contains(name) {
                f.kinds.insert(name.clone(), kind.map_or(0, |k| k as u8));
            }
        }
    }
    // nothing sorted yet (a fresh account): the file would say nothing
    if f.kinds.is_empty() {
        return;
    }
    let ok = serde_json::to_vec(&f)
        .map_err(|e| e.to_string())
        .and_then(|b| crate::write_atomic(&path, &b));
    // the next save describes the folder as the listings of the next pass show it (a blob removed meanwhile is not
    // kept because an older pass saw it)
    *lock(&PRESENT) = Some(HashSet::new());
    if ok.is_err() {
        DIRTY.store(true, Ordering::SeqCst); // try again on the next save
    }
}

pub(crate) fn kind_of(name: &str) -> Option<Option<Kind>> {
    KINDS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert_with(HashMap::new)
        .get(name)
        .copied()
}

pub(crate) fn learn(name: &str, kind: Option<Kind>, inner: Option<Vec<u8>>) {
    KINDS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert_with(HashMap::new)
        .insert(name.to_string(), kind);
    DIRTY.store(true, Ordering::SeqCst);
    if let Some(i) = inner {
        let mut p = PENDING.lock().unwrap_or_else(|e| e.into_inner());
        let (m, n) = p.get_or_insert_with(Default::default);
        if *n + i.len() > PENDING_MAX {
            m.clear(); // read again on demand: only a cost, never a loss
            *n = 0;
        }
        *n += i.len();
        if let Some(old) = m.insert(name.to_string(), i) {
            *n -= old.len();
        }
    }
}

pub(crate) fn take(name: &str) -> Option<Vec<u8>> {
    PENDING
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_mut()
        .and_then(|(m, n)| {
            let v = m.remove(name)?;
            *n -= v.len();
            Some(v)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrap_unwrap_sizes() {
        for (kind, n) in [
            (Kind::Envelope, 21_141),
            (Kind::Handshake, 9_053),
            (Kind::Cert, 0),
            (Kind::Profile, C - HDR),
        ] {
            let inner: Vec<u8> = (0..n).map(|i| i as u8).collect();
            let b = wrap(kind, &inner);
            assert_eq!(b.len(), C, "{kind:?} fits one unit");
            assert_eq!(unwrap(&b), Some((kind, &inner[..])));
        }
        let big = vec![7u8; 123_343];
        let b = wrap(Kind::Disclosure, &big);
        assert_eq!(b.len(), 6 * C);
        assert_eq!(unwrap(&b).unwrap().1, &big[..]);
        // equal records are different blobs (the fill is random)
        assert_ne!(wrap(Kind::Cert, b"x"), wrap(Kind::Cert, b"x"));
    }

    #[test]
    fn unwrap_refuses_what_we_never_write() {
        let mut b = wrap(Kind::Envelope, b"abc");
        assert!(unwrap(&b[..C - 1]).is_none(), "not a whole unit");
        b[0] = 9;
        assert!(unwrap(&b).is_none(), "unknown kind");
        let mut b = wrap(Kind::Envelope, b"abc");
        b[1..5].copy_from_slice(&(C as u32).to_le_bytes());
        assert!(unwrap(&b).is_none(), "length past the end");
        let mut two = wrap(Kind::Envelope, b"abc");
        two.extend_from_slice(&[0u8; C]);
        assert!(unwrap(&two).is_none(), "a whole unit of fill");
        assert!(unwrap(&[]).is_none());
    }
}
