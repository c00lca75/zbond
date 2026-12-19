//! Hybrid envelope signature (§4.1): Ed25519 and ML-DSA-87 over `H("ZKF_SliceSig_v1", MsgId)`;
//! valid only if both are valid. Keys come from `State.ids[author]`, or from the body for
//! `IdRegister`. This is a separate node step before `apply_msg`.

use crate::hash::h;
use crate::state::{State, MLDSA_PK_LEN};
use crate::stf::{Envelope, T_ID_REGISTER};

pub const ED_SIG_LEN: usize = 64;
pub const MLDSA_SIG_LEN: usize = 4627;

/// The 32-byte message both schemes sign.
pub fn sig_message(msg_id: &[u8; 32]) -> [u8; 32] {
    h("ZKF_SliceSig_v1", msg_id)
}

fn keys_for(state: &State, env: &Envelope) -> Option<([u8; 32], Vec<u8>)> {
    if env.typ == T_ID_REGISTER {
        let m = env.body.as_map()?;
        let mut ed = None;
        let mut ml = None;
        for (k, v) in m {
            match k.as_uint()? {
                0 => ed = v.as_bytes_n::<32>(),
                1 => ml = v.as_bytes().map(|b| b.to_vec()),
                _ => {}
            }
        }
        Some((ed?, ml?))
    } else {
        state.ids.get(&env.author).cloned()
    }
}

pub fn verify_ed25519(pk: &[u8; 32], msg: &[u8], sig: &[u8]) -> bool {
    let Ok(vk) = ed25519_dalek::VerifyingKey::from_bytes(pk) else {
        return false;
    };
    let Ok(sig) = ed25519_dalek::Signature::from_slice(sig) else {
        return false;
    };
    vk.verify_strict(msg, &sig).is_ok()
}

// SPEC-AMBIGUITY: the spec does not say which ML-DSA variant/context; we use pure ML-DSA-87
// (FIPS 204 ML-DSA.Verify) with an empty context string.
#[cfg(feature = "pq-sig")]
pub fn verify_mldsa87(pk: &[u8], msg: &[u8], sig: &[u8]) -> bool {
    use ml_dsa::signature::Verifier;
    use ml_dsa::{EncodedVerifyingKey, MlDsa87, Signature, VerifyingKey};
    if pk.len() != MLDSA_PK_LEN || sig.len() != MLDSA_SIG_LEN {
        return false;
    }
    let Ok(enc) = EncodedVerifyingKey::<MlDsa87>::try_from(pk) else {
        return false;
    };
    let vk = VerifyingKey::<MlDsa87>::decode(&enc);
    let Ok(s) = Signature::<MlDsa87>::try_from(sig) else {
        return false;
    };
    vk.verify(msg, &s).is_ok()
}

#[cfg(not(feature = "pq-sig"))]
pub fn verify_mldsa87(_pk: &[u8], _msg: &[u8], _sig: &[u8]) -> bool {
    // Without the `pq-sig` feature the hybrid signature can never be valid (fail closed).
    let _ = MLDSA_PK_LEN;
    false
}

/// Verifies the hybrid signature of an encoded envelope. `false` on any decode problem.
pub fn verify_envelope_sig(state: &State, chain_id: &[u8; 32], env_cbor: &[u8]) -> bool {
    let Ok(env) = Envelope::from_cbor(env_cbor) else {
        return false;
    };
    if env.ed_sig.len() != ED_SIG_LEN || env.mldsa_sig.len() != MLDSA_SIG_LEN {
        return false;
    }
    let Some((ed, ml)) = keys_for(state, &env) else {
        return false;
    };
    let m = sig_message(&env.msg_id(chain_id));
    verify_ed25519(&ed, &m, &env.ed_sig) && verify_mldsa87(&ml, &m, &env.mldsa_sig)
}

/// Test/demo signer key pair (deterministic from seeds).
#[cfg(feature = "pq-sig")]
pub struct HybridKey {
    pub ed: ed25519_dalek::SigningKey,
    pub ml: ml_dsa::SigningKey<ml_dsa::MlDsa87>,
}

#[cfg(feature = "pq-sig")]
impl HybridKey {
    pub fn from_seeds(ed_seed: [u8; 32], ml_seed: [u8; 32]) -> HybridKey {
        let ml = ml_dsa::SigningKey::<ml_dsa::MlDsa87>::from_seed(&ml_seed.into());
        HybridKey {
            ed: ed25519_dalek::SigningKey::from_bytes(&ed_seed),
            ml,
        }
    }
    pub fn ed_pk(&self) -> [u8; 32] {
        self.ed.verifying_key().to_bytes()
    }
    pub fn mldsa_pk(&self) -> Vec<u8> {
        use ml_dsa::signature::Keypair;
        self.ml.verifying_key().encode().to_vec()
    }
    pub fn id(&self) -> [u8; 32] {
        crate::state::identity_id(&self.ed_pk(), &self.mldsa_pk())
    }
    /// Fills both signatures of `env`.
    pub fn sign(&self, chain_id: &[u8; 32], env: &mut Envelope) {
        use ed25519_dalek::Signer as _;
        use ml_dsa::signature::Signer as _;
        let m = sig_message(&env.msg_id(chain_id));
        env.ed_sig = self.ed.sign(&m).to_bytes().to_vec();
        env.mldsa_sig = self.ml.sign(&m).encode().to_vec();
    }
}

#[cfg(all(test, feature = "pq-sig"))]
mod tests {
    use super::*;
    use crate::cbor::Value;
    use crate::stf::unsigned_envelope;

    #[test]
    fn hybrid_roundtrip() {
        let k = HybridKey::from_seeds([7; 32], [9; 32]);
        assert_eq!(k.mldsa_pk().len(), MLDSA_PK_LEN);
        let st = State {
            ids: [(k.id(), (k.ed_pk(), k.mldsa_pk()))].into_iter().collect(),
            ..crate::test_support::empty_state()
        };
        let cid = [3u8; 32];
        let mut env = unsigned_envelope(
            0x0100,
            k.id(),
            Value::umap(vec![(0, Value::bytes(&[1; 32]))]),
        );
        k.sign(&cid, &mut env);
        assert_eq!(env.mldsa_sig.len(), MLDSA_SIG_LEN);
        assert!(verify_envelope_sig(&st, &cid, &env.to_cbor()));
        assert!(!verify_envelope_sig(&st, &[4u8; 32], &env.to_cbor()));
        let mut bad = env.clone();
        bad.mldsa_sig[10] ^= 1;
        assert!(!verify_envelope_sig(&st, &cid, &bad.to_cbor()));
        let mut bad = env.clone();
        bad.ed_sig[10] ^= 1;
        assert!(!verify_envelope_sig(&st, &cid, &bad.to_cbor()));
        // IdRegister: keys from the body
        let mut reg = unsigned_envelope(
            0x0002,
            k.id(),
            Value::umap(vec![
                (0, Value::bytes(&k.ed_pk())),
                (1, Value::bytes(&k.mldsa_pk())),
            ]),
        );
        k.sign(&cid, &mut reg);
        assert!(verify_envelope_sig(
            &crate::test_support::empty_state(),
            &cid,
            &reg.to_cbor()
        ));
    }
}
