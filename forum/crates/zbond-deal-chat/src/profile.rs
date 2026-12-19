//! Signed directory profile (DC-1 §11): nick → identity, for search by nick or ID.

use crate::cbor::{self, Value};
use crate::error::*;
use crate::keys::{identity_id, HybridSig, Party, SigKeys, MLDSA_PK_LEN};
use crate::prim::h;

/// A verified profile record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Profile {
    pub nick: String,
    pub id: [u8; 32],
    pub keys: SigKeys,
    pub created_at: u64,
}

/// `^[a-z][a-z0-9_]{2,31}$`.
pub fn nick_ok(n: &str) -> bool {
    let b = n.as_bytes();
    (3..=32).contains(&b.len())
        && b[0].is_ascii_lowercase()
        && b.iter()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'_')
}

fn p0(nick: &str, id: &[u8; 32], keys: &SigKeys, created_at: u64) -> Vec<(u64, Value)> {
    vec![
        (0, Value::Uint(1)),
        (1, Value::Text(nick.to_string())),
        (2, Value::bytes(id)),
        (3, Value::bytes(&keys.ed_pk)),
        (4, Value::bytes(&keys.mldsa_pk)),
        (5, Value::Uint(created_at)),
    ]
}

/// `p_msg = H("ZKF_DcProfile_v1", chain_id ‖ P0)`.
pub fn profile_msg(
    chain_id: &[u8; 32],
    nick: &str,
    id: &[u8; 32],
    keys: &SigKeys,
    created_at: u64,
) -> [u8; 32] {
    h(
        "ZKF_DcProfile_v1",
        &[
            chain_id,
            &cbor::encode(&Value::umap(p0(nick, id, keys, created_at))),
        ],
    )
}

/// Builds and signs a profile record for `me`. `E_DC_PROFILE` on a bad nick.
pub fn profile_sign(
    chain_id: &[u8; 32],
    me: &Party,
    nick: &str,
    created_at: u64,
) -> Result<Vec<u8>> {
    if !nick_ok(nick) {
        return err(E_DC_PROFILE);
    }
    let keys = me.public().sig.clone();
    let id = me.id();
    let sig = me.sign(&profile_msg(chain_id, nick, &id, &keys, created_at));
    let mut m = p0(nick, &id, &keys, created_at);
    m.push((6, sig.to_value()));
    Ok(cbor::encode(&Value::umap(m)))
}

/// What could be read from a record before it failed (for showing invalid records, never dropping them).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Claimed {
    pub nick: Option<String>,
    pub id: Option<[u8; 32]>,
}

/// Verifies a record: `E_DC_PROFILE` (form, nick, ID ≠ H(keys)) → `E_DC_SIG`.
/// On failure returns what the record claims, so a UI can show it with the reason.
pub fn profile_verify(
    chain_id: &[u8; 32],
    bytes: &[u8],
) -> core::result::Result<Profile, (DcError, Claimed)> {
    let bad = |c: Claimed| (DcError::new(E_DC_PROFILE), c);
    let Ok(v) = cbor::decode(bytes) else {
        return Err(bad(Claimed::default()));
    };
    // best-effort claims
    let mut claimed = Claimed::default();
    if let Some(m) = v.as_map() {
        for (k, val) in m {
            match (k.as_uint(), val) {
                (Some(1), Value::Text(s)) => claimed.nick = Some(s.clone()),
                (Some(2), b) => claimed.id = b.as_bytes_n::<32>(),
                _ => {}
            }
        }
    }
    let Ok(f) = cbor::umap_fields(&v, &[0, 1, 2, 3, 4, 5, 6], &[]) else {
        return Err(bad(claimed));
    };
    let nick = match f[&1] {
        Value::Text(s) if nick_ok(s) => s.clone(),
        _ => return Err(bad(claimed)),
    };
    let (Some(1), Some(id), Some(ed_pk), Some(ml), Some(created_at), Some(sig)) = (
        f[&0].as_uint(),
        f[&2].as_bytes_n::<32>(),
        f[&3].as_bytes_n::<32>(),
        f[&4].as_bytes().filter(|b| b.len() == MLDSA_PK_LEN),
        f[&5].as_uint(),
        HybridSig::from_value(f[&6]),
    ) else {
        return Err(bad(claimed));
    };
    let keys = SigKeys {
        ed_pk,
        mldsa_pk: ml.to_vec(),
    };
    if identity_id(&keys.ed_pk, &keys.mldsa_pk) != id {
        return Err(bad(claimed));
    }
    if !keys.verify(&profile_msg(chain_id, &nick, &id, &keys, created_at), &sig) {
        return Err((DcError::new(E_DC_SIG), claimed));
    }
    Ok(Profile {
        nick,
        id,
        keys,
        created_at,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sign_verify_and_reject() {
        let c = [5u8; 32];
        let p = Party::from_seed(&[1; 32]);
        let r = profile_sign(&c, &p, "alice_1", 1_765_600_000).unwrap();
        let v = profile_verify(&c, &r).unwrap();
        assert_eq!((v.nick.as_str(), v.id), ("alice_1", p.id()));
        // other chain → signature fails
        assert_eq!(profile_verify(&[6; 32], &r).unwrap_err().0.code, E_DC_SIG);
        // flipped byte in the ML-DSA signature
        let mut f = r.clone();
        let n = f.len();
        f[n - 10] ^= 1;
        let (e, cl) = profile_verify(&c, &f).unwrap_err();
        assert_eq!(e.code, E_DC_SIG);
        assert_eq!(cl.nick.as_deref(), Some("alice_1"));
        for n in [
            "Al",
            "ab",
            "1abc",
            "alice!",
            "аlice",
            "a\u{202e}bc",
            &"a".repeat(33),
        ] {
            assert!(!nick_ok(n), "{n}");
            assert_eq!(profile_sign(&c, &p, n, 0).unwrap_err().code, E_DC_PROFILE);
        }
        assert!(nick_ok("abc") && nick_ok(&"a".repeat(32)));
        assert_eq!(
            profile_verify(&c, b"\x00").unwrap_err().0.code,
            E_DC_PROFILE
        );
    }
}
