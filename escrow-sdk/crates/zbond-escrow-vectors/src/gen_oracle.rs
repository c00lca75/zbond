//! `oracle.json`: объявление, `c_i`/`T_i` всех 57 исходов, аттестации, двойная аттестация, составной оракул.

use serde_json::{Value, json};
use zbond_escrow_adaptor::curve::mul_g;
use zbond_escrow_adaptor::oracle::{
    Announcement, Attestation, CompositeAnnouncement, DealOracleSecret, DealRef, EquivocationProof,
    ORACLE_DOMAIN,
};
use zbond_escrow_grid::{Outcome, OutcomeIdx, grid_len};

use crate::{header, hex, pt, rng_for, sc, wide_scalar};

/// Метка исхода сетки (порядок индексов DS §14.9, как в `zbond-escrow-grid`).
pub fn outcome_label(o: Outcome) -> Value {
    match o {
        Outcome::Release => json!({"kind": "release"}),
        Outcome::Default => json!({"kind": "default"}),
        Outcome::Ruling { xi, di, level } | Outcome::Settle { xi, di, level } => {
            json!({"kind": "ruling", "xi": xi, "di": di, "level": level})
        }
    }
}

fn secret(rng: &mut crate::RecordingRng<rand_chacha::ChaCha20Rng>) -> (DealOracleSecret, Value) {
    rng.take();
    let s = DealOracleSecret::random(rng);
    let bytes = rng.take();
    assert_eq!(bytes.len(), 128);
    let x = wide_scalar(&bytes[..64]);
    let k = wide_scalar(&bytes[64..]);
    let v = json!({
        "randomness": hex(&bytes),
        "x": sc(&x),
        "k": sc(&k),
    });
    (s, v)
}

fn att_json(a: &Attestation) -> Value {
    json!({"outcome": a.outcome, "s": sc(&a.s)})
}

/// Сгенерировать `oracle.json`.
pub fn generate() -> Value {
    let mut rng = rng_for("oracle");
    let mut h = header(
        "oracle.json",
        "oracle",
        "Per-deal outcome oracle (zbond-escrow-adaptor::oracle). x, k ← LEOS2IP_512(64 rng bytes) mod q each \
         (randomness = x_wide ‖ k_wide); P = [x]G, R_o = [k]G; \
         c_i = H*_{\"ZKF_EP1_OracleCh\"}(I2LEOSP_8(15) ‖ \"ZBOND EP-1 oracle\" ‖ deal_id ‖ I2LEOSP_32(version) ‖ I2LEOSP_32(grid_v) ‖ I2LEOSP_32(i) ‖ enc(R_o) ‖ enc(P)); \
         T_i = R_o + [c_i]P; s_i = k + c_i·x, check [s_i]G = T_i. Equivocation: x = (s_a − s_b)/(c_a − c_b), k = s_a − c_a·x. \
         Composite (committee c AND validators v): μ_i = H*_{\"ZKF_EP1_OracleMu\"}(deal_id ‖ I2LEOSP_32(version) ‖ I2LEOSP_32(grid_v) ‖ I2LEOSP_32(i) ‖ \
         enc(R_c) ‖ enc(R_v) ‖ enc(P_c) ‖ enc(P_v)); T_i = T_c(i) + [μ_i]T_v(i); t_i = s_c(i) + μ_i·s_v(i). \
         Outcome index order: DS §14.9 (rulings 55·L + 5·xi + di, then release, default), max_level = 0.",
    );
    let max_level = 0u8;
    let n = grid_len(max_level).expect("grid");
    let deal = DealRef {
        deal_id: rng.bytes32(),
        version: 3,
        grid_v: 2,
    };
    let (sec, sec_json) = secret(&mut rng);
    let ann = sec.announcement(deal, n);
    let outcomes: Vec<Value> = (0..n)
        .map(|i| {
            let o = Outcome::from_idx(OutcomeIdx(i), max_level).expect("idx");
            json!({
                "i": i,
                "outcome": outcome_label(o),
                "c": sc(&ann.outcome_challenge(i).expect("c")),
                "T": pt(&ann.outcome_point(i).expect("T")),
            })
        })
        .collect();
    let att_idx = [55u32, 12, 56];
    let atts: Vec<Attestation> = att_idx
        .iter()
        .map(|i| {
            let a = sec.sign_outcome(&ann, *i).expect("attest");
            ann.verify_attestation(&a).expect("valid");
            a
        })
        .collect();
    let proof = EquivocationProof {
        announcement: ann,
        a: atts[0],
        b: atts[1],
    };
    let (x, k) = proof.verify_and_extract().expect("equivocation");
    assert_eq!(mul_g(&x), ann.p);
    let same = EquivocationProof {
        announcement: ann,
        a: atts[0],
        b: atts[0],
    };
    let mut forged = atts[2];
    forged.s += zbond_escrow_adaptor::curve::Scalar::from(1u64);
    let bad_att = ann.verify_attestation(&forged);

    h.insert(
        "deal".into(),
        json!({
            "deal_id": hex(&deal.deal_id),
            "version": deal.version,
            "grid_v": deal.grid_v,
            "max_level": max_level,
            "n_outcomes": n,
            "domain": String::from_utf8_lossy(ORACLE_DOMAIN),
        }),
    );
    h.insert(
        "announcement".into(),
        json!({
            "secret": sec_json,
            "P": pt(&ann.p),
            "R_o": pt(&ann.r),
            "outcomes": outcomes,
        }),
    );
    h.insert(
        "attestations".into(),
        json!(atts.iter().map(att_json).collect::<Vec<_>>()),
    );
    h.insert(
        "equivocation".into(),
        json!({
            "a": att_json(&atts[0]),
            "b": att_json(&atts[1]),
            "x": sc(&x),
            "k": sc(&k),
            "negative": [
                {"kind": "same_outcome_twice", "a": att_json(&atts[0]), "b": att_json(&atts[0]),
                 "expected": format!("{:?}", same.verify_and_extract().expect_err("not equivocation"))},
                {"kind": "forged_attestation", "attestation": att_json(&forged),
                 "expected": format!("{:?}", bad_att.expect_err("forged"))},
            ],
        }),
    );

    // Составной оракул: комитет = объявление выше, валидаторы — второй секрет.
    let (sec_v, sec_v_json) = secret(&mut rng);
    let ann_v: Announcement = sec_v.announcement(deal, n);
    let comp = CompositeAnnouncement::new(ann, ann_v).expect("composite");
    let comp_outcomes: Vec<Value> = (0..n)
        .map(|i| {
            json!({
                "i": i,
                "mu": sc(&comp.mu(i).expect("mu")),
                "c_v": sc(&ann_v.outcome_challenge(i).expect("c_v")),
                "T_v": pt(&ann_v.outcome_point(i).expect("T_v")),
                "T": pt(&comp.outcome_point(i).expect("T")),
            })
        })
        .collect();
    let comp_atts: Vec<Value> = [55u32, 7]
        .iter()
        .map(|i| {
            let ac = sec.sign_outcome(&ann, *i).expect("ac");
            let av = sec_v.sign_outcome(&ann_v, *i).expect("av");
            let t = comp.combine(&ac, &av).expect("combine");
            assert_eq!(mul_g(&t), comp.outcome_point(*i).expect("T"));
            let plain = mul_g(&(ac.s + av.s)) == comp.outcome_point(*i).expect("T");
            json!({
                "outcome": i,
                "s_c": sc(&ac.s),
                "s_v": sc(&av.s),
                "t": sc(&t),
                "plain_sum_matches_T": plain,
                "committee_alone_matches_T": mul_g(&ac.s) == comp.outcome_point(*i).expect("T"),
            })
        })
        .collect();
    h.insert(
        "composite".into(),
        json!({
            "committee": {"P": pt(&ann.p), "R": pt(&ann.r), "note": "same as `announcement`"},
            "validators": {"secret": sec_v_json, "P": pt(&ann_v.p), "R": pt(&ann_v.r)},
            "outcomes": comp_outcomes,
            "attestations": comp_atts,
        }),
    );
    Value::Object(h)
}
