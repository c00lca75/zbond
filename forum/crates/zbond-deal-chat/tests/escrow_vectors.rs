//! DC-1 §12 vectors (escrow over the deal chat, `kind = 6`): `docs/spec/test-vectors/41-deal-chat/dc-escrow.json`.
//!
//! One canonical body per message type from fixed fields, the naming hashes (`esc_id`, `link_deal`, `pczt_hash`,
//! `dkg_transcript`), PCZT chunking, and bodies that must be refused with `E_DC_ESCROW`. Deterministic: the file is
//! rebuilt here and compared byte for byte; `ZKF_REGEN_VECTORS=1 cargo test -p zbond-deal-chat --test escrow_vectors`
//! rewrites it. `docs/spec/tools/check_dc_escrow.py` rebuilds the CBOR and the hashes independently.

use serde_json::{json, Value as J};
use zbond_deal_chat::cbor::{self, Value};
use zbond_deal_chat::error::*;
use zbond_deal_chat::escrow::*;

const PATH: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../docs/spec/test-vectors/41-deal-chat/dc-escrow.json"
);
const CHAIN_ID: [u8; 32] = [0xC1; 32];
const DEAL: [u8; 32] = [0xD1; 32];

fn hx(b: &[u8]) -> String {
    hex::encode(b)
}

fn invite() -> Invite {
    Invite {
        deal32: DEAL,
        terms_hash: [0x7E; 32],
        amount_zat: 100_000_000,
        fee_cap: 100_000,
        birthday: 376,
        network: "regtest".into(),
        buyer_id: [0x21; 32],
        seller_id: [0x22; 32],
        arbiter_id: [0x23; 32],
        buyer_ua: "uregtest1buyerrefundaddress".into(),
        nonce: [0x4E; 32],
        collateral_zat: 0,
        forum: None,
        arb_fee_cap: 0,
    }
}

fn body(m: &EscMsg) -> J {
    let b = m.encode().unwrap();
    assert_eq!(&EscMsg::parse(&b).unwrap(), m);
    json!({ "name": m.name(), "type": m.type_code(), "cbor": hx(&b) })
}

/// A body that is a valid canonical map but breaks a §12 rule.
fn raw(fields: Vec<(u64, Value)>) -> Vec<u8> {
    cbor::encode(&Value::umap(fields))
}

fn build() -> J {
    let inv = invite();
    let inv_b = EscMsg::Invite(inv.clone()).encode().unwrap();
    let eid = esc_id(&CHAIN_ID, &inv_b);
    let sh = [0x5E; 32];
    let pk = |s: u8| vec![0xA0 + s; 40 + s as usize];
    let tr = dkg_transcript(&eid, [&pk(1), &pk(2), &pk(3)]);
    let pczt: Vec<u8> = (0..(MAX_CHUNK + 100)).map(|i| (i % 251) as u8).collect();
    let ph = pczt_hash(&pczt);
    let ch = chunks(&sh, &pczt).unwrap();
    assert_eq!(
        reassemble(&ph, ch.iter().rev()).unwrap().as_deref(),
        Some(pczt.as_slice())
    );
    let msgs = vec![
        EscMsg::Invite(inv.clone()),
        EscMsg::Join {
            esc_id: eid,
            seat: 2,
            payout_ua: Some("uregtest1sellerpayout".into()),
            ruling_key: None,
        },
        EscMsg::Join {
            esc_id: eid,
            seat: 3,
            payout_ua: None,
            ruling_key: Some([0x33; 32]),
        },
        EscMsg::DkgRound1 {
            esc_id: eid,
            seat: 1,
            package: pk(1),
        },
        EscMsg::DkgRound2 {
            esc_id: eid,
            from: 1,
            to: 2,
            package: vec![0xB2; 48],
        },
        EscMsg::SetupAck {
            esc_id: eid,
            seat: 2,
            setup_hash: sh,
            transcript_hash: tr,
        },
        EscMsg::FundingNotice {
            setup_hash: sh,
            txid: [0xF1; 32],
        },
        EscMsg::OutcomeRequest {
            setup_hash: sh,
            outcome: Outcome::Release,
            pczt_hash: ph,
            basis: Basis::ConfirmReceipt,
            ruling_sig: None,
        },
        EscMsg::OutcomeRequest {
            setup_hash: sh,
            outcome: Outcome::Refund,
            pczt_hash: ph,
            basis: Basis::Ruling,
            ruling_sig: Some([0x99; 64]),
        },
        EscMsg::Round1 {
            setup_hash: sh,
            sighash: [0x51; 32],
            seat: 1,
            commitments: vec![vec![0xC1; 69]],
        },
        EscMsg::Round2 {
            setup_hash: sh,
            sighash: [0x51; 32],
            seat: 2,
            shares: vec![vec![0xC2; 32]],
        },
        EscMsg::Done {
            setup_hash: sh,
            outcome: Outcome::Release,
            txid: [0xD0; 32],
        },
        EscMsg::Dispute {
            setup_hash: sh,
            seat: 1,
            reason: "not delivered".into(),
        },
        EscMsg::Ruling {
            setup_hash: sh,
            outcome: Outcome::Refund,
            sig: [0x77; 64],
        },
        // D-85: an invite with a seller collateral (key 12) and a compensate ruling / request ([3, damage])
        EscMsg::Invite(Invite {
            collateral_zat: 30_000_000,
            ..inv.clone()
        }),
        EscMsg::OutcomeRequest {
            setup_hash: sh,
            outcome: Outcome::Compensate(200_000),
            pczt_hash: ph,
            basis: Basis::Ruling,
            ruling_sig: Some([0x99; 64]),
        },
        EscMsg::Ruling {
            setup_hash: sh,
            outcome: Outcome::Compensate(200_000),
            sig: [0x77; 64],
        },
    ];
    let bodies: Vec<J> = msgs.iter().map(body).collect();
    let u = Value::Uint;
    let b = Value::bytes;
    let bad: Vec<(&str, Vec<u8>)> = vec![
        ("unknown type 14", raw(vec![(0, u(14)), (1, b(&sh))])),
        (
            "FundingNotice with an extra key 3",
            raw(vec![(0, u(6)), (1, b(&sh)), (2, b(&[0xF1; 32])), (3, u(0))]),
        ),
        (
            "Join seat 1",
            raw(vec![
                (0, u(2)),
                (1, b(&eid)),
                (2, u(1)),
                (3, Value::Text("uregtest1x".into())),
            ]),
        ),
        (
            "Join seat 3 with a text key",
            raw(vec![
                (0, u(2)),
                (1, b(&eid)),
                (2, u(3)),
                (3, Value::Text("uregtest1x".into())),
            ]),
        ),
        (
            "DkgRound2 from == to",
            raw(vec![
                (0, u(4)),
                (1, b(&eid)),
                (2, u(2)),
                (3, u(2)),
                (4, b(&[1])),
            ]),
        ),
        (
            "OutcomeRequest basis Ruling without signature",
            raw(vec![
                (0, u(8)),
                (1, b(&sh)),
                (2, u(2)),
                (3, b(&ph)),
                (4, u(3)),
            ]),
        ),
        (
            "OutcomeRequest outcome 3",
            raw(vec![
                (0, u(8)),
                (1, b(&sh)),
                (2, u(3)),
                (3, b(&ph)),
                (4, u(1)),
            ]),
        ),
        (
            "PcztChunk j == n",
            raw(vec![
                (0, u(7)),
                (1, b(&sh)),
                (2, b(&ph)),
                (3, u(1)),
                (4, u(1)),
                (5, b(&[1])),
            ]),
        ),
        (
            "Round1 with no commitments",
            raw(vec![
                (0, u(9)),
                (1, b(&sh)),
                (2, b(&[0x51; 32])),
                (3, u(1)),
                (4, Value::Array(vec![])),
            ]),
        ),
        (
            "Dispute by the arbiter",
            raw(vec![
                (0, u(12)),
                (1, b(&sh)),
                (2, u(3)),
                (3, Value::Text("x".into())),
            ]),
        ),
        (
            "OutcomeRequest compensate without a ruling",
            raw(vec![
                (0, u(8)),
                (1, b(&sh)),
                (2, Value::Array(vec![u(3), u(5)])),
                (3, b(&ph)),
                (4, u(1)),
            ]),
        ),
        (
            "Ruling compensate with damage 0",
            raw(vec![
                (0, u(13)),
                (1, b(&sh)),
                (2, Value::Array(vec![u(3), u(0)])),
                (3, b(&[0x77; 64])),
            ]),
        ),
        ("Invite collateral key 12 = 0", {
            let mut v = cbor::decode(&inv_b).unwrap();
            if let Value::Map(m) = &mut v {
                m.push((u(12), u(0)));
            }
            cbor::encode(&v)
        }),
        ("Invite network main", {
            let mut v = cbor::decode(&inv_b).unwrap();
            if let Value::Map(m) = &mut v {
                m[6].1 = Value::Text("main".into());
            }
            cbor::encode(&v)
        }),
        ("Invite fee_cap > amount", {
            let i = Invite {
                fee_cap: 200_000_000,
                ..inv.clone()
            };
            let mut v = cbor::decode(&inv_b).unwrap();
            if let Value::Map(m) = &mut v {
                m[4].1 = u(i.fee_cap);
            }
            cbor::encode(&v)
        }),
    ];
    let negatives: Vec<J> = bad
        .iter()
        .map(|(why, x)| {
            let e = EscMsg::parse(x).unwrap_err();
            assert_eq!(e.code, E_DC_ESCROW, "{why}");
            json!({ "why": why, "cbor": hx(x), "error": e.code })
        })
        .collect();
    json!({
        "spec": "DC-1 §12 (escrow over the deal chat), kind = 6",
        "chain_id": hx(&CHAIN_ID), "deal32": hx(&DEAL),
        "invite": { "deal32": hx(&inv.deal32), "terms_hash": hx(&inv.terms_hash), "amount_zat": inv.amount_zat, "fee_cap": inv.fee_cap,
                    "birthday": inv.birthday, "network": inv.network, "buyer_id": hx(&inv.buyer_id), "seller_id": hx(&inv.seller_id),
                    "arbiter_id": hx(&inv.arbiter_id), "buyer_ua": inv.buyer_ua, "nonce": hx(&inv.nonce) },
        "esc_id": { "domain": "ZKF_DcEscInv_v1", "value": hx(&eid) },
        "link_deal": { "domain": "ZKF_DcEscLink_v1", "seat1": hx(&link_deal(&CHAIN_ID, &DEAL, 1)), "seat2": hx(&link_deal(&CHAIN_ID, &DEAL, 2)) },
        "dkg_transcript": { "domain": "ZKF_DcEscDkg_v1", "packages": [hx(&pk(1)), hx(&pk(2)), hx(&pk(3))], "value": hx(&tr) },
        "pczt": { "domain": "ZKF_DcEscPczt_v1", "len": pczt.len(), "rule": "byte i = i mod 251", "pczt_hash": hx(&ph),
                  "chunks": ch.iter().map(|m| hx(&m.encode().unwrap())).collect::<Vec<_>>() },
        "setup_hash": hx(&sh),
        "bodies": bodies,
        "negatives": negatives,
    })
}

#[test]
fn escrow_vectors() {
    let v = serde_json::to_string_pretty(&build()).unwrap() + "\n";
    if std::env::var("ZKF_REGEN_VECTORS").is_ok() {
        std::fs::write(PATH, &v).unwrap();
    }
    let have =
        std::fs::read_to_string(PATH).expect("vectors missing: run with ZKF_REGEN_VECTORS=1");
    assert_eq!(have, v, "dc-escrow.json differs from the implementation");
}
