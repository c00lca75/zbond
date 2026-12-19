//! Writes / checks `docs/spec/test-vectors/53-escrow-sealed/es-collateral.json` (ES-1 §12, D-85): the payout formula
//! of the seller-collateral escrow (who gets how much for each outcome and amount of funds), the outcome encoding,
//! the compensation memo and both ruling digests. Independent check: `docs/spec/tools/check_escrow_sealed.py`.
//! `ZKF_WRITE_VECTORS=1` rewrites the file.

use orchard::keys::{FullViewingKey, Scope, SpendingKey};
use serde_json::json;
use zbond_testnet::escrow::{self, h_esc, Outcome, SetupParams, DOM_COLLATERAL, DOM_COMPENSATE};
use zbond_testnet::network::{regtest_default, ZNet};
use zbond_testnet::sealed::ruling_digest_v2;

const AMOUNT: u64 = 100_000_000;
const COLL: u64 = 50_000_000;
const FEE: u64 = 10_000;

fn ua(n: &ZNet, seed: u8) -> String {
    let a = FullViewingKey::from(&SpendingKey::from_bytes([seed; 32]).unwrap())
        .address_at(0u32, Scope::External);
    zbond_testnet::treasury::encode_ua(n, &a).unwrap()
}

#[test]
fn es_collateral_vectors() {
    let n = ZNet::Regtest(regtest_default());
    let mk = |collateral| {
        escrow::generate(
            n,
            SetupParams {
                deal32: [0xD1; 32],
                terms_hash: [0x7E; 32],
                amount: AMOUNT,
                collateral,
                fee_cap: 50_000,
                arb_fee_cap: 0,
                birthday: 120,
                seller_ua: ua(&n, 2),
                buyer_ua: ua(&n, 1),
                arbiter_id: [0x11; 32],
            },
        )
        .unwrap()
        .setup
    };
    let (with, without) = (mk(COLL), mk(0));
    let mut cases = vec![];
    let outcomes = [
        Outcome::Release,
        Outcome::Refund,
        Outcome::Compensate(1),
        Outcome::Compensate(20_000_000),
        Outcome::Compensate(COLL),
        Outcome::Compensate(COLL + 1),
    ];
    // funds: everything paid in; collateral short; only the price; overpaid by the seller
    for (setup, coll) in [(&with, COLL), (&without, 0)] {
        // (total in the escrow, what the buyer paid with the deposit memo)
        for (total, paid) in [
            (AMOUNT + COLL, AMOUNT),
            (AMOUNT + 5_000_000, AMOUNT),
            (AMOUNT, AMOUNT),
            (AMOUNT + COLL + 7_000, AMOUNT),
            (COLL, 0),
            (AMOUNT + COLL - 1, AMOUNT - 1),
            (AMOUNT + COLL + 3_000_000, AMOUNT + 3_000_000),
        ] {
            for o in outcomes {
                let avail = total - FEE;
                let b = setup.buyer_addr().unwrap();
                let r = setup
                    .check_paid(o, paid)
                    .and_then(|_| setup.payouts(o, avail, paid, None));
                cases.push(json!({
                    "amount": AMOUNT, "collateral": coll, "outcome": o.name(), "avail": avail, "paid": paid,
                    "payouts": r.as_ref().ok().map(|v| v.iter().map(|(to, val)| json!([if *to == b { "buyer" } else { "seller" }, val])).collect::<Vec<_>>()),
                    "error": r.is_err(),
                }));
            }
        }
    }
    let sh = [0x5Au8; 32];
    let chain = [0xC4u8; 32];
    let arb = [0xA7u8; 32];
    let enc: Vec<_> = outcomes[..5]
        .iter()
        .map(|o| json!({"outcome": o.name(), "encode": hex::encode(o.encode())}))
        .collect();
    let digests: Vec<_> = outcomes[..5]
        .iter()
        .map(|o| {
            json!({"outcome": o.name(), "ruling_v1": hex::encode(escrow::ruling_digest(&sh, *o)),
                   "ruling_v2": hex::encode(ruling_digest_v2(&sh, &chain, &arb, *o)),
                   "memo": hex::encode(match o { Outcome::Compensate(d) => h_esc(DOM_COMPENSATE, &[&sh, &d.to_le_bytes()]), _ => h_esc(o.domain(), &[&sh]) })})
        })
        .collect();
    // the setup's own memo functions follow the same rule
    let wsh = with.setup_hash().unwrap();
    assert_eq!(
        with.outcome_memo_hash(Outcome::Compensate(7)).unwrap(),
        h_esc(DOM_COMPENSATE, &[&wsh, &7u64.to_le_bytes()])
    );
    assert_eq!(
        with.collateral_memo_hash().unwrap(),
        h_esc(DOM_COLLATERAL, &[&wsh])
    );
    let v = json!({
        "file": "es-collateral.json",
        "spec": "docs/spec/escrow/ES-1.md §12 (D-85)",
        "fee": FEE,
        "payout_cases": cases,
        "outcome_encoding": enc,
        "setup_hash": hex::encode(sh), "chain_id": hex::encode(chain), "arbiter_id": hex::encode(arb),
        "digests": digests,
        "collateral_memo": hex::encode(h_esc(DOM_COLLATERAL, &[&sh])),
    });
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../docs/spec/test-vectors/53-escrow-sealed/es-collateral.json");
    let text = serde_json::to_string_pretty(&v).unwrap() + "\n";
    if std::env::var("ZKF_WRITE_VECTORS").is_ok() {
        std::fs::write(&path, &text).unwrap();
    } else {
        assert_eq!(
            std::fs::read_to_string(&path).expect("run with ZKF_WRITE_VECTORS=1"),
            text,
            "es-collateral.json is stale"
        );
    }
}
