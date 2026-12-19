//! Session opening `Handshake` (§2). Only the buyer (role 0) opens a session.

use crate::cbor::{self, Value};
use crate::error::*;
use crate::keys::{
    check_addr, kem_combine, kem_encaps, HybridSig, Party, PartyPublic, SigKeys, CT_M_LEN,
    MLDSA_PK_LEN,
};
use crate::prim::{aead_open, aead_seal, ct_eq, h, kdf, key_commit};
use crate::session::Session;
use zeroize::Zeroizing;

/// Minimum handshake length: `1 + 1568 + 32 + 32 + 16`.
pub const HS_MIN_LEN: usize = 1 + CT_M_LEN + 32 + 32 + 16;

#[allow(clippy::too_many_arguments)]
fn transcript(
    chain_id: &[u8; 32],
    deal32: &[u8; 32],
    ct_m: &[u8],
    epk: &[u8; 32],
    ek_s: &[u8],
    x_pk_s: &[u8; 32],
    id_s: &[u8; 32],
    id_b: &[u8; 32],
) -> [u8; 32] {
    h(
        "ZKF_DcHsTr_v1",
        &[chain_id, deal32, ct_m, epk, ek_s, x_pk_s, id_s, id_b],
    )
}

fn hs_ad(ct_m: &[u8], epk: &[u8; 32], kc: &[u8; 32]) -> Vec<u8> {
    let mut ad = Vec::with_capacity(10 + ct_m.len() + 64);
    ad.extend_from_slice(b"ZKF-DC1-HS");
    ad.extend_from_slice(ct_m);
    ad.extend_from_slice(epk);
    ad.extend_from_slice(kc);
    ad
}

fn root(k: &[u8; 32], t: &[u8; 32], deal32: &[u8; 32]) -> [u8; 32] {
    kdf("ZKF v1 deal root", &[k, t, deal32])
}

/// Buyer side (§2.1). `seller` must come from a verified [`crate::verify_addr_cert`] (or the
/// on-chain `KeyBundle`) for the seller of `deal32`. Returns the handshake bytes and the session.
pub fn handshake_send(
    chain_id: &[u8; 32],
    deal32: &[u8; 32],
    buyer: &Party,
    seller: &PartyPublic,
    rseed: &[u8; 32],
) -> Result<(Vec<u8>, Session)> {
    check_addr(seller)?;
    let kem = kem_encaps(&seller.ek, &seller.x_pk, rseed)?;
    let id_b = buyer.id();
    let id_s = seller.id();
    let t = transcript(
        chain_id,
        deal32,
        &kem.ct_m,
        &kem.epk,
        &seller.ek,
        &seller.x_pk,
        &id_s,
        &id_b,
    );
    let k_root = Zeroizing::new(root(&kem.k, &t, deal32));
    let bp = buyer.public();
    let sig = buyer.sign(&h("ZKF_DcHsSig_v1", &[&t]));
    let inner = Zeroizing::new(cbor::encode(&Value::umap(vec![
        (0, Value::bytes(deal32)),
        (1, Value::Uint(0)),
        (2, Value::bytes(&id_b)),
        (3, Value::bytes(&bp.sig.ed_pk)),
        (4, Value::bytes(&bp.sig.mldsa_pk)),
        (5, Value::Uint(0)),
        (6, sig.to_value()),
    ])));
    let ct = aead_seal(&kem.k, &hs_ad(&kem.ct_m, &kem.epk, &kem.kc), &inner);
    let mut out = Vec::with_capacity(1 + CT_M_LEN + 64 + ct.len());
    out.push(0x01);
    out.extend_from_slice(&kem.ct_m);
    out.extend_from_slice(&kem.epk);
    out.extend_from_slice(&kem.kc);
    out.extend_from_slice(&ct);
    let s = Session::new(
        *chain_id,
        *deal32,
        0,
        *k_root,
        [bp.sig.clone(), seller.sig.clone()],
    );
    Ok((out, s))
}

/// Seller side (§2.2).
///
/// * `buyer_of(deal32)` returns the buyer `ID` of a deal in which I am the seller (`None` otherwise).
/// * `has_session(deal32)` tells whether a session for that deal already exists (`E_DC_DUP`).
pub fn handshake_recv(
    chain_id: &[u8; 32],
    seller: &Party,
    bytes: &[u8],
    buyer_of: &impl Fn(&[u8; 32]) -> Option<[u8; 32]>,
    has_session: &impl Fn(&[u8; 32]) -> bool,
) -> Result<Session> {
    // 1. format
    if bytes.len() < HS_MIN_LEN || bytes[0] != 0x01 {
        return err(E_DC_FORMAT);
    }
    let ct_m = &bytes[1..1 + CT_M_LEN];
    let mut epk = [0u8; 32];
    epk.copy_from_slice(&bytes[1 + CT_M_LEN..1 + CT_M_LEN + 32]);
    let mut kc = [0u8; 32];
    kc.copy_from_slice(&bytes[1 + CT_M_LEN + 32..1 + CT_M_LEN + 64]);
    let ct = &bytes[1 + CT_M_LEN + 64..];
    // 2–3. KEM and key commitment
    let sp = seller.public();
    let (ss_m, ss_x) = seller.kem_shared(ct_m, &epk)?;
    let k = kem_combine(&ss_m, &ss_x, ct_m, &epk, &sp.ek, &sp.x_pk);
    if !ct_eq(&key_commit(&k), &kc) {
        return err(E_DC_KEM);
    }
    // 4. AEAD and inner
    let inner = Zeroizing::new(aead_open(&k, &hs_ad(ct_m, &epk, &kc), ct)?);
    let v = cbor::decode(&inner)?;
    let f = cbor::umap_fields(&v, &[0, 1, 2, 3, 4, 5, 6], &[])?;
    let fmt = || DcError::new(E_DC_FORMAT);
    let deal32 = f[&0].as_bytes_n::<32>().ok_or_else(fmt)?;
    let role = f[&1].as_uint().ok_or_else(fmt)?;
    let id_b = f[&2].as_bytes_n::<32>().ok_or_else(fmt)?;
    let ed_pk = f[&3].as_bytes_n::<32>().ok_or_else(fmt)?;
    let mldsa_pk = f[&4]
        .as_bytes()
        .filter(|b| b.len() == MLDSA_PK_LEN)
        .ok_or_else(fmt)?
        .to_vec();
    let dev = f[&5].as_uint().ok_or_else(fmt)?;
    let sig = HybridSig::from_value(f[&6]).ok_or_else(fmt)?;
    // 5. role, peer, dev
    if role != 0 {
        return err(E_DC_ROLE);
    }
    let buyer = SigKeys { ed_pk, mldsa_pk };
    match buyer_of(&deal32) {
        Some(expected) if expected == id_b && buyer.id() == id_b => {}
        _ => return err(E_DC_PEER),
    }
    if dev != 0 {
        return err(E_DC_FORMAT);
    }
    // 6. signature over the transcript
    let id_s = sp.id();
    let t = transcript(
        chain_id, &deal32, ct_m, &epk, &sp.ek, &sp.x_pk, &id_s, &id_b,
    );
    if !buyer.verify(&h("ZKF_DcHsSig_v1", &[&t]), &sig) {
        return err(E_DC_SIG);
    }
    // 7. duplicate
    if has_session(&deal32) {
        return err(E_DC_DUP);
    }
    // 8. session
    let k_root = Zeroizing::new(root(&k, &t, &deal32));
    Ok(Session::new(
        *chain_id,
        deal32,
        1,
        *k_root,
        [buyer, sp.sig.clone()],
    ))
}

/// An invitation (§2.2a): who opens which deal with me, read from a handshake **before** I added the deal. Returns
/// `(deal32, buyer ID)` only if the handshake is for me and fully valid for that buyer (KEM, key commitment, AEAD,
/// role, the buyer's ID = its keys, the hybrid signature over the transcript): a handshake naming somebody else's ID
/// is refused (`E_DC_PEER` / `E_DC_SIG`), so an invitation cannot be forged in another person's name. No session is
/// kept; accepting means adding the deal as its seller, after which the normal [`handshake_recv`] opens it.
pub fn handshake_peek(
    chain_id: &[u8; 32],
    seller: &Party,
    bytes: &[u8],
) -> Result<([u8; 32], [u8; 32])> {
    if bytes.len() < HS_MIN_LEN || bytes[0] != 0x01 {
        return err(E_DC_FORMAT);
    }
    let ct_m = &bytes[1..1 + CT_M_LEN];
    let mut epk = [0u8; 32];
    epk.copy_from_slice(&bytes[1 + CT_M_LEN..1 + CT_M_LEN + 32]);
    let mut kc = [0u8; 32];
    kc.copy_from_slice(&bytes[1 + CT_M_LEN + 32..1 + CT_M_LEN + 64]);
    let ct = &bytes[1 + CT_M_LEN + 64..];
    let sp = seller.public();
    let (ss_m, ss_x) = seller.kem_shared(ct_m, &epk)?;
    let k = kem_combine(&ss_m, &ss_x, ct_m, &epk, &sp.ek, &sp.x_pk);
    if !ct_eq(&key_commit(&k), &kc) {
        return err(E_DC_KEM);
    }
    let inner = Zeroizing::new(aead_open(&k, &hs_ad(ct_m, &epk, &kc), ct)?);
    let v = cbor::decode(&inner)?;
    let f = cbor::umap_fields(&v, &[0, 1, 2, 3, 4, 5, 6], &[])?;
    let fmt = || DcError::new(E_DC_FORMAT);
    let deal32 = f[&0].as_bytes_n::<32>().ok_or_else(fmt)?;
    let id_b = f[&2].as_bytes_n::<32>().ok_or_else(fmt)?;
    // the full check, as if the deal named this buyer; the session it would open is dropped
    handshake_recv(
        chain_id,
        seller,
        bytes,
        &|d: &[u8; 32]| (*d == deal32).then_some(id_b),
        &|_: &[u8; 32]| false,
    )?;
    Ok((deal32, id_b))
}
