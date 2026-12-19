//! Writes / checks `docs/spec/test-vectors/53-escrow-sealed/es-arb-fee.json` (ES-1 §13, D-86): the payout formula
//! with the arbiter's fee for every outcome and amount of funds, with and without a seller collateral, the fee memo
//! and the setup encoding flag. Independent check: `docs/spec/tools/check_escrow_sealed.py`.
//! `ZKF_WRITE_VECTORS=1` rewrites the file.
//!
//! The formula is evaluated on a D-83 setup whose `arb_fee_cap` is set in memory (an arbiter fee cap is valid only
//! on a sealed setup; the formula does not depend on the binding).

use orchard::keys::{FullViewingKey, Scope, SpendingKey};
use serde_json::json;
use zbond_testnet::escrow::{self, h_esc, ArbFee, Outcome, SetupParams, ARB_FEE_FLAG, DOM_ARB_FEE};
use zbond_testnet::network::{regtest_default, ZNet};

const AMOUNT: u64 = 100_000_000;
const COLL: u64 = 50_000_000;
const FEE: u64 = 15_000;

fn addr(seed: u8) -> orchard::Address {
    FullViewingKey::from(&SpendingKey::from_bytes([seed; 32]).unwrap())
        .address_at(0u32, Scope::External)
}

#[test]
fn es_arb_fee_vectors() {
    let n = ZNet::Regtest(regtest_default());
    let ua = |s| zbond_testnet::treasury::encode_ua(&n, &addr(s)).unwrap();
    let mk = |collateral| {
        let mut s = escrow::generate(
            n,
            SetupParams {
                deal32: [0xD1; 32],
                terms_hash: [0x7E; 32],
                amount: AMOUNT,
                collateral,
                fee_cap: 50_000,
                arb_fee_cap: 0,
                birthday: 120,
                seller_ua: ua(2),
                buyer_ua: ua(1),
                arbiter_id: [0x11; 32],
            },
        )
        .unwrap()
        .setup;
        s.arb_fee_cap = 1_000;
        s
    };
    let (with, without) = (mk(COLL), mk(0));
    let arb_to = addr(3);
    let mut cases = vec![];
    let outcomes = [
        Outcome::Release,
        Outcome::Refund,
        Outcome::Compensate(20_000_000),
        Outcome::Compensate(COLL),
    ];
    for (setup, coll) in [(&with, COLL), (&without, 0)] {
        let (b, s) = (setup.buyer_addr().unwrap(), setup.seller_addr().unwrap());
        for fee in [1u64, 500, 999, 1_000, 1_001] {
            for (total, paid) in [
                (AMOUNT + COLL, AMOUNT),
                (AMOUNT, AMOUNT),
                (COLL, 0),
                (AMOUNT + COLL - 1, AMOUNT - 1),
                (FEE + 3, 3),
                (AMOUNT + COLL + 7, AMOUNT + 7),
            ] {
                for o in outcomes {
                    let avail = total - FEE;
                    let a = ArbFee { fee, to: arb_to };
                    let r = setup
                        .check_paid(o, paid)
                        .and_then(|_| setup.payouts(o, avail, paid, Some(&a)));
                    let who = |to: &orchard::Address| {
                        if *to == b {
                            "buyer"
                        } else if *to == s {
                            "seller"
                        } else {
                            "arbiter"
                        }
                    };
                    cases.push(json!({
                        "amount": AMOUNT, "collateral": coll, "fee_bp": fee, "outcome": o.name(), "avail": avail, "paid": paid,
                        "payouts": r.as_ref().ok().map(|v| v.iter().map(|(to, val)| json!([who(to), val])).collect::<Vec<_>>()),
                        "error": r.is_err(),
                    }));
                }
            }
        }
    }
    // an arbiter output to a party's address is refused
    let bad = ArbFee {
        fee: 500,
        to: with.buyer_addr().unwrap(),
    };
    assert!(with
        .payouts(Outcome::Release, AMOUNT + COLL - FEE, AMOUNT, Some(&bad))
        .is_err());
    // the fee memo and the setup flag
    let wsh = with.setup_hash().unwrap();
    let memo = with
        .payout_memo(
            Outcome::Release,
            &arb_to,
            5_000_000,
            Some(&ArbFee {
                fee: 500,
                to: arb_to,
            }),
        )
        .unwrap();
    assert_eq!(
        &memo[..32],
        &h_esc(DOM_ARB_FEE, &[&wsh, &5_000_000u64.to_le_bytes()])
    );
    let canon = with.canonical().unwrap();
    assert_eq!(canon[0] & ARB_FEE_FLAG, ARB_FEE_FLAG);
    assert_eq!(&canon[canon.len() - 8..], &1_000u64.to_le_bytes());
    let mut zero = with.clone();
    zero.arb_fee_cap = 0;
    assert_eq!(
        zero.canonical().unwrap()[0] & ARB_FEE_FLAG,
        0,
        "no cap: encoding as before"
    );
    let sh = [0x5Au8; 32];
    let fee_memo: Vec<_> = [5_000_000u64, 1].iter().map(|f| json!({"fee": f, "memo": hex::encode(h_esc(DOM_ARB_FEE, &[&sh, &f.to_le_bytes()]))})).collect();
    let v = json!({
        "file": "es-arb-fee.json",
        "spec": "docs/spec/escrow/ES-1.md §13 (D-86)",
        "fee": FEE,
        "arb_fee_cap_bp": 1_000,
        "payout_cases": cases,
        "setup_hash": hex::encode(sh),
        "fee_memo": fee_memo,
    });
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../docs/spec/test-vectors/53-escrow-sealed/es-arb-fee.json");
    let text = serde_json::to_string_pretty(&v).unwrap() + "\n";
    if std::env::var("ZKF_WRITE_VECTORS").is_ok() {
        std::fs::write(&path, &text).unwrap();
    } else {
        assert_eq!(
            std::fs::read_to_string(&path).expect("run with ZKF_WRITE_VECTORS=1"),
            text,
            "es-arb-fee.json is stale"
        );
    }
}

/// The STF's ruling digest (slash evidence, STF §15.10) is the signer's ruling digest v2 (ES-1 §10).
#[test]
fn ruling_digest_same_in_stf_and_signer() {
    let (sh, ch, arb) = ([1u8; 32], [2u8; 32], [3u8; 32]);
    for o in [Outcome::Release, Outcome::Refund, Outcome::Compensate(77)] {
        assert_eq!(
            zbond_gov_core::escrow::ruling_digest(&sh, &ch, &arb, &o.encode()),
            zbond_testnet::sealed::ruling_digest_v2(&sh, &ch, &arb, o)
        );
        assert!(zbond_gov_core::escrow::outcome_ok(&o.encode()));
    }
    assert_eq!(
        zbond_gov_core::escrow::h_esc("ab", &[b"c"]),
        h_esc("ab", &[b"c"])
    );
}
