//! ZK-REP v0: zero-knowledge reputation for arbiter elections (spec §15.17, audit А-84).
//!
//! A hash-based STARK (Plonky3 `uni-stark` in zero-knowledge mode, hiding FRI, Poseidon2 over BabyBear,
//! Keccak commitments): no trusted setup, post-quantum assumptions only (D-51, D-56).
//!
//! Model:
//! * a member keeps a secret `s` and registers `tau = C(s, DOM_TAU)` once (`RepKey`);
//! * after a completed deal the member publishes `cm = C(C(s, n), cp)` with a **bind proof**, where `n` is the deal
//!   nonce and `cp` the counterparty digest. The chain then appends the leaf `C(cm, [w, ep, 0..])` to the
//!   reputation tree, `w` being the deal weight by the public formula (§14.14) and `ep` the deal's epoch;
//! * to vote, the member proves with a **vote proof**, without revealing `s`, which leaves or who the member is:
//!   - it knows `s` and up to `slots` leaves of `s` in the tree with root `root`;
//!   - the sum of their weights, halved per epoch from `ep` to `epoch`, is `wsum`;
//!   - `nu = C(s, pid)` (one ballot per member per poll);
//!   - per used leaf `lam = C(C(s, n), pid)` (no leaf counted twice);
//!   - per used leaf `kap = C(C(s, pid + DOM_KEY), cp)` (counterparties distinct or not, not who they are);
//!   - `f(tau)` differs from every value of the exclusion list: the target and its deal partners.
//!
//! Public per-row data (exclusions, `lam`, `kap`) enter through a Poseidon2 transcript `t` that the verifier recomputes.

use core::borrow::Borrow;

use p3_air::{Air, AirBuilder, BaseAir, WindowAccess};
use p3_baby_bear::{
    default_babybear_poseidon2_16, BabyBear, GenericPoseidon2LinearLayersBabyBear,
    BABYBEAR_POSEIDON2_RC_16_EXTERNAL_FINAL, BABYBEAR_POSEIDON2_RC_16_EXTERNAL_INITIAL,
    BABYBEAR_POSEIDON2_RC_16_INTERNAL,
};
use p3_challenger::{HashChallenger, SerializingChallenger32};
use p3_commit::ExtensionMmcs;
use p3_field::extension::BinomialExtensionField;
use p3_field::{Field, PrimeCharacteristicRing, PrimeField32};
use p3_fri::{FriParameters, HidingFriPcs};
use p3_keccak::{Keccak256Hash, KeccakF};
use p3_matrix::dense::RowMajorMatrix;
use p3_matrix::Matrix;
use p3_merkle_tree::MerkleTreeHidingMmcs;
use p3_poseidon2_air::{
    generate_trace_rows, num_cols, Poseidon2Air, Poseidon2Cols, RoundConstants,
};
use p3_symmetric::{
    CompressionFunctionFromHasher, PaddingFreeSponge, Permutation, SerializingHasher,
};
use p3_uni_stark::{
    prove_with_preprocessed, setup_preprocessed, verify_with_preprocessed, StarkConfig,
    SubAirBuilder,
};
use rand::rngs::StdRng;
use rand::SeedableRng;

pub use p3_field::PrimeCharacteristicRing as Ring;
pub type F = BabyBear;
/// A digest: 8 BabyBear elements (~248 bits).
pub type Dg = [F; 8];

/// Merkle depth of the reputation tree (2^20 leaves).
pub const DEPTH: usize = 20;
/// Smallest trace: the hiding FRI masks need room for every query opening.
const MIN_HEIGHT: usize = 128;
/// Most leaves one ballot can use.
pub const MAX_SLOTS: usize = 16;
/// Most exclusion values (target and its partners).
pub const MAX_EXCL: usize = 512;
/// Largest serialized proof accepted.
pub const MAX_PROOF: usize = 1 << 20;
/// Largest halving count a leaf can carry into a proof; older leaves are left out.
pub const MAX_HALVINGS: u32 = 7;
/// Largest leaf weight (milli-points): `deal_weight_milli` ≤ 4000 < 2^12.
pub const MAX_W: u32 = 4095;

const WIDTH: usize = 16;
const SBOX_DEGREE: u64 = 7;
const SBOX_REGS: usize = 1;
const HALF_FULL: usize = 4;
const PARTIAL: usize = 13;
type P2Air = Poseidon2Air<
    F,
    GenericPoseidon2LinearLayersBabyBear,
    WIDTH,
    SBOX_DEGREE,
    SBOX_REGS,
    HALF_FULL,
    PARTIAL,
>;
type P2Cols<T> = Poseidon2Cols<T, WIDTH, SBOX_DEGREE, SBOX_REGS, HALF_FULL, PARTIAL>;
const P2W: usize = num_cols::<WIDTH, SBOX_DEGREE, SBOX_REGS, HALF_FULL, PARTIAL>();

// ---- extra main columns (after the Poseidon2 block) ----
const C_S: usize = P2W; // secret s (8), constant
const C_TAU: usize = C_S + 8; // tau (8), constant
const C_KEY: usize = C_TAU + 8; // per-poll counterparty key (8), constant
const C_RK: usize = C_KEY + 8; // C(s, n) of the slot (8), slot-constant
const C_CP: usize = C_RK + 8; // counterparty digest of the slot (8), slot-constant
const C_C: usize = C_CP + 8; // chain value (8)
const C_T: usize = C_C + 8; // transcript (8)
const C_W: usize = C_T + 8; // free witness (8)
const C_INV: usize = C_W + 8; // inverses for exclusions (8)
const C_ACC: usize = C_INV + 8; // weight accumulator
const C_E: usize = C_ACC + 1; // slot enabled, slot-constant
const C_B: usize = C_E + 1; // Merkle direction bit
const C_QP: usize = C_B + 1; // q * 2^d
const C_Q: usize = C_QP + 1; // q bits (12)
const C_R: usize = C_Q + 12; // r bits (7)
const C_D: usize = C_R + 7; // d one-hot (8)
const WIDTH_ALL: usize = C_D + 8;

// ---- preprocessed flags ----
const K_NU: usize = 0;
const K_TAU: usize = 1;
const K_KEY: usize = 2;
const K_EXC: usize = 3;
const K_RK: usize = 4;
const K_LAM: usize = 5;
const K_ABS: usize = 6;
const K_KAP: usize = 7;
const K_LF1: usize = 8;
const K_LF2: usize = 9;
const K_MRK: usize = 10;
const K_MRKL: usize = 11;
const K_FREE: usize = 12; // slot-constant registers may change after this row
const K_START: usize = 13;
const K_END: usize = 14;
const K_TAUP: usize = 15;
const K_RKP: usize = 16;
const K_CMP: usize = 17;
const NFLAGS: usize = 18;

/// Domain constants: second halves of compressions.
fn dom(tag: u32) -> Dg {
    let mut d = [F::ZERO; 8];
    d[0] = F::from_u32(0x5A4B_0000 | tag);
    d[7] = F::ONE;
    d
}
pub fn dom_tau() -> Dg {
    dom(1)
}
fn dom_key() -> Dg {
    dom(2)
}
/// Coefficient of the exclusion fingerprint `f(x) = Σ c^i x_i`.
const FC: u32 = 0x3779_B97F;

/// Exclusion fingerprint of a `tau`.
pub fn fingerprint(x: &Dg) -> F {
    let c = F::from_u32(FC);
    let mut acc = F::ZERO;
    let mut p = F::ONE;
    for v in x {
        acc += p * *v;
        p *= c;
    }
    acc
}

/// The 2-to-1 compression: first half of Poseidon2(a ‖ b).
pub fn compress(a: &Dg, b: &Dg) -> Dg {
    let mut st = [F::ZERO; WIDTH];
    st[..8].copy_from_slice(a);
    st[8..].copy_from_slice(b);
    default_babybear_poseidon2_16().permute_mut(&mut st);
    let mut o = [F::ZERO; 8];
    o.copy_from_slice(&st[..8]);
    o
}

/// A digest of bytes under a domain label (BLAKE2b-512, each 8 bytes reduced mod p).
pub fn digest(label: &[u8], bytes: &[u8]) -> Dg {
    let h = blake2b_simd::Params::new()
        .hash_length(64)
        .personal(b"ZKF_ZkRep_v0____")
        .to_state()
        .update(&(label.len() as u64).to_le_bytes())
        .update(label)
        .update(bytes)
        .finalize();
    let mut o = [F::ZERO; 8];
    for (i, c) in h.as_bytes().chunks(8).enumerate() {
        o[i] = F::from_u64(u64::from_le_bytes(c.try_into().unwrap()) % F::ORDER_U32 as u64);
    }
    o
}

pub fn dg_bytes(d: &Dg) -> [u8; 32] {
    let mut o = [0u8; 32];
    for (i, v) in d.iter().enumerate() {
        o[4 * i..4 * i + 4].copy_from_slice(&v.as_canonical_u32().to_le_bytes());
    }
    o
}
/// Parse a digest; `None` unless every element is canonical.
pub fn dg_from(b: &[u8; 32]) -> Option<Dg> {
    let mut o = [F::ZERO; 8];
    for i in 0..8 {
        let v = u32::from_le_bytes(b[4 * i..4 * i + 4].try_into().unwrap());
        if v >= F::ORDER_U32 {
            return None;
        }
        o[i] = F::from_u32(v);
    }
    Some(o)
}

/// `tau` of a secret.
pub fn tau_of(s: &Dg) -> Dg {
    compress(s, &dom_tau())
}
/// The bound commitment of a deal: `C(C(s, n), cp)`.
pub fn cm_of(s: &Dg, n: &Dg, cp: &Dg) -> Dg {
    compress(&compress(s, n), cp)
}
/// A leaf of the reputation tree.
pub fn leaf(cm: &Dg, w: u32, ep: u32) -> Dg {
    let mut x = [F::ZERO; 8];
    x[0] = F::from_u32(w);
    x[1] = F::from_u32(ep);
    compress(cm, &x)
}
/// The ballot nullifier.
pub fn nu_of(s: &Dg, pid: &Dg) -> Dg {
    compress(s, pid)
}
fn add(a: &Dg, b: &Dg) -> Dg {
    core::array::from_fn(|i| a[i] + b[i])
}

// ---------------------------------------------------------------- Merkle tree

/// Append-only Merkle tree of depth `DEPTH` with zero leaves for the empty part.
#[derive(Clone, Debug, Default)]
pub struct Tree {
    pub leaves: Vec<Dg>,
}

fn zeros() -> Vec<Dg> {
    let mut z = vec![[F::ZERO; 8]];
    for k in 0..DEPTH {
        z.push(compress(&z[k], &z[k]));
    }
    z
}

impl Tree {
    pub fn root(&self) -> Dg {
        let z = zeros();
        let mut level: Vec<Dg> = self.leaves.clone();
        for zk in z.iter().take(DEPTH) {
            if level.is_empty() {
                level.push(*zk);
            }
            if level.len() % 2 == 1 {
                level.push(*zk);
            }
            level = level.chunks(2).map(|p| compress(&p[0], &p[1])).collect();
        }
        level[0]
    }
    /// Path of leaf `i`: (sibling, this node is the right child).
    pub fn path(&self, mut i: usize) -> Vec<(Dg, bool)> {
        let z = zeros();
        let mut level: Vec<Dg> = self.leaves.clone();
        let mut out = Vec::with_capacity(DEPTH);
        for zk in z.iter().take(DEPTH) {
            if level.len() % 2 == 1 {
                level.push(*zk);
            }
            let sib = if i ^ 1 < level.len() {
                level[i ^ 1]
            } else {
                *zk
            };
            out.push((sib, i & 1 == 1));
            level = level.chunks(2).map(|p| compress(&p[0], &p[1])).collect();
            if level.is_empty() {
                level.push(z[0]);
            }
            i >>= 1;
        }
        out
    }
}

// ---------------------------------------------------------------- programs

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// rows: TAUP, RKP, CMP.
    Bind,
    /// `slots` leaves, `xrows` rows of 8 exclusion values.
    Vote { slots: usize, xrows: usize },
}

impl Mode {
    fn flags(&self) -> Vec<[bool; NFLAGS]> {
        let mut rows: Vec<[bool; NFLAGS]> = Vec::new();
        let mut r = |ks: &[usize]| {
            let mut f = [false; NFLAGS];
            for &k in ks {
                f[k] = true;
            }
            rows.push(f);
        };
        match *self {
            Mode::Bind => {
                r(&[K_TAUP, K_FREE]);
                r(&[K_RKP, K_FREE]);
                r(&[K_CMP, K_FREE]);
            }
            Mode::Vote { slots, xrows } => {
                r(&[K_NU, K_START, K_FREE]);
                r(&[K_TAU, K_FREE]);
                r(&[K_KEY, K_FREE]);
                for _ in 0..xrows {
                    r(&[K_EXC, K_FREE]);
                }
                for _ in 0..slots {
                    r(&[K_RK]);
                    r(&[K_LAM]);
                    r(&[K_ABS]);
                    r(&[K_KAP]);
                    r(&[K_ABS]);
                    r(&[K_LF1]);
                    r(&[K_LF2]);
                    for _ in 0..DEPTH - 1 {
                        r(&[K_MRK]);
                    }
                    r(&[K_MRKL, K_FREE]);
                }
                r(&[K_END, K_FREE]);
            }
        }
        let h = rows.len().next_power_of_two().max(MIN_HEIGHT);
        while rows.len() < h {
            let mut f = [false; NFLAGS];
            f[K_FREE] = true;
            rows.push(f);
        }
        rows
    }
    fn num_public(&self) -> usize {
        match self {
            Mode::Bind => 40,
            Mode::Vote { .. } => 42,
        }
    }
}

/// The AIR: one Poseidon2 permutation per row plus the wiring of the program.
pub struct RepAir {
    mode: Mode,
    p2: P2Air,
    pre: RowMajorMatrix<F>,
}

fn p2_constants() -> RoundConstants<F, WIDTH, HALF_FULL, PARTIAL> {
    RoundConstants::new(
        BABYBEAR_POSEIDON2_RC_16_EXTERNAL_INITIAL,
        BABYBEAR_POSEIDON2_RC_16_INTERNAL,
        BABYBEAR_POSEIDON2_RC_16_EXTERNAL_FINAL,
    )
}

impl RepAir {
    pub fn new(mode: Mode) -> Self {
        let rows = mode.flags();
        let mut v = Vec::with_capacity(rows.len() * NFLAGS);
        for r in &rows {
            v.extend(r.iter().map(|&b| if b { F::ONE } else { F::ZERO }));
        }
        RepAir {
            mode,
            p2: P2Air::new(p2_constants()),
            pre: RowMajorMatrix::new(v, NFLAGS),
        }
    }
    pub fn height(&self) -> usize {
        self.pre.height()
    }
}

impl BaseAir<F> for RepAir {
    fn width(&self) -> usize {
        WIDTH_ALL
    }
    fn preprocessed_trace(&self) -> Option<RowMajorMatrix<F>> {
        Some(self.pre.clone())
    }
    fn num_public_values(&self) -> usize {
        self.mode.num_public()
    }
    fn max_constraint_degree(&self) -> Option<usize> {
        Some(3)
    }
}

impl<AB: AirBuilder<F = F>> Air<AB> for RepAir {
    fn eval(&self, builder: &mut AB) {
        {
            let mut sub = SubAirBuilder::<AB, P2Air, AB::Var>::new(builder, 0..P2W);
            self.p2.eval(&mut sub);
        }
        let main = builder.main();
        let loc: Vec<AB::Expr> = main.current_slice().iter().map(|v| (*v).into()).collect();
        let nxt: Vec<AB::Expr> = main.next_slice().iter().map(|v| (*v).into()).collect();
        let pre = builder.preprocessed().clone();
        let fl: Vec<AB::Expr> = pre.current_slice().iter().map(|v| (*v).into()).collect();
        let pv: Vec<AB::Expr> = builder
            .public_values()
            .iter()
            .map(|v| (*v).into())
            .collect();
        let p2: &P2Cols<AB::Var> = main.current_slice()[..P2W].borrow();
        let inp: Vec<AB::Expr> = p2.inputs.iter().map(|v| (*v).into()).collect();
        let out: Vec<AB::Expr> = p2.ending_full_rounds[HALF_FULL - 1].post[..8]
            .iter()
            .map(|v| (*v).into())
            .collect();
        let l = |i: usize| inp[i].clone();
        let r = |i: usize| inp[8 + i].clone();
        let o = |i: usize| out[i].clone();
        let c = |col: usize, i: usize| loc[col + i].clone();
        let n = |col: usize, i: usize| nxt[col + i].clone();
        let f = |k: usize| fl[k].clone();
        let one = AB::Expr::ONE;
        let konst = |x: F| -> AB::Expr { x.into() };

        let e = c(C_E, 0);
        let b = c(C_B, 0);
        builder.assert_zero(e.clone() * (one.clone() - e.clone()));
        builder.assert_zero(b.clone() * (one.clone() - b.clone()));
        for k in 0..12 {
            let x = c(C_Q, k);
            builder.assert_zero(x.clone() * (one.clone() - x));
        }
        for k in 0..7 {
            let x = c(C_R, k);
            builder.assert_zero(x.clone() * (one.clone() - x));
        }
        for k in 0..8 {
            let x = c(C_D, k);
            builder.assert_zero(x.clone() * (one.clone() - x));
        }

        let ftau = {
            let cc = F::from_u32(FC);
            let mut p = F::ONE;
            let mut acc = AB::Expr::ZERO;
            for i in 0..8 {
                acc += c(C_TAU, i) * konst(p);
                p *= cc;
            }
            acc
        };
        let (dtau, dkey) = (dom_tau(), dom_key());
        let outc = f(K_LAM) + f(K_KAP) + f(K_LF1) + f(K_LF2) + f(K_MRK) + f(K_MRKL);
        let tupd = f(K_EXC) + f(K_ABS);
        let mrk = f(K_MRK) + f(K_MRKL);

        for i in 0..8 {
            match self.mode {
                Mode::Vote { .. } => {
                    let pid = pv[i].clone();
                    let nu = pv[8 + i].clone();
                    let root = pv[16 + i].clone();
                    let tpub = pv[24 + i].clone();
                    // NU: C(s, pid) = nu
                    builder.assert_zero(f(K_NU) * (l(i) - c(C_S, i)));
                    builder.assert_zero(f(K_NU) * (r(i) - pid.clone()));
                    builder.assert_zero(f(K_NU) * (o(i) - nu));
                    // TAU: C(s, DOM_TAU) = tau
                    builder.assert_zero(f(K_TAU) * (l(i) - c(C_S, i)));
                    builder.assert_zero(f(K_TAU) * (r(i) - konst(dtau[i])));
                    builder.assert_zero(f(K_TAU) * (o(i) - c(C_TAU, i)));
                    // KEY: C(s, pid + DOM_KEY) = key
                    builder.assert_zero(f(K_KEY) * (l(i) - c(C_S, i)));
                    builder.assert_zero(f(K_KEY) * (r(i) - pid.clone() - konst(dkey[i])));
                    builder.assert_zero(f(K_KEY) * (o(i) - c(C_KEY, i)));
                    // EXC: t' = C(t, w), f(tau) != w_i
                    builder.assert_zero(f(K_EXC) * (l(i) - c(C_T, i)));
                    builder.assert_zero(f(K_EXC) * (r(i) - c(C_W, i)));
                    builder.assert_zero(
                        f(K_EXC) * ((ftau.clone() - c(C_W, i)) * c(C_INV, i) - one.clone()),
                    );
                    // RK: C(s, n) = rk
                    builder.assert_zero(f(K_RK) * (l(i) - c(C_S, i)));
                    builder.assert_zero(f(K_RK) * (r(i) - c(C_W, i)));
                    builder.assert_zero(f(K_RK) * (o(i) - c(C_RK, i)));
                    // LAM: C(rk, pid)
                    builder.assert_zero(f(K_LAM) * (l(i) - c(C_RK, i)));
                    builder.assert_zero(f(K_LAM) * (r(i) - pid.clone()));
                    // ABS: t' = C(t, e * c)
                    builder.assert_zero(f(K_ABS) * (l(i) - c(C_T, i)));
                    builder.assert_zero(f(K_ABS) * (r(i) - e.clone() * c(C_C, i)));
                    // KAP: C(key, cp)
                    builder.assert_zero(f(K_KAP) * (l(i) - c(C_KEY, i)));
                    builder.assert_zero(f(K_KAP) * (r(i) - c(C_CP, i)));
                    // LF1: C(rk, cp) = cm
                    builder.assert_zero(f(K_LF1) * (l(i) - c(C_RK, i)));
                    builder.assert_zero(f(K_LF1) * (r(i) - c(C_CP, i)));
                    // LF2: C(cm, [w, ep, 0..]) = leaf
                    builder.assert_zero(f(K_LF2) * (l(i) - c(C_C, i)));
                    builder.assert_zero(f(K_LF2) * (r(i) - c(C_W, i)));
                    if i >= 2 {
                        builder.assert_zero(f(K_LF2) * c(C_W, i));
                    }
                    // MRK: ordered by the direction bit
                    builder.assert_zero(
                        mrk.clone()
                            * (l(i)
                                - b.clone() * c(C_W, i)
                                - (one.clone() - b.clone()) * c(C_C, i)),
                    );
                    builder.assert_zero(
                        mrk.clone()
                            * (r(i)
                                - b.clone() * c(C_C, i)
                                - (one.clone() - b.clone()) * c(C_W, i)),
                    );
                    builder.assert_zero(f(K_MRKL) * e.clone() * (o(i) - root));
                    // START / END
                    builder.assert_zero(f(K_START) * c(C_T, i));
                    builder.assert_zero(f(K_END) * (c(C_T, i) - tpub));
                }
                Mode::Bind => {
                    let tau = pv[i].clone();
                    let nn = pv[8 + i].clone();
                    let cp = pv[16 + i].clone();
                    let cm = pv[24 + i].clone();
                    builder.assert_zero(f(K_TAUP) * (l(i) - c(C_S, i)));
                    builder.assert_zero(f(K_TAUP) * (r(i) - konst(dtau[i])));
                    builder.assert_zero(f(K_TAUP) * (o(i) - tau));
                    builder.assert_zero(f(K_RKP) * (l(i) - c(C_S, i)));
                    builder.assert_zero(f(K_RKP) * (r(i) - nn));
                    builder.assert_zero(f(K_RKP) * (o(i) - c(C_RK, i)));
                    builder.assert_zero(f(K_CMP) * (l(i) - c(C_RK, i)));
                    builder.assert_zero(f(K_CMP) * (r(i) - cp));
                    builder.assert_zero(f(K_CMP) * (o(i) - cm));
                }
            }
            // registers across rows
            let mut t = builder.when_transition();
            t.assert_zero(n(C_S, i) - c(C_S, i));
            t.assert_zero(n(C_TAU, i) - c(C_TAU, i));
            t.assert_zero(n(C_KEY, i) - c(C_KEY, i));
            t.assert_zero((one.clone() - f(K_FREE)) * (n(C_RK, i) - c(C_RK, i)));
            t.assert_zero((one.clone() - f(K_FREE)) * (n(C_CP, i) - c(C_CP, i)));
            t.assert_zero(outc.clone() * (n(C_C, i) - o(i)));
            t.assert_zero(tupd.clone() * (n(C_T, i) - o(i)));
            t.assert_zero((one.clone() - tupd.clone()) * (n(C_T, i) - c(C_T, i)));
        }
        if let Mode::Vote { .. } = self.mode {
            let epoch = pv[40].clone();
            let wsum = pv[41].clone();
            // weight of a leaf: w = q * 2^d + r, r < 2^d, d = epoch - ep
            let mut q = AB::Expr::ZERO;
            for k in 0..12 {
                q += c(C_Q, k) * konst(F::from_u32(1 << k));
            }
            let mut rv = AB::Expr::ZERO;
            for k in 0..7 {
                rv += c(C_R, k) * konst(F::from_u32(1 << k));
            }
            let mut pow = AB::Expr::ZERO;
            let mut dsum = AB::Expr::ZERO;
            let mut dd = AB::Expr::ZERO;
            for k in 0..8 {
                pow += c(C_D, k) * konst(F::from_u32(1 << k));
                dsum += c(C_D, k);
                dd += c(C_D, k) * konst(F::from_u32(k as u32));
            }
            let lf2 = f(K_LF2);
            builder.assert_zero(lf2.clone() * (dsum - one.clone()));
            builder.assert_zero(lf2.clone() * (c(C_QP, 0) - q.clone() * pow));
            builder.assert_zero(lf2.clone() * e.clone() * (c(C_W, 0) - c(C_QP, 0) - rv));
            builder.assert_zero(lf2.clone() * e.clone() * (dd - epoch + c(C_W, 1)));
            for i in 0..7 {
                let mut le = AB::Expr::ZERO;
                for k in 0..=i {
                    le += c(C_D, k);
                }
                builder.assert_zero(lf2.clone() * c(C_R, i) * le);
            }
            builder.assert_zero(f(K_START) * c(C_ACC, 0));
            builder.assert_zero(f(K_END) * (c(C_ACC, 0) - wsum));
            builder
                .when_transition()
                .assert_zero(n(C_ACC, 0) - c(C_ACC, 0) - lf2 * e * q);
        }
    }
}

// ---------------------------------------------------------------- STARK configuration

type Val = F;
type Challenge = BinomialExtensionField<Val, 4>;
type U64Hash = PaddingFreeSponge<KeccakF, 25, 17, 4>;
type FieldHash = SerializingHasher<U64Hash>;
type MyCompress = CompressionFunctionFromHasher<U64Hash, 2, 4>;
type ValMmcs = MerkleTreeHidingMmcs<
    [Val; p3_keccak::VECTOR_LEN],
    [u64; p3_keccak::VECTOR_LEN],
    FieldHash,
    MyCompress,
    StdRng,
    2,
    4,
    4,
>;
type ChallengeMmcs = ExtensionMmcs<Val, Challenge, ValMmcs>;
type Challenger = SerializingChallenger32<Val, HashChallenger<u8, Keccak256Hash, 32>>;
type Dft = p3_dft::Radix2DitParallel<Val>;
type Pcs = HidingFriPcs<Val, Dft, ValMmcs, ChallengeMmcs, StdRng>;
pub type Config = StarkConfig<Pcs, Challenge, Challenger>;
pub type Proof = p3_uni_stark::Proof<Config>;

/// FRI: blowup 2^3, 40 queries, 16-bit query grinding: ~136 bits conjectured.
fn config(seed: [u8; 32]) -> Config {
    let u64_hash = U64Hash::new(KeccakF {});
    let field_hash = FieldHash::new(u64_hash);
    let compress = MyCompress::new(u64_hash);
    let val_mmcs = ValMmcs::new(field_hash, compress, 0, StdRng::from_seed(seed));
    let challenge_mmcs = ChallengeMmcs::new(val_mmcs.clone());
    let fri = FriParameters {
        log_blowup: 3,
        log_final_poly_len: 0,
        max_log_arity: 1,
        num_queries: 40,
        batch_proof_of_work_bits: 0,
        commit_proof_of_work_bits: 0,
        query_proof_of_work_bits: 16,
        mmcs: challenge_mmcs,
    };
    let mut s2 = seed;
    s2[0] ^= 0x55;
    let pcs = Pcs::new(Dft::default(), val_mmcs, fri, 4, StdRng::from_seed(s2));
    Config::new(pcs, Challenger::from_hasher(vec![], Keccak256Hash {}))
}

fn os_seed() -> [u8; 32] {
    let mut s = [0u8; 32];
    rand::fill(&mut s);
    s
}

fn prove_rows(air: &RepAir, rows: Vec<RowW>, public: &[F]) -> Vec<u8> {
    let h = air.height();
    assert!(rows.len() <= h);
    let mut rows = rows;
    while rows.len() < h {
        let last = rows.last().cloned().unwrap_or_default();
        rows.push(RowW {
            inputs: [F::ZERO; 16],
            ..last.carry()
        });
    }
    let inputs: Vec<[F; 16]> = rows.iter().map(|r| r.inputs).collect();
    let p2 = generate_trace_rows::<
        F,
        GenericPoseidon2LinearLayersBabyBear,
        WIDTH,
        SBOX_DEGREE,
        SBOX_REGS,
        HALF_FULL,
        PARTIAL,
    >(inputs, &p2_constants(), 0);
    let mut v = Vec::with_capacity(h * WIDTH_ALL);
    for (i, rw) in rows.iter().enumerate() {
        v.extend_from_slice(&p2.values[i * P2W..(i + 1) * P2W]);
        v.extend_from_slice(&rw.extra());
    }
    let trace = RowMajorMatrix::new(v, WIDTH_ALL);
    // The program (preprocessed columns) is public: its commitment uses a fixed seed so the verifier rebuilds it.
    let degree_bits = h.trailing_zeros() as usize;
    let (pd, _vk) = setup_preprocessed(&config([0u8; 32]), air, degree_bits)
        .expect("setup")
        .expect("preprocessed");
    let cfg = config(os_seed());
    let proof = prove_with_preprocessed(&cfg, air, trace, public, Some(&pd)).expect("prove");
    postcard::to_allocvec(&proof).expect("serialize")
}

fn verify_bytes(air: &RepAir, proof: &[u8], public: &[F]) -> bool {
    if proof.len() > MAX_PROOF {
        return false;
    }
    let Ok(proof) = postcard::from_bytes::<Proof>(proof) else {
        return false;
    };
    let cfg = config([0u8; 32]);
    let degree_bits = air.height().trailing_zeros() as usize;
    let Ok(Some((_pd, vk))) = setup_preprocessed(&cfg, air, degree_bits) else {
        return false;
    };
    let r = verify_with_preprocessed(&cfg, air, &proof, public, Some(&vk));
    if std::env::var("ZKREP_DEBUG").is_ok() {
        eprintln!("zkrep verify: {r:?}");
    }
    r.is_ok()
}

/// Extra columns of one row (the witness the prover fills).
#[derive(Clone, Default)]
struct RowW {
    inputs: [F; 16],
    s: Dg,
    tau: Dg,
    key: Dg,
    rk: Dg,
    cp: Dg,
    c: Dg,
    t: Dg,
    w: Dg,
    inv: Dg,
    acc: F,
    e: F,
    b: F,
    qp: F,
    q: [F; 12],
    r: [F; 7],
    d: [F; 8],
}

impl RowW {
    /// A padding row keeps every register.
    fn carry(&self) -> RowW {
        let mut d = [F::ZERO; 8];
        d[0] = F::ONE;
        RowW {
            inputs: [F::ZERO; 16],
            s: self.s,
            tau: self.tau,
            key: self.key,
            rk: self.rk,
            cp: self.cp,
            c: compress(&[F::ZERO; 8], &[F::ZERO; 8]),
            t: self.t,
            acc: self.acc,
            e: self.e,
            d,
            ..Default::default()
        }
    }
    fn extra(&self) -> Vec<F> {
        let mut v = Vec::with_capacity(WIDTH_ALL - P2W);
        for x in [
            &self.s, &self.tau, &self.key, &self.rk, &self.cp, &self.c, &self.t, &self.w, &self.inv,
        ] {
            v.extend_from_slice(x);
        }
        v.extend_from_slice(&[self.acc, self.e, self.b, self.qp]);
        v.extend_from_slice(&self.q);
        v.extend_from_slice(&self.r);
        v.extend_from_slice(&self.d);
        debug_assert_eq!(v.len(), WIDTH_ALL - P2W);
        v
    }
}

fn cat(a: &Dg, b: &Dg) -> [F; 16] {
    let mut x = [F::ZERO; 16];
    x[..8].copy_from_slice(a);
    x[8..].copy_from_slice(b);
    x
}

// ---------------------------------------------------------------- bind proof

/// Prove `tau = C(s, DOM_TAU)` and `cm = C(C(s, n), cp)`; `msg` binds the proof to its envelope.
pub fn prove_bind(s: &Dg, n: &Dg, cp: &Dg, msg: &Dg) -> (Dg, Dg, Vec<u8>) {
    let air = RepAir::new(Mode::Bind);
    let tau = tau_of(s);
    let rk = compress(s, n);
    let cm = compress(&rk, cp);
    let base = RowW {
        s: *s,
        rk,
        d: [
            F::ONE,
            F::ZERO,
            F::ZERO,
            F::ZERO,
            F::ZERO,
            F::ZERO,
            F::ZERO,
            F::ZERO,
        ],
        ..Default::default()
    };
    let rows = vec![
        RowW {
            inputs: cat(s, &dom_tau()),
            ..base.clone()
        },
        RowW {
            inputs: cat(s, n),
            ..base.clone()
        },
        RowW {
            inputs: cat(&rk, cp),
            ..base.clone()
        },
    ];
    let public = bind_public(&tau, n, cp, &cm, msg);
    (tau, cm, prove_rows(&air, rows, &public))
}

fn bind_public(tau: &Dg, n: &Dg, cp: &Dg, cm: &Dg, msg: &Dg) -> Vec<F> {
    [tau, n, cp, cm, msg]
        .iter()
        .flat_map(|d| d.iter().copied())
        .collect()
}

pub fn verify_bind(tau: &Dg, n: &Dg, cp: &Dg, cm: &Dg, msg: &Dg, proof: &[u8]) -> bool {
    verify_bytes(
        &RepAir::new(Mode::Bind),
        proof,
        &bind_public(tau, n, cp, cm, msg),
    )
}

// ---------------------------------------------------------------- vote proof

/// One leaf the voter uses.
#[derive(Clone, Debug)]
pub struct Slot {
    pub n: Dg,
    pub cp: Dg,
    pub w: u32,
    pub ep: u32,
    pub path: Vec<(Dg, bool)>,
}

/// What a vote proof states publicly besides `pid, root, epoch, excl, msg`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VoteOut {
    pub nu: Dg,
    pub lams: Vec<Dg>,
    pub kaps: Vec<Dg>,
    pub wsum: u32,
}

pub fn xrows(excl: usize) -> usize {
    excl.div_ceil(8).max(1)
}

/// Transcript the verifier recomputes.
fn transcript(excl: &[F], xr: usize, slots: usize, lams: &[Dg], kaps: &[Dg]) -> Dg {
    let mut t = [F::ZERO; 8];
    for k in 0..xr {
        let mut w = [F::ZERO; 8];
        for (i, x) in w.iter_mut().enumerate() {
            *x = excl.get(8 * k + i).copied().unwrap_or(F::ZERO);
        }
        t = compress(&t, &w);
    }
    for j in 0..slots {
        t = compress(&t, &lams.get(j).copied().unwrap_or([F::ZERO; 8]));
        t = compress(&t, &kaps.get(j).copied().unwrap_or([F::ZERO; 8]));
    }
    t
}

fn vote_public(pid: &Dg, out: &VoteOut, root: &Dg, t: &Dg, msg: &Dg, epoch: u32) -> Vec<F> {
    let mut v: Vec<F> = [pid, &out.nu, root, t, msg]
        .iter()
        .flat_map(|d| d.iter().copied())
        .collect();
    v.push(F::from_u32(epoch));
    v.push(F::from_u32(out.wsum));
    v
}

/// Weight of a leaf seen at `epoch`.
pub fn halved(w: u32, ep: u32, epoch: u32) -> Option<u32> {
    let d = epoch.checked_sub(ep)?;
    (d <= MAX_HALVINGS).then_some(w >> d)
}

#[derive(Debug)]
pub enum ProveError {
    TooManySlots,
    TooManyExclusions,
    Excluded,
    BadSlot(usize),
}

/// Prove a ballot's right to vote. `excl` are fingerprints of the target and its partners.
#[allow(clippy::too_many_arguments)]
pub fn prove_vote(
    s: &Dg,
    pid: &Dg,
    root: &Dg,
    epoch: u32,
    excl: &[F],
    msg: &Dg,
    slots: usize,
    used: &[Slot],
) -> Result<(VoteOut, Vec<u8>), ProveError> {
    prove_vote_inner(s, pid, root, epoch, excl, msg, slots, used, None)
}

/// A dishonest prover for the soundness tests: skips its own checks and writes what the AIR must refuse.
#[doc(hidden)]
#[derive(Clone, Copy, Debug)]
pub enum Forge {
    /// Claim this weight sum instead of the accumulated one.
    WSum(u32),
    /// Vote although `f(tau)` is in the exclusion list.
    Excluded,
    /// Use leaves that are not under the root.
    ForeignLeaf,
}

#[doc(hidden)]
#[allow(clippy::too_many_arguments)]
pub fn forge_vote(
    s: &Dg,
    pid: &Dg,
    root: &Dg,
    epoch: u32,
    excl: &[F],
    msg: &Dg,
    slots: usize,
    used: &[Slot],
    forge: Forge,
) -> Result<(VoteOut, Vec<u8>), ProveError> {
    prove_vote_inner(s, pid, root, epoch, excl, msg, slots, used, Some(forge))
}

#[allow(clippy::too_many_arguments)]
fn prove_vote_inner(
    s: &Dg,
    pid: &Dg,
    root: &Dg,
    epoch: u32,
    excl: &[F],
    msg: &Dg,
    slots: usize,
    used: &[Slot],
    forge: Option<Forge>,
) -> Result<(VoteOut, Vec<u8>), ProveError> {
    let excluded_ok = matches!(forge, Some(Forge::Excluded));
    let foreign_ok = matches!(forge, Some(Forge::ForeignLeaf));
    if slots == 0 || slots > MAX_SLOTS || used.len() > slots {
        return Err(ProveError::TooManySlots);
    }
    if excl.len() > MAX_EXCL {
        return Err(ProveError::TooManyExclusions);
    }
    let tau = tau_of(s);
    let ft = fingerprint(&tau);
    if (ft.is_zero() || excl.contains(&ft)) && !excluded_ok {
        return Err(ProveError::Excluded);
    }
    let xr = xrows(excl.len());
    let air = RepAir::new(Mode::Vote { slots, xrows: xr });
    let key = compress(s, &add(pid, &dom_key()));
    let nu = nu_of(s, pid);
    let mut d0 = [F::ZERO; 8];
    d0[0] = F::ONE;
    let mut base = RowW {
        s: *s,
        tau,
        key,
        d: d0,
        ..Default::default()
    };
    let mut rows = Vec::new();
    rows.push(RowW {
        inputs: cat(s, pid),
        ..base.clone()
    });
    rows.push(RowW {
        inputs: cat(s, &dom_tau()),
        ..base.clone()
    });
    rows.push(RowW {
        inputs: cat(s, &add(pid, &dom_key())),
        ..base.clone()
    });
    for k in 0..xr {
        let mut w = [F::ZERO; 8];
        let mut inv = [F::ZERO; 8];
        for i in 0..8 {
            w[i] = excl.get(8 * k + i).copied().unwrap_or(F::ZERO);
            inv[i] = (ft - w[i]).try_inverse().unwrap_or(F::ZERO);
        }
        let t2 = compress(&base.t, &w);
        rows.push(RowW {
            inputs: cat(&base.t, &w),
            w,
            inv,
            ..base.clone()
        });
        base.t = t2;
    }
    let mut lams = Vec::new();
    let mut kaps = Vec::new();
    let mut wsum = 0u32;
    for j in 0..slots {
        let (sl, e) = match used.get(j) {
            Some(sl) => (sl.clone(), true),
            None => (
                Slot {
                    n: [F::ZERO; 8],
                    cp: [F::ZERO; 8],
                    w: 0,
                    ep: epoch,
                    path: vec![([F::ZERO; 8], false); DEPTH],
                },
                false,
            ),
        };
        if sl.path.len() != DEPTH || sl.w > MAX_W {
            return Err(ProveError::BadSlot(j));
        }
        let ef = if e { F::ONE } else { F::ZERO };
        let rk = compress(s, &sl.n);
        base.rk = rk;
        base.cp = sl.cp;
        base.e = ef;
        // RK
        rows.push(RowW {
            inputs: cat(s, &sl.n),
            w: sl.n,
            ..base.clone()
        });
        // LAM
        let lam = compress(&rk, pid);
        rows.push(RowW {
            inputs: cat(&rk, pid),
            ..base.clone()
        });
        // ABS lam
        base.c = lam;
        let lv = if e { lam } else { [F::ZERO; 8] };
        rows.push(RowW {
            inputs: cat(&base.t, &lv),
            ..base.clone()
        });
        base.t = compress(&base.t, &lv);
        // KAP
        let kap = compress(&key, &sl.cp);
        rows.push(RowW {
            inputs: cat(&key, &sl.cp),
            ..base.clone()
        });
        // ABS kap
        base.c = kap;
        let kv = if e { kap } else { [F::ZERO; 8] };
        rows.push(RowW {
            inputs: cat(&base.t, &kv),
            ..base.clone()
        });
        base.t = compress(&base.t, &kv);
        // LF1
        let cm = compress(&rk, &sl.cp);
        rows.push(RowW {
            inputs: cat(&rk, &sl.cp),
            ..base.clone()
        });
        base.c = cm;
        // LF2 with the weight split
        let mut wv = [F::ZERO; 8];
        wv[0] = F::from_u32(sl.w);
        wv[1] = F::from_u32(sl.ep);
        let dh = if e {
            match epoch.checked_sub(sl.ep) {
                Some(d) if d <= MAX_HALVINGS => d,
                _ => return Err(ProveError::BadSlot(j)),
            }
        } else {
            0
        };
        let q = if e { sl.w >> dh } else { 0 };
        let rr = if e { sl.w & ((1 << dh) - 1) } else { 0 };
        let mut row = RowW {
            inputs: cat(&cm, &wv),
            w: wv,
            ..base.clone()
        };
        row.qp = F::from_u32(q << dh);
        row.q = core::array::from_fn(|k| F::from_u32((q >> k) & 1));
        row.r = core::array::from_fn(|k| F::from_u32((rr >> k) & 1));
        row.d = core::array::from_fn(|k| if k as u32 == dh { F::ONE } else { F::ZERO });
        rows.push(row);
        base.acc += F::from_u32(q);
        wsum += q;
        let lf = compress(&cm, &wv);
        base.c = lf;
        // Merkle
        for (k, (sib, right)) in sl.path.iter().enumerate() {
            let (a, bb) = if *right {
                (sib, &base.c)
            } else {
                (&base.c, sib)
            };
            let inputs = cat(a, bb);
            let out = compress(a, bb);
            rows.push(RowW {
                inputs,
                w: *sib,
                b: if *right { F::ONE } else { F::ZERO },
                ..base.clone()
            });
            base.c = out;
            let _ = k;
        }
        if e {
            if base.c != *root && !foreign_ok {
                return Err(ProveError::BadSlot(j));
            }
            lams.push(lam);
            kaps.push(kap);
        }
    }
    // END
    rows.push(RowW {
        inputs: [F::ZERO; 16],
        ..base.clone()
    });
    if let Some(Forge::WSum(x)) = forge {
        wsum = x;
    }
    let out = VoteOut {
        nu,
        lams,
        kaps,
        wsum,
    };
    let t = transcript(excl, xr, slots, &out.lams, &out.kaps);
    debug_assert!(forge.is_some() || t == base.t);
    let public = vote_public(pid, &out, root, &t, msg, epoch);
    Ok((out.clone(), prove_rows(&air, rows, &public)))
}

/// Verify a vote proof for `slots` slots.
#[allow(clippy::too_many_arguments)]
pub fn verify_vote(
    pid: &Dg,
    root: &Dg,
    epoch: u32,
    excl: &[F],
    msg: &Dg,
    slots: usize,
    out: &VoteOut,
    proof: &[u8],
) -> bool {
    if slots == 0 || slots > MAX_SLOTS || excl.len() > MAX_EXCL {
        return false;
    }
    if out.lams.len() != out.kaps.len() || out.lams.len() > slots {
        return false;
    }
    let xr = xrows(excl.len());
    let t = transcript(excl, xr, slots, &out.lams, &out.kaps);
    let air = RepAir::new(Mode::Vote { slots, xrows: xr });
    verify_bytes(&air, proof, &vote_public(pid, out, root, &t, msg, epoch))
}
