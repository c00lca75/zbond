//! Runs `demo.sh` end to end against the built binaries (real sockets, timer-driven leader,
//! observer node, zbond-verify, tamper check).
use std::path::Path;
use std::process::Command;

#[test]
fn demo_script_end_to_end() {
    let dir = std::env::temp_dir().join(format!("zbond-devnet-demo-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let bin_dir = Path::new(env!("CARGO_BIN_EXE_zbond")).parent().unwrap();
    assert!(bin_dir.join("zbond-node").exists() && bin_dir.join("zbond-verify").exists());
    let port = 20_000 + (std::process::id() % 10_000) * 2;
    let out = Command::new("bash")
        .arg(concat!(env!("CARGO_MANIFEST_DIR"), "/demo.sh"))
        .arg(&dir)
        .env("BIN_DIR", bin_dir)
        .env("PORT", port.to_string())
        .env("BLOCK_MS", "300")
        .output()
        .expect("run demo.sh");
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "demo failed:\n{text}\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        text.contains("result: passed (yes 2 no 1 abstain 0)"),
        "{text}"
    );
    assert!(text.contains("replacement, no new fee"));
    assert!(text.contains("payout: executed"));
    assert!(text.contains("[OK  ] anchors"));
    assert!(text.contains("RESULT: OK"));
    assert!(text.contains("RESULT: FAILED"));
    assert!(text.contains("tampered log REJECTED as expected"));
    assert!(text.contains("DEMO OK"));
    let html = std::fs::read_to_string(dir.join("result.html")).unwrap();
    assert!(html.contains("VERIFIED") && !html.contains("<script"));
    let _ = std::fs::remove_dir_all(&dir);
}
