//! Runs `demo.sh` end to end against the built binary: buyer, seller, juror, relay directory.
use std::process::Command;

#[test]
// On Windows `bash` may resolve to System32\bash.exe (the WSL launcher) rather than Git Bash; run demo.sh by hand there.
#[cfg_attr(
    windows,
    ignore = "needs a POSIX bash; run demo.sh under Git Bash or WSL"
)]
fn demo_end_to_end() {
    let dir = std::env::temp_dir().join(format!("zbond-chat-demo-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let out = Command::new("bash")
        .arg(concat!(env!("CARGO_MANIFEST_DIR"), "/demo.sh"))
        .arg(&dir)
        .env("BIN", env!("CARGO_BIN_EXE_zbond-chat"))
        .output()
        .expect("run demo.sh");
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "demo failed:\n{text}\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(text.contains("no plaintext in the relay"));
    assert!(text.contains("anchor #1 accepted: buyer 2 / seller 2"));
    assert!(text.contains("by the seller: 4 buyer / 4 seller messages, verified"));
    assert!(text.contains("by the buyer: 4 buyer / 4 seller messages, verified"));
    assert!(text.contains("[anchored] Please include the charger."));
    assert!(!text.contains("REJECTED") && !text.contains("WARNING"));
    let _ = std::fs::remove_dir_all(&dir);
}
