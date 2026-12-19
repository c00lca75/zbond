//! Two gateways: B mirrors A. Only what verifies on its own crosses (А-47).
use std::path::Path;
use std::process::{Child, Command};
use std::time::{Duration, Instant};

struct Kill(Child);
impl Drop for Kill {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn gate(relay: &Path, port: u16, mirror: Option<u16>) -> Kill {
    gate_with(relay, port, mirror.map(|m| ("--mirror", m)))
}

fn gate_with(relay: &Path, port: u16, peer: Option<(&str, u16)>) -> Kill {
    let mut c = Command::new(env!("CARGO_BIN_EXE_zbond-webgate"));
    c.args(["--listen", &format!("127.0.0.1:{port}"), "--relay"])
        .arg(relay)
        .args(["--mirror-secs", "1"]);
    if let Some((flag, m)) = peer {
        c.args([flag, &format!("http://127.0.0.1:{m}")]);
    }
    Kill(c.spawn().unwrap())
}

use zbond_chat::ub;

/// A UB-1 blob under its hash in `b/`.
fn blob(relay: &Path, kind: ub::Kind, inner: &[u8]) -> String {
    put(relay, &ub::wrap(kind, inner))
}

fn put(relay: &Path, b: &[u8]) -> String {
    let dir = relay.join(ub::DIR);
    std::fs::create_dir_all(&dir).unwrap();
    let name = format!("{}.bin", blake3::hash(b).to_hex());
    std::fs::write(dir.join(&name), b).unwrap();
    name
}

fn names(relay: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(relay.join(ub::DIR))
        .map(|r| {
            r.flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

#[test]
fn mirror_copies_only_what_verifies() {
    let root = std::env::temp_dir().join(format!("zbond-mirror-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let (ra, rb) = (root.join("a"), root.join("b"));
    std::fs::create_dir_all(&rb).unwrap();
    // A: a real certificate (from init), a good blob, a blob under the wrong name, bytes that are not UB-1, junk elsewhere
    zbond_chat::init(&root.join("home"), &ra, Some([5; 32])).unwrap();
    let cert = names(&ra);
    assert_eq!(cert.len(), 1, "init publishes one blob: the certificate");
    let good = blob(&ra, ub::Kind::Envelope, b"sealed envelope bytes");
    std::fs::write(
        ra.join(ub::DIR).join(format!("{}.bin", "ab".repeat(32))),
        ub::wrap(ub::Kind::Envelope, b"swapped"),
    )
    .unwrap();
    put(&ra, b"self-verifying, not UB-1");
    std::fs::create_dir_all(ra.join("other")).unwrap();
    std::fs::write(ra.join("other").join("x.bin"), b"x").unwrap();

    let base = 21000 + (std::process::id() % 1000) as u16 * 2;
    let _a = gate(&ra, base, None);
    let _b = gate(&rb, base + 1, Some(base));
    let t = Instant::now();
    let mut want = vec![good.clone(), cert[0].clone()];
    want.sort();
    while names(&rb) != want {
        assert!(t.elapsed() < Duration::from_secs(30), "nothing mirrored");
        std::thread::sleep(Duration::from_millis(200));
    }
    std::thread::sleep(Duration::from_millis(1500)); // one more round
    assert_eq!(names(&rb), want);
    assert!(!rb.join("other").exists());
    assert_eq!(
        std::fs::read(rb.join(ub::DIR).join(&good)).unwrap(),
        std::fs::read(ra.join(ub::DIR).join(&good)).unwrap()
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn upstream_pushes_and_pulls() {
    let root = std::env::temp_dir().join(format!("zbond-upstream-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let (public, local) = (root.join("public"), root.join("local"));
    std::fs::create_dir_all(&public).unwrap();
    // the native user's relay (behind NAT): their certificate, an envelope, and a file that does not verify
    zbond_chat::init(&root.join("home"), &local, Some([6; 32])).unwrap();
    let cert = names(&local)[0].clone();
    let mine = blob(&local, ub::Kind::Envelope, b"from the native user");
    std::fs::write(
        local.join(ub::DIR).join(format!("{}.bin", "ef".repeat(32))),
        b"bad",
    )
    .unwrap();
    // something already on the public gateway
    let theirs = blob(&public, ub::Kind::Handshake, b"from a browser user");

    let base = 23000 + (std::process::id() % 1000) as u16 * 2;
    let _p = gate(&public, base, None);
    let _l = gate_with(&local, base + 1, Some(("--upstream", base)));
    let t = Instant::now();
    let at = |r: &Path, n: &str| r.join(ub::DIR).join(n).exists();
    while !(at(&public, &mine) && at(&public, &cert) && at(&local, &theirs)) {
        assert!(
            t.elapsed() < Duration::from_secs(30),
            "upstream did not sync"
        );
        std::thread::sleep(Duration::from_millis(200));
    }
    std::thread::sleep(Duration::from_millis(1500));
    assert_eq!(
        names(&public).len(),
        3,
        "the file that does not verify is not pushed"
    );
    let _ = std::fs::remove_dir_all(&root);
}
