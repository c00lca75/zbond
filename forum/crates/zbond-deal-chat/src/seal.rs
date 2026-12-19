//! Sealing a short secret to a party's KEM address (D-84, `docs/architecture/53-…`): the same hybrid KEM
//! (ML-KEM-1024 + X25519, §2.1) and committing AEAD (ChaCha20-Poly1305 + `kc`) as the disclosure to a juror (§6),
//! with a caller-chosen KDF context and associated data. Nothing new: `kem_encaps` / `kem_shared` / `kem_combine`,
//! `KDF`, `aead_seal` are the DC-1 primitives.
//!
//! `sealed = ct_m (1568) ‖ epk (32) ‖ kc (32) ‖ AEAD(k_s, ad ‖ kc, pt)` with
//! `k_s = KDF(ctx, k ‖ H("ZKF_SealAd_v1", ad))`, `kc = MAC(k, "ZKF v2 key commit")`.
//! The opener recomputes `k` and rejects a ciphertext whose `kc` does not match before the AEAD.

use zeroize::Zeroizing;

use crate::error::{err, Result, E_DC_FORMAT, E_DC_KEM};
use crate::keys::{check_addr, kem_combine, kem_encaps, Party, PartyPublic, CT_M_LEN, EK_LEN};
use crate::prim::{aead_open, aead_seal, ct_eq, h, kdf, key_commit};

/// `ct_m ‖ epk ‖ kc` + the AEAD tag: the sealed length is `SEAL_OVERHEAD + |pt|`.
pub const SEAL_OVERHEAD: usize = CT_M_LEN + 32 + 32 + 16;

fn seal_key(ctx: &str, k: &[u8; 32], ad: &[u8]) -> Zeroizing<[u8; 32]> {
    Zeroizing::new(kdf(ctx, &[&k[..], &h("ZKF_SealAd_v1", &[ad])]))
}

fn full_ad(ad: &[u8], kc: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(ad.len() + 32);
    v.extend_from_slice(ad);
    v.extend_from_slice(kc);
    v
}

/// Seals `pt` to the KEM address `(ek, x_pk)`. `ctx` is a fixed BLAKE3 KDF context string of the caller's
/// protocol; `ad` binds the ciphertext to its use (it is not sent). `rseed` must be fresh randomness (it
/// determines the ML-KEM message and the X25519 ephemeral key).
pub fn seal_to(
    ek: &[u8],
    x_pk: &[u8; 32],
    ctx: &str,
    ad: &[u8],
    pt: &[u8],
    rseed: &[u8; 32],
) -> Result<Vec<u8>> {
    if ek.len() != EK_LEN {
        return err(E_DC_FORMAT);
    }
    let kem = kem_encaps(ek, x_pk, rseed)?;
    let ks = seal_key(ctx, &kem.k, ad);
    let blob = aead_seal(&ks, &full_ad(ad, &kem.kc), pt);
    let mut out = Vec::with_capacity(SEAL_OVERHEAD + pt.len());
    out.extend_from_slice(&kem.ct_m);
    out.extend_from_slice(&kem.epk);
    out.extend_from_slice(&kem.kc);
    out.extend_from_slice(&blob);
    Ok(out)
}

/// [`seal_to`] a verified party address (the ML-KEM key is checked to be well-formed first, FIPS 203).
pub fn seal_to_party(
    to: &PartyPublic,
    ctx: &str,
    ad: &[u8],
    pt: &[u8],
    rseed: &[u8; 32],
) -> Result<Vec<u8>> {
    check_addr(to)?;
    seal_to(&to.ek, &to.x_pk, ctx, ad, pt, rseed)
}

impl Party {
    /// Opens a [`seal_to`] ciphertext addressed to this party with the same `ctx` and `ad`.
    /// `E_DC_FORMAT` (too short), `E_DC_KEM` (`kc` mismatch: wrong recipient or tampered KEM part),
    /// `E_DC_AEAD` (wrong `ad` / `ctx` or tampered body).
    pub fn open_sealed(&self, ctx: &str, ad: &[u8], sealed: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
        if sealed.len() < SEAL_OVERHEAD {
            return err(E_DC_FORMAT);
        }
        let ct_m = &sealed[..CT_M_LEN];
        let mut epk = [0u8; 32];
        epk.copy_from_slice(&sealed[CT_M_LEN..CT_M_LEN + 32]);
        let kc = &sealed[CT_M_LEN + 32..CT_M_LEN + 64];
        let p = self.public();
        let (ss_m, ss_x) = self.kem_shared(ct_m, &epk)?;
        let k = kem_combine(&ss_m, &ss_x, ct_m, &epk, &p.ek, &p.x_pk);
        if !ct_eq(&key_commit(&k), kc) {
            return err(E_DC_KEM);
        }
        let ks = seal_key(ctx, &k, ad);
        Ok(Zeroizing::new(aead_open(
            &ks,
            &full_ad(ad, kc),
            &sealed[CT_M_LEN + 64..],
        )?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seal_roundtrip_and_refusals() {
        let a = Party::from_seed(&[1; 32]);
        let b = Party::from_seed(&[2; 32]);
        let ct = seal_to_party(a.public(), "ZKF test seal", b"ad", b"secret", &[9; 32]).unwrap();
        assert_eq!(ct.len(), SEAL_OVERHEAD + 6);
        assert_eq!(
            &a.open_sealed("ZKF test seal", b"ad", &ct).unwrap()[..],
            b"secret"
        );
        // wrong recipient: kc does not match
        assert_eq!(
            b.open_sealed("ZKF test seal", b"ad", &ct).unwrap_err().code,
            E_DC_KEM
        );
        // wrong ad / ctx: AEAD fails
        assert!(a.open_sealed("ZKF test seal", b"ae", &ct).is_err());
        assert!(a.open_sealed("ZBOND other", b"ad", &ct).is_err());
        // tampered body / KEM part
        let mut t = ct.clone();
        *t.last_mut().unwrap() ^= 1;
        assert!(a.open_sealed("ZKF test seal", b"ad", &t).is_err());
        let mut t = ct.clone();
        t[CT_M_LEN + 40] ^= 1;
        assert!(a.open_sealed("ZKF test seal", b"ad", &t).is_err());
        assert_eq!(
            a.open_sealed("ZKF test seal", b"ad", &ct[..10])
                .unwrap_err()
                .code,
            E_DC_FORMAT
        );
    }
}
