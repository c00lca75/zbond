//! Live checks against the public testnet lightwalletd. Ignored by default (network); run manually:
//! `cargo test -p zbond-testnet --test live -- --ignored --nocapture`

use zbond_testnet::lwd::{LightwalletdSource, LwdConfig};
use zbond_testnet::network::ZNet;
use zbond_testnet::DEFAULT_LIGHTWALLETD;
use zbond_zcash_tx::chain::ChainSource;

fn src() -> LightwalletdSource {
    // `SSL_CERT_FILE` (if set) is added to the webpki roots by `net::extra_roots`, e.g. behind a TLS-inspecting proxy.
    LightwalletdSource::connect(&LwdConfig::new(DEFAULT_LIGHTWALLETD, ZNet::Test))
        .expect("testnet lightwalletd")
}

#[test]
#[ignore]
fn live_info_is_testnet() {
    let s = src();
    assert_eq!(s.info.chain_name, "test");
    assert!(s.info.nu7_active(&ZNet::Test));
    assert!(
        s.info.branch_supported(),
        "tip branch {} is NU7/NU8",
        s.info.consensus_branch_id
    );
    let (tip, _) = s.latest().unwrap();
    assert!(tip >= s.info.block_height.saturating_sub(5));
    println!("tip {tip}, branch {}", s.info.consensus_branch_id);
}

#[test]
#[ignore]
fn live_scan_last_1000_blocks_and_get_transaction() {
    let s = src();
    let tip = s.tip().unwrap();
    let from = tip - 999;
    let layer = s
        .compact_blocks(from, tip)
        .expect("1000 blocks, paged and linked");
    let heights: std::collections::BTreeSet<u64> = layer.iter().map(|b| b.height).collect();
    assert_eq!(heights.len(), 1000, "every height present");
    let blocks = s.blocks(from, tip).unwrap();
    let iw: Vec<_> = blocks
        .iter()
        .flat_map(|b| &b.txs)
        .filter(|t| !t.ironwood.is_empty())
        .collect();
    println!(
        "{} txs with Ironwood actions in the last 1000 blocks",
        iw.len()
    );
    // Since 4 726 000 the testnet is on NU8: every full transaction must parse under 0x42E13092 (NU8 spike), the txid
    // must be the requested one (checked inside raw_transaction), and the full Ironwood bundle must match the compact
    // actions lightwalletd served (same count, same nullifiers and cmx, in order).
    let sample: Vec<_> = iw.iter().rev().take(40).collect();
    assert!(
        !sample.is_empty(),
        "the testnet carries Ironwood transactions"
    );
    let mut versions = std::collections::BTreeMap::new();
    for t in &sample {
        let raw = s
            .raw_transaction(&t.txid)
            .expect("GetTransaction + parse under a supported branch");
        let tx = zbond_testnet::lwd::parse_tx(&raw).unwrap();
        assert_eq!(
            u32::from(tx.consensus_branch_id()),
            zbond_testnet::BRANCH_ID_NU8,
            "tip region is NU8"
        );
        *versions
            .entry(format!("{:?}", tx.version()))
            .or_insert(0u32) += 1;
        let b = tx.ironwood_bundle().expect("Ironwood bundle");
        assert_eq!(
            b.actions().len(),
            t.ironwood.len(),
            "full vs compact action count"
        );
        for (a, c) in b.actions().iter().zip(&t.ironwood) {
            assert_eq!(a.nullifier().to_bytes(), c.nullifier);
            assert_eq!(a.cmx().to_bytes(), c.cmx);
        }
    }
    println!(
        "parsed {} full NU8 transactions; versions {versions:?}",
        sample.len()
    );
}
