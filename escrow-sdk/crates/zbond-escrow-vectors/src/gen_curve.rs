//! `curve.json`: генератор SpendAuth, `H*`, `rk = ak + [α]G`, кодировка точек.

use ff::PrimeField;
use group::Curve;
use pasta_curves::arithmetic::CurveAffine;
use serde_json::{Value, json};
use zbond_escrow_adaptor::adaptor::randomize_public;
use zbond_escrow_adaptor::curve::{
    Point, REDPALLAS_H_PERSONALIZATION, SPEND_AUTH_G_BYTES, SecretScalar, decode_point,
    encode_point, encode_scalar, generator, hstar,
};

use crate::{PALLAS_P_LE, add_p_to_x, header, hex, pt, rng_for, sc};

/// Аффинные координаты `(x, y)` как `I2LEOSP_256`.
pub fn affine_xy(p: &Point) -> ([u8; 32], [u8; 32]) {
    let a = p.to_affine();
    let c = Option::from(a.coordinates()).expect("not identity");
    let c: pasta_curves::arithmetic::Coordinates<_> = c;
    (c.x().to_repr(), c.y().to_repr())
}

fn encoding_case(name: &str, enc: [u8; 32], note: &str) -> Value {
    let dec = decode_point(&enc);
    let identity = matches!(&dec, Ok(p) if bool::from(group::Group::is_identity(p)));
    json!({
        "name": name,
        "encoding": hex(&enc),
        "valid": dec.is_ok(),
        "identity": identity,
        "note": note,
    })
}

/// Сгенерировать `curve.json`.
pub fn generate() -> Value {
    let mut rng = rng_for("curve");
    let mut h = header(
        "curve.json",
        "curve",
        "Pallas group for SpendAuthSig^Orchard/Ironwood: generator G = GroupHash^P(\"z.cash:Orchard\", \"G\") (§5.4.7.1), \
         H* = BLAKE2b-512(\"Zcash_RedPallasH\", ·) mod q (§5.4.7, §5.4.1.2), RandomizePublic rk = ak + [α]G, \
         point encoding repr_P/abst_P (§5.4.9.6, ZIP-216).",
    );

    let g = generator();
    let (gx, gy) = affine_xy(&g);
    assert_eq!(encode_point(&g), SPEND_AUTH_G_BYTES);
    h.insert(
        "generator".into(),
        json!({
            "group_hash_domain": "z.cash:Orchard",
            "group_hash_msg_hex": hex(b"G"),
            "encoding": hex(&SPEND_AUTH_G_BYTES),
            "x_le": hex(&gx),
            "y_le": hex(&gy),
            "reddsa_basepoint_matches": true,
        }),
    );

    // H*: 5 входов разной длины.
    let mut inputs: Vec<(&str, Vec<u8>)> = vec![
        ("empty", Vec::new()),
        ("ascii abc", b"abc".to_vec()),
        ("one zero byte", vec![0u8]),
        ("bytes 0..63", (0u8..64).collect()),
        ("200 random bytes", Vec::new()),
    ];
    inputs[4].1 = rng.bytes(200);
    let hstar_vecs: Vec<Value> = inputs
        .iter()
        .map(|(name, inp)| {
            let digest = blake2b_simd::Params::new()
                .hash_length(64)
                .personal(REDPALLAS_H_PERSONALIZATION)
                .hash(inp);
            let s = hstar(&[inp]);
            assert_eq!(s, crate::wide_scalar(digest.as_bytes()));
            json!({
                "name": name,
                "input": hex(inp),
                "blake2b_512": hex(digest.as_bytes()),
                "hstar": sc(&s),
            })
        })
        .collect();
    h.insert(
        "hstar".into(),
        json!({
            "personalization": "Zcash_RedPallasH",
            "rule": "hstar = LEOS2IP_512(BLAKE2b-512(personalization, input)) mod q, encoded I2LEOSP_256",
            "vectors": hstar_vecs,
        }),
    );

    // rk = ak + [α]G.
    let mut rand_vecs = Vec::new();
    for i in 0..5 {
        let ask = SecretScalar::random(&mut rng);
        let alpha = SecretScalar::random(&mut rng).expose();
        rng.take();
        let ak = ask.public();
        let rk = randomize_public(&ak, &alpha);
        let sk = reddsa::SigningKey::<reddsa::orchard::SpendAuth>::try_from(encode_scalar(
            &ask.expose(),
        ))
        .expect("sk");
        let vk: [u8; 32] = reddsa::VerificationKey::from(&sk).randomize(&alpha).into();
        assert_eq!(vk, encode_point(&rk));
        rand_vecs.push(json!({
            "id": i,
            "ask": sc(&ask.expose()),
            "ak": pt(&ak),
            "alpha": sc(&alpha),
            "rk": pt(&rk),
            "reddsa_randomize_matches": true,
        }));
    }
    h.insert("randomize".into(), json!(rand_vecs));

    // Кодировка точек.
    let mut cases = vec![
        encoding_case(
            "identity",
            [0u8; 32],
            "repr_P(O) = I2LEBSP_256(0); abst_P returns O (x = 0, ỹ = 0)",
        ),
        encoding_case("generator", SPEND_AUTH_G_BYTES, "G"),
        encoding_case(
            "minus generator",
            encode_point(&(-g)),
            "-G: same x, ỹ flipped",
        ),
        encoding_case(
            "generator x+p",
            add_p_to_x(&SPEND_AUTH_G_BYTES).expect("fits"),
            "x ≥ p: non-canonical alias of G, abst_P = ⊥",
        ),
        encoding_case("x = p", PALLAS_P_LE, "x ≥ p → ⊥"),
    ];
    let mut x0y1 = [0u8; 32];
    x0y1[31] = 0x80;
    cases.push(encoding_case(
        "x = 0, ỹ = 1",
        x0y1,
        "5 is a non-square in F_p → ⊥ (I2LEBSP_256(2^255), spec note §5.4.9.6)",
    ));
    cases.push(encoding_case(
        "all ones",
        [0xff; 32],
        "x = 2^255 − 1 ≥ p → ⊥",
    ));
    // Наименьшие x ≥ 1: первый не на кривой и первый на кривой.
    let mut first_bad = None;
    let mut first_good = None;
    for x in 1u8..=255 {
        let mut e = [0u8; 32];
        e[0] = x;
        match decode_point(&e) {
            Ok(_) if first_good.is_none() => first_good = Some(e),
            Err(_) if first_bad.is_none() => first_bad = Some(e),
            _ => {}
        }
        if first_good.is_some() && first_bad.is_some() {
            break;
        }
    }
    let fb = first_bad.expect("some x off-curve");
    let fg = first_good.expect("some x on-curve");
    cases.push(encoding_case(
        &format!("x = {}, ỹ = 0 (smallest x ≥ 1 off-curve)", fb[0]),
        fb,
        "x^3 + 5 is a non-square → ⊥",
    ));
    cases.push(encoding_case(
        &format!("x = {}, ỹ = 0 (smallest x ≥ 1 on-curve)", fg[0]),
        fg,
        "valid",
    ));
    let mut fg1 = fg;
    fg1[31] |= 0x80;
    cases.push(encoding_case(
        &format!("x = {}, ỹ = 1", fg[0]),
        fg1,
        "valid, the other y",
    ));
    h.insert("point_encoding".into(), json!(cases));
    Value::Object(h)
}
