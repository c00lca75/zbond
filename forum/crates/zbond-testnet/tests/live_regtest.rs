//! The whole step-2 flow on a LOCAL regtest (D-82): runs `forum/regtest/e2e.sh` and checks it ends with a mined,
//! FROST-signed treasury payout that `zbond-verify` reports VERIFIED. Ignored by default (needs zebrad, lightwalletd
//! and zingo from `regtest/up.sh`); run manually:
//! `ZBOND_REGTEST_BIN=… ZBOND_REGTEST_DATA=… cargo test -p zbond-testnet --test live_regtest -- --ignored --nocapture`

use std::path::Path;
use std::process::Command;

#[test]
#[ignore]
fn live_regtest_governance_payout_e2e() {
    for v in ["ZBOND_REGTEST_BIN", "ZBOND_REGTEST_DATA"] {
        assert!(
            std::env::var_os(v).is_some(),
            "{v} must be set (see forum/regtest/README.md)"
        );
    }
    let forum = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let script = forum.join("regtest/e2e.sh");
    let data = std::env::var("ZBOND_REGTEST_DATA").unwrap();
    let work = Path::new(&data).join(format!("e2e-test-{}", std::process::id()));
    let out = Command::new("bash")
        .arg(&script)
        .arg(&work)
        .output()
        .expect("run e2e.sh");
    let stdout = String::from_utf8_lossy(&out.stdout);
    println!("{stdout}");
    eprintln!("{}", String::from_utf8_lossy(&out.stderr));
    assert!(out.status.success(), "e2e.sh failed");
    let txid = stdout
        .lines()
        .find_map(|l| l.strip_prefix("PAYOUT_TXID="))
        .expect("payout txid printed");
    assert_eq!(txid.trim().len(), 64);
    assert!(stdout.contains("E2E OK"), "e2e did not finish");
    let html = std::fs::read_to_string(work.join("verify.html")).expect("verify report");
    assert!(html.contains("VERIFIED"));
    assert!(
        stdout.contains(&format!("E2E OK: payout tx {}", txid.trim())),
        "the verified payout is the executed one"
    );
}
