//! `adaptor-single.json`: одиночная адапторная подпись RedPallas с рерандомизацией ключа.

use serde_json::{Value, json};
use zbond_escrow_adaptor::adaptor::{
    PreSignature, Signature, adapt, adapt_checked, extract, pre_sign, pre_verify, randomize_public,
    verify, verify_with_reddsa,
};
use zbond_escrow_adaptor::curve::{
    Point, Scalar, SecretScalar, challenge, encode_point, hstar_with, mul_g,
};

use crate::{add_p_to_x, header, hex, pt, rng_for, sc};

/// Personalization nonce одиночной предподписи (копия приватной константы `adaptor.rs`; совпадение
/// проверяется: `[r]G + T` обязан дать `R'` предподписи).
pub const NONCE_PERSONALIZATION: &[u8; 16] = b"ZKF_EP1_AdaNonce";

/// Длины `msg` в 10 векторах: в основном 32 (sighash), плюс крайние.
const MSG_LENS: [usize; 10] = [32, 32, 32, 32, 32, 32, 0, 1, 64, 100];

fn err<T>(r: zbond_escrow_adaptor::Result<T>) -> String {
    match r {
        Ok(_) => "ok".into(),
        Err(e) => format!("{e:?}"),
    }
}

struct Base {
    rk: Point,
    msg: Vec<u8>,
    t: Scalar,
    tp: Point,
    pre: PreSignature,
    sig: Signature,
}

/// Сгенерировать `adaptor-single.json`.
pub fn generate() -> Value {
    let mut rng = rng_for("adaptor-single");
    let mut h = header(
        "adaptor-single.json",
        "adaptor-single",
        "Single-signer Schnorr adaptor signature for RedPallas SpendAuthSig with key re-randomization \
         (zbond-escrow-adaptor::adaptor). rsk = ask + α, rk = ak + [α]G; r = H*_{\"ZKF_EP1_AdaNonce\"}(randomness ‖ enc(rk) ‖ enc(T) ‖ msg); \
         R = [r]G; R' = R + T; c = H*(enc(R') ‖ enc(rk) ‖ msg); ŝ = r + c·rsk; presig = enc(R') ‖ ŝ; \
         sig = enc(R') ‖ (ŝ + t); extract = S − ŝ.",
    );
    let mut vecs = Vec::new();
    let mut bases = Vec::new();
    for (i, len) in MSG_LENS.iter().enumerate() {
        let ask = SecretScalar::random(&mut rng);
        let alpha = SecretScalar::random(&mut rng).expose();
        let t = SecretScalar::random(&mut rng);
        rng.take();
        let msg = rng.bytes(*len);
        let tp = t.public();
        let ak = ask.public();
        let rk = randomize_public(&ak, &alpha);
        let pre = pre_sign(&ask, &alpha, &msg, &tp, &mut rng).expect("pre_sign");
        let randomness = rng.take();
        assert_eq!(randomness.len(), 80);
        let r = hstar_with(
            NONCE_PERSONALIZATION,
            &[&randomness, &encode_point(&rk), &encode_point(&tp), &msg],
        );
        let big_r = mul_g(&r);
        assert_eq!(encode_point(&(big_r + tp)), pre.r_enc);
        let c = challenge(&pre.r_enc, &encode_point(&rk), &msg);
        pre_verify(&rk, &msg, &tp, &pre).expect("pre_verify");
        assert!(verify_with_reddsa(&rk, &msg, &Signature(pre.to_bytes())).is_err());
        let sig = adapt_checked(&rk, &msg, &tp, &pre, &t.expose()).expect("adapt");
        verify(&rk, &msg, &sig).expect("verify");
        verify_with_reddsa(&rk, &msg, &sig).expect("reddsa verify");
        let ex = extract(&pre, &sig).expect("extract");
        assert_eq!(ex, t.expose());
        vecs.push(json!({
            "id": i,
            "ask": sc(&ask.expose()),
            "ak": pt(&ak),
            "alpha": sc(&alpha),
            "rk": pt(&rk),
            "msg": hex(&msg),
            "t": sc(&t.expose()),
            "T": pt(&tp),
            "randomness": hex(&randomness),
            "r": sc(&r),
            "R": pt(&big_r),
            "R_prime": hex(&pre.r_enc),
            "c": sc(&c),
            "s_hat": sc(&pre.s_hat),
            "presig": hex(&pre.to_bytes()),
            "sig": hex(&sig.0),
            "extract": sc(&ex),
            "checks": {
                "pre_verify": "ok",
                "presig_as_signature_rejected": true,
                "verify": "ok",
                "reddsa_verify": "ok",
            },
        }));
        bases.push(Base {
            rk,
            msg,
            t: t.expose(),
            tp,
            pre,
            sig,
        });
    }
    h.insert("vectors".into(), json!(vecs));

    // Негативные: по одному на базовые векторы 0..3, неканонический R — первый подходящий.
    let mut neg = Vec::new();
    {
        let b = &bases[0];
        let wrong_t = b.t + Scalar::from(1u64);
        let bad_sig = adapt(&b.pre, &wrong_t);
        neg.push(json!({
            "id": 0,
            "kind": "wrong_t",
            "base": 0,
            "description": "t' = t + 1: adapt_checked refuses; raw adapt gives a signature that fails verification",
            "t": sc(&wrong_t),
            "adapted_sig": hex(&bad_sig.0),
            "expected": {
                "adapt_checked": err(adapt_checked(&b.rk, &b.msg, &b.tp, &b.pre, &wrong_t)),
                "verify": err(verify(&b.rk, &b.msg, &bad_sig)),
                "reddsa_verify": err(verify_with_reddsa(&b.rk, &b.msg, &bad_sig)),
            },
        }));
    }
    {
        let b = &bases[1];
        let mut m2 = b.msg.clone();
        m2[0] ^= 0x01;
        neg.push(json!({
            "id": 1,
            "kind": "msg_swap",
            "base": 1,
            "description": "msg with the lowest bit of byte 0 flipped",
            "msg": hex(&m2),
            "expected": {
                "pre_verify": err(pre_verify(&b.rk, &m2, &b.tp, &b.pre)),
                "verify": err(verify(&b.rk, &m2, &b.sig)),
                "reddsa_verify": err(verify_with_reddsa(&b.rk, &m2, &b.sig)),
            },
        }));
    }
    {
        let b = &bases[2];
        let rk2 = randomize_public(&b.rk, &Scalar::from(1u64));
        neg.push(json!({
            "id": 2,
            "kind": "rk_swap",
            "base": 2,
            "description": "rk' = rk + G (another randomizer)",
            "rk": pt(&rk2),
            "expected": {
                "pre_verify": err(pre_verify(&rk2, &b.msg, &b.tp, &b.pre)),
                "verify": err(verify(&rk2, &b.msg, &b.sig)),
                "reddsa_verify": err(verify_with_reddsa(&rk2, &b.msg, &b.sig)),
            },
        }));
    }
    {
        let b = &bases[3];
        let t2 = b.tp + mul_g(&Scalar::from(1u64));
        neg.push(json!({
            "id": 3,
            "kind": "T_swap",
            "base": 3,
            "description": "T' = T + G (point of another outcome)",
            "T": pt(&t2),
            "expected": {
                "pre_verify": err(pre_verify(&b.rk, &b.msg, &t2, &b.pre)),
            },
        }));
    }
    {
        let (k, b, alias) = bases
            .iter()
            .enumerate()
            .find_map(|(k, b)| add_p_to_x(&b.pre.r_enc).map(|a| (k, b, a)))
            .expect("some R' with x < 2^255 − p");
        let mut presig = b.pre.to_bytes();
        presig[..32].copy_from_slice(&alias);
        let mut sig = b.sig.0;
        sig[..32].copy_from_slice(&alias);
        let as_struct = PreSignature {
            r_enc: alias,
            s_hat: b.pre.s_hat,
        };
        neg.push(json!({
            "id": 4,
            "kind": "noncanonical_R",
            "base": k,
            "description": "R' encoded with x + p (same point mod p, non-canonical, ZIP-216): must be rejected everywhere",
            "presig": hex(&presig),
            "sig": hex(&sig),
            "expected": {
                "presig_from_bytes": err(PreSignature::from_bytes(&presig)),
                "pre_verify": err(pre_verify(&b.rk, &b.msg, &b.tp, &as_struct)),
                "verify": err(verify(&b.rk, &b.msg, &Signature(sig))),
                "reddsa_verify": err(verify_with_reddsa(&b.rk, &b.msg, &Signature(sig))),
            },
        }));
    }
    h.insert("negative".into(), json!(neg));
    Value::Object(h)
}
