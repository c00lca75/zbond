//! Exponential ElGamal ballots (§1.4), CDS "0 or 1" proofs (§1.5), the VoteEnc 3-proof bundle (§6.5),
//! DLEQ decryption shares (§1.6), Lagrange interpolation at 0 and small-dlog search (§1.7).
//!
//! Provers take all randomness as explicit scalars so test vectors are reproducible; `*_rand`
//! wrappers draw it from `OsRng`.

use crate::codes::{E_BALLOT_FORM, E_BALLOT_PROOF};
use crate::group::{decode_point, decode_scalar, encode_point, gen, Point, Scalar};
use crate::hash::hq_parts;
use ff::Field;
use group::Group;
use rand_core::OsRng;

pub const DOM_BALLOT_PF: &str = "ZKF_BallotPf_v1";
pub const DOM_TALLY_PF: &str = "ZKF_TallyPf_v1";

/// `ctx = chain_id ‖ proposal ‖ name_key ‖ LE64(idx)` (104 bytes).
pub fn ballot_ctx(
    chain_id: &[u8; 32],
    proposal: &[u8; 32],
    name_key: &[u8; 32],
    idx: u64,
) -> Vec<u8> {
    let mut v = Vec::with_capacity(104);
    v.extend_from_slice(chain_id);
    v.extend_from_slice(proposal);
    v.extend_from_slice(name_key);
    v.extend_from_slice(&idx.to_le_bytes());
    v
}

/// `Enc(m; r) = (r·G, m·G + r·PK)`.
pub fn encrypt(pk: &Point, m: &Scalar, r: &Scalar) -> (Point, Point) {
    (gen() * r, gen() * m + pk * r)
}

fn bit_challenge(
    ctx: &[u8],
    a: &Point,
    b: &Point,
    a0: &Point,
    b0: &Point,
    a1: &Point,
    b1: &Point,
) -> Scalar {
    hq_parts(
        DOM_BALLOT_PF,
        &[
            ctx,
            &encode_point(a),
            &encode_point(b),
            &encode_point(a0),
            &encode_point(b0),
            &encode_point(a1),
            &encode_point(b1),
        ],
    )
}

/// CDS OR-proof prover (§1.5). `branch` is the branch the prover claims to know (`m` for an honest
/// prover, must be 0 or 1); `r` is the encryption randomness; `w`, `c_fake`, `z_fake` the proof
/// randomness. Returns `c_0 ‖ c_1 ‖ z_0 ‖ z_1`.
#[allow(clippy::too_many_arguments)]
pub fn prove_bit(
    pk: &Point,
    ctx: &[u8],
    a: &Point,
    b: &Point,
    branch: u8,
    r: &Scalar,
    w: &Scalar,
    c_fake: &Scalar,
    z_fake: &Scalar,
) -> [u8; 128] {
    assert!(branch <= 1);
    let m = branch as usize;
    let k = 1 - m;
    let g = gen();
    let kk = Scalar::from(k as u64);
    let mut av = [Point::identity(); 2];
    let mut bv = [Point::identity(); 2];
    // fake branch
    av[k] = g * z_fake - a * c_fake;
    bv[k] = pk * z_fake - (b - g * kk) * c_fake;
    // true branch
    av[m] = g * w;
    bv[m] = pk * w;
    let c = bit_challenge(ctx, a, b, &av[0], &bv[0], &av[1], &bv[1]);
    let c_m = c - c_fake;
    let z_m = *w + c_m * r;
    let mut cs = [Scalar::ZERO; 2];
    let mut zs = [Scalar::ZERO; 2];
    cs[k] = *c_fake;
    zs[k] = *z_fake;
    cs[m] = c_m;
    zs[m] = z_m;
    let mut out = [0u8; 128];
    out[0..32].copy_from_slice(&crate::group::encode_scalar(&cs[0]));
    out[32..64].copy_from_slice(&crate::group::encode_scalar(&cs[1]));
    out[64..96].copy_from_slice(&crate::group::encode_scalar(&zs[0]));
    out[96..128].copy_from_slice(&crate::group::encode_scalar(&zs[1]));
    out
}

/// Decoded proof scalars `[c_0, c_1, z_0, z_1]`.
pub fn decode_bit_proof(proof: &[u8]) -> Result<[Scalar; 4], u16> {
    if proof.len() != 128 {
        return Err(E_BALLOT_FORM);
    }
    let mut s = [Scalar::ZERO; 4];
    for (i, item) in s.iter_mut().enumerate() {
        let mut b = [0u8; 32];
        b.copy_from_slice(&proof[i * 32..i * 32 + 32]);
        *item = decode_scalar(&b)?;
    }
    Ok(s)
}

/// CDS verification on already-decoded scalars.
pub fn verify_bit_scalars(pk: &Point, ctx: &[u8], a: &Point, b: &Point, s: &[Scalar; 4]) -> bool {
    let g = gen();
    let (c0, c1, z0, z1) = (s[0], s[1], s[2], s[3]);
    let a0 = g * z0 - a * c0;
    let b0 = pk * z0 - b * c0;
    let a1 = g * z1 - a * c1;
    let b1 = pk * z1 - (b - g) * c1;
    let c = bit_challenge(ctx, a, b, &a0, &b0, &a1, &b1);
    c0 + c1 == c
}

/// CDS verification from bytes (`false` on undecodable scalars).
pub fn verify_bit(pk: &Point, ctx: &[u8], a: &Point, b: &Point, proof: &[u8]) -> bool {
    match decode_bit_proof(proof) {
        Ok(s) => verify_bit_scalars(pk, ctx, a, b, &s),
        Err(_) => false,
    }
}

/// Vote choice for method 3: (y, n) = yes (1,0), no (0,1), abstain (0,0).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Yes,
    No,
    Abstain,
}

impl Choice {
    pub fn yn(self) -> (u8, u8) {
        match self {
            Choice::Yes => (1, 0),
            Choice::No => (0, 1),
            Choice::Abstain => (0, 0),
        }
    }
}

/// A VoteEnc ciphertext `[A_y, B_y, A_n, B_n]` and 384-byte proof `Y ‖ N ‖ S`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EncBallot {
    pub ct: [[u8; 32]; 4],
    pub proof: Vec<u8>,
}

/// Builds a VoteEnc ballot with explicit randomness. `rand` order: for Y, N, S: `w, c_fake, z_fake`.
/// The S proof uses `r_y + r_n`.
#[allow(clippy::too_many_arguments)]
pub fn make_ballot(
    pk: &Point,
    chain_id: &[u8; 32],
    proposal: &[u8; 32],
    name_key: &[u8; 32],
    choice: Choice,
    r_y: &Scalar,
    r_n: &Scalar,
    rand: &[Scalar; 9],
) -> EncBallot {
    let (y, n) = choice.yn();
    make_ballot_raw(
        pk,
        chain_id,
        proposal,
        name_key,
        (y as u64, n as u64),
        (y, n, y + n),
        r_y,
        r_n,
        rand,
    )
}

/// Low-level builder: encrypts `(my, mn)` and proves with claimed branches `branches` (Y, N, S).
/// Used by tests to show that a dishonest plaintext (e.g. 2) cannot produce a verifying proof.
#[allow(clippy::too_many_arguments)]
pub fn make_ballot_raw(
    pk: &Point,
    chain_id: &[u8; 32],
    proposal: &[u8; 32],
    name_key: &[u8; 32],
    plain: (u64, u64),
    branches: (u8, u8, u8),
    r_y: &Scalar,
    r_n: &Scalar,
    rand: &[Scalar; 9],
) -> EncBallot {
    let (ay, by) = encrypt(pk, &Scalar::from(plain.0), r_y);
    let (an, bn) = encrypt(pk, &Scalar::from(plain.1), r_n);
    let (asum, bsum) = (ay + an, by + bn);
    let rs = *r_y + r_n;
    let py = prove_bit(
        pk,
        &ballot_ctx(chain_id, proposal, name_key, 0),
        &ay,
        &by,
        branches.0,
        r_y,
        &rand[0],
        &rand[1],
        &rand[2],
    );
    let pn = prove_bit(
        pk,
        &ballot_ctx(chain_id, proposal, name_key, 1),
        &an,
        &bn,
        branches.1,
        r_n,
        &rand[3],
        &rand[4],
        &rand[5],
    );
    let ps = prove_bit(
        pk,
        &ballot_ctx(chain_id, proposal, name_key, 2),
        &asum,
        &bsum,
        branches.2,
        &rs,
        &rand[6],
        &rand[7],
        &rand[8],
    );
    let mut proof = Vec::with_capacity(384);
    proof.extend_from_slice(&py);
    proof.extend_from_slice(&pn);
    proof.extend_from_slice(&ps);
    EncBallot {
        ct: [
            encode_point(&ay),
            encode_point(&by),
            encode_point(&an),
            encode_point(&bn),
        ],
        proof,
    }
}

/// Convenience: ballot with fresh randomness from `OsRng`.
pub fn make_ballot_rand(
    pk: &Point,
    chain_id: &[u8; 32],
    proposal: &[u8; 32],
    name_key: &[u8; 32],
    choice: Choice,
) -> EncBallot {
    let mut rng = OsRng;
    let r_y = Scalar::random(&mut rng);
    let r_n = Scalar::random(&mut rng);
    let rand: [Scalar; 9] = core::array::from_fn(|_| Scalar::random(&mut rng));
    make_ballot(pk, chain_id, proposal, name_key, choice, &r_y, &r_n, &rand)
}

/// Decoded ballot: 4 points and 12 scalars.
pub struct DecodedBallot {
    pub pts: [Point; 4],
    pub scalars: [[Scalar; 4]; 3],
}

/// Step 2 of VoteEnc: decode 4 points and 12 scalars → `E_BALLOT_FORM`.
pub fn decode_ballot(ct: &[[u8; 32]; 4], proof: &[u8]) -> Result<DecodedBallot, u16> {
    if proof.len() != 384 {
        return Err(E_BALLOT_FORM);
    }
    let mut pts = [Point::identity(); 4];
    for i in 0..4 {
        pts[i] = decode_point(&ct[i])?;
    }
    let mut scalars = [[Scalar::ZERO; 4]; 3];
    for (j, sc) in scalars.iter_mut().enumerate() {
        *sc = decode_bit_proof(&proof[j * 128..j * 128 + 128])?;
    }
    Ok(DecodedBallot { pts, scalars })
}

/// Step 3 of VoteEnc: the three proofs (idx 0: (A_y,B_y), 1: (A_n,B_n), 2: S) → `E_BALLOT_PROOF`.
pub fn verify_decoded_ballot(
    pk: &Point,
    chain_id: &[u8; 32],
    proposal: &[u8; 32],
    name_key: &[u8; 32],
    d: &DecodedBallot,
) -> Result<(), u16> {
    let [ay, by, an, bn] = d.pts;
    let ok = verify_bit_scalars(
        pk,
        &ballot_ctx(chain_id, proposal, name_key, 0),
        &ay,
        &by,
        &d.scalars[0],
    ) && verify_bit_scalars(
        pk,
        &ballot_ctx(chain_id, proposal, name_key, 1),
        &an,
        &bn,
        &d.scalars[1],
    ) && verify_bit_scalars(
        pk,
        &ballot_ctx(chain_id, proposal, name_key, 2),
        &(ay + an),
        &(by + bn),
        &d.scalars[2],
    );
    if ok {
        Ok(())
    } else {
        Err(E_BALLOT_PROOF)
    }
}

/// Full ballot check: `Err(E_BALLOT_FORM)` or `Err(E_BALLOT_PROOF)` or `Ok`.
pub fn verify_ballot(
    pk: &Point,
    chain_id: &[u8; 32],
    proposal: &[u8; 32],
    name_key: &[u8; 32],
    ct: &[[u8; 32]; 4],
    proof: &[u8],
) -> Result<(), u16> {
    let d = decode_ballot(ct, proof)?;
    verify_decoded_ballot(pk, chain_id, proposal, name_key, &d)
}

#[allow(clippy::too_many_arguments)]
fn dleq_challenge(
    chain_id: &[u8; 32],
    proposal: &[u8; 32],
    i: u64,
    pk_i: &Point,
    sa_y: &Point,
    sa_n: &Point,
    d_y: &Point,
    d_n: &Point,
    t: &[Point; 3],
) -> Scalar {
    hq_parts(
        DOM_TALLY_PF,
        &[
            chain_id,
            proposal,
            &i.to_le_bytes(),
            &encode_point(pk_i),
            &encode_point(sa_y),
            &encode_point(sa_n),
            &encode_point(d_y),
            &encode_point(d_n),
            &encode_point(&t[0]),
            &encode_point(&t[1]),
            &encode_point(&t[2]),
        ],
    )
}

/// Decryption share with DLEQ proof (§1.6). Returns `([D_y, D_n], c ‖ z)`.
pub fn tally_share(
    chain_id: &[u8; 32],
    proposal: &[u8; 32],
    i: u64,
    s_i: &Scalar,
    sa_y: &Point,
    sa_n: &Point,
    w: &Scalar,
) -> ([[u8; 32]; 2], [u8; 64]) {
    let pk_i = gen() * s_i;
    let d_y = sa_y * s_i;
    let d_n = sa_n * s_i;
    let t = [gen() * w, sa_y * w, sa_n * w];
    let c = dleq_challenge(chain_id, proposal, i, &pk_i, sa_y, sa_n, &d_y, &d_n, &t);
    let z = *w + c * s_i;
    let mut proof = [0u8; 64];
    proof[..32].copy_from_slice(&crate::group::encode_scalar(&c));
    proof[32..].copy_from_slice(&crate::group::encode_scalar(&z));
    ([encode_point(&d_y), encode_point(&d_n)], proof)
}

pub fn tally_share_rand(
    chain_id: &[u8; 32],
    proposal: &[u8; 32],
    i: u64,
    s_i: &Scalar,
    sa_y: &Point,
    sa_n: &Point,
) -> ([[u8; 32]; 2], [u8; 64]) {
    tally_share(
        chain_id,
        proposal,
        i,
        s_i,
        sa_y,
        sa_n,
        &Scalar::random(&mut OsRng),
    )
}

/// DLEQ verification on decoded inputs.
#[allow(clippy::too_many_arguments)]
pub fn verify_dleq(
    chain_id: &[u8; 32],
    proposal: &[u8; 32],
    i: u64,
    pk_i: &Point,
    sa_y: &Point,
    sa_n: &Point,
    d_y: &Point,
    d_n: &Point,
    c: &Scalar,
    z: &Scalar,
) -> bool {
    let t = [gen() * z - pk_i * c, sa_y * z - d_y * c, sa_n * z - d_n * c];
    dleq_challenge(chain_id, proposal, i, pk_i, sa_y, sa_n, d_y, d_n, &t) == *c
}

/// Lagrange coefficient at 0: `λ_i = Π_{j∈S, j≠i} j·(j − i)^{-1} mod q`.
pub fn lagrange_at_zero(i: u64, set: &[u64]) -> Scalar {
    let si = Scalar::from(i);
    let mut acc = Scalar::ONE;
    for &j in set {
        if j == i {
            continue;
        }
        let sj = Scalar::from(j);
        let inv: Option<Scalar> = (sj - si).invert().into();
        acc *= sj * inv.expect("distinct indices");
    }
    acc
}

/// Find the first `V ∈ [0, max]` with `V·G = M`.
pub fn small_dlog(m: &Point, max: u64) -> Option<u64> {
    let g = gen();
    let mut acc = Point::identity();
    for v in 0..=max {
        if acc == *m {
            return Some(v);
        }
        acc += g;
    }
    None
}

/// `Σ λ_i · D_i` over the given (index, share) pairs, with S = their indices.
pub fn combine_shares(shares: &[(u64, Point)]) -> Point {
    let set: Vec<u64> = shares.iter().map(|(i, _)| *i).collect();
    let mut acc = Point::identity();
    for (i, d) in shares {
        acc += d * lagrange_at_zero(*i, &set);
    }
    acc
}

/// Shamir split of `s` with threshold `t` among members `1..=n`, with explicit polynomial
/// coefficients `coeffs` (length t−1). Test/demo helper ("trusted dealer" simplification).
pub fn shamir_split(s: &Scalar, coeffs: &[Scalar], n: u64) -> Vec<Scalar> {
    (1..=n)
        .map(|i| {
            let x = Scalar::from(i);
            let mut acc = Scalar::ZERO;
            for c in coeffs.iter().rev() {
                acc = (acc + c) * x;
            }
            acc + s
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sc(v: u64) -> Scalar {
        Scalar::from(v)
    }

    #[test]
    fn bit_proofs() {
        let sk = sc(12345);
        let pk = gen() * sk;
        let ctx = ballot_ctx(&[1; 32], &[2; 32], &[3; 32], 0);
        for m in 0..2u8 {
            let r = sc(77);
            let (a, b) = encrypt(&pk, &sc(m as u64), &r);
            let p = prove_bit(&pk, &ctx, &a, &b, m, &r, &sc(5), &sc(6), &sc(7));
            assert!(verify_bit(&pk, &ctx, &a, &b, &p));
            let ctx2 = ballot_ctx(&[1; 32], &[2; 32], &[4; 32], 0);
            assert!(!verify_bit(&pk, &ctx2, &a, &b, &p));
            // wrong branch claimed fails
            let p2 = prove_bit(&pk, &ctx, &a, &b, 1 - m, &r, &sc(5), &sc(6), &sc(7));
            assert!(!verify_bit(&pk, &ctx, &a, &b, &p2));
        }
    }

    #[test]
    fn ballot_roundtrip() {
        let pk = gen() * sc(999);
        for ch in [Choice::Yes, Choice::No, Choice::Abstain] {
            let b = make_ballot_rand(&pk, &[1; 32], &[2; 32], &[3; 32], ch);
            assert_eq!(
                verify_ballot(&pk, &[1; 32], &[2; 32], &[3; 32], &b.ct, &b.proof),
                Ok(())
            );
            assert_eq!(
                verify_ballot(&pk, &[1; 32], &[2; 32], &[9; 32], &b.ct, &b.proof),
                Err(E_BALLOT_PROOF)
            );
            let mut bad = b.proof.clone();
            bad[31] = 0xFF;
            assert_eq!(
                verify_ballot(&pk, &[1; 32], &[2; 32], &[3; 32], &b.ct, &bad),
                Err(E_BALLOT_FORM)
            );
        }
        // (1,1) cannot pass the S proof
        let rand: [Scalar; 9] = core::array::from_fn(|i| sc(100 + i as u64));
        for sb in 0..2u8 {
            let b = make_ballot_raw(
                &pk,
                &[1; 32],
                &[2; 32],
                &[3; 32],
                (1, 1),
                (1, 1, sb),
                &sc(3),
                &sc(4),
                &rand,
            );
            assert_eq!(
                verify_ballot(&pk, &[1; 32], &[2; 32], &[3; 32], &b.ct, &b.proof),
                Err(E_BALLOT_PROOF)
            );
        }
    }

    #[test]
    fn dleq_and_threshold() {
        let s = sc(4242);
        let shares = shamir_split(&s, &[sc(11), sc(13)], 5); // t = 3
        let sa_y = gen() * sc(31);
        let sa_n = gen() * sc(37);
        for (k, s_i) in shares.iter().enumerate() {
            let i = k as u64 + 1;
            let (d, pf) = tally_share(&[0; 32], &[1; 32], i, s_i, &sa_y, &sa_n, &sc(55));
            let dy = decode_point(&d[0]).unwrap();
            let dn = decode_point(&d[1]).unwrap();
            let c = decode_scalar(&pf[..32].try_into().unwrap()).unwrap();
            let z = decode_scalar(&pf[32..].try_into().unwrap()).unwrap();
            let pk_i = gen() * s_i;
            assert!(verify_dleq(
                &[0; 32], &[1; 32], i, &pk_i, &sa_y, &sa_n, &dy, &dn, &c, &z
            ));
            assert!(!verify_dleq(
                &[0; 32],
                &[1; 32],
                i + 1,
                &pk_i,
                &sa_y,
                &sa_n,
                &dy,
                &dn,
                &c,
                &z
            ));
            assert!(!verify_dleq(
                &[0; 32], &[1; 32], i, &pk_i, &sa_y, &sa_n, &dn, &dy, &c, &z
            ));
        }
        let sub: Vec<(u64, Point)> = [1u64, 3, 5]
            .iter()
            .map(|&i| (i, sa_y * shares[i as usize - 1]))
            .collect();
        assert_eq!(combine_shares(&sub), sa_y * s);
        assert_eq!(small_dlog(&(gen() * sc(7)), 10), Some(7));
        assert_eq!(small_dlog(&(gen() * sc(11)), 10), None);
        assert_eq!(small_dlog(&Point::identity(), 0), Some(0));
    }
}
