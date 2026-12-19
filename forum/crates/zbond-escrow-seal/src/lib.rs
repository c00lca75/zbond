//! `zbond-escrow-seal` — the cryptographic core of D-84 (`docs/architecture/53-escrow-sealed-arbiter-seat.md`,
//! normative encodings in `docs/spec/state-transition/50-governance.md` §15 and `docs/spec/escrow/ES-1.md`).
//!
//! The escrow key is FROST(Pallas, BLAKE2b-512) 2-of-3 with seats 1 (buyer), 2 (seller), 3 (arbiter), generator
//! `G = GroupHash^P("z.cash:Orchard", "G")` (the RedPallas SpendAuth base, the group of reddsa's FROST). Seat 3 is
//! never held by anyone until a dispute:
//!
//! 1. **Two-dealer DKG** ([`Dealer`], [`Group`]): buyer and seller each pick `f_i(x) = a_i0 + a_i1·x`, publish a
//!    commitment `H(reveal)` first, then the reveal `C_i = ([a_i0]G, [a_i1]G)` with a Schnorr proof of knowledge of
//!    `a_i0` bound to the deal context; only then do they exchange `f_i(j)` privately. Share `s_j = f_1(j) + f_2(j)`,
//!    group key `Y = C_10 + C_20`, `Y_j = Σ_i C_i0 + j·C_i1`. A group key with odd ỹ is refused (Orchard): rerun.
//! 2. **Sub-sharing** ([`sub_share`]): dealer `i` splits `σ_i = f_i(3)` with `g_i(x) = σ_i + Σ_k b_ik·x^k` of degree
//!    `t − 1` into pieces `g_i(v + 1)` for validator seats `v = 0…n−1`; commitments `D_ik = [b_ik]G`, `k ≥ 1`, and
//!    `D_i0 := C_i0 + 3·C_i1` (derived, so a sub-sharing of anything but `f_i(3)` cannot verify).
//! 3. **Sealing** ([`seal_pieces`]): each piece is sealed to the seat's hybrid KEM address (ML-KEM-1024 + X25519,
//!    `zbond_deal_chat::seal`), bound by associated data to `(chain_id, setup_hash, dealer, seat)`.
//! 4. **Validator check** ([`validator_open`]): a seat opens its two pieces and checks them against `D_i`.
//! 5. **Release** ([`release_to_arbiter`]): after `ArbiterAssigned` (checked by the caller on its OWN replayed state)
//!    the seat re-seals its two pieces to the arbiter's KEM address, bound to the arbiter's ID.
//! 6. **Reconstruction** ([`arbiter_reconstruct`]): the arbiter opens the releases, keeps only pieces that verify,
//!    interpolates `σ_1`, `σ_2` from `t` of each, and checks `[σ_1 + σ_2]G = Y_3` before using `s_3`.
//!
//! No new primitive: Pallas (pasta_curves 0.5, as reddsa 0.5.2), BLAKE2b, the DC-1 seal. Secrets live in memory;
//! scalars are not zeroized by `pasta_curves` (noted for the audit, А-31).

#![forbid(unsafe_code)]

use ff::{Field, FromUniformBytes, PrimeField};
use group::{Group as _, GroupEncoding};
use pasta_curves::arithmetic::CurveExt;
pub use pasta_curves::pallas::{Point, Scalar};
use rand_core::{CryptoRng, RngCore};
use zbond_deal_chat::Party;
use zbond_gov_core::escrow::{EscBody, SEALED_PIECE_LEN};
use zeroize::Zeroizing;

pub type Id = [u8; 32];

/// BLAKE2b personalization of the escrow hash (same as `zbond_testnet::escrow::H_ESC_PERSONAL`).
pub const H_ESC_PERSONAL: &[u8; 14] = b"ZKF_EscrowH_v1";
pub const DOM_CTX: &str = "ZKF_EscrowSealedCtx_v1";
pub const DOM_COMMIT: &str = "ZKF_EscrowDkgCommit_v1";
pub const DOM_POK: &str = "ZKF_EscrowDkgPok_v1";
pub const DOM_NONCE: &str = "ZKF_EscrowDkgNonce_v1";
pub const DOM_TRANSCRIPT: &str = "ZKF_EscrowSealedDkg_v1";
/// KDF contexts of the two seals (BLAKE3 derive-key contexts, DC-1 `KDF`).
pub const KDF_SEAL: &str = "ZKF v1 escrow seal piece";
pub const KDF_RELEASE: &str = "ZKF v1 escrow release piece";
/// A seat's re-seal of its own pieces to its key of a later epoch (§15.15, D-93).
pub const KDF_ROTATE: &str = "ZKF v1 escrow rotate piece";
/// Seat of the sealed share.
pub const SEALED_SEAT: u64 = 3;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SealError {
    /// Malformed bytes (point / scalar not canonical, identity, wrong length or count).
    Form(String),
    /// A reveal does not match the commitment published before it.
    Commit,
    /// Schnorr proof of knowledge of `a_i0` does not verify.
    Pok,
    /// A share `f_i(j)` does not match `C_i0 + j·C_i1`.
    Share,
    /// Group key with odd ỹ: Orchard needs ỹ = 0, the DKG must be rerun with fresh polynomials.
    OddY,
    /// A sealed piece does not open (wrong recipient / tampered) — dealer, seat.
    Open { dealer: u8, seat: u64 },
    /// A piece opens but does not match the sub-sharing commitments — dealer, seat.
    BadPiece { dealer: u8, seat: u64 },
    /// Fewer than `t` valid pieces of a dealer.
    Threshold {
        dealer: u8,
        have: usize,
        need: usize,
    },
    /// Reconstructed `s_3` does not satisfy `[s_3]G = Y_3`.
    Y3,
}

impl std::fmt::Display for SealError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SealError::Form(s) => write!(f, "malformed: {s}"),
            SealError::Commit => f.write_str("reveal does not match the earlier commitment"),
            SealError::Pok => f.write_str("proof of knowledge of f_i(0) does not verify"),
            SealError::Share => {
                f.write_str("share does not match the dealer's Feldman commitments")
            }
            SealError::OddY => {
                f.write_str("group key has odd y (Orchard needs ỹ = 0): rerun the DKG")
            }
            SealError::Open { dealer, seat } => {
                write!(f, "piece of dealer {dealer} for seat {seat} does not open")
            }
            SealError::BadPiece { dealer, seat } => write!(
                f,
                "piece of dealer {dealer} for seat {seat} does not match the commitments"
            ),
            SealError::Threshold { dealer, have, need } => {
                write!(f, "dealer {dealer}: {have} valid pieces, {need} needed")
            }
            SealError::Y3 => f.write_str("reconstructed s_3 does not match Y_3 = [s_3]G"),
        }
    }
}
impl std::error::Error for SealError {}

type R<T> = Result<T, SealError>;

// ------------------------------------------------------------------------------------------ primitives

/// `G` = the RedPallas SpendAuth base `GroupHash^P("z.cash:Orchard", "G")` (Zcash spec §5.4.7.1).
pub fn g() -> Point {
    Point::hash_to_curve("z.cash:Orchard")(b"G")
}

pub fn enc_p(p: &Point) -> [u8; 32] {
    p.to_bytes()
}
/// Canonical non-identity point.
pub fn dec_p(b: &[u8; 32]) -> R<Point> {
    let p: Option<Point> = Point::from_bytes(b).into();
    match p {
        Some(p) if !bool::from(p.is_identity()) && p.to_bytes() == *b => Ok(p),
        _ => Err(SealError::Form("point".into())),
    }
}
pub fn enc_s(s: &Scalar) -> [u8; 32] {
    s.to_repr()
}
/// Canonical scalar (`< q`, little-endian).
pub fn dec_s(b: &[u8; 32]) -> R<Scalar> {
    Option::<Scalar>::from(Scalar::from_repr(*b)).ok_or_else(|| SealError::Form("scalar".into()))
}
fn dec_s_slice(b: &[u8]) -> R<Scalar> {
    dec_s(
        &b.try_into()
            .map_err(|_| SealError::Form("scalar length".into()))?,
    )
}

fn blake(len: usize, dom: &str, parts: &[&[u8]]) -> blake2b_simd::Hash {
    let d = dom.as_bytes();
    assert!(d.len() <= 255, "domain too long");
    let mut p = [0u8; 16];
    p[..H_ESC_PERSONAL.len()].copy_from_slice(H_ESC_PERSONAL);
    let mut st = blake2b_simd::Params::new()
        .hash_length(len)
        .personal(&p)
        .to_state();
    st.update(&[d.len() as u8]);
    st.update(d);
    for x in parts {
        st.update(x);
    }
    st.finalize()
}

/// `H_esc(dom, x) = BLAKE2b-256(personal "ZKF_EscrowH_v1"‖0², LE8(|dom|) ‖ dom ‖ x)` (as `zbond_testnet::escrow`).
pub fn h_esc(dom: &str, parts: &[&[u8]]) -> [u8; 32] {
    blake(32, dom, parts).as_bytes().try_into().expect("32")
}

/// `H_esc_q(dom, x)`: the same input under BLAKE2b-512, read little-endian, reduced mod q.
pub fn hq_esc(dom: &str, parts: &[&[u8]]) -> Scalar {
    let w: [u8; 64] = blake(64, dom, parts).as_bytes().try_into().expect("64");
    Scalar::from_uniform_bytes(&w)
}

fn sx(x: u64) -> Scalar {
    Scalar::from(x)
}

// ------------------------------------------------------------------------------------------ DKG

/// Deal context the DKG is bound to: `H_esc("ZKF_EscrowSealedCtx_v1", chain_id ‖ deal32 ‖ terms_hash ‖ buyer_id ‖
/// seller_id)` (forum chain, deal, accepted terms, both forum identities).
pub fn ctx_hash(
    chain_id: &[u8; 32],
    deal32: &[u8; 32],
    terms_hash: &[u8; 32],
    buyer: &Id,
    seller: &Id,
) -> [u8; 32] {
    h_esc(DOM_CTX, &[chain_id, deal32, terms_hash, buyer, seller])
}

/// A dealer's public reveal: Feldman commitments and the Schnorr proof `(R, z)`. 128 bytes `C0 ‖ C1 ‖ R ‖ z`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reveal {
    pub seat: u8,
    pub c: [Point; 2],
    pub r: Point,
    pub z: Scalar,
}

impl Reveal {
    pub fn to_bytes(&self) -> [u8; 128] {
        let mut o = [0u8; 128];
        o[..32].copy_from_slice(&enc_p(&self.c[0]));
        o[32..64].copy_from_slice(&enc_p(&self.c[1]));
        o[64..96].copy_from_slice(&enc_p(&self.r));
        o[96..].copy_from_slice(&enc_s(&self.z));
        o
    }
    pub fn from_bytes(seat: u8, b: &[u8]) -> R<Reveal> {
        if b.len() != 128 || !(seat == 1 || seat == 2) {
            return Err(SealError::Form("reveal: 128 bytes of dealer 1 or 2".into()));
        }
        let p = |i: usize| dec_p(b[i..i + 32].try_into().expect("32"));
        Ok(Reveal {
            seat,
            c: [p(0)?, p(32)?],
            r: p(64)?,
            z: dec_s_slice(&b[96..])?,
        })
    }
}

/// `c = H_esc_q("ZKF_EscrowDkgPok_v1", ctx ‖ seat ‖ C0 ‖ C1 ‖ R)`.
fn pok_challenge(ctx: &[u8; 32], seat: u8, c: &[Point; 2], r: &Point) -> Scalar {
    hq_esc(
        DOM_POK,
        &[ctx, &[seat], &enc_p(&c[0]), &enc_p(&c[1]), &enc_p(r)],
    )
}

/// `commit = H_esc("ZKF_EscrowDkgCommit_v1", ctx ‖ seat ‖ reveal)`: published before any reveal.
pub fn commit_of(ctx: &[u8; 32], rv: &Reveal) -> [u8; 32] {
    h_esc(DOM_COMMIT, &[ctx, &[rv.seat], &rv.to_bytes()])
}

/// Checks a peer's reveal: it matches the commitment it published first, and the proof of knowledge verifies
/// (`[z]G = R + [c]C0`).
pub fn verify_reveal(ctx: &[u8; 32], rv: &Reveal, commit: &[u8; 32]) -> R<()> {
    if commit_of(ctx, rv) != *commit {
        return Err(SealError::Commit);
    }
    let c = pok_challenge(ctx, rv.seat, &rv.c, &rv.r);
    if g() * rv.z != rv.r + rv.c[0] * c {
        return Err(SealError::Pok);
    }
    Ok(())
}

/// One dealer (seat 1 or 2): its polynomial and its reveal.
pub struct Dealer {
    pub seat: u8,
    pub ctx: [u8; 32],
    a: [Scalar; 2],
    pub reveal: Reveal,
}

impl std::fmt::Debug for Dealer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Dealer(seat {}, ..)", self.seat)
    }
}

impl Dealer {
    pub fn new(seat: u8, ctx: [u8; 32], rng: &mut (impl RngCore + CryptoRng)) -> R<Dealer> {
        Self::from_coeffs(
            seat,
            ctx,
            [Scalar::random(&mut *rng), Scalar::random(&mut *rng)],
        )
    }

    /// Deterministic from the coefficients; the PoK nonce is `H_esc_q("ZKF_EscrowDkgNonce_v1", a0 ‖ a1 ‖ ctx ‖
    /// seat)` (derived like RFC 6979: one fixed message per polynomial, so no nonce reuse across messages).
    pub fn from_coeffs(seat: u8, ctx: [u8; 32], a: [Scalar; 2]) -> R<Dealer> {
        if !(seat == 1 || seat == 2) {
            return Err(SealError::Form("dealer seat must be 1 or 2".into()));
        }
        if a.iter().any(|x| bool::from(x.is_zero())) {
            return Err(SealError::Form("zero coefficient".into()));
        }
        let gg = g();
        let c = [gg * a[0], gg * a[1]];
        let k = hq_esc(DOM_NONCE, &[&enc_s(&a[0]), &enc_s(&a[1]), &ctx, &[seat]]);
        let r = gg * k;
        let ch = pok_challenge(&ctx, seat, &c, &r);
        let z = k + ch * a[0];
        Ok(Dealer {
            seat,
            ctx,
            a,
            reveal: Reveal { seat, c, r, z },
        })
    }

    /// `a0 ‖ a1` (64 bytes, secret).
    pub fn secret_bytes(&self) -> Zeroizing<[u8; 64]> {
        let mut o = Zeroizing::new([0u8; 64]);
        o[..32].copy_from_slice(&enc_s(&self.a[0]));
        o[32..].copy_from_slice(&enc_s(&self.a[1]));
        o
    }
    pub fn from_secret_bytes(seat: u8, ctx: [u8; 32], b: &[u8]) -> R<Dealer> {
        if b.len() != 64 {
            return Err(SealError::Form("dealer secret: 64 bytes".into()));
        }
        Self::from_coeffs(seat, ctx, [dec_s_slice(&b[..32])?, dec_s_slice(&b[32..])?])
    }

    pub fn commit(&self) -> [u8; 32] {
        commit_of(&self.ctx, &self.reveal)
    }

    /// `f_i(j)`. `share_for(3) = σ_i`, the summand of the sealed seat.
    pub fn share_for(&self, j: u64) -> Scalar {
        self.a[0] + self.a[1] * sx(j)
    }
}

/// The public group from both reveals (dealer 1 = buyer, dealer 2 = seller).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub c: [[Point; 2]; 2],
}

impl Group {
    /// Both reveals, in either order; refuses an odd-ỹ group key (rerun).
    pub fn new(a: &Reveal, b: &Reveal) -> R<Group> {
        let (r1, r2) = match (a.seat, b.seat) {
            (1, 2) => (a, b),
            (2, 1) => (b, a),
            _ => {
                return Err(SealError::Form(
                    "reveals of dealers 1 and 2 expected".into(),
                ))
            }
        };
        let gr = Group { c: [r1.c, r2.c] };
        if bool::from(gr.group_key().is_identity()) {
            return Err(SealError::Form("group key is the identity".into()));
        }
        if enc_p(&gr.group_key())[31] & 0x80 != 0 {
            return Err(SealError::OddY);
        }
        Ok(gr)
    }
    pub fn from_bytes(c: &[[[u8; 32]; 2]; 2]) -> R<Group> {
        let gr = Group {
            c: [
                [dec_p(&c[0][0])?, dec_p(&c[0][1])?],
                [dec_p(&c[1][0])?, dec_p(&c[1][1])?],
            ],
        };
        if enc_p(&gr.group_key())[31] & 0x80 != 0 {
            return Err(SealError::OddY);
        }
        Ok(gr)
    }
    pub fn to_bytes(&self) -> [[[u8; 32]; 2]; 2] {
        self.c.map(|d| d.map(|p| enc_p(&p)))
    }
    /// `Y = C_10 + C_20`.
    pub fn group_key(&self) -> Point {
        self.c[0][0] + self.c[1][0]
    }
    /// `Y_j = Σ_i C_i0 + j·C_i1`.
    pub fn verifying_share(&self, j: u64) -> Point {
        self.c
            .iter()
            .map(|c| c[0] + c[1] * sx(j))
            .fold(Point::identity(), |a, b| a + b)
    }
    /// `[f_i(j)]G = C_i0 + j·C_i1` for the share dealer `dealer` (1|2) sent to seat `j`.
    pub fn check_share(&self, dealer: u8, j: u64, s: &Scalar) -> R<()> {
        let c = self
            .c
            .get(usize::from(dealer).wrapping_sub(1))
            .ok_or_else(|| SealError::Form("dealer".into()))?;
        if g() * s != c[0] + c[1] * sx(j) {
            return Err(SealError::Share);
        }
        Ok(())
    }
    /// `[σ_i]G = D_i0 = C_i0 + 3·C_i1`.
    pub fn d0(&self, dealer: u8) -> Point {
        let c = &self.c[usize::from(dealer) - 1];
        c[0] + c[1] * sx(SEALED_SEAT)
    }
    /// `H_esc("ZKF_EscrowSealedDkg_v1", ctx ‖ reveal_1 ‖ reveal_2)`: input of the escrow FVK's `nk`, `rivk`.
    pub fn transcript(ctx: &[u8; 32], r1: &Reveal, r2: &Reveal) -> [u8; 32] {
        h_esc(DOM_TRANSCRIPT, &[ctx, &r1.to_bytes(), &r2.to_bytes()])
    }
}

/// Party `me`'s signing share `s_me = f_me(me) + f_peer(me)`, after checking the peer's share against the group.
pub fn party_share(me: &Dealer, gr: &Group, from_peer: &Scalar) -> R<Scalar> {
    let peer = 3 - me.seat;
    gr.check_share(peer, u64::from(me.seat), from_peer)?;
    let s = me.share_for(u64::from(me.seat)) + from_peer;
    if g() * s != gr.verifying_share(u64::from(me.seat)) {
        return Err(SealError::Share);
    }
    Ok(s)
}

// ------------------------------------------------------------------------------------------ sub-sharing

/// Sub-sharing of `σ_i` to `n` validator seats with threshold `t`.
pub struct SubShares {
    /// `D_i1 … D_i,t−1`.
    pub d: Vec<Point>,
    /// Piece of validator seat `v` = `g_i(v + 1)`.
    pub pieces: Vec<Scalar>,
}

pub fn sub_share(
    sigma: &Scalar,
    t: u64,
    n: u64,
    rng: &mut (impl RngCore + CryptoRng),
) -> R<SubShares> {
    if t == 0 || t > n {
        return Err(SealError::Form("1 ≤ t ≤ n".into()));
    }
    let b: Vec<Scalar> = (1..t).map(|_| Scalar::random(&mut *rng)).collect();
    Ok(sub_share_with(sigma, &b, n))
}

/// Deterministic form (test vectors): coefficients `b_1 … b_{t−1}` given.
pub fn sub_share_with(sigma: &Scalar, b: &[Scalar], n: u64) -> SubShares {
    let gg = g();
    let pieces = (0..n)
        .map(|v| {
            let x = sx(v + 1);
            let mut acc = Scalar::ZERO;
            for c in b.iter().rev() {
                acc = (acc + c) * x;
            }
            acc + sigma
        })
        .collect();
    SubShares {
        d: b.iter().map(|c| gg * c).collect(),
        pieces,
    }
}

/// `[p]G = D_i0 + Σ_k (seat+1)^k · D_ik` with `D_i0 = C_i0 + 3·C_i1`.
pub fn check_piece(c: &[Point; 2], d: &[Point], seat: u64, p: &Scalar) -> bool {
    let x = sx(seat + 1);
    let mut want = c[0] + c[1] * sx(SEALED_SEAT);
    let mut xk = Scalar::ONE;
    for dk in d {
        xk *= x;
        want += dk * xk;
    }
    g() * p == want
}

/// AD of a seal: `"ZKF-ESC-SEAL" ‖ chain_id ‖ setup_hash ‖ dealer ‖ LE64(seat)`.
pub fn seal_ad(chain_id: &[u8; 32], setup_hash: &[u8; 32], dealer: u8, seat: u64) -> Vec<u8> {
    let mut v = b"ZKF-ESC-SEAL".to_vec();
    v.extend_from_slice(chain_id);
    v.extend_from_slice(setup_hash);
    v.push(dealer);
    v.extend_from_slice(&seat.to_le_bytes());
    v
}

/// AD of a release: `"ZKF-ESC-REL" ‖ chain_id ‖ setup_hash ‖ dealer ‖ LE64(seat) ‖ arbiter_id`.
pub fn release_ad(
    chain_id: &[u8; 32],
    setup_hash: &[u8; 32],
    dealer: u8,
    seat: u64,
    arbiter: &Id,
) -> Vec<u8> {
    let mut v = b"ZKF-ESC-REL".to_vec();
    v.extend_from_slice(chain_id);
    v.extend_from_slice(setup_hash);
    v.push(dealer);
    v.extend_from_slice(&seat.to_le_bytes());
    v.extend_from_slice(arbiter);
    v
}

/// AD of a seat's re-seal: `"ZKF-ESC-ROT" ‖ chain_id ‖ setup_hash ‖ dealer ‖ LE64(seat) ‖ LE64(epoch)`.
pub fn rotate_ad(
    chain_id: &[u8; 32],
    setup_hash: &[u8; 32],
    dealer: u8,
    seat: u64,
    epoch: u64,
) -> Vec<u8> {
    let mut v = b"ZKF-ESC-ROT".to_vec();
    v.extend_from_slice(chain_id);
    v.extend_from_slice(setup_hash);
    v.push(dealer);
    v.extend_from_slice(&seat.to_le_bytes());
    v.extend_from_slice(&epoch.to_le_bytes());
    v
}

fn rseed(rng: &mut (impl RngCore + CryptoRng)) -> [u8; 32] {
    let mut r = [0u8; 32];
    rng.fill_bytes(&mut r);
    r
}

fn kem_err(e: zbond_deal_chat::DcError) -> SealError {
    SealError::Form(format!("KEM 0x{:04X}", e.code))
}

/// Seals each piece to its validator seat's KEM address `kem[v] = (ek, x_pk)` (genesis field 7).
pub fn seal_pieces(
    chain_id: &[u8; 32],
    setup_hash: &[u8; 32],
    dealer: u8,
    pieces: &[Scalar],
    kem: &[(Vec<u8>, [u8; 32])],
    rng: &mut (impl RngCore + CryptoRng),
) -> R<Vec<Vec<u8>>> {
    if pieces.len() != kem.len() {
        return Err(SealError::Form("one piece per validator seat".into()));
    }
    let mut out = vec![];
    for (v, (p, (ek, x))) in pieces.iter().zip(kem).enumerate() {
        let ad = seal_ad(chain_id, setup_hash, dealer, v as u64);
        let ct = zbond_deal_chat::seal::seal_to(ek, x, KDF_SEAL, &ad, &enc_s(p), &rseed(rng))
            .map_err(kem_err)?;
        debug_assert_eq!(ct.len(), SEALED_PIECE_LEN);
        out.push(ct);
    }
    Ok(out)
}

/// Dealer side, end to end: sub-share `σ = f_dealer(3)` and build the `EscrowSeal` body.
#[allow(clippy::too_many_arguments)]
pub fn build_seal(
    me: &Dealer,
    gr: &Group,
    peer: &Id,
    chain_id: &[u8; 32],
    setup_hash: &[u8; 32],
    t: u64,
    kem: &[(Vec<u8>, [u8; 32])],
    terms: Option<(u64, u64)>,
    rng: &mut (impl RngCore + CryptoRng),
) -> R<EscBody> {
    let sigma = me.share_for(SEALED_SEAT);
    debug_assert_eq!(g() * sigma, gr.d0(me.seat));
    let ss = sub_share(&sigma, t, kem.len() as u64, rng)?;
    let enc = seal_pieces(chain_id, setup_hash, me.seat, &ss.pieces, kem, rng)?;
    Ok(EscBody::Seal {
        setup_hash: *setup_hash,
        dealer: u64::from(me.seat),
        peer: *peer,
        c: [
            enc_p(&gr.c[usize::from(me.seat) - 1][0]),
            enc_p(&gr.c[usize::from(me.seat) - 1][1]),
        ],
        d: ss.d.iter().map(enc_p).collect(),
        enc,
        terms,
        // §15.12: the caller sets the named arbiter (both seals must name the same one)
        named: None,
        // §15.15: the caller sets the epoch of the keys in `kem` (chains with seat-key epochs)
        epoch: None,
    })
}

/// A dealer's seal as the chain state keeps it (`C_i`, `D_i`), decoded.
#[derive(Clone, Debug)]
pub struct SealPub {
    pub c: [Point; 2],
    pub d: Vec<Point>,
}

impl SealPub {
    pub fn from_bytes(c: &[[u8; 32]; 2], d: &[[u8; 32]]) -> R<SealPub> {
        Ok(SealPub {
            c: [dec_p(&c[0])?, dec_p(&c[1])?],
            d: d.iter().map(dec_p).collect::<R<_>>()?,
        })
    }
}

/// Validator seat `seat`: opens its piece of each dealer (`own_enc[i]` = `enc[seat]` of dealer `i + 1`'s seal) and
/// checks both against the commitments. `Ok` → `SealAck ok = true`; a [`SealError::Open`]/[`SealError::BadPiece`]
/// → `ok = false` (the error names the dealer).
pub fn validator_open(
    me: &Party,
    chain_id: &[u8; 32],
    setup_hash: &[u8; 32],
    seat: u64,
    seals: &[SealPub; 2],
    own_enc: [&[u8]; 2],
) -> R<[Scalar; 2]> {
    validator_open_each([me, me], chain_id, setup_hash, seat, seals, own_enc)
}

/// [`validator_open`] with a key per dealer's seal (§15.15: the two seals may name different seat-key epochs).
pub fn validator_open_each(
    me: [&Party; 2],
    chain_id: &[u8; 32],
    setup_hash: &[u8; 32],
    seat: u64,
    seals: &[SealPub; 2],
    own_enc: [&[u8]; 2],
) -> R<[Scalar; 2]> {
    let mut out = [Scalar::ZERO; 2];
    for i in 0..2 {
        out[i] = open_seal_piece(
            me[i],
            chain_id,
            setup_hash,
            i as u8 + 1,
            seat,
            &seals[i],
            own_enc[i],
        )?;
    }
    Ok(out)
}

/// Opens and checks one piece: dealer `dealer`'s piece of `seat`, sealed under `kdf`/`ad` to `me`.
fn open_piece(
    me: &Party,
    kdf: &str,
    ad: &[u8],
    enc: &[u8],
    seal: &SealPub,
    seat: u64,
    dealer: u8,
) -> R<Scalar> {
    let pt = me
        .open_sealed(kdf, ad, enc)
        .map_err(|_| SealError::Open { dealer, seat })?;
    let p = dec_s_slice(&pt).map_err(|_| SealError::BadPiece { dealer, seat })?;
    if !check_piece(&seal.c, &seal.d, seat, &p) {
        return Err(SealError::BadPiece { dealer, seat });
    }
    Ok(p)
}

/// One piece of a dealer's `EscrowSeal` (as [`validator_open`] for one dealer): a seat tries its keys of several epochs.
pub fn open_seal_piece(
    me: &Party,
    chain_id: &[u8; 32],
    setup_hash: &[u8; 32],
    dealer: u8,
    seat: u64,
    seal: &SealPub,
    enc: &[u8],
) -> R<Scalar> {
    let ad = seal_ad(chain_id, setup_hash, dealer, seat);
    open_piece(me, KDF_SEAL, &ad, enc, seal, seat, dealer)
}

/// One piece of a seat's `SealRotate` of `epoch` (as [`open_rotated`] for one dealer).
#[allow(clippy::too_many_arguments)]
pub fn open_rotated_piece(
    me: &Party,
    chain_id: &[u8; 32],
    setup_hash: &[u8; 32],
    dealer: u8,
    seat: u64,
    epoch: u64,
    seal: &SealPub,
    enc: &[u8],
) -> R<Scalar> {
    let ad = rotate_ad(chain_id, setup_hash, dealer, seat, epoch);
    open_piece(me, KDF_ROTATE, &ad, enc, seal, seat, dealer)
}

/// Validator seat (§15.15): re-seals its two (checked) pieces to its own key `(ek, x_pk)` of `epoch` (`SealRotate`),
/// so that the key of the older epoch can be destroyed.
#[allow(clippy::too_many_arguments)]
pub fn reseal_own(
    pieces: &[Scalar; 2],
    ek: &[u8],
    x_pk: &[u8; 32],
    chain_id: &[u8; 32],
    setup_hash: &[u8; 32],
    seat: u64,
    epoch: u64,
    rng: &mut (impl RngCore + CryptoRng),
) -> R<[Vec<u8>; 2]> {
    let mut out: [Vec<u8>; 2] = Default::default();
    for (i, p) in pieces.iter().enumerate() {
        let ad = rotate_ad(chain_id, setup_hash, i as u8 + 1, seat, epoch);
        out[i] = zbond_deal_chat::seal::seal_to(ek, x_pk, KDF_ROTATE, &ad, &enc_s(p), &rseed(rng))
            .map_err(kem_err)?;
        debug_assert_eq!(out[i].len(), SEALED_PIECE_LEN);
    }
    Ok(out)
}

/// Validator seat: opens its re-sealed pieces of `epoch` (its latest `SealRotate`) with its key of that epoch and
/// checks both against the commitments.
pub fn open_rotated(
    me: &Party,
    chain_id: &[u8; 32],
    setup_hash: &[u8; 32],
    seat: u64,
    epoch: u64,
    seals: &[SealPub; 2],
    enc: [&[u8]; 2],
) -> R<[Scalar; 2]> {
    let mut out = [Scalar::ZERO; 2];
    for i in 0..2 {
        out[i] = open_rotated_piece(
            me,
            chain_id,
            setup_hash,
            i as u8 + 1,
            seat,
            epoch,
            &seals[i],
            enc[i],
        )?;
    }
    Ok(out)
}

/// Validator seat: re-seals its two (checked) pieces to the assigned arbiter. The caller must have checked on its
/// OWN replayed state that `ArbiterAssigned(setup_hash) = arbiter` and the escrow is not done.
#[allow(clippy::too_many_arguments)]
pub fn release_to_arbiter(
    pieces: &[Scalar; 2],
    arbiter_ek: &[u8],
    arbiter_x_pk: &[u8; 32],
    arbiter_id: &Id,
    chain_id: &[u8; 32],
    setup_hash: &[u8; 32],
    seat: u64,
    rng: &mut (impl RngCore + CryptoRng),
) -> R<[Vec<u8>; 2]> {
    let mut out: [Vec<u8>; 2] = Default::default();
    for (i, p) in pieces.iter().enumerate() {
        let ad = release_ad(chain_id, setup_hash, i as u8 + 1, seat, arbiter_id);
        out[i] = zbond_deal_chat::seal::seal_to(
            arbiter_ek,
            arbiter_x_pk,
            KDF_RELEASE,
            &ad,
            &enc_s(p),
            &rseed(rng),
        )
        .map_err(kem_err)?;
    }
    Ok(out)
}

/// Lagrange interpolation at 0 over distinct `x`: `Σ p_v · Π_{w≠v} x_w / (x_w − x_v)`.
pub fn interpolate0(pts: &[(Scalar, Scalar)]) -> R<Scalar> {
    let mut acc = Scalar::ZERO;
    for (i, (xi, yi)) in pts.iter().enumerate() {
        let mut num = Scalar::ONE;
        let mut den = Scalar::ONE;
        for (j, (xj, _)) in pts.iter().enumerate() {
            if i != j {
                num *= xj;
                den *= *xj - xi;
            }
        }
        let inv: Option<Scalar> = den.invert().into();
        acc += *yi * num * inv.ok_or_else(|| SealError::Form("repeated x".into()))?;
    }
    Ok(acc)
}

/// Arbiter: opens each `ShareRelease` `(seat, [enc_1, enc_2])`, keeps the pieces that open and verify, needs `t`
/// per dealer, interpolates `σ_1`, `σ_2`, and checks `[σ_1 + σ_2]G = Y_3` of the group. Returns `s_3` and the
/// seats whose releases were rejected (for the report).
#[allow(clippy::too_many_arguments)]
pub fn arbiter_reconstruct(
    me: &Party,
    my_id: &Id,
    chain_id: &[u8; 32],
    setup_hash: &[u8; 32],
    gr: &Group,
    seals: &[SealPub; 2],
    t: u64,
    releases: &[(u64, [Vec<u8>; 2])],
) -> R<(Scalar, Vec<(u64, u8)>)> {
    let mut good: [Vec<(Scalar, Scalar)>; 2] = Default::default();
    let mut rejected = vec![];
    for (seat, enc) in releases {
        for i in 0..2usize {
            let dealer = i as u8 + 1;
            let ok = me
                .open_sealed(
                    KDF_RELEASE,
                    &release_ad(chain_id, setup_hash, dealer, *seat, my_id),
                    &enc[i],
                )
                .ok()
                .and_then(|pt| dec_s_slice(&pt).ok())
                .filter(|p| check_piece(&seals[i].c, &seals[i].d, *seat, p));
            match ok {
                Some(p) if !good[i].iter().any(|(x, _)| *x == sx(seat + 1)) => {
                    good[i].push((sx(seat + 1), p))
                }
                _ => rejected.push((*seat, dealer)),
            }
        }
    }
    let mut s3 = Scalar::ZERO;
    for (i, pts) in good.iter().enumerate() {
        if (pts.len() as u64) < t {
            return Err(SealError::Threshold {
                dealer: i as u8 + 1,
                have: pts.len(),
                need: t as usize,
            });
        }
        if seals[i].c != gr.c[i] {
            return Err(SealError::Form(
                "seal commitments differ from the group".into(),
            ));
        }
        s3 += interpolate0(&pts[..t as usize])?;
    }
    if g() * s3 != gr.verifying_share(SEALED_SEAT) {
        return Err(SealError::Y3);
    }
    Ok((s3, rejected))
}

#[cfg(test)]
mod tests;
