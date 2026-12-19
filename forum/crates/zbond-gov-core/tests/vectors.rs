//! Runs the shared test vectors from `docs/spec/test-vectors/50-governance/` if present.
//! Missing fields are skipped, missing directory → test passes with a note.

use std::path::PathBuf;

use serde_json::Value as J;
use zbond_gov_core::ballot::{self, Choice};
use zbond_gov_core::group::{decode_point, decode_scalar, encode_point, gen, Scalar};
use zbond_gov_core::hash::{h, hq};
use zbond_gov_core::stf::{finish_block, Envelope};
use zbond_gov_core::*;

fn dir() -> Option<PathBuf> {
    let base = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    for rel in [
        "../../docs/spec/test-vectors/50-governance",
        "../../../docs/spec/test-vectors/50-governance",
    ] {
        let p = base.join(rel);
        if p.is_dir() {
            return Some(p);
        }
    }
    None
}

fn load(name: &str) -> Option<J> {
    let p = dir()?.join(name);
    let s = std::fs::read_to_string(p).ok()?;
    Some(serde_json::from_str(&s).expect("valid json"))
}

fn hx(v: &J) -> Vec<u8> {
    hex::decode(v.as_str().expect("hex string")).expect("hex")
}
fn h32(v: &J) -> [u8; 32] {
    hx(v).try_into().expect("32 bytes")
}
fn sc(v: &J) -> Scalar {
    decode_scalar(&h32(v)).expect("scalar")
}

#[test]
fn hash_vectors() {
    let Some(v) = load("hash.json") else {
        return eprintln!("hash.json absent, skipped");
    };
    let mut n = 0;
    for e in v.get("H").and_then(|x| x.as_array()).into_iter().flatten() {
        assert_eq!(
            hex::encode(h(e["dom"].as_str().unwrap(), &hx(&e["in"]))),
            e["out"].as_str().unwrap(),
            "{e}"
        );
        n += 1;
    }
    for e in v.get("Hq").and_then(|x| x.as_array()).into_iter().flatten() {
        let s = hq(e["dom"].as_str().unwrap(), &hx(&e["in"]));
        assert_eq!(
            hex::encode(zbond_gov_core::group::encode_scalar(&s)),
            e["out"].as_str().unwrap(),
            "{e}"
        );
        n += 1;
    }
    eprintln!("hash vectors: {n}");
}

#[test]
fn memo_vectors() {
    let Some(v) = load("memo.json") else { return };
    for e in v.as_array().unwrap() {
        let f = &e["fields"];
        let out = match e["kind"].as_str().unwrap() {
            "FeePay" => memo_fee(f),
            "Payout" => zbond_gov_core::memo::payout(
                &h32(&f["chain_id"]),
                &h32(&f["proposal"]),
                f["amount"].as_u64().unwrap(),
                &h32(&f["recipient_hash"]),
            ),
            "Change" => zbond_gov_core::memo::change(&h32(&f["chain_id"]), &h32(&f["proposal"])),
            "Anchor" => zbond_gov_core::memo::anchor(
                &h32(&f["chain_id"]),
                f["height"].as_u64().unwrap(),
                &h32(&f["block_hash"]),
                &h32(&f["state_root"]),
            ),
            "RcptAddr" => zbond_gov_core::memo::rcpt_addr(&hx(&f["addr"])),
            k => panic!("unknown memo kind {k}"),
        };
        assert_eq!(hex::encode(out), e["out"].as_str().unwrap(), "{e}");
    }
}

fn memo_fee(f: &J) -> [u8; 32] {
    zbond_gov_core::memo::fee_pay(
        &h32(&f["chain_id"]),
        &h32(&f["payer_id"]),
        f["msg_type"].as_u64().unwrap() as u16,
        &h32(&f["context"]),
        &h32(&f["nonce"]),
    )
}

#[test]
fn pallas_vectors() {
    let Some(v) = load("pallas.json") else { return };
    for e in v
        .get("mul")
        .and_then(|x| x.as_array())
        .into_iter()
        .flatten()
    {
        let k = sc(&e["k"]);
        let p = gen() * k;
        assert_eq!(
            hex::encode(encode_point(&p)),
            e["P"].as_str().unwrap(),
            "{e}"
        );
        assert_eq!(decode_point(&h32(&e["P"])).unwrap(), p);
    }
    for e in v
        .get("decode_reject")
        .and_then(|x| x.as_array())
        .into_iter()
        .flatten()
    {
        assert_eq!(decode_point(&h32(&e["bytes"])), Err(E_BALLOT_FORM), "{e}");
    }
    for e in v
        .get("scalar_reject")
        .and_then(|x| x.as_array())
        .into_iter()
        .flatten()
    {
        assert_eq!(decode_scalar(&h32(e)), Err(E_BALLOT_FORM), "{e}");
    }
}

#[test]
fn ballot_vectors() {
    let Some(v) = load("ballot.json") else { return };
    for (i, e) in v.as_array().unwrap().iter().enumerate() {
        let pk = decode_point(&h32(&e["pk"])).unwrap();
        let c = &e["ctx_prefix"];
        let (cid, pid, nk) = (
            h32(&c["chain_id"]),
            h32(&c["proposal"]),
            h32(&c["name_key"]),
        );
        let ct: [[u8; 32]; 4] = core::array::from_fn(|k| h32(&e["ct"][k]));
        let proof = hx(&e["proof"]);
        let ok = ballot::verify_ballot(&pk, &cid, &pid, &nk, &ct, &proof).is_ok();
        assert_eq!(ok, e["valid"].as_bool().unwrap(), "ballot #{i}");
        if ok {
            if let (Some(ry), Some(rn), Some(r)) = (
                e.get("r_y"),
                e.get("r_n"),
                e.get("rand").and_then(|x| x.as_array()),
            ) {
                let choice = match e["choice"].as_str().unwrap() {
                    "yes" => Choice::Yes,
                    "no" => Choice::No,
                    _ => Choice::Abstain,
                };
                let rand: [Scalar; 9] = core::array::from_fn(|k| sc(&r[k]));
                let b = ballot::make_ballot(&pk, &cid, &pid, &nk, choice, &sc(ry), &sc(rn), &rand);
                assert_eq!(b.ct, ct, "ballot #{i} ct");
                assert_eq!(b.proof, proof, "ballot #{i} proof");
            }
        }
    }
}

#[test]
fn dleq_vectors() {
    let Some(v) = load("dleq.json") else { return };
    for (i, e) in v.as_array().unwrap().iter().enumerate() {
        let (cid, pid) = (h32(&e["chain_id"]), h32(&e["proposal"]));
        let m = e["member"].as_u64().unwrap();
        let pk_i = decode_point(&h32(&e["PK_i"])).unwrap();
        let sa_y = decode_point(&h32(&e["SA_y"])).unwrap();
        let sa_n = decode_point(&h32(&e["SA_n"])).unwrap();
        let d = [h32(&e["D"][0]), h32(&e["D"][1])];
        let proof = hx(&e["proof"]);
        let ok = (|| {
            let dy = decode_point(&d[0]).ok()?;
            let dn = decode_point(&d[1]).ok()?;
            let c = decode_scalar(&proof[..32].try_into().ok()?).ok()?;
            let z = decode_scalar(&proof[32..].try_into().ok()?).ok()?;
            Some(ballot::verify_dleq(
                &cid, &pid, m, &pk_i, &sa_y, &sa_n, &dy, &dn, &c, &z,
            ))
        })()
        .unwrap_or(false);
        assert_eq!(ok, e["valid"].as_bool().unwrap(), "dleq #{i}");
        if ok {
            if let (Some(s), Some(w)) = (e.get("s_i"), e.get("w")) {
                let (dd, pf) = ballot::tally_share(&cid, &pid, m, &sc(s), &sa_y, &sa_n, &sc(w));
                assert_eq!(dd, d, "dleq #{i} D");
                assert_eq!(pf.to_vec(), proof, "dleq #{i} proof");
            }
        }
    }
}

#[test]
fn tally_vectors() {
    let Some(v) = load("tally.json") else { return };
    for e in v
        .get("lagrange")
        .and_then(|x| x.as_array())
        .into_iter()
        .flatten()
    {
        let set: Vec<u64> = e["S"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x.as_u64().unwrap())
            .collect();
        for (k, lam) in e["lambda"].as_object().unwrap() {
            let i: u64 = k.parse().unwrap();
            let got = ballot::lagrange_at_zero(i, &set);
            assert_eq!(
                hex::encode(zbond_gov_core::group::encode_scalar(&got)),
                lam.as_str().unwrap(),
                "{e}"
            );
        }
    }
    for e in v
        .get("decrypt")
        .and_then(|x| x.as_array())
        .into_iter()
        .flatten()
    {
        let set: Vec<u64> = e["S"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x.as_u64().unwrap())
            .collect();
        let shares = e["shares"].as_object().unwrap();
        let max = e.get("ballots").and_then(|x| x.as_u64()).unwrap_or(1000);
        for (sa, sb, want) in [("SA_y", "SB_y", "yes"), ("SA_n", "SB_n", "no")] {
            let a = decode_point(&h32(&e[sa])).unwrap();
            let b = decode_point(&h32(&e[sb])).unwrap();
            let ds: Vec<(u64, zbond_gov_core::group::Point)> = set
                .iter()
                .map(|i| (*i, a * sc(&shares[&i.to_string()])))
                .collect();
            let m = b - ballot::combine_shares(&ds);
            assert_eq!(ballot::small_dlog(&m, max), e[want].as_u64(), "{e}");
        }
    }
}

fn code_of(v: &J) -> Option<u16> {
    v.as_u64().map(|x| x as u16)
}

fn run_stf(name: &str, v: &J) -> Vec<String> {
    let mut errs = Vec::new();
    let g = match Genesis::from_cbor(&hx(&v["genesis"])) {
        Ok(g) => g,
        Err(e) => return vec![format!("{name}: genesis rejected: {e:#06x}")],
    };
    if let Some(c) = v.get("chain_id") {
        if hex::encode(chain_id(&g)) != c.as_str().unwrap() {
            errs.push(format!("{name}: chain_id mismatch"));
        }
    }
    let mut st = State::genesis(&g);
    for (bi, b) in v["blocks"].as_array().unwrap().iter().enumerate() {
        let height = b
            .get("height")
            .and_then(|x| x.as_u64())
            .unwrap_or(st.height + 1);
        let prev = b.get("prev").map(h32).unwrap_or(st.prev_hash);
        let zc_tip = b
            .get("zc_tip")
            .and_then(|x| x.as_u64())
            .unwrap_or(st.zc_tip);
        let zc_in: Vec<ZcIn> = b
            .get("zc_in")
            .and_then(|x| x.as_array())
            .into_iter()
            .flatten()
            .map(|z| ZcIn {
                txid: h32(&z[0]),
                action_idx: z[1].as_u64().unwrap(),
                height: z[2].as_u64().unwrap(),
                value: z[3].as_u64().unwrap(),
                memo_hash: if z[4].is_null() {
                    None
                } else {
                    Some(h32(&z[4]))
                },
            })
            .collect();
        let zc_spent: Vec<([u8; 32], u16)> = b
            .get("zc_spent")
            .and_then(|x| x.as_array())
            .into_iter()
            .flatten()
            .map(|z| (h32(&z[0]), z[1].as_u64().unwrap() as u16))
            .collect();
        let before = st.clone();
        let r = begin_block(&mut st, &g, height, prev, zc_tip, &zc_in, &zc_spent);
        let want_begin = b.get("begin").cloned().unwrap_or(J::String("ok".into()));
        match (&r, want_begin.as_str()) {
            (Ok(()), Some("ok")) => {}
            (Err(e), Some("ok")) => {
                errs.push(format!(
                    "{name} block#{bi} h={height}: begin failed {e:#06x}, expected ok"
                ));
                return errs;
            }
            (Ok(()), _) => {
                errs.push(format!(
                    "{name} block#{bi} h={height}: begin ok, expected {want_begin}"
                ));
                return errs;
            }
            (Err(e), _) => {
                if Some(*e) != code_of(&want_begin) {
                    errs.push(format!(
                        "{name} block#{bi}: begin {e:#06x}, expected {want_begin}"
                    ));
                }
                if st != before {
                    errs.push(format!("{name} block#{bi}: state changed on failed begin"));
                }
                continue;
            }
        }
        for (mi, m) in b
            .get("msgs")
            .and_then(|x| x.as_array())
            .into_iter()
            .flatten()
            .enumerate()
        {
            let env = hx(&m["env"]);
            let note = m.get("note").and_then(|x| x.as_str()).unwrap_or("");
            let before = st.clone();
            let r = apply_msg(&mut st, &g, &env);
            let want = m.get("result").cloned().unwrap_or(J::Null);
            let ok_match = match (&r, want.as_str()) {
                (Ok(_), Some("ok")) => true,
                (Err(e), None) if !want.is_null() => Some(*e) == code_of(&want),
                _ => want.is_null(),
            };
            if !ok_match {
                errs.push(format!(
                    "{name} block#{bi} h={height} msg#{mi} ({note}): got {:?}, expected {want}",
                    r.map(hex::encode).map_err(|e| format!("{e:#06x}={e}"))
                ));
            }
            if r.is_err() && st != before {
                errs.push(format!(
                    "{name} block#{bi} msg#{mi}: state changed on error"
                ));
            }
            if let Some(mid) = m.get("msg_id").and_then(|x| x.as_str()) {
                if let Ok(e) = Envelope::from_cbor(&env) {
                    let got = hex::encode(e.msg_id(&chain_id(&g)));
                    if got != mid {
                        errs.push(format!(
                            "{name} block#{bi} msg#{mi} ({note}): msg_id {got} != {mid}"
                        ));
                    }
                }
            }
        }
        let hd = finish_block(&mut st);
        if let Some(sr) = b.get("state_root").and_then(|x| x.as_str()) {
            if hex::encode(hd.state_root) != sr {
                errs.push(format!("{name} block#{bi} h={height}: state_root mismatch"));
                return errs; // further blocks would cascade
            }
        }
        if let Some(bh) = b.get("block_hash").and_then(|x| x.as_str()) {
            if hex::encode(block_hash(&hd)) != bh {
                errs.push(format!("{name} block#{bi} h={height}: block_hash mismatch"));
                return errs;
            }
        }
    }
    errs
}

#[test]
fn stf_vectors() {
    let Some(d) = dir() else {
        return eprintln!("vector dir absent, skipped");
    };
    let mut files: Vec<_> = std::fs::read_dir(&d)
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|n| n.starts_with("stf-") && n.ends_with(".json"))
        // stf-08 is a weight table, not a message sequence: escrow_elect_stf.rs::vector_stf_08_weights checks it
        .filter(|n| !n.starts_with("stf-08-"))
        .collect();
    files.sort();
    let mut all = Vec::new();
    for f in &files {
        let v = load(f).unwrap();
        let errs = run_stf(f, &v);
        eprintln!("{f}: {} problems", errs.len());
        all.extend(errs);
    }
    for e in &all {
        eprintln!("  {e}");
    }
    assert!(all.is_empty(), "{} STF vector mismatches", all.len());
}
