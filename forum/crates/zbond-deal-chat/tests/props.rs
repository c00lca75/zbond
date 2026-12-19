//! Unit and property tests beyond the vectors.

use proptest::prelude::*;
use std::sync::OnceLock;
use zbond_deal_chat::error::*;
use zbond_deal_chat::*;

const CHAIN: [u8; 32] = [7u8; 32];
const DEAL: [u8; 32] = [9u8; 32];

struct World {
    buyer: Party,
    seller: Party,
    juror: Party,
}

fn world() -> &'static World {
    static W: OnceLock<World> = OnceLock::new();
    W.get_or_init(|| World {
        buyer: Party::from_seed(&[1u8; 32]),
        seller: Party::from_seed(&[2u8; 32]),
        juror: Party::from_seed(&[3u8; 32]),
    })
}

fn open_pair() -> (Session, Session) {
    let w = world();
    let cert = addr_cert(&CHAIN, &w.seller);
    let seller_pub = verify_addr_cert(&CHAIN, &cert, &w.seller.id()).unwrap();
    let (hs, b) = handshake_send(&CHAIN, &DEAL, &w.buyer, &seller_pub, &[5u8; 32]).unwrap();
    let bid = w.buyer.id();
    let s = handshake_recv(
        &CHAIN,
        &w.seller,
        &hs,
        &|d: &[u8; 32]| (*d == DEAL).then_some(bid),
        &|_: &[u8; 32]| false,
    )
    .unwrap();
    assert_eq!(b.k_root(), s.k_root());
    (b, s)
}

/// A conversation shared by several tests: buyer 0..3, seller replies, anchors.
fn base() -> &'static (Session, Session, Vec<Vec<u8>>) {
    static B: OnceLock<(Session, Session, Vec<Vec<u8>>)> = OnceLock::new();
    B.get_or_init(|| {
        let w = world();
        let (mut b, mut s) = open_pair();
        let mut envs = Vec::new();
        for k in 0..4u64 {
            envs.push(
                b.send(&w.buyer, 0, 100 + k, format!("buyer {k}").as_bytes())
                    .unwrap(),
            );
        }
        s.receive(&envs[0]).unwrap();
        (b, s, envs)
    })
}

#[test]
fn handshake_errors() {
    let w = world();
    let (hs, _) = handshake_send(&CHAIN, &DEAL, &w.buyer, w.seller.public(), &[5u8; 32]).unwrap();
    let bid = w.buyer.id();
    let ok = |d: &[u8; 32]| (*d == DEAL).then_some(bid);
    // duplicate
    let r = handshake_recv(&CHAIN, &w.seller, &hs, &ok, &|_: &[u8; 32]| true);
    assert_eq!(r.unwrap_err().code, E_DC_DUP);
    // wrong deal mapping
    let r = handshake_recv(
        &CHAIN,
        &w.seller,
        &hs,
        &|_: &[u8; 32]| None,
        &|_: &[u8; 32]| false,
    );
    assert_eq!(r.unwrap_err().code, E_DC_PEER);
    // not for me
    let r = handshake_recv(&CHAIN, &w.juror, &hs, &ok, &|_: &[u8; 32]| false);
    assert_eq!(r.unwrap_err().code, E_DC_KEM);
    // wrong chain id → signature over a different transcript
    let r = handshake_recv(&[8u8; 32], &w.seller, &hs, &ok, &|_: &[u8; 32]| false);
    assert_eq!(r.unwrap_err().code, E_DC_SIG);
    // truncated
    let r = handshake_recv(&CHAIN, &w.seller, &hs[..100], &ok, &|_: &[u8; 32]| false);
    assert_eq!(r.unwrap_err().code, E_DC_FORMAT);
}

/// An invitation names the deal and the buyer, verified before the seller added the deal (§2.2a).
#[test]
fn handshake_peek_reads_a_verified_invitation() {
    let w = world();
    let (hs, _) = handshake_send(&CHAIN, &DEAL, &w.buyer, w.seller.public(), &[5u8; 32]).unwrap();
    assert_eq!(
        handshake_peek(&CHAIN, &w.seller, &hs).unwrap(),
        (DEAL, w.buyer.id())
    );
    // not for me, another chain (signature), truncated: no invitation
    assert_eq!(
        handshake_peek(&CHAIN, &w.juror, &hs).unwrap_err().code,
        E_DC_KEM
    );
    assert_eq!(
        handshake_peek(&[8u8; 32], &w.seller, &hs).unwrap_err().code,
        E_DC_SIG
    );
    assert_eq!(
        handshake_peek(&CHAIN, &w.seller, &hs[..100])
            .unwrap_err()
            .code,
        E_DC_FORMAT
    );
    // any flipped byte of the sealed part breaks the AEAD or the key commitment
    let mut bad = hs.clone();
    let n = bad.len() - 1;
    bad[n] ^= 1;
    assert!(handshake_peek(&CHAIN, &w.seller, &bad).is_err());
}

#[test]
fn addr_cert_checks() {
    let w = world();
    let cert = addr_cert(&CHAIN, &w.seller);
    assert!(verify_addr_cert(&CHAIN, &cert, &w.seller.id()).is_ok());
    assert_eq!(
        verify_addr_cert(&CHAIN, &cert, &w.buyer.id())
            .unwrap_err()
            .code,
        E_DC_PEER
    );
    assert_eq!(
        verify_addr_cert(&[0u8; 32], &cert, &w.seller.id())
            .unwrap_err()
            .code,
        E_DC_SIG
    );
    assert_eq!(
        verify_addr_cert(&CHAIN, &cert[..cert.len() - 1], &w.seller.id())
            .unwrap_err()
            .code,
        E_DC_FORMAT
    );
}

#[test]
fn conversation_anchor_disclose_merge_persist() {
    let w = world();
    let (mut b, mut s) = open_pair();
    let e0 = b.send(&w.buyer, 0, 1, b"hello").unwrap();
    let e1 = s.send(&w.seller, 0, 2, b"hi").unwrap(); // concurrent: acks 0 buyer messages
    assert_eq!(s.receive(&e0).unwrap().delivered.len(), 1);
    assert_eq!(b.receive(&e1).unwrap().delivered[0].body, b"hi");
    assert_eq!(b.heads(), s.heads());
    // replay
    assert_eq!(b.receive(&e1).unwrap_err().code, E_DC_REPLAY);
    // own envelope is not in the peer window
    assert_eq!(b.receive(&e0).unwrap_err().code, E_DC_UNKNOWN_TAG);

    // anchor proposed by the seller this time
    let prop = s.anchor_propose(&w.seller).unwrap();
    let full = b.anchor_cosign(&w.buyer, &prop).unwrap();
    s.anchor_accept(&full).unwrap();
    assert_eq!(s.last_anchor(), b.last_anchor());
    // the same anchor again: k must grow
    assert_eq!(s.anchor_accept(&full).unwrap_err().code, E_DC_ANCHOR);

    // А-54.6: padded above the smallest class, still received, disclosed and merged below like any other
    let e2 = b.send_min(&w.buyer, 2, 3, b"shipped?", 2).unwrap();
    assert_eq!(e2[17], 2);
    assert_eq!(e2.len(), e1.len() + 1024 - 256);
    s.receive(&e2).unwrap();

    // persistence round trip
    let s2 = Session::from_bytes(&s.to_bytes()).unwrap();
    assert_eq!(s2.to_bytes(), s.to_bytes());
    assert_eq!(s2.heads(), s.heads());
    assert!(Session::from_bytes(&s.to_bytes()[1..]).is_err());

    // disclosure: gate refuses, then allows
    let gate = MockGate {
        allowed: vec![(DEAL, w.juror.id())],
    };
    let jp = w.juror.public();
    assert_eq!(
        disclose(&s, &MockGate::default(), jp, &[1u8; 32])
            .unwrap_err()
            .code,
        E_DC_NOT_DISPUTED
    );
    let ds = disclose(&s2, &gate, jp, &[1u8; 32]).unwrap();
    let db = disclose(&b, &gate, jp, &[2u8; 32]).unwrap();
    let parties = [w.buyer.id(), w.seller.id()];
    let ts = juror_open(&CHAIN, &DEAL, &w.juror, &ds, parties).unwrap();
    let tb = juror_open(&CHAIN, &DEAL, &w.juror, &db, parties).unwrap();
    assert_eq!(ts.n(0), 2);
    assert_eq!(ts.n(1), 1);
    assert_eq!(ts.anchor.as_ref().unwrap().k, 1);
    assert!(ts.before_anchor(0, 0));
    assert!(!ts.before_anchor(0, 1));
    let m = merge(&ts, &tb).unwrap();
    assert_eq!(m.head(0), ts.head(0));
    // wrong deal / parties / juror
    assert_eq!(
        juror_open(&CHAIN, &[0u8; 32], &w.juror, &ds, parties)
            .unwrap_err()
            .code,
        E_DC_PEER
    );
    assert_eq!(
        juror_open(&CHAIN, &DEAL, &w.juror, &ds, [parties[1], parties[0]])
            .unwrap_err()
            .code,
        E_DC_PEER
    );
    assert_eq!(
        juror_open(&CHAIN, &DEAL, &w.seller, &ds, parties)
            .unwrap_err()
            .code,
        E_DC_PEER
    );

    // too long
    assert_eq!(
        b.send(&w.buyer, 0, 0, &vec![0u8; 16_400]).unwrap_err().code,
        E_DC_TOO_LONG
    );
    // wrong party for the session
    assert_eq!(b.send(&w.seller, 0, 0, b"x").unwrap_err().code, E_DC_PEER);
}

#[test]
fn gap_buffer_and_window() {
    let (b, mut s, envs) = base().clone();
    // envs[0] already delivered to s by base(); deliver 3 then 2 then 1.
    assert_eq!(s.receive(&envs[3]).unwrap_err().code, E_DC_GAP);
    assert_eq!(s.receive(&envs[3]).unwrap_err().code, E_DC_GAP); // duplicate is not stored twice
    assert_eq!(s.pending_len(), 1);
    assert_eq!(s.receive(&envs[2]).unwrap_err().code, E_DC_GAP);
    let r = s.receive(&envs[1]).unwrap();
    assert_eq!(
        r.delivered.iter().map(|d| d.i).collect::<Vec<_>>(),
        vec![1, 2, 3]
    );
    assert_eq!(s.pending_len(), 0);
    assert_eq!(s.heads(), b.heads());
}

#[test]
fn equivocation_detected() {
    let w = world();
    let (b, s, _) = base().clone();
    let mut s_fork = s.clone();
    let mut s = s;
    s.send(&w.seller, 0, 1, b"refund").unwrap();
    s_fork.send(&w.seller, 0, 1, b"no refund").unwrap();
    let gate = MockGate {
        allowed: vec![(DEAL, w.juror.id())],
    };
    let parties = [w.buyer.id(), w.seller.id()];
    let open = |x: &Session, r: u8| {
        juror_open(
            &CHAIN,
            &DEAL,
            &w.juror,
            &disclose(x, &gate, w.juror.public(), &[r; 32]).unwrap(),
            parties,
        )
        .unwrap()
    };
    let e = merge(&open(&s, 1), &open(&s_fork, 2)).unwrap_err();
    assert_eq!(
        (e.code, e.party, e.index),
        (E_DC_EQUIVOCATION, Some(1), Some(0))
    );
    // a shorter, consistent disclosure merges into the longer one
    let m = merge(&open(&b, 3), &open(&s, 4)).unwrap();
    assert_eq!((m.n(0), m.n(1)), (4, 1));
}

#[test]
fn pad_classes() {
    use zbond_deal_chat::prim::{pad, pick_class, unpad};
    assert_eq!(pick_class(255).unwrap(), 1);
    assert_eq!(pick_class(256).unwrap(), 2);
    assert_eq!(pick_class(16384).unwrap_err().code, E_DC_TOO_LONG);
    let p = pad(b"abc", 1).unwrap();
    assert_eq!(p.len(), 256);
    assert_eq!(unpad(&p).unwrap(), b"abc");
    assert_eq!(unpad(&[0u8; 256]).unwrap_err().code, E_DC_PAD);
    assert_eq!(unpad(&[1u8, 0x81, 0]).unwrap_err().code, E_DC_PAD);
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 12, .. ProptestConfig::default() })]

    /// Any delivery order of the buyer's messages converges to the same transcript.
    #[test]
    fn any_order_converges(perm in Just((1usize..4).collect::<Vec<_>>()).prop_shuffle()) {
        let (b, mut s, envs) = base().clone();
        let mut delivered = vec![0u64];
        for &k in &perm {
            match s.receive(&envs[k]) {
                Ok(r) => delivered.extend(r.delivered.iter().map(|d| d.i)),
                Err(e) => prop_assert_eq!(e.code, E_DC_GAP),
            }
        }
        prop_assert_eq!(delivered, vec![0, 1, 2, 3]);
        prop_assert_eq!(s.heads(), b.heads());
    }

    /// Flipping any single bit of an envelope makes it rejected without changing state.
    #[test]
    fn bit_flip_rejected(pos in 0usize..5013 * 8) {
        let (_, s0, envs) = base();
        let mut env = envs[1].clone();
        let byte = pos / 8 % env.len();
        env[byte] ^= 1 << (pos % 8);
        let mut s = s0.clone();
        let before = s.to_bytes();
        let r = s.receive(&env);
        prop_assert!(r.is_err());
        let code = r.unwrap_err().code;
        if code != E_DC_GAP {
            prop_assert_eq!(s.to_bytes(), before);
        }
        // the genuine envelope is still accepted afterwards
        prop_assert!(s.receive(&envs[1]).is_ok());
    }

    /// Random bytes never panic any parser.
    #[test]
    fn random_input_no_panic(data in proptest::collection::vec(any::<u8>(), 0..2000), first in 0u8..3) {
        let w = world();
        let (_, s0, _) = base();
        let mut d = data.clone();
        if !d.is_empty() { d[0] = first; }
        let mut s = s0.clone();
        let _ = s.receive(&d);
        let bid = w.buyer.id();
        let _ = handshake_recv(&CHAIN, &w.seller, &d, &|x: &[u8; 32]| (*x == DEAL).then_some(bid), &|_: &[u8; 32]| false);
        let _ = juror_open(&CHAIN, &DEAL, &w.juror, &d, [w.buyer.id(), w.seller.id()]);
        let _ = verify_addr_cert(&CHAIN, &d, &w.seller.id());
        let _ = Session::from_bytes(&d);
        let _ = s.anchor_accept(&d);
    }

    /// Random-length envelopes of the right shape (valid header) never panic and are rejected.
    #[test]
    fn shaped_garbage_rejected(class in 0u8..6, tail in proptest::collection::vec(any::<u8>(), 0..64)) {
        let (_, s0, _) = base();
        let mut s = s0.clone();
        let c = [0usize, 256, 1024, 4096, 16384, 0][class as usize];
        let mut env = vec![0x01];
        env.extend_from_slice(&tail);
        env.resize(50, 0);
        env[17] = class;
        env.resize(50 + c + 4707, 0xAA);
        prop_assert!(s.receive(&env).is_err());
    }
}
