//! DC-1 v0.2 vectors (§9 terms, §10 deal history, §11 profile): `docs/spec/test-vectors/41-deal-chat/dc-typed.json`.
//!
//! Everything is deterministic (seeds, deterministic Ed25519 / ML-DSA-87), so the file is rebuilt here and compared
//! byte for byte. `ZKF_REGEN_VECTORS=1 cargo test -p zbond-deal-chat --test typed_vectors` rewrites it.
//! The hash / CBOR parts without signatures are also checked by `docs/spec/tools/check_dc_typed.py`.

use serde_json::{json, Value as J};
use zbond_deal_chat::error::*;
use zbond_deal_chat::profile::{profile_msg, profile_sign, profile_verify};
use zbond_deal_chat::typed::*;
use zbond_deal_chat::{Party, SigKeys};

const PATH: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../docs/spec/test-vectors/41-deal-chat/dc-typed.json"
);
const CHAIN_ID: [u8; 32] = [0xC1; 32];
const DEAL: [u8; 32] = [0xD1; 32];

fn hx(b: &[u8]) -> String {
    hex::encode(b)
}

fn parties() -> Vec<(&'static str, [u8; 32], Party)> {
    [("buyer", 0x21u8), ("seller", 0x22), ("carol", 0x23)]
        .into_iter()
        .map(|(n, s)| (n, [s; 32], Party::from_seed(&[s; 32])))
        .collect()
}

fn report_json(r: &CardReport) -> J {
    json!({
        "error": r.error.map(|e| e.code),
        "deals": r.deals, "counterparties": r.counterparties, "since": r.since,
        "items": r.items.iter().map(|i| json!({ "j": i.j, "deal32": hx(&i.deal32), "k": i.k, "error": i.error.map(|e| e.code) })).collect::<Vec<_>>(),
    })
}

fn build() -> J {
    let ps = parties();
    let (b, s, c) = (&ps[0].2, &ps[1].2, &ps[2].2);
    // ---- §9 terms
    let t1 = Terms {
        deal32: DEAL,
        rev: 1,
        prev: [0; 32],
        amount_zat: 1_250_000_000,
        deadline: 1_766_188_800,
        description: "2 × ThinkPad X1 Carbon, 32 GB; ship within 3 days".into(),
    };
    let t1b = t1.encode().unwrap();
    let h1 = terms_hash(&CHAIN_ID, &t1b);
    let t2 = Terms {
        rev: 2,
        prev: h1,
        amount_zat: 1_200_000_000,
        ..t1.clone()
    };
    let t2b = t2.encode().unwrap();
    let h2 = terms_hash(&CHAIN_ID, &t2b);
    let a1 = accept_encode(&DEAL, &h1);
    let a2 = accept_encode(&DEAL, &h2);
    let msgs = [
        TermsInput {
            d: 0,
            i: 0,
            body: &t1b,
        },
        TermsInput {
            d: 0,
            i: 1,
            body: &a1,
        },
        TermsInput {
            d: 1,
            i: 0,
            body: &a1,
        },
        TermsInput {
            d: 1,
            i: 1,
            body: &t2b,
        },
        TermsInput {
            d: 1,
            i: 2,
            body: &a2,
        },
    ];
    let st = terms_state(&CHAIN_ID, &DEAL, &msgs);
    let terms = json!({
        "domain": "ZKF_DcTerms_v1",
        "rev1": { "rev": 1, "prev": hx(&t1.prev), "amount_zat": t1.amount_zat, "deadline": t1.deadline, "description": t1.description,
                  "cbor": hx(&t1b), "terms_hash": hx(&h1) },
        "rev2": { "rev": 2, "prev": hx(&h1), "amount_zat": t2.amount_zat, "deadline": t2.deadline, "description": t2.description,
                  "cbor": hx(&t2b), "terms_hash": hx(&h2) },
        "accept_rev1": hx(&a1), "accept_rev2": hx(&a2),
        "sequence": "buyer: Terms r1, Accept(r1); seller: Accept(r1), Terms r2, Accept(r2)",
        "expect": { "current": hx(&h2), "accepted_buyer": st.accepted[0].is_some(), "accepted_seller": st.accepted[1].is_some(),
                    "both": st.both_accepted() },
    });
    // ---- §11 profile
    let created = 1_765_600_000u64;
    let rec = profile_sign(&CHAIN_ID, s, "satoshi_shop", created).unwrap();
    let profile = json!({
        "domain": "ZKF_DcProfile_v1", "seed": hx(&ps[1].1), "nick": "satoshi_shop", "created_at": created,
        "id": hx(&s.id()), "ed_pk": hx(&s.public().sig.ed_pk), "mldsa_pk": hx(&s.public().sig.mldsa_pk),
        "p_msg": hx(&profile_msg(&CHAIN_ID, "satoshi_shop", &s.id(), &s.public().sig, created)),
        "record": hx(&rec),
    });
    // ---- §10 deal history: presenter = seller
    let d1 = [0xA1u8; 32];
    let d2 = [0xA2u8; 32];
    let d3 = [0xA3u8; 32];
    let an1 = signed_anchor_for_test(&CHAIN_ID, &d1, 1, [3, 4], &[0x11; 48], b, s); // buyer–seller
    let an2 = signed_anchor_for_test(&CHAIN_ID, &d2, 2, [5, 2], &[0x22; 48], c, s); // carol–seller
    let an3 = signed_anchor_for_test(&CHAIN_ID, &d3, 1, [1, 1], &[0x33; 48], b, c); // buyer–carol: seller not a party
    let mut forged = an2.clone();
    let n = forged.len();
    forged[n - 100] ^= 0x01; // inside the seller's ML-DSA signature
    let (bi, si, ci) = (b.id(), s.id(), c.id());
    let since = 1_764_000_000u64;
    let keys = move |id: &[u8; 32]| -> Option<SigKeys> {
        [b, s, c]
            .iter()
            .find(|p| p.id() == *id)
            .map(|p| p.public().sig.clone())
    };
    let mut cases = vec![];
    let mut case = |name: &str, items: Vec<([u8; 32], [u8; 32], Vec<u8>)>, note: &str| {
        let parts = rep_card(&si, since, &items).unwrap();
        let refs: Vec<&[u8]> = parts.iter().map(|p| p.as_slice()).collect();
        let r = verify_card(&CHAIN_ID, &refs, &si, &keys);
        cases.push(json!({ "name": name, "note": note, "parts": parts.iter().map(|p| hx(p)).collect::<Vec<_>>(), "expect": report_json(&r) }));
    };
    case(
        "valid",
        vec![(bi, si, an1.clone()), (ci, si, an2.clone())],
        "2 deals, 2 distinct counterparties",
    );
    case(
        "forged_signature",
        vec![(bi, si, an1.clone()), (ci, si, forged)],
        "seller ML-DSA signature on the 2nd anchor flipped → E_DC_SIG",
    );
    case(
        "duplicate",
        vec![
            (bi, si, an1.clone()),
            (bi, si, an1.clone()),
            (ci, si, an2.clone()),
        ],
        "same anchor twice → counted once, E_DC_REP_DUP",
    );
    case(
        "not_a_party",
        vec![(bi, si, an1.clone()), (bi, ci, an3)],
        "anchor between buyer and carol presented by seller → E_DC_REP_PARTY",
    );
    json!({
        "spec": "DC-1 v0.2 §9–§11", "chain_id": hx(&CHAIN_ID), "deal32": hx(&DEAL),
        "parties": ps.iter().map(|(n, sd, p)| json!({ "name": n, "seed": hx(sd), "id": hx(&p.id()) })).collect::<Vec<_>>(),
        "terms": terms, "profile": profile,
        "rep": { "domain": "ZKF_DcRepCard_v1", "presenter": "seller", "since": since,
                 "anchors": [hx(&an1), hx(&an2)], "cases": cases },
    })
}

#[test]
fn typed_vectors() {
    let v = build();
    let s = serde_json::to_string_pretty(&v).unwrap() + "\n";
    if std::env::var("ZKF_REGEN_VECTORS").is_ok() {
        std::fs::write(PATH, &s).unwrap();
    }
    let file =
        std::fs::read_to_string(PATH).expect("dc-typed.json (regenerate with ZKF_REGEN_VECTORS=1)");
    assert!(file == s, "dc-typed.json differs from the implementation");

    // expected outcomes (normative, independent of the file)
    let t = &v["terms"]["expect"];
    assert_eq!(
        (
            t["accepted_buyer"].as_bool(),
            t["accepted_seller"].as_bool(),
            t["both"].as_bool()
        ),
        (Some(false), Some(true), Some(false))
    );
    let c = v["rep"]["cases"].as_array().unwrap();
    let e = |i: usize| &c[i]["expect"];
    let item_errs = |i: usize| {
        e(i)["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x["error"].as_u64())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        (e(0)["deals"].as_u64(), e(0)["counterparties"].as_u64()),
        (Some(2), Some(2))
    );
    assert_eq!(item_errs(0), vec![None, None]);
    assert_eq!(
        (e(1)["deals"].as_u64(), item_errs(1)),
        (Some(1), vec![None, Some(E_DC_SIG as u64)])
    );
    assert_eq!(e(2)["deals"].as_u64(), Some(2));
    assert_eq!(
        item_errs(2)
            .iter()
            .filter(|x| **x == Some(E_DC_REP_DUP as u64))
            .count(),
        1
    );
    assert_eq!(
        (e(3)["deals"].as_u64(), e(3)["counterparties"].as_u64()),
        (Some(1), Some(1))
    );
    assert!(item_errs(3).contains(&Some(E_DC_REP_PARTY as u64)));
    let p = &v["profile"];
    assert!(profile_verify(
        &CHAIN_ID,
        &hex::decode(p["record"].as_str().unwrap()).unwrap()
    )
    .is_ok());
}

/// Card-level rules (§10.2 p. 1): wrong presenter, a missing part, a mixed-in part, a part from another card.
#[test]
fn rep_card_binding() {
    let ps = parties();
    let (b, s, c) = (&ps[0].2, &ps[1].2, &ps[2].2);
    let keys = |id: &[u8; 32]| -> Option<SigKeys> {
        [b, s, c]
            .iter()
            .find(|p| p.id() == *id)
            .map(|p| p.public().sig.clone())
    };
    let a1 = signed_anchor_for_test(&CHAIN_ID, &[1; 32], 1, [1, 1], &[1; 48], b, s);
    let a2 = signed_anchor_for_test(&CHAIN_ID, &[2; 32], 1, [1, 1], &[2; 48], c, s);
    let parts = rep_card(
        &s.id(),
        10,
        &[(b.id(), s.id(), a1.clone()), (c.id(), s.id(), a2.clone())],
    )
    .unwrap();
    let r = |ps: &[&Vec<u8>], who: [u8; 32]| {
        let refs: Vec<&[u8]> = ps.iter().map(|p| p.as_slice()).collect();
        verify_card(&CHAIN_ID, &refs, &who, &keys)
    };
    let ok = r(&[&parts[0], &parts[1]], s.id());
    assert_eq!((ok.error, ok.deals, ok.counterparties), (None, 2, 2));
    // order of arrival and an exact repeat of a part do not matter
    assert_eq!(r(&[&parts[1], &parts[0], &parts[1]], s.id()).deals, 2);
    // presenter must be the session peer
    assert_eq!(
        r(&[&parts[0], &parts[1]], b.id()).error.unwrap().code,
        E_DC_REP_CARD
    );
    // incomplete card
    let inc = r(&[&parts[0]], s.id());
    assert_eq!(
        (inc.error.unwrap().code, inc.have, inc.n),
        (E_DC_REP_CARD, 1, 2)
    );
    // a part of another card with the same shape is refused (card_id binds all items)
    let other = rep_card(
        &s.id(),
        10,
        &[
            (b.id(), s.id(), a1),
            (
                c.id(),
                s.id(),
                signed_anchor_for_test(&CHAIN_ID, &[2; 32], 2, [2, 2], &[3; 48], c, s),
            ),
        ],
    )
    .unwrap();
    assert_eq!(
        r(&[&parts[0], &other[1]], s.id()).error.unwrap().code,
        E_DC_REP_CARD
    );
    // unknown keys → per item E_DC_REP_KEYS
    let none = |_: &[u8; 32]| -> Option<SigKeys> { None };
    let refs: Vec<&[u8]> = parts.iter().map(|p| p.as_slice()).collect();
    let nk = verify_card(&CHAIN_ID, &refs, &s.id(), &none);
    assert!(
        nk.items
            .iter()
            .all(|i| i.error.map(|e| e.code) == Some(E_DC_REP_KEYS))
            && nk.deals == 0
    );
    // empty card cannot be built
    assert_eq!(rep_card(&s.id(), 0, &[]).unwrap_err().code, E_DC_REP_CARD);
}
