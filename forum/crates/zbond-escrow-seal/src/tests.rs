use super::*;
use rand_core::OsRng;

const CID: [u8; 32] = [0xC1; 32];
const SH: [u8; 32] = [0x5E; 32];

fn ctx() -> [u8; 32] {
    ctx_hash(&CID, &[1; 32], &[2; 32], &[0xB0; 32], &[0x5E; 32])
}

/// Runs the two-dealer DKG until an even-ỹ key comes out (as the protocol does).
fn dkg() -> (Dealer, Dealer, Group, usize) {
    for tries in 1..100 {
        let b = Dealer::new(1, ctx(), &mut OsRng).unwrap();
        let s = Dealer::new(2, ctx(), &mut OsRng).unwrap();
        // commit before reveal; each checks the other's reveal against the earlier commitment
        let (cb, cs) = (b.commit(), s.commit());
        verify_reveal(&ctx(), &s.reveal, &cs).unwrap();
        verify_reveal(&ctx(), &b.reveal, &cb).unwrap();
        match Group::new(&b.reveal, &s.reveal) {
            Ok(gr) => return (b, s, gr, tries),
            Err(SealError::OddY) => continue,
            Err(e) => panic!("{e}"),
        }
    }
    panic!("no even key in 100 tries");
}

fn validators() -> Vec<Party> {
    (0..3u8)
        .map(|i| Party::from_seed(&[0x70 + i; 32]))
        .collect()
}
fn kem_of(v: &[Party]) -> Vec<(Vec<u8>, [u8; 32])> {
    v.iter()
        .map(|p| (p.public().ek.clone(), p.public().x_pk))
        .collect()
}

#[test]
fn generator_is_spendauth_base() {
    // Not the Pallas generator (p − 1, 2); round-trips; the equality with reddsa's FROST generator is checked in
    // zbond-testnet (`sealed` tests), which links reddsa.
    let gg = g();
    assert!(!bool::from(gg.is_identity()));
    assert_ne!(gg, Point::generator());
    assert_eq!(dec_p(&enc_p(&gg)).unwrap(), gg);
    println!("G = {}", hex(&enc_p(&gg)));
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

#[test]
fn dkg_shares_and_group() {
    let (b, s, gr, _) = dkg();
    let s1 = party_share(&b, &gr, &s.share_for(1)).unwrap();
    let s2 = party_share(&s, &gr, &b.share_for(2)).unwrap();
    assert_eq!(g() * s1, gr.verifying_share(1));
    assert_eq!(g() * s2, gr.verifying_share(2));
    // interpolation of seats 1, 2 gives the group secret; seat 3 lies on the same line
    let y = interpolate0(&[(sx(1), s1), (sx(2), s2)]).unwrap();
    assert_eq!(g() * y, gr.group_key());
    let s3 = b.share_for(3) + s.share_for(3);
    assert_eq!(g() * s3, gr.verifying_share(3));
    assert_eq!(enc_p(&gr.group_key())[31] & 0x80, 0, "even ỹ");
    // a wrong share from the peer is refused
    assert_eq!(
        party_share(&b, &gr, &(s.share_for(1) + Scalar::ONE)),
        Err(SealError::Share)
    );
    // a share for another seat is refused
    assert_eq!(party_share(&b, &gr, &s.share_for(3)), Err(SealError::Share));
    // secret round trip
    let b2 = Dealer::from_secret_bytes(1, ctx(), &b.secret_bytes()[..]).unwrap();
    assert_eq!(b2.reveal, b.reveal);
}

#[test]
fn reveal_commit_and_pok_negatives() {
    let b = Dealer::new(1, ctx(), &mut OsRng).unwrap();
    let c = b.commit();
    // a reveal that differs from the commitment (rogue key chosen after seeing the peer)
    let other = Dealer::new(1, ctx(), &mut OsRng).unwrap();
    assert_eq!(
        verify_reveal(&ctx(), &other.reveal, &c),
        Err(SealError::Commit)
    );
    // rogue key with a fresh commitment but no knowledge of a_0: PoK fails
    let mut rogue = b.reveal.clone();
    rogue.c[0] -= other.reveal.c[0];
    assert_eq!(
        verify_reveal(&ctx(), &rogue, &commit_of(&ctx(), &rogue)),
        Err(SealError::Pok)
    );
    // the proof is bound to the deal context
    let ctx2 = ctx_hash(&CID, &[9; 32], &[2; 32], &[0xB0; 32], &[0x5E; 32]);
    assert_eq!(
        verify_reveal(&ctx2, &b.reveal, &commit_of(&ctx2, &b.reveal)),
        Err(SealError::Pok)
    );
    // bytes
    let rb = Reveal::from_bytes(1, &b.reveal.to_bytes()).unwrap();
    assert_eq!(rb, b.reveal);
    assert!(Reveal::from_bytes(3, &b.reveal.to_bytes()).is_err());
    assert!(
        Reveal::from_bytes(1, &[0u8; 128]).is_err(),
        "identity / zero refused"
    );
}

#[test]
fn odd_y_is_refused() {
    // keep sampling until an odd key appears; Group::new must refuse it
    for _ in 0..200 {
        let b = Dealer::new(1, ctx(), &mut OsRng).unwrap();
        let s = Dealer::new(2, ctx(), &mut OsRng).unwrap();
        let y = b.reveal.c[0] + s.reveal.c[0];
        if enc_p(&y)[31] & 0x80 != 0 {
            assert_eq!(Group::new(&b.reveal, &s.reveal), Err(SealError::OddY));
            return;
        }
    }
    panic!("no odd key in 200 tries");
}

struct Sealed {
    gr: Group,
    seals: [SealPub; 2],
    enc: [Vec<Vec<u8>>; 2],
    s3: Scalar,
}

fn seal_both(v: &[Party]) -> Sealed {
    let (b, s, gr, _) = dkg();
    let kem = kem_of(v);
    let mut seals = vec![];
    let mut enc = vec![];
    for (me, peer) in [(&b, [0x5E; 32]), (&s, [0xB0; 32])] {
        let body = build_seal(me, &gr, &peer, &CID, &SH, 2, &kem, None, &mut OsRng).unwrap();
        let EscBody::Seal {
            c,
            d,
            enc: e,
            dealer,
            ..
        } = body
        else {
            panic!()
        };
        assert_eq!(dealer, u64::from(me.seat));
        assert!(e.iter().all(|x| x.len() == SEALED_PIECE_LEN));
        seals.push(SealPub::from_bytes(&c, &d).unwrap());
        enc.push(e);
    }
    let s3 = b.share_for(3) + s.share_for(3);
    Sealed {
        gr,
        seals: [seals[0].clone(), seals[1].clone()],
        enc: [enc[0].clone(), enc[1].clone()],
        s3,
    }
}

#[test]
fn seal_check_release_reconstruct() {
    let v = validators();
    let x = seal_both(&v);
    let arb = Party::from_seed(&[0xA0; 32]);
    let arb_id = [0xAA; 32];
    let mut rel = vec![];
    for seat in 0..3u64 {
        let own = [&x.enc[0][seat as usize][..], &x.enc[1][seat as usize][..]];
        let p = validator_open(&v[seat as usize], &CID, &SH, seat, &x.seals, own).unwrap();
        rel.push((
            seat,
            release_to_arbiter(
                &p,
                &arb.public().ek,
                &arb.public().x_pk,
                &arb_id,
                &CID,
                &SH,
                seat,
                &mut OsRng,
            )
            .unwrap(),
        ));
    }
    // any 2 of 3 releases reconstruct s_3 and pass [s_3]G = Y_3
    for pair in [[0usize, 1], [0, 2], [1, 2]] {
        let r: Vec<_> = pair.iter().map(|i| rel[*i].clone()).collect();
        let (s3, rej) =
            arbiter_reconstruct(&arb, &arb_id, &CID, &SH, &x.gr, &x.seals, 2, &r).unwrap();
        assert_eq!(s3, x.s3);
        assert!(rej.is_empty());
    }
    // below threshold
    assert_eq!(
        arbiter_reconstruct(&arb, &arb_id, &CID, &SH, &x.gr, &x.seals, 2, &rel[..1]).unwrap_err(),
        SealError::Threshold {
            dealer: 1,
            have: 1,
            need: 2
        }
    );
    // wrong arbiter key: nothing opens
    let other = Party::from_seed(&[0xA1; 32]);
    assert!(matches!(
        arbiter_reconstruct(&other, &arb_id, &CID, &SH, &x.gr, &x.seals, 2, &rel),
        Err(SealError::Threshold { .. })
    ));
    // right key, but the releases were bound to another arbiter id (AD)
    assert!(matches!(
        arbiter_reconstruct(&arb, &[0xAB; 32], &CID, &SH, &x.gr, &x.seals, 2, &rel),
        Err(SealError::Threshold { .. })
    ));
    // another escrow's setup hash
    assert!(matches!(
        arbiter_reconstruct(&arb, &arb_id, &CID, &[0; 32], &x.gr, &x.seals, 2, &rel),
        Err(SealError::Threshold { .. })
    ));
    // a malicious validator releases a garbage piece: rejected, the other two still suffice
    let mut bad = rel.clone();
    let garbage = [Scalar::from(7u64), Scalar::from(8u64)];
    bad[1] = (
        1,
        release_to_arbiter(
            &garbage,
            &arb.public().ek,
            &arb.public().x_pk,
            &arb_id,
            &CID,
            &SH,
            1,
            &mut OsRng,
        )
        .unwrap(),
    );
    let (s3, rej) =
        arbiter_reconstruct(&arb, &arb_id, &CID, &SH, &x.gr, &x.seals, 2, &bad).unwrap();
    assert_eq!(s3, x.s3);
    assert_eq!(rej, vec![(1, 1), (1, 2)]);
    // with only that garbage and one good release: below threshold, never a wrong key
    assert!(matches!(
        arbiter_reconstruct(&arb, &arb_id, &CID, &SH, &x.gr, &x.seals, 2, &bad[..2]),
        Err(SealError::Threshold { .. })
    ));
    // a seal whose commitments are not the group's (seals swapped) is refused
    let swapped = [x.seals[1].clone(), x.seals[0].clone()];
    assert!(arbiter_reconstruct(&arb, &arb_id, &CID, &SH, &x.gr, &swapped, 2, &rel).is_err());
}

#[test]
fn validator_negatives() {
    let v = validators();
    let x = seal_both(&v);
    // the piece of seat 0 opened by seat 1's key: does not open
    let own = [&x.enc[0][0][..], &x.enc[1][0][..]];
    assert_eq!(
        validator_open(&v[1], &CID, &SH, 0, &x.seals, own).unwrap_err(),
        SealError::Open { dealer: 1, seat: 0 }
    );
    // a seal moved to another escrow (AD binds setup_hash) does not open
    assert!(matches!(
        validator_open(&v[0], &CID, &[1; 32], 0, &x.seals, own),
        Err(SealError::Open { .. })
    ));
    // wrong commitments (another dealer's D): bad piece
    let mut wrong = x.seals.clone();
    wrong[0].d = wrong[1].d.clone();
    assert_eq!(
        validator_open(&v[0], &CID, &SH, 0, &wrong, own).unwrap_err(),
        SealError::BadPiece { dealer: 1, seat: 0 }
    );
    // a malicious dealer seals a piece that is not on its polynomial
    let kem = kem_of(&v);
    let bogus = seal_pieces(
        &CID,
        &SH,
        2,
        &[Scalar::ONE, Scalar::ONE, Scalar::ONE],
        &kem,
        &mut OsRng,
    )
    .unwrap();
    let own = [&x.enc[0][2][..], &bogus[2][..]];
    assert_eq!(
        validator_open(&v[2], &CID, &SH, 2, &x.seals, own).unwrap_err(),
        SealError::BadPiece { dealer: 2, seat: 2 }
    );
    // a dealer that sub-shares something other than f_i(3) cannot make pieces verify against D_i0 = C_i0 + 3·C_i1
    let fake = sub_share_with(&Scalar::from(42u64), &[Scalar::from(5u64)], 3);
    let fake_pub = [
        x.seals[0].clone(),
        SealPub {
            c: x.seals[1].c,
            d: fake.d.clone(),
        },
    ];
    assert!(!check_piece(
        &fake_pub[1].c,
        &fake_pub[1].d,
        0,
        &fake.pieces[0]
    ));
}

#[test]
fn interpolation_and_hash_vectors() {
    // f(x) = 5 + 7x: f(1) = 12, f(3) = 26 → f(0) = 5
    assert_eq!(
        interpolate0(&[(sx(1), sx(12)), (sx(3), sx(26))]).unwrap(),
        sx(5)
    );
    assert!(interpolate0(&[(sx(1), sx(12)), (sx(1), sx(12))]).is_err());
    // H_esc matches the definition (length-prefixed domain under the escrow personalization)
    let mut p = [0u8; 16];
    p[..14].copy_from_slice(H_ESC_PERSONAL);
    let want = blake2b_simd::Params::new()
        .hash_length(32)
        .personal(&p)
        .hash(b"\x02abc");
    assert_eq!(&h_esc("ab", &[b"c"])[..], want.as_bytes());
}

/// §15.15 (D-93): a seat re-seals its two pieces to its key of a later epoch; only that key opens them, only with the
/// same epoch and seat in the AD; the re-sealed pieces release and reconstruct like the original ones.
#[test]
fn reseal_to_epoch_key_and_open() {
    let v = validators();
    let x = seal_both(&v);
    let seat = 1u64;
    let own = [&x.enc[0][1][..], &x.enc[1][1][..]];
    let p = validator_open(&v[1], &CID, &SH, seat, &x.seals, own).unwrap();
    let next = Party::from_seed(&[0x91; 32]);
    let rs = reseal_own(
        &p,
        &next.public().ek,
        &next.public().x_pk,
        &CID,
        &SH,
        seat,
        5,
        &mut OsRng,
    )
    .unwrap();
    assert!(rs.iter().all(|c| c.len() == SEALED_PIECE_LEN));
    let r = [&rs[0][..], &rs[1][..]];
    assert_eq!(
        open_rotated(&next, &CID, &SH, seat, 5, &x.seals, r).unwrap(),
        p
    );
    // the old key does not open the re-sealed pieces; the epoch, the seat and the KDF are bound
    assert!(open_rotated(&v[1], &CID, &SH, seat, 5, &x.seals, r).is_err());
    assert!(open_rotated(&next, &CID, &SH, seat, 4, &x.seals, r).is_err());
    assert!(open_rotated(&next, &CID, &SH, 2, 5, &x.seals, r).is_err());
    assert!(open_rotated(&next, &CID, &[1; 32], seat, 5, &x.seals, r).is_err());
    assert!(validator_open(&next, &CID, &SH, seat, &x.seals, r).is_err());
    // the original seals do not open with the new key (it never saw them)
    assert!(validator_open(&next, &CID, &SH, seat, &x.seals, own).is_err());
    // one key per dealer's seal (the two seals may name different epochs)
    assert_eq!(
        validator_open_each([&v[1], &v[1]], &CID, &SH, seat, &x.seals, own).unwrap(),
        p
    );
}
