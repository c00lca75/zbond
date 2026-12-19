//! Тест-векторы на диске: (1) совпадают побайтно с генерацией, (2) заново проверяются функциями крейтов.
//! Если тест (1) упал после намеренного изменения крейтов — перегенерировать (`spec/test-vectors/README.md`)
//! и прогнать `spec/tools/check_vectors.py`.

use pasta_curves::arithmetic::CurveExt;
use pasta_curves::pallas;
use serde_json::Value;
use zbond_escrow_adaptor::adaptor::{
    PreSignature, Signature, adapt, adapt_checked, extract, pre_sign, pre_verify, randomize_public,
    verify, verify_with_reddsa,
};
use zbond_escrow_adaptor::curve::{
    SPEND_AUTH_G_BYTES, Scalar, SecretScalar, decode_point, encode_point, encode_scalar, hstar,
    mul_g,
};
use zbond_escrow_adaptor::frost2::{AdaptorSigningPackage, aggregate, commit, sign_cet};
use zbond_escrow_adaptor::oracle::{
    Attestation, CompositeAnnouncement, DealOracleSecret, DealRef, EquivocationProof,
};
use zbond_escrow_grid::{
    DealParams, Error as GridError, Side, Zat, deal_weight_milli, grid, log2_q16,
};
use zbond_escrow_vectors::gen_frost::key_shares_from_parts;
use zbond_escrow_vectors::{
    ReplayRng, default_dir, generate_all, hex, point_from_hex, pt, render, sc, scalar_from_hex,
    unhex, unhex32, unhex64,
};

fn load(name: &str) -> Value {
    let path = default_dir().join(name);
    let s = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    serde_json::from_str(&s).expect("json")
}

fn s<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or_else(|| panic!("field {k}"))
}

fn arr<'a>(v: &'a Value, k: &str) -> &'a Vec<Value> {
    v[k].as_array().unwrap_or_else(|| panic!("array {k}"))
}

fn res<T>(r: zbond_escrow_adaptor::Result<T>) -> String {
    match r {
        Ok(_) => "ok".into(),
        Err(e) => format!("{e:?}"),
    }
}

#[test]
fn files_match_generator() {
    for (name, value) in generate_all() {
        let path = default_dir().join(name);
        let on_disk = std::fs::read_to_string(&path).unwrap_or_default();
        assert!(
            on_disk == render(&value),
            "{} is stale: regenerate with `cargo run -p zbond-escrow-vectors --bin gen-vectors`",
            path.display()
        );
    }
}

#[test]
fn curve_vectors() {
    let v = load("curve.json");
    let g = &v["generator"];
    assert_eq!(unhex32(s(g, "encoding")), SPEND_AUTH_G_BYTES);
    let hg =
        pallas::Point::hash_to_curve(s(g, "group_hash_domain"))(&unhex(s(g, "group_hash_msg_hex")));
    assert_eq!(pt(&hg), s(g, "encoding"));
    for h in arr(&v["hstar"], "vectors") {
        assert_eq!(sc(&hstar(&[&unhex(s(h, "input"))])), s(h, "hstar"));
    }
    for r in arr(&v, "randomize") {
        let ask = SecretScalar::from_bytes(&unhex32(s(r, "ask"))).expect("ask");
        let alpha = scalar_from_hex(s(r, "alpha"));
        assert_eq!(pt(&ask.public()), s(r, "ak"));
        assert_eq!(pt(&randomize_public(&ask.public(), &alpha)), s(r, "rk"));
        let sk = reddsa::SigningKey::<reddsa::orchard::SpendAuth>::try_from(unhex32(s(r, "ask")))
            .expect("sk");
        let vk: [u8; 32] = reddsa::VerificationKey::from(&sk).randomize(&alpha).into();
        assert_eq!(hex(&vk), s(r, "rk"));
    }
    for c in arr(&v, "point_encoding") {
        let d = decode_point(&unhex32(s(c, "encoding")));
        assert_eq!(
            d.is_ok(),
            c["valid"].as_bool().expect("valid"),
            "{}",
            s(c, "name")
        );
        let id = matches!(&d, Ok(p) if bool::from(group::Group::is_identity(p)));
        assert_eq!(id, c["identity"].as_bool().expect("identity"));
    }
}

#[test]
fn adaptor_single_vectors() {
    let v = load("adaptor-single.json");
    let vecs = arr(&v, "vectors");
    assert_eq!(vecs.len(), 10);
    for x in vecs {
        let ask = SecretScalar::from_bytes(&unhex32(s(x, "ask"))).expect("ask");
        let alpha = scalar_from_hex(s(x, "alpha"));
        let t = scalar_from_hex(s(x, "t"));
        let tp = point_from_hex(s(x, "T"));
        let rk = point_from_hex(s(x, "rk"));
        let msg = unhex(s(x, "msg"));
        assert_eq!(mul_g(&t), tp);
        assert_eq!(randomize_public(&ask.public(), &alpha), rk);
        let mut rng = ReplayRng::new(unhex(s(x, "randomness")));
        let pre = pre_sign(&ask, &alpha, &msg, &tp, &mut rng).expect("pre_sign");
        assert!(rng.exhausted());
        assert_eq!(hex(&pre.to_bytes()), s(x, "presig"));
        assert_eq!(PreSignature::from_bytes(&unhex64(s(x, "presig"))), Ok(pre));
        pre_verify(&rk, &msg, &tp, &pre).expect("pre_verify");
        let sig = adapt_checked(&rk, &msg, &tp, &pre, &t).expect("adapt");
        assert_eq!(hex(&sig.0), s(x, "sig"));
        verify_with_reddsa(&rk, &msg, &sig).expect("reddsa");
        assert!(verify_with_reddsa(&rk, &msg, &Signature(pre.to_bytes())).is_err());
        assert_eq!(sc(&extract(&pre, &sig).expect("extract")), s(x, "extract"));
    }
    for n in arr(&v, "negative") {
        let b = &vecs[n["base"].as_u64().expect("base") as usize];
        let rk = point_from_hex(s(b, "rk"));
        let tp = point_from_hex(s(b, "T"));
        let msg = unhex(s(b, "msg"));
        let pre = PreSignature::from_bytes(&unhex64(s(b, "presig"))).expect("presig");
        let sig = Signature(unhex64(s(b, "sig")));
        let e = &n["expected"];
        let check = |k: &str, got: String| assert_eq!(got, s(e, k), "{} / {k}", s(n, "kind"));
        match s(n, "kind") {
            "wrong_t" => {
                let t2 = scalar_from_hex(s(n, "t"));
                let bad = adapt(&pre, &t2);
                assert_eq!(hex(&bad.0), s(n, "adapted_sig"));
                check(
                    "adapt_checked",
                    res(adapt_checked(&rk, &msg, &tp, &pre, &t2)),
                );
                check("verify", res(verify(&rk, &msg, &bad)));
                check("reddsa_verify", res(verify_with_reddsa(&rk, &msg, &bad)));
            }
            "msg_swap" => {
                let m2 = unhex(s(n, "msg"));
                check("pre_verify", res(pre_verify(&rk, &m2, &tp, &pre)));
                check("verify", res(verify(&rk, &m2, &sig)));
                check("reddsa_verify", res(verify_with_reddsa(&rk, &m2, &sig)));
            }
            "rk_swap" => {
                let rk2 = point_from_hex(s(n, "rk"));
                check("pre_verify", res(pre_verify(&rk2, &msg, &tp, &pre)));
                check("verify", res(verify(&rk2, &msg, &sig)));
                check("reddsa_verify", res(verify_with_reddsa(&rk2, &msg, &sig)));
            }
            "T_swap" => {
                let t2 = point_from_hex(s(n, "T"));
                check("pre_verify", res(pre_verify(&rk, &msg, &t2, &pre)));
            }
            "noncanonical_R" => {
                let pb = unhex64(s(n, "presig"));
                let sb = Signature(unhex64(s(n, "sig")));
                let mut r = [0u8; 32];
                r.copy_from_slice(&pb[..32]);
                let st = PreSignature {
                    r_enc: r,
                    s_hat: pre.s_hat,
                };
                check("presig_from_bytes", res(PreSignature::from_bytes(&pb)));
                check("pre_verify", res(pre_verify(&rk, &msg, &tp, &st)));
                check("verify", res(verify(&rk, &msg, &sb)));
                check("reddsa_verify", res(verify_with_reddsa(&rk, &msg, &sb)));
            }
            k => panic!("unknown negative kind {k}"),
        }
    }
}

#[test]
fn frost2_vectors() {
    let v = load("frost2-adaptor.json");
    let key = &v["key"];
    let (a, b) = key_shares_from_parts(
        &scalar_from_hex(s(key, "s1")),
        &scalar_from_hex(s(key, "s2")),
    );
    assert_eq!(pt(&a.ak()), s(key, "ak"));
    let sessions = arr(&v, "sessions");
    assert_eq!(sessions.len(), 5);
    for x in sessions {
        let msg = unhex32(s(x, "msg"));
        let t = scalar_from_hex(s(x, "t"));
        let tp = point_from_hex(s(x, "T"));
        let (p1, p2) = (&x["party1"], &x["party2"]);
        let mut r1 = ReplayRng::new(unhex(s(p1, "randomness")));
        let mut r2 = ReplayRng::new(unhex(s(p2, "randomness")));
        let (na, ma) = commit(&a, &mut r1);
        let (nb, mb) = commit(&b, &mut r2);
        assert!(r1.exhausted() && r2.exhausted());
        assert_eq!(pt(&ma.commitments.hiding), s(p1, "D"));
        assert_eq!(pt(&mb.commitments.binding), s(p2, "E"));
        let pkg = AdaptorSigningPackage::new(&a, &[ma, mb], msg, tp).expect("pkg");
        let pkg_b = AdaptorSigningPackage::new(&b, &[mb, ma], msg, tp).expect("pkg b");
        assert_eq!(sc(&pkg.alpha()), s(x, "alpha"));
        assert_eq!(pt(&pkg.rk()), s(x, "rk"));
        assert_eq!(pt(&pkg.group_commitment()), s(x, "R"));
        let exp = zbond_escrow_vectors::gen_frost::policy_payout(0);
        let za = sign_cet(&a, na, &pkg, tp, exp, exp).expect("za");
        let zb = sign_cet(&b, nb, &pkg_b, tp, exp, exp).expect("zb");
        assert_eq!(sc(&za.z), s(p1, "z"));
        assert_eq!(sc(&zb.z), s(p2, "z"));
        let pre = aggregate(&a, &pkg, &[za, zb]).expect("aggregate");
        assert_eq!(hex(&pre.to_bytes()), s(x, "presig"));
        assert_eq!(hex(&pre.r_enc), s(x, "R_prime"));
        let sig = adapt_checked(&pkg.rk(), &msg, &tp, &pre, &t).expect("adapt");
        assert_eq!(hex(&sig.0), s(x, "sig"));
        verify_with_reddsa(&pkg.rk(), &msg, &sig).expect("reddsa");
        assert_eq!(sc(&extract(&pre, &sig).expect("extract")), s(x, "extract"));
    }
}

fn att(a: &Value, deal: DealRef) -> Attestation {
    Attestation {
        deal,
        outcome: u32::try_from(a["outcome"].as_u64().expect("outcome")).expect("u32"),
        s: scalar_from_hex(s(a, "s")),
    }
}

#[test]
fn oracle_vectors() {
    let v = load("oracle.json");
    let d = &v["deal"];
    let deal = DealRef {
        deal_id: unhex32(s(d, "deal_id")),
        version: u32::try_from(d["version"].as_u64().expect("v")).expect("u32"),
        grid_v: u32::try_from(d["grid_v"].as_u64().expect("grid_v")).expect("u32"),
    };
    let n = u32::try_from(d["n_outcomes"].as_u64().expect("n")).expect("u32");
    assert_eq!(n, 57);
    let a = &v["announcement"];
    let mut rng = ReplayRng::new(unhex(s(&a["secret"], "randomness")));
    let sec = DealOracleSecret::random(&mut rng);
    assert!(rng.exhausted());
    let ann = sec.announcement(deal, n);
    assert_eq!(pt(&ann.p), s(a, "P"));
    assert_eq!(pt(&ann.r), s(a, "R_o"));
    let outs = arr(a, "outcomes");
    assert_eq!(outs.len(), 57);
    for (i, o) in outs.iter().enumerate() {
        let i = u32::try_from(i).expect("u32");
        assert_eq!(sc(&ann.outcome_challenge(i).expect("c")), s(o, "c"));
        assert_eq!(pt(&ann.outcome_point(i).expect("T")), s(o, "T"));
    }
    let atts: Vec<Attestation> = arr(&v, "attestations")
        .iter()
        .map(|x| att(x, deal))
        .collect();
    assert_eq!(atts.len(), 3);
    for x in &atts {
        ann.verify_attestation(x).expect("attestation");
        assert_eq!(sec.sign_outcome(&ann, x.outcome).expect("sign").s, x.s);
    }
    let e = &v["equivocation"];
    let proof = EquivocationProof {
        announcement: ann,
        a: att(&e["a"], deal),
        b: att(&e["b"], deal),
    };
    let (x, k) = proof.verify_and_extract().expect("extract");
    assert_eq!(sc(&x), s(e, "x"));
    assert_eq!(sc(&k), s(e, "k"));
    assert_eq!(s(&a["secret"], "x"), s(e, "x"));
    for neg in arr(e, "negative") {
        let got = match s(neg, "kind") {
            "same_outcome_twice" => format!(
                "{:?}",
                EquivocationProof {
                    announcement: ann,
                    a: att(&neg["a"], deal),
                    b: att(&neg["b"], deal)
                }
                .verify_and_extract()
                .expect_err("neg")
            ),
            "forged_attestation" => format!(
                "{:?}",
                ann.verify_attestation(&att(&neg["attestation"], deal))
                    .expect_err("neg")
            ),
            k => panic!("unknown {k}"),
        };
        assert_eq!(got, s(neg, "expected"));
    }
    let c = &v["composite"];
    let mut rng = ReplayRng::new(unhex(s(&c["validators"]["secret"], "randomness")));
    let sec_v = DealOracleSecret::random(&mut rng);
    let ann_v = sec_v.announcement(deal, n);
    assert_eq!(pt(&ann_v.p), s(&c["validators"], "P"));
    let comp = CompositeAnnouncement::new(ann, ann_v).expect("composite");
    for (i, o) in arr(c, "outcomes").iter().enumerate() {
        let i = u32::try_from(i).expect("u32");
        assert_eq!(sc(&comp.mu(i).expect("mu")), s(o, "mu"));
        assert_eq!(pt(&ann_v.outcome_point(i).expect("Tv")), s(o, "T_v"));
        assert_eq!(pt(&comp.outcome_point(i).expect("T")), s(o, "T"));
    }
    for x in arr(c, "attestations") {
        let i = u32::try_from(x["outcome"].as_u64().expect("i")).expect("u32");
        let ac = Attestation {
            deal,
            outcome: i,
            s: scalar_from_hex(s(x, "s_c")),
        };
        let av = Attestation {
            deal,
            outcome: i,
            s: scalar_from_hex(s(x, "s_v")),
        };
        assert_eq!(sc(&comp.combine(&ac, &av).expect("combine")), s(x, "t"));
        let tp = comp.outcome_point(i).expect("T");
        assert_eq!(
            mul_g(&(ac.s + av.s)) == tp,
            x["plain_sum_matches_T"].as_bool().expect("b")
        );
    }
}

fn params(p: &Value) -> DealParams {
    let u = |k: &str| p[k].as_u64().unwrap_or_else(|| panic!("{k}"));
    let dp = DealParams {
        v: Zat(u("v")),
        c: Zat(u("c")),
        category: u8::try_from(u("category")).expect("u8"),
        phi0_bp: u("phi0_bp"),
        f_min: Zat(u("f_min")),
        max_level: u8::try_from(u("max_level")).expect("u8"),
        gamma_bp: u("gamma_bp"),
        payout_fee: Zat(u("payout_fee")),
        default_to: if s(p, "default_to") == "buyer" {
            Side::Buyer
        } else {
            Side::Seller
        },
        dust_threshold: Zat(u("dust_threshold")),
    };
    dp.validate().expect("params");
    dp
}

#[test]
fn grid_vectors() {
    let v = load("grid.json");
    let sets = arr(&v, "sets");
    assert_eq!(sets.len(), 6);
    for set in sets {
        let p = params(&set["params"]);
        let d = &set["derived"];
        let l = p.locks().expect("locks");
        assert_eq!(d["locks"]["total"].as_u64(), Some(l.total.0));
        assert_eq!(d["r_app"].as_u64(), Some(p.r_app().expect("r_app").0));
        assert_eq!(d["f0_prime"].as_u64(), Some(p.f0_prime().expect("f0p").0));
        let rows = grid(&p).expect("grid");
        let want = arr(set, "payouts");
        assert_eq!(rows.len(), want.len());
        for ((idx, r), w) in rows.iter().zip(want) {
            let g = |k: &str| w[k].as_u64().expect("u64");
            assert_eq!(u64::from(idx.0), g("idx"));
            assert_eq!(
                (r.buyer.0, r.seller.0, r.treasury.0, r.court_pool.0, r.fee.0),
                (
                    g("buyer"),
                    g("seller"),
                    g("treasury"),
                    g("court_pool"),
                    g("fee")
                ),
                "{} idx {}",
                s(set, "name"),
                idx.0
            );
            assert_eq!(r.total().expect("total"), l.total);
        }
    }
    for c in arr(&v["dust"], "cases") {
        let p = params(&c["params"]);
        let r = &c["result"];
        match grid(&p) {
            Ok(rows) => {
                assert_eq!(r["ok"].as_bool(), Some(true), "{}", s(c, "name"));
                assert_eq!(r["n_outcomes"].as_u64(), Some(rows.len() as u64));
            }
            Err(GridError::Dust {
                idx,
                amount,
                threshold,
            }) => {
                assert_eq!(r["ok"].as_bool(), Some(false), "{}", s(c, "name"));
                assert_eq!(r["idx"].as_u64(), Some(u64::from(idx)));
                assert_eq!(r["amount"].as_u64(), Some(amount));
                assert_eq!(r["threshold"].as_u64(), Some(threshold));
            }
            Err(e) => panic!("{e:?}"),
        }
    }
}

fn num(v: &Value, k: &str) -> u64 {
    s(v, k).parse().expect("decimal u64")
}

#[test]
fn log2_vectors() {
    let v = load("log2_q16.json");
    let mut n = 0;
    for k in ["ds_log2", "boundary_log2"] {
        for x in arr(&v, k) {
            n += 1;
            match log2_q16(num(x, "x")) {
                Ok(y) => assert_eq!(y, num(x, "y")),
                Err(e) => assert_eq!(format!("{e:?}"), s(x, "error")),
            }
        }
    }
    assert_eq!(n, 62);
    for k in ["ds_weight", "boundary_weight"] {
        for x in arr(&v, k) {
            match deal_weight_milli(Zat(num(x, "v")), num(x, "k")) {
                Ok(w) => assert_eq!(w, num(x, "w")),
                Err(e) => assert_eq!(format!("{e:?}"), s(x, "error")),
            }
        }
    }
}

#[test]
fn replay_rng_and_scalar_encoding_roundtrip() {
    // Скаляр из 64 байт ГСЧ: LEOS2IP_512 mod q (то же, что SecretScalar::random).
    let wide = [0xffu8; 64];
    let mut rng = ReplayRng::new(wide.to_vec());
    let s1 = SecretScalar::random(&mut rng).expose();
    assert_eq!(s1, zbond_escrow_vectors::wide_scalar(&wide));
    assert_eq!(scalar_from_hex(&hex(&encode_scalar(&s1))), s1);
    assert_eq!(
        hex(&encode_point(&mul_g(&Scalar::from(1u64)))),
        hex(&SPEND_AUTH_G_BYTES)
    );
}
