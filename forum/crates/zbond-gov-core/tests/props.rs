//! Property tests: CBOR canonicity, ElGamal homomorphism, OR-proof completeness/soundness-ish,
//! threshold tally correctness, revote consistency of encrypted sums.

mod common;

use common::*;
use ff::Field;
use group::Group;
use proptest::prelude::*;
use zbond_gov_core::ballot::{self, Choice};
use zbond_gov_core::cbor::{decode, encode, Value};
use zbond_gov_core::group::{decode_point, encode_point, gen, Point, Scalar};
use zbond_gov_core::state::Ballot;

fn arb_scalar() -> impl Strategy<Value = Scalar> {
    any::<[u8; 32]>().prop_map(|b| {
        let mut w = [0u8; 64];
        w[..32].copy_from_slice(&b);
        <Scalar as ff::FromUniformBytes<64>>::from_uniform_bytes(&w)
    })
}

fn arb_value() -> impl Strategy<Value = Value> {
    let leaf = prop_oneof![
        any::<u64>().prop_map(Value::Uint),
        (0u64..30).prop_map(Value::Uint),
        prop::collection::vec(any::<u8>(), 0..40).prop_map(Value::Bytes),
        "[a-zA-Z0-9 ЖЗ]{0,30}".prop_map(Value::Text),
        Just(Value::Null),
        any::<bool>().prop_map(Value::Bool),
    ];
    leaf.prop_recursive(4, 64, 8, |inner| {
        prop_oneof![
            prop::collection::vec(inner.clone(), 0..6).prop_map(Value::Array),
            prop::collection::btree_map(any::<u64>(), inner.clone(), 0..6).prop_map(
                |m| Value::Map(m.into_iter().map(|(k, v)| (Value::Uint(k), v)).collect())
            ),
            (
                1usize..5,
                prop::collection::btree_map(prop::collection::vec(any::<u8>(), 4), inner, 0..5)
            )
                .prop_map(|(l, m)| Value::Map(
                    m.into_iter()
                        .map(|(k, v)| (Value::Bytes(k[..l].to_vec()), v))
                        .collect::<Vec<_>>()
                )),
        ]
    })
}

/// Drops duplicate keys after truncation in bstr-keyed maps (so the value is representable).
fn normalize(v: Value) -> Value {
    match v {
        Value::Array(a) => Value::Array(a.into_iter().map(normalize).collect()),
        Value::Map(m) => {
            let mut seen = std::collections::BTreeMap::new();
            for (k, val) in m {
                seen.entry(encode(&k)).or_insert((k, normalize(val)));
            }
            Value::Map(seen.into_values().collect())
        }
        x => x,
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 256, .. ProptestConfig::default() })]

    #[test]
    fn cbor_roundtrip_canonical(v in arb_value()) {
        let v = normalize(v);
        let e = encode(&v);
        let d = decode(&e).expect("canonical encoding decodes");
        prop_assert_eq!(&d, &v); // `normalize` produced sorted maps
        prop_assert_eq!(encode(&d), e);
    }

    #[test]
    fn cbor_decoder_accepts_only_canonical(bytes in prop::collection::vec(any::<u8>(), 0..64)) {
        if let Ok(v) = decode(&bytes) {
            prop_assert_eq!(encode(&v), bytes);
        }
    }

    #[test]
    fn cbor_mutation_never_yields_noncanonical(v in arb_value(), pos in any::<prop::sample::Index>(), x in any::<u8>()) {
        let mut e = encode(&normalize(v));
        let i = pos.index(e.len());
        e[i] = x;
        if let Ok(d) = decode(&e) {
            prop_assert_eq!(encode(&d), e);
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 32, .. ProptestConfig::default() })]

    #[test]
    fn elgamal_homomorphic(sk in arb_scalar(), m1 in 0u64..1000, m2 in 0u64..1000, r1 in arb_scalar(), r2 in arb_scalar()) {
        let pk = gen() * sk;
        let (a1, b1) = ballot::encrypt(&pk, &Scalar::from(m1), &r1);
        let (a2, b2) = ballot::encrypt(&pk, &Scalar::from(m2), &r2);
        let (a, b) = ballot::encrypt(&pk, &Scalar::from(m1 + m2), &(r1 + r2));
        prop_assert_eq!(a1 + a2, a);
        prop_assert_eq!(b1 + b2, b);
        // decrypt with sk
        prop_assert_eq!(ballot::small_dlog(&(b - a * sk), 2000), Some(m1 + m2));
    }

    #[test]
    fn or_proof_complete_and_sound_ish(sk in arb_scalar(), r in arb_scalar(), w in arb_scalar(), cf in arb_scalar(), zf in arb_scalar(),
                                       ctx in prop::collection::vec(any::<u8>(), 104)) {
        let pk = gen() * sk;
        for m in 0..2u8 {
            let (a, b) = ballot::encrypt(&pk, &Scalar::from(m as u64), &r);
            let p = ballot::prove_bit(&pk, &ctx, &a, &b, m, &r, &w, &cf, &zf);
            prop_assert!(ballot::verify_bit(&pk, &ctx, &a, &b, &p));
        }
        // m = 2: the honest prover algorithm, whichever branch it claims, does not verify
        let (a, b) = ballot::encrypt(&pk, &Scalar::from(2u64), &r);
        for branch in 0..2u8 {
            let p = ballot::prove_bit(&pk, &ctx, &a, &b, branch, &r, &w, &cf, &zf);
            prop_assert!(!ballot::verify_bit(&pk, &ctx, &a, &b, &p));
        }
    }

    #[test]
    fn tally_threshold_correct(votes in prop::collection::vec(0u8..3, 0..10),
                               s in arb_scalar(), coeffs in prop::collection::vec(arb_scalar(), 0..4),
                               extra in 0u64..3, pick in any::<u64>()) {
        let t = coeffs.len() as u64 + 1;
        let n = t + extra;
        let shares = ballot::shamir_split(&s, &coeffs, n);
        let pk = gen() * s;
        let mut sums = [Point::identity(); 4];
        let (mut yes, mut no) = (0u64, 0u64);
        for (i, v) in votes.iter().enumerate() {
            let choice = [Choice::No, Choice::Yes, Choice::Abstain][*v as usize];
            match choice { Choice::Yes => yes += 1, Choice::No => no += 1, _ => {} }
            let b = ballot::make_ballot_rand(&pk, &[1; 32], &[2; 32], &[i as u8; 32], choice);
            prop_assert!(ballot::verify_ballot(&pk, &[1; 32], &[2; 32], &[i as u8; 32], &b.ct, &b.proof).is_ok());
            for (sum, c) in sums.iter_mut().zip(b.ct.iter()) { *sum += decode_point(c).unwrap(); }
        }
        // random t-subset of 1..=n
        let mut idx: Vec<u64> = (1..=n).collect();
        let mut p = pick;
        for i in (1..idx.len()).rev() { let j = (p % (i as u64 + 1)) as usize; p /= i as u64 + 1; idx.swap(i, j); }
        let set: Vec<u64> = idx[..t as usize].to_vec();
        let ds_y: Vec<(u64, Point)> = set.iter().map(|&i| (i, sums[0] * shares[i as usize - 1])).collect();
        let ds_n: Vec<(u64, Point)> = set.iter().map(|&i| (i, sums[2] * shares[i as usize - 1])).collect();
        let c = votes.len() as u64;
        prop_assert_eq!(ballot::small_dlog(&(sums[1] - ballot::combine_shares(&ds_y)), c), Some(yes));
        prop_assert_eq!(ballot::small_dlog(&(sums[3] - ballot::combine_shares(&ds_n)), c), Some(no));
        // λ sanity: Σ λ_i s_i = s
        let mut acc = Scalar::ZERO;
        for &i in &set { acc += ballot::lagrange_at_zero(i, &set) * shares[i as usize - 1]; }
        prop_assert_eq!(acc, s);
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 12, .. ProptestConfig::default() })]

    /// Random sequences of encrypted votes and revotes through the STF: the stored sums always equal
    /// the component-wise sum of the current ballots, and the final tally equals the plaintext counts
    /// of the last choice of each voter.
    #[test]
    fn revote_keeps_sums_consistent(seq in prop::collection::vec((0usize..4, 0u8..3), 1..12)) {
        let mut net = Net::new(test_params());
        net.fund_treasury(10_000_000);
        let voters = ["alice", "bob", "carol", "eve"];
        net.nicks(&voters);
        let pid = net.propose("alice", 1000, 3).unwrap(); // h = 3; vote [4, 8)
        net.block(vec![]);
        let mut last: [Option<u8>; 4] = [None; 4];
        let mut msgs = vec![];
        for (who, c) in &seq {
            let choice = [Choice::No, Choice::Yes, Choice::Abstain][*c as usize];
            let first = last[*who].is_none();
            msgs.push(net.vote3(voters[*who], &pid, choice, first));
            last[*who] = Some(*c);
        }
        for r in net.block(msgs) { prop_assert!(r.is_ok()); }
        // sums == Σ current ballots
        let pr = net.st.props[&pid].clone();
        let mut expect = [Point::identity(); 4];
        for (k, b) in net.st.ballots.iter() {
            if k[..32] != pid { continue; }
            if let Ballot::Enc { ct, .. } = b {
                for i in 0..4 { expect[i] += decode_point(&ct[i]).unwrap(); }
            }
        }
        let sums = pr.sums.unwrap();
        for i in 0..4 { prop_assert_eq!(sums[i], encode_point(&expect[i])); }
        prop_assert_eq!(pr.commits, last.iter().filter(|x| x.is_some()).count() as u64);
        // finish: shares from members 2 and 3, tally
        net.until(8);
        let m = vec![net.tally_share(2, &pid), net.tally_share(3, &pid)];
        for r in net.block(m) { prop_assert!(r.is_ok()); }
        net.until(11);
        net.block(vec![]);
        let pr = &net.st.props[&pid];
        let yes = last.iter().filter(|x| **x == Some(1)).count() as u64;
        let no = last.iter().filter(|x| **x == Some(0)).count() as u64;
        let commits = last.iter().filter(|x| x.is_some()).count() as u64;
        if commits >= 2 {
            prop_assert_eq!((pr.yes, pr.no, pr.abstain), (yes, no, commits - yes - no));
            prop_assert!(pr.result == 1 || pr.result == 2);
        } else {
            prop_assert_eq!(pr.result, 3);
        }
    }
}
