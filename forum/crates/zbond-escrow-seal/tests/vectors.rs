//! Writes / checks `docs/spec/test-vectors/53-escrow-sealed/es-crypto.json` (ES-1): deterministic two-dealer DKG,
//! PoK, shares, sub-sharing, interpolation. `ZKF_WRITE_VECTORS=1` writes; otherwise the file must match.
//! KEM ciphertexts are not in the vector (randomized, and outside the Python standard library); the AD byte
//! strings are.

use serde_json::json;
use zbond_escrow_seal::*;

fn sc(label: &str, i: u64) -> Scalar {
    hq_esc("ZKF_EscrowVector_v1", &[label.as_bytes(), &i.to_le_bytes()])
}
fn hx(b: &[u8]) -> String {
    hex::encode(b)
}

#[test]
fn es_crypto_vector() {
    let chain_id = [0xC1u8; 32];
    let (deal32, terms, buyer, seller) = ([0x11u8; 32], [0x22u8; 32], [0xB0u8; 32], [0x5Eu8; 32]);
    let ctx = ctx_hash(&chain_id, &deal32, &terms, &buyer, &seller);
    // first counter with an even-ỹ group key; the odd attempts before it are kept as "rerun" examples
    let mut odd = vec![];
    let (b, s, gr, ctr) = (0u64..)
        .find_map(|i| {
            let b = Dealer::from_coeffs(1, ctx, [sc("a10", i), sc("a11", i)]).unwrap();
            let s = Dealer::from_coeffs(2, ctx, [sc("a20", i), sc("a21", i)]).unwrap();
            match Group::new(&b.reveal, &s.reveal) {
                Ok(gr) => Some((b, s, gr, i)),
                Err(SealError::OddY) => {
                    odd.push(json!({"ctr": i, "group_key": hx(&enc_p(&(b.reveal.c[0] + s.reveal.c[0])))}));
                    None
                }
                Err(e) => panic!("{e}"),
            }
        })
        .unwrap();
    let dealer = |d: &Dealer, tag: &str| {
        json!({
            "seat": d.seat,
            "a0": hx(&d.secret_bytes()[..32]), "a1": hx(&d.secret_bytes()[32..]),
            "C0": hx(&enc_p(&d.reveal.c[0])), "C1": hx(&enc_p(&d.reveal.c[1])),
            "pok_R": hx(&enc_p(&d.reveal.r)), "pok_z": hx(&enc_s(&d.reveal.z)),
            "reveal": hx(&d.reveal.to_bytes()),
            "commit": hx(&d.commit()),
            "f": (1..=3u64).map(|j| hx(&enc_s(&d.share_for(j)))).collect::<Vec<_>>(),
            "tag": tag,
        })
    };
    let s1 = party_share(&b, &gr, &s.share_for(1)).unwrap();
    let s2 = party_share(&s, &gr, &b.share_for(2)).unwrap();
    let s3 = b.share_for(3) + s.share_for(3);
    // sub-sharing t = 2 of n = 3 with deterministic b_1
    let setup_hash = [0x5Au8; 32];
    let arb = [0xAAu8; 32];
    let subs: Vec<_> = [&b, &s]
        .iter()
        .map(|d| {
            let bb = [sc("b1", u64::from(d.seat))];
            let ss = sub_share_with(&d.share_for(3), &bb, 3);
            for (v, p) in ss.pieces.iter().enumerate() {
                assert!(check_piece(&gr.c[usize::from(d.seat) - 1], &ss.d, v as u64, p));
            }
            json!({
                "dealer": d.seat,
                "sigma": hx(&enc_s(&d.share_for(3))),
                "D0": hx(&enc_p(&gr.d0(d.seat))),
                "b": [hx(&enc_s(&bb[0]))],
                "D": ss.d.iter().map(|p| hx(&enc_p(p))).collect::<Vec<_>>(),
                "pieces": ss.pieces.iter().map(|p| hx(&enc_s(p))).collect::<Vec<_>>(),
                "seal_ad": (0..3u64).map(|v| hx(&seal_ad(&chain_id, &setup_hash, d.seat, v))).collect::<Vec<_>>(),
                "release_ad": (0..3u64).map(|v| hx(&release_ad(&chain_id, &setup_hash, d.seat, v, &arb))).collect::<Vec<_>>(),
                "reconstruct_from_seats_0_2": hx(&enc_s(&interpolate0(&[(Scalar::from(1u64), ss.pieces[0]), (Scalar::from(3u64), ss.pieces[2])]).unwrap())),
            })
        })
        .collect();
    let v = json!({
        "file": "es-crypto.json",
        "spec": "docs/spec/escrow/ES-1.md (D-84); STF-50G §15",
        "G": hx(&enc_p(&g())),
        "G_note": "RedPallas SpendAuth base GroupHash^P(\"z.cash:Orchard\", \"G\"); the Rust test sealed_generator_is_reddsa (zbond-testnet) checks it equals reddsa's FROST generator",
        "h_esc": {"dom": "ab", "x": "63", "out": hx(&h_esc("ab", &[b"c"]))},
        "hq_esc": {"dom": "ab", "x": "63", "out": hx(&enc_s(&hq_esc("ab", &[b"c"])))},
        "vector_scalars": "scalar(label, i) = H_esc_q(\"ZKF_EscrowVector_v1\", label ‖ LE64(i))",
        "ctx": {"chain_id": hx(&chain_id), "deal32": hx(&deal32), "terms_hash": hx(&terms), "buyer_id": hx(&buyer), "seller_id": hx(&seller), "ctx_hash": hx(&ctx)},
        "odd_y_reruns": odd,
        "ctr": ctr,
        "dealers": [dealer(&b, "buyer"), dealer(&s, "seller")],
        "group": {
            "Y": hx(&enc_p(&gr.group_key())),
            "Y1": hx(&enc_p(&gr.verifying_share(1))), "Y2": hx(&enc_p(&gr.verifying_share(2))), "Y3": hx(&enc_p(&gr.verifying_share(3))),
            "s1": hx(&enc_s(&s1)), "s2": hx(&enc_s(&s2)), "s3": hx(&enc_s(&s3)),
            "transcript": hx(&Group::transcript(&ctx, &b.reveal, &s.reveal)),
        },
        "setup_hash": hx(&setup_hash),
        "arbiter_id": hx(&arb),
        "t": 2, "n": 3,
        "sub": subs,
    });
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../docs/spec/test-vectors/53-escrow-sealed/es-crypto.json");
    let text = serde_json::to_string_pretty(&v).unwrap() + "\n";
    if std::env::var("ZKF_WRITE_VECTORS").is_ok() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &text).unwrap();
    } else {
        assert_eq!(
            std::fs::read_to_string(&path).expect("run with ZKF_WRITE_VECTORS=1"),
            text,
            "es-crypto.json is stale"
        );
    }
}
