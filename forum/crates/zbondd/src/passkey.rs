//! Passkey approvals of the desktop app: the web version's "approve with your passkey" (`web/runtime/engine.js`
//! `verifyPasskey`), checked here in Rust.
//!
//! - **Set up** only with the console: the page offers a passkey it just made (`POST /api/passkey/offer`), the console
//!   prints its fingerprint, and the person types `passkey yes` there. A script in the page alone cannot register one.
//! - **Approve**: the page asks for a challenge for one waiting confirmation (`GET /api/passkey/challenge?id=N`):
//!   `c = SHA-256("zbond-approve-v1\0y:<id>\0" ‖ SHA-256(the confirmation's full text) ‖ r)`, one use, 3 minutes.
//!   The authenticator asks the person (fingerprint / face / PIN) every time; zbondd checks the assertion
//!   (`POST /api/passkey/approve`): type, challenge, origin = the page's own, RP ID hash, user presence and
//!   verification, the ES256 signature over `authData ‖ SHA-256(clientDataJSON)`, the signature counter.
//! - The console keeps working as before (`y <id>`), with or without a passkey.

use std::path::Path;
use std::time::{Duration, Instant};

use ring::digest::{digest, SHA256};
use serde_json::{json, Value};

pub const FILE: &str = "passkey.json";
const CHALLENGE_TTL: Duration = Duration::from_secs(180);
/// DER prefix of an uncompressed P-256 SubjectPublicKeyInfo (id-ecPublicKey, prime256v1, BIT STRING of 66 bytes).
const P256_SPKI_PREFIX: [u8; 26] = [
    0x30, 0x59, 0x30, 0x13, 0x06, 0x07, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01, 0x06, 0x08, 0x2a,
    0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07, 0x03, 0x42, 0x00,
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Key {
    /// credential ID, base64url
    pub id: String,
    /// 65-byte uncompressed P-256 point
    pub pk: Vec<u8>,
    pub rp_id: String,
    pub counter: u32,
}

/// What a page offered and the console has not accepted yet.
#[derive(Clone, Debug)]
pub struct Offer {
    pub key: Key,
    pub at: Instant,
}

pub struct Challenge {
    pub id: u64,
    pub c: [u8; 32],
    pub text_hash: [u8; 32],
    pub at: Instant,
}

pub fn b64u(b: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut s = String::with_capacity(b.len() * 4 / 3 + 2);
    for c in b.chunks(3) {
        let n = (c[0] as u32) << 16
            | (*c.get(1).unwrap_or(&0) as u32) << 8
            | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..=c.len() {
            s.push(A[(n >> (18 - 6 * i) & 63) as usize] as char);
        }
    }
    s
}

pub fn unb64u(s: &str) -> Result<Vec<u8>, String> {
    let v = |c: u8| -> Result<u32, String> {
        Ok(match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'-' | b'+' => 62,
            b'_' | b'/' => 63,
            _ => return Err("passkey: bad base64".into()),
        } as u32)
    };
    let s = s.trim_end_matches('=').as_bytes();
    if s.len() % 4 == 1 || s.len() > 8192 {
        return Err("passkey: bad base64".into());
    }
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    for c in s.chunks(4) {
        let mut n = 0u32;
        for (i, &b) in c.iter().enumerate() {
            n |= v(b)? << (18 - 6 * i);
        }
        out.push((n >> 16) as u8);
        if c.len() > 2 {
            out.push((n >> 8) as u8);
        }
        if c.len() > 3 {
            out.push(n as u8);
        }
    }
    Ok(out)
}

fn sha256(b: &[u8]) -> [u8; 32] {
    digest(&SHA256, b).as_ref().try_into().expect("32 bytes")
}

/// The key a page offers: `{id, spki, rpId}` as `web/runtime/passkey.js` `create()` returns it.
pub fn parse_offer(body: &Value, host: &str) -> Result<Key, String> {
    let s = |k: &str| body.get(k).and_then(Value::as_str).unwrap_or("");
    let id = s("id");
    let spki = unb64u(s("spki"))?;
    let rp_id = s("rpId");
    if id.is_empty() || id.len() > 1400 || unb64u(id).is_err() {
        return Err("passkey: bad credential ID".into());
    }
    if spki.len() != 91 || spki[..26] != P256_SPKI_PREFIX || spki[26] != 4 {
        return Err("passkey: only ES256 (P-256) keys".into());
    }
    // the page's own host name: a passkey made elsewhere cannot sign for this origin anyway
    if rp_id != host.split(':').next().unwrap_or("") || rp_id != "localhost" {
        return Err("passkey: open ZBOND at http://localhost:PORT to use a passkey (browsers refuse them on 127.0.0.1)".into());
    }
    Ok(Key {
        id: id.to_string(),
        pk: spki[26..].to_vec(),
        rp_id: rp_id.to_string(),
        counter: 0,
    })
}

/// Two words a person compares between the page and the console.
pub fn fingerprint(k: &Key) -> String {
    let h = sha256(&k.pk);
    format!("{:02X}{:02X}-{:02X}{:02X}", h[0], h[1], h[2], h[3])
}

pub fn load(home: &Path) -> Option<Key> {
    let v: Value = serde_json::from_slice(&std::fs::read(home.join(FILE)).ok()?).ok()?;
    let pk = unb64u(v.get("pk")?.as_str()?).ok()?;
    (pk.len() == 65).then(|| Key {
        id: v
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        pk,
        rp_id: v
            .get("rp_id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        counter: v.get("counter").and_then(Value::as_u64).unwrap_or(0) as u32,
    })
}

pub fn save(home: &Path, k: &Key) -> Result<(), String> {
    let v = json!({ "id": k.id, "pk": b64u(&k.pk), "rp_id": k.rp_id, "counter": k.counter });
    std::fs::write(home.join(FILE), v.to_string()).map_err(|e| format!("passkey: {e}"))
}

pub fn new_challenge(id: u64, text: &str) -> Challenge {
    let mut r = [0u8; 32];
    getrandom::getrandom(&mut r).expect("randomness");
    let text_hash = sha256(text.as_bytes());
    let mut m = format!("zbond-approve-v1\0y:{id}\0").into_bytes();
    m.extend_from_slice(&text_hash);
    m.extend_from_slice(&r);
    Challenge {
        id,
        c: sha256(&m),
        text_hash,
        at: Instant::now(),
    }
}

/// Checks an assertion `{id, authData, clientData, sig}` (base64url) for challenge `ch`, made by `key` on `origin`.
/// Returns the new signature counter.
pub fn verify(key: &Key, ch: &Challenge, origin: &str, a: &Value) -> Result<u32, String> {
    if ch.at.elapsed() > CHALLENGE_TTL {
        return Err("passkey: the challenge expired; try again".into());
    }
    let s = |k: &str| a.get(k).and_then(Value::as_str).unwrap_or("");
    if s("id") != key.id {
        return Err("passkey: this action needs the passkey of this account".into());
    }
    let ad = unb64u(s("authData"))?;
    let cdj = unb64u(s("clientData"))?;
    let sig = unb64u(s("sig"))?;
    let cd: Value =
        serde_json::from_slice(&cdj).map_err(|_| "passkey: bad client data".to_string())?;
    if cd.get("type").and_then(Value::as_str) != Some("webauthn.get")
        || cd.get("challenge").and_then(Value::as_str) != Some(b64u(&ch.c).as_str())
        || cd.get("origin").and_then(Value::as_str) != Some(origin)
        || cd.get("crossOrigin").and_then(Value::as_bool) == Some(true)
    {
        return Err("passkey: the assertion is not for this action or this page".into());
    }
    if ad.len() < 37 || ad[..32] != sha256(key.rp_id.as_bytes()) {
        return Err("passkey: wrong relying party".into());
    }
    if ad[32] & 0x05 != 0x05 {
        return Err("passkey: user presence and verification are required".into());
    }
    let mut msg = ad.clone();
    msg.extend_from_slice(&sha256(&cdj));
    ring::signature::UnparsedPublicKey::new(&ring::signature::ECDSA_P256_SHA256_ASN1, &key.pk)
        .verify(&msg, &sig)
        .map_err(|_| "passkey: bad signature".to_string())?;
    let cnt = u32::from_be_bytes([ad[33], ad[34], ad[35], ad[36]]);
    if (cnt != 0 || key.counter != 0) && cnt <= key.counter {
        return Err("passkey: the signature counter went back (a cloned authenticator?)".into());
    }
    Ok(cnt)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::rand::SystemRandom;
    use ring::signature::{EcdsaKeyPair, KeyPair, ECDSA_P256_SHA256_ASN1_SIGNING};

    fn authenticator() -> (EcdsaKeyPair, Key) {
        let rng = SystemRandom::new();
        let pkcs8 = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, &rng).unwrap();
        let kp = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, pkcs8.as_ref(), &rng)
            .unwrap();
        let mut spki = P256_SPKI_PREFIX.to_vec();
        spki.extend_from_slice(kp.public_key().as_ref());
        let k = parse_offer(
            &json!({ "id": b64u(b"cred-1"), "spki": b64u(&spki), "rpId": "localhost" }),
            "localhost:8787",
        )
        .unwrap();
        (kp, k)
    }

    fn assertion(
        kp: &EcdsaKeyPair,
        ch: &Challenge,
        origin: &str,
        rp: &str,
        flags: u8,
        cnt: u32,
    ) -> Value {
        let cdj = json!({ "type": "webauthn.get", "challenge": b64u(&ch.c), "origin": origin })
            .to_string();
        let mut ad = sha256(rp.as_bytes()).to_vec();
        ad.push(flags);
        ad.extend_from_slice(&cnt.to_be_bytes());
        let mut msg = ad.clone();
        msg.extend_from_slice(&sha256(cdj.as_bytes()));
        let sig = kp.sign(&SystemRandom::new(), &msg).unwrap();
        json!({ "id": b64u(b"cred-1"), "authData": b64u(&ad), "clientData": b64u(cdj.as_bytes()), "sig": b64u(sig.as_ref()) })
    }

    #[test]
    fn base64url_round_trip() {
        for n in 0..70 {
            let b: Vec<u8> = (0..n).map(|i| (i * 37 + 11) as u8).collect();
            assert_eq!(unb64u(&b64u(&b)).unwrap(), b);
        }
        assert!(unb64u("a").is_err());
        assert!(unb64u("ab*c").is_err());
    }

    #[test]
    fn a_real_assertion_passes_and_every_tampering_fails() {
        let (kp, k) = authenticator();
        let o = "http://localhost:8787";
        let ch = new_challenge(7, "Pay 1 ZEC into the safe");
        assert_eq!(
            verify(&k, &ch, o, &assertion(&kp, &ch, o, "localhost", 0x05, 0)),
            Ok(0)
        );
        assert_eq!(
            verify(&k, &ch, o, &assertion(&kp, &ch, o, "localhost", 0x05, 3)),
            Ok(3)
        );
        // another page, another RP, no user verification, another action
        assert!(verify(
            &k,
            &ch,
            o,
            &assertion(&kp, &ch, "http://evil.example", "localhost", 0x05, 0)
        )
        .is_err());
        assert!(verify(&k, &ch, o, &assertion(&kp, &ch, o, "evil.example", 0x05, 0)).is_err());
        assert!(verify(&k, &ch, o, &assertion(&kp, &ch, o, "localhost", 0x01, 0)).is_err());
        let other = new_challenge(8, "Pay 1 ZEC into the safe");
        assert!(verify(&k, &other, o, &assertion(&kp, &ch, o, "localhost", 0x05, 0)).is_err());
        // a counter that goes back
        let k5 = Key {
            counter: 5,
            ..k.clone()
        };
        assert!(verify(&k5, &ch, o, &assertion(&kp, &ch, o, "localhost", 0x05, 5)).is_err());
        // another key's signature
        let (kp2, _) = authenticator();
        assert!(verify(&k, &ch, o, &assertion(&kp2, &ch, o, "localhost", 0x05, 0)).is_err());
    }

    #[test]
    fn the_same_text_gives_a_new_challenge_each_time() {
        let a = new_challenge(1, "x");
        let b = new_challenge(1, "x");
        assert_ne!(a.c, b.c);
        assert_eq!(a.text_hash, b.text_hash);
    }

    #[test]
    fn offers_are_checked() {
        let (_, k) = authenticator();
        let spki = {
            let mut s = P256_SPKI_PREFIX.to_vec();
            s.extend_from_slice(&k.pk);
            s
        };
        assert!(parse_offer(
            &json!({ "id": "abc", "spki": b64u(&spki), "rpId": "127.0.0.1" }),
            "127.0.0.1:8787"
        )
        .is_err());
        assert!(parse_offer(
            &json!({ "id": "abc", "spki": b64u(&spki[1..]), "rpId": "localhost" }),
            "localhost:8787"
        )
        .is_err());
        assert!(parse_offer(
            &json!({ "id": "", "spki": b64u(&spki), "rpId": "localhost" }),
            "localhost:8787"
        )
        .is_err());
        assert!(parse_offer(
            &json!({ "id": "abc", "spki": b64u(&spki), "rpId": "localhost" }),
            "evil:8787"
        )
        .is_err());
    }
}
