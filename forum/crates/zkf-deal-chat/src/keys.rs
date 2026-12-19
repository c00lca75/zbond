//! Party keys (§1.1), hybrid signatures, the signed KEM address `AddrCert` (§1.1a) and the hybrid KEM
//! combiner (§2.1).

use crate::cbor::{self, Value};
use crate::error::{err, DcError, Result, E_DC_FORMAT, E_DC_KEM, E_DC_PEER, E_DC_SIG};
use crate::prim::{h, kdf, key_commit};
use ml_dsa::{EncodedVerifyingKey, MlDsa87, Signature, VerifyingKey};
use ml_kem::{Decapsulate, KeyExport, MlKem1024};
use zeroize::Zeroizing;

pub const ED_PK_LEN: usize = 32;
pub const ED_SIG_LEN: usize = 64;
pub const MLDSA_PK_LEN: usize = 2592;
pub const MLDSA_SIG_LEN: usize = 4627;
/// `ed_sig ‖ mldsa_sig`.
pub const HYBRID_SIG_LEN: usize = ED_SIG_LEN + MLDSA_SIG_LEN;
pub const EK_LEN: usize = 1568;
pub const CT_M_LEN: usize = 1568;
pub const X_PK_LEN: usize = 32;

/// `ID = H("ZKF_Identity_v1", ed_pk ‖ mldsa_pk)`.
pub fn identity_id(ed_pk: &[u8], mldsa_pk: &[u8]) -> [u8; 32] {
    h("ZKF_Identity_v1", &[ed_pk, mldsa_pk])
}

/// A hybrid signature `[Ed25519, ML-DSA-87]`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HybridSig {
    pub ed: [u8; ED_SIG_LEN],
    pub mldsa: Vec<u8>,
}

impl HybridSig {
    /// CBOR form used inside maps: `[bstr .size 64, bstr .size 4627]`.
    pub(crate) fn to_value(&self) -> Value {
        Value::Array(vec![Value::bytes(&self.ed), Value::bytes(&self.mldsa)])
    }
    pub(crate) fn from_value(v: &Value) -> Option<HybridSig> {
        let a = v.as_array()?;
        if a.len() != 2 {
            return None;
        }
        let ed = a[0].as_bytes_n::<ED_SIG_LEN>()?;
        let ml = a[1].as_bytes()?;
        if ml.len() != MLDSA_SIG_LEN {
            return None;
        }
        Some(HybridSig {
            ed,
            mldsa: ml.to_vec(),
        })
    }
    /// Raw form `ed_sig (64) ‖ mldsa_sig (4627)` (message plaintext, §4.2).
    pub(crate) fn to_raw(&self) -> Vec<u8> {
        let mut v = Vec::with_capacity(HYBRID_SIG_LEN);
        v.extend_from_slice(&self.ed);
        v.extend_from_slice(&self.mldsa);
        v
    }
    pub(crate) fn from_raw(b: &[u8]) -> Option<HybridSig> {
        if b.len() != HYBRID_SIG_LEN {
            return None;
        }
        let mut ed = [0u8; ED_SIG_LEN];
        ed.copy_from_slice(&b[..ED_SIG_LEN]);
        Some(HybridSig {
            ed,
            mldsa: b[ED_SIG_LEN..].to_vec(),
        })
    }
}

/// Public signing keys of a party.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SigKeys {
    pub ed_pk: [u8; 32],
    pub mldsa_pk: Vec<u8>,
}

impl SigKeys {
    pub fn id(&self) -> [u8; 32] {
        identity_id(&self.ed_pk, &self.mldsa_pk)
    }

    /// `HybridSig` is valid only if both signatures are valid. Never panics on malformed keys.
    pub fn verify(&self, msg: &[u8], sig: &HybridSig) -> bool {
        verify_ed25519(&self.ed_pk, msg, &sig.ed) && verify_mldsa87(&self.mldsa_pk, msg, &sig.mldsa)
    }
}

fn verify_ed25519(pk: &[u8; 32], msg: &[u8], sig: &[u8; 64]) -> bool {
    let Ok(vk) = ed25519_dalek::VerifyingKey::from_bytes(pk) else {
        return false;
    };
    let sig = ed25519_dalek::Signature::from_bytes(sig);
    vk.verify_strict(msg, &sig).is_ok()
}

fn verify_mldsa87(pk: &[u8], msg: &[u8], sig: &[u8]) -> bool {
    use ml_dsa::signature::Verifier;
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

/// Public part of a party: signing keys and KEM address `addr = (ek, x_pk)`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PartyPublic {
    pub sig: SigKeys,
    pub ek: Vec<u8>,
    pub x_pk: [u8; 32],
}

impl PartyPublic {
    pub fn id(&self) -> [u8; 32] {
        self.sig.id()
    }
}

/// A party's secret keys (§1.1). Derived deterministically from a 32-byte seed (demo / vectors).
pub struct Party {
    ed: ed25519_dalek::SigningKey,
    ml: ml_dsa::SigningKey<MlDsa87>,
    dk: ml_kem::DecapsulationKey<MlKem1024>,
    x_sk: x25519_dalek::StaticSecret,
    public: PartyPublic,
}

impl Party {
    pub fn from_seed(seed: &[u8; 32]) -> Party {
        let ed_sk = Zeroizing::new(kdf("ZKF dc v1 ed25519", &[seed]));
        let ml_xi = Zeroizing::new(kdf("ZKF dc v1 mldsa87", &[seed]));
        let mut dz = Zeroizing::new([0u8; 64]);
        dz[..32].copy_from_slice(&kdf("ZKF dc v1 mlkem d", &[seed]));
        dz[32..].copy_from_slice(&kdf("ZKF dc v1 mlkem z", &[seed]));
        let x_sk = Zeroizing::new(kdf("ZKF dc v1 x25519", &[seed]));

        let ed = ed25519_dalek::SigningKey::from_bytes(&ed_sk);
        let ml = ml_dsa::SigningKey::<MlDsa87>::from_seed(&(*ml_xi).into());
        let dk = ml_kem::DecapsulationKey::<MlKem1024>::from_seed((*dz).into());
        let x_sk = x25519_dalek::StaticSecret::from(*x_sk);

        let ed_pk = ed.verifying_key().to_bytes();
        let mldsa_pk = {
            use ml_dsa::signature::Keypair;
            ml.verifying_key().encode().to_vec()
        };
        let ek = dk.encapsulation_key().to_bytes().to_vec();
        let x_pk = x25519_dalek::PublicKey::from(&x_sk).to_bytes();
        Party {
            ed,
            ml,
            dk,
            x_sk,
            public: PartyPublic {
                sig: SigKeys { ed_pk, mldsa_pk },
                ek,
                x_pk,
            },
        }
    }

    pub fn public(&self) -> &PartyPublic {
        &self.public
    }
    pub fn id(&self) -> [u8; 32] {
        self.public.id()
    }

    /// Deterministic hybrid signature (Ed25519 RFC 8032; ML-DSA-87 pure, ctx = "", deterministic).
    pub fn sign(&self, msg: &[u8]) -> HybridSig {
        use ed25519_dalek::Signer as _;
        use ml_dsa::signature::Signer as _;
        let ed = self.ed.sign(msg).to_bytes();
        let mldsa = self.ml.sign(msg).encode().to_vec();
        HybridSig { ed, mldsa }
    }

    /// `ss_m = ML-KEM.Decaps(dk, ct_m)`, `ss_x = X25519(x_sk, epk)`; `ss_x = 0` → `E_DC_KEM`.
    pub(crate) fn kem_shared(&self, ct_m: &[u8], epk: &[u8; 32]) -> Result<SharedSecrets> {
        let ct = ml_kem::Ciphertext::<MlKem1024>::try_from(ct_m)
            .map_err(|_| DcError::new(E_DC_FORMAT))?;
        let ss_m: [u8; 32] = self.dk.decapsulate(&ct).into();
        let ss_x = self
            .x_sk
            .diffie_hellman(&x25519_dalek::PublicKey::from(*epk))
            .to_bytes();
        if ss_x == [0u8; 32] {
            return err(E_DC_KEM);
        }
        Ok((Zeroizing::new(ss_m), Zeroizing::new(ss_x)))
    }
}

/// `(ss_m, ss_x)`.
pub(crate) type SharedSecrets = (Zeroizing<[u8; 32]>, Zeroizing<[u8; 32]>);

/// Result of the hybrid KEM (§2.1).
pub(crate) struct KemOut {
    pub ct_m: Vec<u8>,
    pub epk: [u8; 32],
    pub k: Zeroizing<[u8; 32]>,
    pub kc: [u8; 32],
}

/// `k = KDF("ZKF v2 kem", ss_m ‖ ss_x ‖ ct_m ‖ epk ‖ ek ‖ x_pk)`.
pub(crate) fn kem_combine(
    ss_m: &[u8; 32],
    ss_x: &[u8; 32],
    ct_m: &[u8],
    epk: &[u8; 32],
    ek: &[u8],
    x_pk: &[u8; 32],
) -> Zeroizing<[u8; 32]> {
    Zeroizing::new(kdf("ZKF v2 kem", &[ss_m, ss_x, ct_m, epk, ek, x_pk]))
}

/// Sender side of the hybrid KEM to `(ek, x_pk)` with a given `rseed` (§2.1).
pub(crate) fn kem_encaps(ek: &[u8], x_pk: &[u8; 32], rseed: &[u8; 32]) -> Result<KemOut> {
    let m = Zeroizing::new(kdf("ZKF dc v1 rseed", &[rseed, &[0x30]]));
    let esk = Zeroizing::new(kdf("ZKF dc v1 rseed", &[rseed, &[0x31]]));
    let key = ml_kem::Key::<ml_kem::EncapsulationKey<MlKem1024>>::try_from(ek)
        .map_err(|_| DcError::new(E_DC_FORMAT))?;
    let ekk =
        ml_kem::EncapsulationKey::<MlKem1024>::new(&key).map_err(|_| DcError::new(E_DC_FORMAT))?;
    let (ct, ss_m) = ekk.encapsulate_deterministic(&(*m).into());
    let ss_m: Zeroizing<[u8; 32]> = Zeroizing::new(ss_m.into());
    let esk = x25519_dalek::StaticSecret::from(*esk);
    let epk = x25519_dalek::PublicKey::from(&esk).to_bytes();
    let ss_x = Zeroizing::new(
        esk.diffie_hellman(&x25519_dalek::PublicKey::from(*x_pk))
            .to_bytes(),
    );
    if *ss_x == [0u8; 32] {
        return err(E_DC_KEM);
    }
    let ct_m = ct.to_vec();
    let k = kem_combine(&ss_m, &ss_x, &ct_m, &epk, ek, x_pk);
    let kc = key_commit(&k);
    Ok(KemOut { ct_m, epk, k, kc })
}

/// Checks that `ek` is a well-formed ML-KEM-1024 encapsulation key (FIPS 203 modulus check).
fn ek_valid(ek: &[u8]) -> bool {
    match ml_kem::Key::<ml_kem::EncapsulationKey<MlKem1024>>::try_from(ek) {
        Ok(key) => ml_kem::EncapsulationKey::<MlKem1024>::new(&key).is_ok(),
        Err(_) => false,
    }
}

fn addr_msg(chain_id: &[u8; 32], id: &[u8; 32], ek: &[u8], x_pk: &[u8; 32]) -> [u8; 32] {
    h("ZKF_DcAddr_v1", &[chain_id, id, ek, x_pk])
}

/// `AddrCert = canonical({0: ID, 1: ed_pk, 2: mldsa_pk, 3: ek, 4: x_pk, 5: HybridSig(addr_msg)})` (§1.1a).
pub fn addr_cert(chain_id: &[u8; 32], party: &Party) -> Vec<u8> {
    let p = party.public();
    let id = p.id();
    let sig = party.sign(&addr_msg(chain_id, &id, &p.ek, &p.x_pk));
    cbor::encode(&Value::umap(vec![
        (0, Value::bytes(&id)),
        (1, Value::bytes(&p.sig.ed_pk)),
        (2, Value::bytes(&p.sig.mldsa_pk)),
        (3, Value::bytes(&p.ek)),
        (4, Value::bytes(&p.x_pk)),
        (5, sig.to_value()),
    ]))
}

/// Verifies an `AddrCert` for the expected party `expected_id`.
/// Order: `E_DC_FORMAT` (canonical CBOR, keys 0..5, lengths, ek well-formed) → `E_DC_PEER`
/// (`c[0] == expected` and `ID(ed_pk, mldsa_pk) == expected`) → `E_DC_SIG`.
pub fn verify_addr_cert(
    chain_id: &[u8; 32],
    bytes: &[u8],
    expected_id: &[u8; 32],
) -> Result<PartyPublic> {
    let v = cbor::decode(bytes)?;
    let f = cbor::umap_fields(&v, &[0, 1, 2, 3, 4, 5], &[])?;
    let fmt = || DcError::new(E_DC_FORMAT);
    let id = f[&0].as_bytes_n::<32>().ok_or_else(fmt)?;
    let ed_pk = f[&1].as_bytes_n::<32>().ok_or_else(fmt)?;
    let mldsa_pk = f[&2]
        .as_bytes()
        .filter(|b| b.len() == MLDSA_PK_LEN)
        .ok_or_else(fmt)?
        .to_vec();
    let ek = f[&3]
        .as_bytes()
        .filter(|b| b.len() == EK_LEN)
        .ok_or_else(fmt)?
        .to_vec();
    let x_pk = f[&4].as_bytes_n::<32>().ok_or_else(fmt)?;
    let sig = HybridSig::from_value(f[&5]).ok_or_else(fmt)?;
    // SPEC-AMBIGUITY: §1.1a lists only lengths; an ek failing the FIPS 203 modulus check is treated
    // as E_DC_FORMAT here (it could never be encapsulated to).
    if !ek_valid(&ek) {
        return err(E_DC_FORMAT);
    }
    let keys = SigKeys { ed_pk, mldsa_pk };
    if id != *expected_id || keys.id() != *expected_id {
        return err(E_DC_PEER);
    }
    if !keys.verify(&addr_msg(chain_id, &id, &ek, &x_pk), &sig) {
        return err(E_DC_SIG);
    }
    Ok(PartyPublic {
        sig: keys,
        ek,
        x_pk,
    })
}

/// Validates a peer KEM address handed to the API directly.
pub(crate) fn check_addr(p: &PartyPublic) -> Result<()> {
    if p.ek.len() != EK_LEN || !ek_valid(&p.ek) || p.sig.mldsa_pk.len() != MLDSA_PK_LEN {
        return err(E_DC_FORMAT);
    }
    Ok(())
}

/// `(ct_m, epk, k, kc)`.
pub type KemTestOut = (Vec<u8>, [u8; 32], [u8; 32], [u8; 32]);

/// Test hook for the KEM vector: `(ct_m, epk, k, kc)` of the hybrid KEM with a given `rseed`.
#[doc(hidden)]
pub fn kem_encaps_for_test(ek: &[u8], x_pk: &[u8; 32], rseed: &[u8; 32]) -> Result<KemTestOut> {
    let o = kem_encaps(ek, x_pk, rseed)?;
    Ok((o.ct_m, o.epk, *o.k, o.kc))
}
