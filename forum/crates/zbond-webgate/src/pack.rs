//! The UB-1 journal (doc 56 §3б): with `--pack DIR` the gateway keeps the blob folder `b/` in epoch files, not one
//! file per blob. A copy of the disk then shows epoch files of whole 24 KiB units: no names, no per-blob files, no
//! write times, and inside an epoch only the batch a blob came in (the order within a batch is shuffled).
//!
//! - New blobs wait in memory and are written every `batch` seconds, all at once, in a random order; one file per
//!   epoch (`<epoch>.ub`, `epoch = unix time / epoch_secs`), appended, its times set to the Unix epoch (А-75).
//! - A blob is listed (`/relay/list?p=b`) only once its batch is written: someone who polls the listing learns
//!   arrivals per batch, not per blob. Read and stat by name work at once (the writer knows the name).
//! - The index (name → place) is kept in memory only and rebuilt at start by hashing every slot: a name is the
//!   blob's own hash, so it never needs storing.
//! - Staging files (`b/*.tmp`, how clients write) live in memory until renamed onto the blob's name.
//! - Files dropped into the relay folder `b/` (a gateway that ran without `--pack`, or a copy) are taken in.
//!
//! What it does not hide: the gateway itself sees each request when it comes (Tor and А-76 are for that); a copy of
//! the disk still shows how many units each epoch holds and which units a batch wrote. Merkle roots of batches on
//! the forum chain are step 3 of doc 56.

use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use zbond_chat::ub;

use crate::{mirror, Resp, MAX_FILE};

/// The gateway's journal, when it runs with `--pack DIR`.
pub static PACK: OnceLock<Pack> = OnceLock::new();

const C: u64 = ub::C as u64;
/// Staging bytes held at most (unrenamed `.tmp` files from clients that went away are dropped after an hour; when
/// full, the oldest go first).
const TMP_MAX: usize = 64 << 20;
const TMP_TTL: Duration = Duration::from_secs(3600);

pub struct Pack {
    dir: PathBuf,
    epoch_secs: u64,
    quota: u64,
    st: Mutex<St>,
}

#[derive(Default)]
struct St {
    /// name → (epoch, offset, length): the written blobs
    index: HashMap<String, (u64, u64, u64)>,
    stored: u64,
    /// waiting for the next batch: readable by name, not listed yet
    pending: HashMap<String, Vec<u8>>,
    pending_bytes: u64,
    tmps: HashMap<String, (Vec<u8>, SystemTime)>,
    tmp_bytes: usize,
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// The blob that starts at `off` in `f` (`len` bytes long), if a UB-1 blob starts there: its length in bytes.
fn slot(f: &File, off: u64, len: u64) -> Option<Vec<u8>> {
    let mut h = [0u8; 5];
    f.read_exact_at(&mut h, off).ok()?;
    let n = u32::from_le_bytes([h[1], h[2], h[3], h[4]]) as u64;
    let size = (5 + n).div_ceil(C) * C;
    if off + size > len || size > MAX_FILE as u64 {
        return None;
    }
    let mut b = vec![0u8; size as usize];
    f.read_exact_at(&mut b, off).ok()?;
    ub::unwrap(&b)?;
    Some(b)
}

impl Pack {
    /// Opens the journal in `dir`, rebuilding the index from the epoch files. A torn last unit (a crash in the
    /// middle of a batch) is cut off; a unit that does not start a blob is skipped.
    pub fn open(dir: &Path, epoch_secs: u64, quota: u64) -> std::io::Result<Pack> {
        std::fs::create_dir_all(dir)?;
        let mut st = St::default();
        let mut files: Vec<_> = std::fs::read_dir(dir)?.flatten().collect();
        files.sort_by_key(|e| e.file_name());
        for e in files {
            let fname = e.file_name().to_string_lossy().into_owned();
            let Some(ep) = fname
                .strip_suffix(".ub")
                .and_then(|s| s.parse::<u64>().ok())
            else {
                continue;
            };
            let f = OpenOptions::new().read(true).write(true).open(e.path())?;
            let mut len = f.metadata()?.len();
            if len % C != 0 {
                len -= len % C;
                f.set_len(len)?;
            }
            let mut off = 0;
            while off < len {
                match slot(&f, off, len) {
                    Some(b) => {
                        let name = format!("{}.bin", blake3::hash(&b).to_hex());
                        let n = b.len() as u64;
                        if st.index.insert(name, (ep, off, n)).is_none() {
                            st.stored += n;
                        }
                        off += n;
                    }
                    None => off += C,
                }
            }
        }
        Ok(Pack {
            dir: dir.to_path_buf(),
            epoch_secs: epoch_secs.max(1),
            quota,
            st: Mutex::new(st),
        })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, St> {
        self.st.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Written blobs, in name order (what `list b` shows).
    pub fn names(&self) -> Vec<String> {
        let mut v: Vec<String> = self.lock().index.keys().cloned().collect();
        v.sort();
        v
    }

    pub fn has(&self, name: &str) -> bool {
        let st = self.lock();
        st.index.contains_key(name) || st.pending.contains_key(name)
    }

    pub fn get(&self, name: &str) -> Option<Vec<u8>> {
        let (ep, off, n) = {
            let st = self.lock();
            if let Some(b) = st.pending.get(name) {
                return Some(b.clone());
            }
            *st.index.get(name)?
        };
        let f = File::open(self.dir.join(format!("{ep}.ub"))).ok()?;
        let mut b = vec![0u8; n as usize];
        f.read_exact_at(&mut b, off).ok()?;
        Some(b)
    }

    fn size(&self, name: &str) -> Option<u64> {
        let st = self.lock();
        if let Some((b, _)) = st.tmps.get(name) {
            return Some(b.len() as u64);
        }
        if let Some(b) = st.pending.get(name) {
            return Some(b.len() as u64);
        }
        st.index.get(name).map(|x| x.2)
    }

    /// Adds a blob under its name: 403 unless it verifies (its hash, UB-1); the same blob again is fine.
    pub fn add(&self, name: &str, bytes: &[u8]) -> Result<bool, u16> {
        if !mirror::verifies(ub::DIR, name, bytes) {
            return Err(403);
        }
        let mut st = self.lock();
        // the name is the hash of the bytes: a blob already there under it is these very bytes
        if st.index.contains_key(name) || st.pending.contains_key(name) {
            return Ok(false);
        }
        let used = st.stored + st.pending_bytes + st.tmp_bytes as u64;
        if used + bytes.len() as u64 > self.quota {
            return Err(507);
        }
        st.pending_bytes += bytes.len() as u64;
        st.pending.insert(name.to_string(), bytes.to_vec());
        Ok(true)
    }

    fn tmp_put(&self, name: &str, bytes: Vec<u8>) -> Result<(), u16> {
        if bytes.len() > TMP_MAX {
            return Err(413);
        }
        let mut st = self.lock();
        let t = SystemTime::now();
        st.tmps
            .retain(|_, (_, at)| t.duration_since(*at).unwrap_or_default() < TMP_TTL);
        st.tmps.remove(name);
        // full: the oldest staging files go first (a writer that fills the space cannot lock everyone out; one whose
        // file went must write it again)
        while st.tmps.values().map(|(b, _)| b.len()).sum::<usize>() + bytes.len() > TMP_MAX {
            let oldest = st
                .tmps
                .iter()
                .min_by_key(|(_, (_, at))| *at)
                .map(|(k, _)| k.clone());
            match oldest {
                Some(k) => {
                    st.tmps.remove(&k);
                }
                None => break,
            }
        }
        st.tmps.insert(name.to_string(), (bytes, t));
        st.tmp_bytes = st.tmps.values().map(|(b, _)| b.len()).sum();
        Ok(())
    }

    fn tmp_take(&self, name: &str) -> Option<Vec<u8>> {
        let mut st = self.lock();
        let (b, _) = st.tmps.remove(name)?;
        st.tmp_bytes -= b.len();
        Some(b)
    }

    /// Writes the waiting blobs as one batch, in a random order, at the end of the current epoch file. On a write
    /// error they stay waiting. Returns how many were written.
    pub fn flush(&self) -> std::io::Result<usize> {
        let mut st = self.lock();
        if st.pending.is_empty() {
            return Ok(0);
        }
        let mut batch: Vec<(String, Vec<u8>)> = st.pending.drain().collect();
        // Fisher–Yates with the system's randomness: the order in the file says nothing about the order of arrival
        for i in (1..batch.len()).rev() {
            let mut r = [0u8; 8];
            getrandom::getrandom(&mut r).map_err(std::io::Error::other)?;
            let j = (u64::from_le_bytes(r) % (i as u64 + 1)) as usize;
            batch.swap(i, j);
        }
        let ep = now_secs() / self.epoch_secs;
        let path = self.dir.join(format!("{ep}.ub"));
        let res = (|| -> std::io::Result<Vec<(String, u64, u64)>> {
            let mut f = OpenOptions::new().create(true).append(true).open(&path)?;
            let mut off = f.metadata()?.len();
            if off % C != 0 {
                // a torn unit from a crash: start the batch on a whole unit
                f.set_len(off - off % C)?;
                off -= off % C;
            }
            let mut buf = Vec::with_capacity(batch.iter().map(|(_, b)| b.len()).sum());
            let mut at = vec![];
            for (name, b) in &batch {
                at.push((name.clone(), off + buf.len() as u64, b.len() as u64));
                buf.extend_from_slice(b);
            }
            f.write_all(&buf)?;
            f.sync_all()?;
            let t = UNIX_EPOCH;
            let _ = f.set_times(std::fs::FileTimes::new().set_modified(t).set_accessed(t));
            Ok(at)
        })();
        match res {
            Ok(at) => {
                for (name, off, n) in at {
                    st.index.insert(name, (ep, off, n));
                    st.stored += n;
                }
                st.pending_bytes = 0;
                Ok(batch.len())
            }
            Err(e) => {
                for (name, b) in batch {
                    st.pending.insert(name, b);
                }
                Err(e)
            }
        }
    }

    /// Takes in blob files found in the relay folder `b/` (verified; each file removed once it is in the journal).
    pub fn ingest(&self, relay: &Path) -> usize {
        let Ok(rd) = std::fs::read_dir(relay.join(ub::DIR)) else {
            return 0;
        };
        let mut n = 0;
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if !name.ends_with(".bin") {
                continue;
            }
            let Ok(b) = std::fs::read(e.path()) else {
                continue;
            };
            if self.add(&name, &b).is_ok() {
                let _ = std::fs::remove_file(e.path());
                n += 1;
            }
        }
        n
    }

    /// One relay request under `b/` (and `list b`), or `None` for anything else (the file system answers it).
    pub fn op(&self, root: &Path, op: &str, r: &crate::Req) -> Option<Result<Resp, u16>> {
        let name_of = |k: &str| -> Option<Result<String, u16>> {
            let raw = r.param(k)?;
            let parts: Vec<&str> = raw.split('/').filter(|s| !s.is_empty()).collect();
            match parts[..] {
                [d, n] if d == ub::DIR => {
                    Some(crate::relay_path(root, &raw).map(|_| n.to_string()))
                }
                [d, _, ..] if d == ub::DIR => Some(Err(403)),
                _ => None,
            }
        };
        let want = |m: &str| if r.method == m { Ok(()) } else { Err(405u16) };
        let tmp = |n: &str| n.ends_with(".tmp");
        Some(match op {
            "list" => {
                let p = r.param("p").unwrap_or_default();
                if p.trim_matches('/') != ub::DIR {
                    return None;
                }
                want("GET").map(|_| {
                    let v: Vec<_> = self
                        .names()
                        .into_iter()
                        .map(|n| serde_json::json!({"name": n, "type": "file"}))
                        .collect();
                    Resp::json(&serde_json::Value::Array(v))
                })
            }
            "stat" => {
                let n = match name_of("p")? {
                    Ok(n) => n,
                    Err(e) => return Some(Err(e)),
                };
                want("GET").and_then(|_| {
                    let size = self.size(&n).ok_or(404u16)?;
                    Ok(Resp::json(
                        &serde_json::json!({"type": "file", "size": size, "mtime": 0}),
                    ))
                })
            }
            "read" => {
                let n = match name_of("p")? {
                    Ok(n) => n,
                    Err(e) => return Some(Err(e)),
                };
                want("GET").and_then(|_| {
                    let b = if tmp(&n) {
                        self.lock().tmps.get(&n).map(|(b, _)| b.clone())
                    } else {
                        self.get(&n)
                    };
                    Ok(Resp::new(200, "application/octet-stream", b.ok_or(404u16)?))
                })
            }
            "write" => {
                let n = match name_of("p")? {
                    Ok(n) => n,
                    Err(e) => return Some(Err(e)),
                };
                want("PUT").and_then(|_| {
                    if r.body.len() > MAX_FILE {
                        return Err(413);
                    }
                    if tmp(&n) {
                        self.tmp_put(&n, r.body.clone())?;
                    } else {
                        self.add(&n, &r.body)?;
                    }
                    Ok(Resp::text(200, "ok"))
                })
            }
            "rename" => {
                let (fr, to) = (name_of("from"), name_of("to"));
                if fr.is_none() && to.is_none() {
                    return None;
                }
                want("POST").and_then(|_| {
                    // only a staging file moves, and only onto a name in `b/`; a blob never moves (А-59)
                    let (Some(fr), Some(to)) = (fr, to) else {
                        return Err(403);
                    };
                    let (fr, to) = (fr?, to?);
                    if !tmp(&fr) {
                        return Err(403);
                    }
                    let b = self.tmp_take(&fr).ok_or(404u16)?;
                    let res = if tmp(&to) {
                        self.tmp_put(&to, b.clone()).map(|_| ())
                    } else {
                        self.add(&to, &b).map(|_| ())
                    };
                    if let Err(e) = res {
                        let _ = self.tmp_put(&fr, b);
                        return Err(e);
                    }
                    Ok(Resp::text(200, "ok"))
                })
            }
            "unlink" => {
                let n = match name_of("p")? {
                    Ok(n) => n,
                    Err(e) => return Some(Err(e)),
                };
                want("POST").and_then(|_| {
                    if !tmp(&n) {
                        return Err(403);
                    }
                    self.tmp_take(&n).ok_or(404u16)?;
                    Ok(Resp::text(200, "ok"))
                })
            }
            "mkdir" => name_of("p")?.and(Err(403)),
            _ => return None,
        })
    }

    /// The writer: every `batch`, take in files from the relay folder and write what waits.
    pub fn run(&'static self, relay: PathBuf, batch: Duration) {
        std::thread::spawn(move || loop {
            std::thread::sleep(batch);
            self.ingest(&relay);
            if let Err(e) = self.flush() {
                eprintln!("pack: batch not written ({e}); kept in memory, tried again");
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn req(m: &str, q: &str, body: &[u8]) -> crate::Req {
        crate::Req {
            method: m.into(),
            path: String::new(),
            query: q.into(),
            headers: vec![],
            body: body.to_vec(),
        }
    }

    #[test]
    fn journal_batches_lists_late_and_rebuilds() {
        let root = std::env::temp_dir().join(format!("zbond-pack-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (relay, dir) = (root.join("relay"), root.join("pack"));
        std::fs::create_dir_all(relay.join("b")).unwrap();
        let p = Pack::open(&dir, 86400, 1 << 30).unwrap();
        let st = |op: &str, m: &str, q: &str, b: &[u8]| match p.op(&relay, op, &req(m, q, b)) {
            Some(Ok(r)) => r.status,
            Some(Err(e)) => e,
            None => 0,
        };
        let blobs: Vec<Vec<u8>> = (0..5u8)
            .map(|i| ub::wrap(ub::Kind::Envelope, &[i; 9000]))
            .collect();
        let name = |b: &[u8]| format!("{}.bin", blake3::hash(b).to_hex());
        // a client: stage, rename onto the hash
        for b in &blobs {
            let n = name(b);
            assert_eq!(st("write", "PUT", &format!("p=b/{n}.tmp"), b), 200);
            assert_eq!(
                st("rename", "POST", &format!("from=b/{n}.tmp&to=b/{n}"), b""),
                200
            );
        }
        // readable by name at once, listed only after the batch
        assert_eq!(p.get(&name(&blobs[0])).unwrap(), blobs[0]);
        assert_eq!(
            st("stat", "GET", &format!("p=b/{}", name(&blobs[1])), b""),
            200
        );
        assert!(p.names().is_empty());
        assert_eq!(p.flush().unwrap(), 5);
        let mut want: Vec<_> = blobs.iter().map(|b| name(b)).collect();
        want.sort();
        assert_eq!(p.names(), want);
        // one epoch file of whole units, no write time, no names in it
        let files: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().collect();
        assert_eq!(files.len(), 1);
        let m = files[0].metadata().unwrap();
        assert_eq!(m.len(), 5 * C);
        assert_eq!(m.modified().unwrap(), UNIX_EPOCH);
        // Mallory: overwrite, unlink, move away, a dir under b, junk that is not UB-1, a blob under another name
        let n0 = name(&blobs[0]);
        assert_eq!(st("write", "PUT", &format!("p=b/{n0}"), &blobs[1]), 403);
        assert_eq!(st("unlink", "POST", &format!("p=b/{n0}"), b""), 403);
        assert_eq!(
            st("rename", "POST", &format!("from=b/{n0}&to=b/x.tmp"), b""),
            403
        );
        assert_eq!(st("rename", "POST", &format!("from=b/{n0}&to=x"), b""), 403);
        assert_eq!(st("mkdir", "POST", "p=b/sub", b""), 403);
        let raw = b"junk";
        assert_eq!(st("write", "PUT", &format!("p=b/{}", name(raw)), raw), 403);
        assert_eq!(st("write", "PUT", "p=b/j.tmp", raw), 200);
        assert_eq!(
            st(
                "rename",
                "POST",
                &format!("from=b/j.tmp&to=b/{}", name(raw)),
                b""
            ),
            403
        );
        assert_eq!(
            st("unlink", "POST", "p=b/j.tmp", b""),
            200,
            "staging stays removable"
        );
        // the same blob again: fine, stored once
        assert_eq!(st("write", "PUT", &format!("p=b/{n0}"), &blobs[0]), 200);
        assert_eq!(p.flush().unwrap(), 0);
        // a file dropped into the relay folder is taken in
        let extra = ub::wrap(ub::Kind::Cert, b"cert");
        std::fs::write(relay.join("b").join(name(&extra)), &extra).unwrap();
        assert_eq!(p.ingest(&relay), 1);
        assert!(!relay.join("b").join(name(&extra)).exists());
        assert_eq!(p.flush().unwrap(), 1);
        // anything else is the file system's
        assert!(p.op(&relay, "list", &req("GET", "p=", b"")).is_none());
        assert!(p
            .op(&relay, "read", &req("GET", "p=chain/x", b""))
            .is_none());
        // a restart: the index comes back from the slots alone; a torn tail is cut
        drop(p);
        let f = files[0].path();
        let mut o = OpenOptions::new().append(true).open(&f).unwrap();
        o.write_all(&[1, 2, 3]).unwrap();
        drop(o);
        let q = Pack::open(&dir, 86400, 1 << 30).unwrap();
        want.push(name(&extra));
        want.sort();
        assert_eq!(q.names(), want);
        assert_eq!(q.get(&name(&blobs[3])).unwrap(), blobs[3]);
        assert_eq!(std::fs::metadata(&f).unwrap().len() % C, 0);
        // staging space cannot be filled to lock others out: the oldest staging file goes
        let big = vec![0u8; TMP_MAX / 2 + 1];
        q.tmp_put("m1.tmp", big.clone()).unwrap();
        q.tmp_put("m2.tmp", big).unwrap();
        q.tmp_put("mine.tmp", b"x".to_vec()).unwrap();
        assert!(q.tmp_take("m1.tmp").is_none() && q.tmp_take("mine.tmp").is_some());
        // the quota counts what is stored
        let small = Pack::open(&dir, 86400, 6 * C).unwrap();
        let more = ub::wrap(ub::Kind::Envelope, b"more");
        assert_eq!(small.add(&name(&more), &more), Err(507));
        let _ = std::fs::remove_dir_all(&root);
    }
}
