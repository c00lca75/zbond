//! The relay is content-addressed: a blob whose bytes do not hash to its name is dropped before any parsing.
use zbond_chat::{init, ub, Home};

/// UB-1: every record is a blob in `b/`; the test (like a reader of the code) sorts them by the kind byte.
fn blobs(relay: &std::path::Path, kind: ub::Kind) -> Vec<std::path::PathBuf> {
    let mut v: Vec<_> = std::fs::read_dir(relay.join(ub::DIR))
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            std::fs::read(p)
                .ok()
                .and_then(|b| ub::unwrap(&b).map(|(k, _)| k == kind))
                .unwrap_or(false)
        })
        .collect();
    v.sort();
    v
}

#[test]
fn swapped_blob_is_ignored() {
    let root = std::env::temp_dir().join(format!("zbond-relay-int-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let relay = root.join("relay");
    let b_id = init(&root.join("b"), &relay, Some([7; 32])).unwrap();
    let s_id = init(&root.join("s"), &relay, Some([8; 32])).unwrap();
    let b = Home::load(&root.join("b"), &relay).unwrap();
    let s = Home::load(&root.join("s"), &relay).unwrap();
    let deal = [9u8; 32];
    b.add_deal(&deal, "buyer", &s_id, "x").unwrap();
    b.open(&b.deal(&hex::encode(deal)).unwrap()).unwrap();
    assert_eq!(
        s.invitations(),
        vec![(hex::encode(deal), hex::encode(b_id))]
    );

    let hs_dir = relay.join(ub::DIR);
    let hs = blobs(&relay, ub::Kind::Handshake);
    assert_eq!(hs.len(), 1);
    let name = hs[0].clone();
    let good = std::fs::read(&name).unwrap();
    // the same bytes under another name, and other bytes under the right name: both dropped
    let fresh = || Home::load(&root.join("s"), &relay).unwrap(); // no peek cache
    std::fs::rename(&name, hs_dir.join(format!("{}.bin", "ab".repeat(32)))).unwrap();
    assert!(fresh().invitations().is_empty());
    std::fs::remove_file(hs_dir.join(format!("{}.bin", "ab".repeat(32)))).unwrap();
    let mut bad = good.clone();
    let last = bad.len() - 1;
    bad[last] ^= 1;
    std::fs::write(&name, &bad).unwrap();
    assert!(fresh().invitations().is_empty());
    // restored: visible again
    std::fs::write(&name, &good).unwrap();
    assert_eq!(fresh().invitations().len(), 1);
    let _ = std::fs::remove_dir_all(&root);
}

/// А-59: Mallory may write to the relay and corrupt what a client reads. Junk is dropped without a word, and a
/// corrupted read never sticks: no "rejected" notice, no lost nick, no person made unreachable.
#[test]
fn junk_and_corrupted_reads_harm_nobody() {
    use zbond_chat::{AnchorPolicy, Event};
    let root = std::env::temp_dir().join(format!("zbond-relay-junk-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let relay = root.join("relay");
    let _b_id = init(&root.join("b"), &relay, Some([17; 32])).unwrap();
    let s_id = init(&root.join("s"), &relay, Some([18; 32])).unwrap();
    init(&root.join("c"), &relay, Some([19; 32])).unwrap();
    let b = Home::load(&root.join("b"), &relay).unwrap();
    let s = Home::load(&root.join("s"), &relay).unwrap();
    let deal = [21u8; 32];
    b.add_deal(&deal, "buyer", &s_id, "x").unwrap();
    b.open(&b.deal(&hex::encode(deal)).unwrap()).unwrap();
    s.add_deal(&deal, "seller", &b.me.id(), "x").unwrap();
    s.sync(AnchorPolicy::Park).unwrap();
    s.publish_profile("seller").unwrap();
    assert_eq!(b.nick_of(&s_id).as_deref(), Some("seller"));

    // junk under its own hash: not UB-1 at all, and well-formed blobs of every kind holding junk; nobody is told anything
    let mut junk = vec![b"\xffMALLORY".to_vec(), vec![0xff; ub::C]];
    for k in [1u8, 2, 3, 4, 5] {
        junk.push(ub::wrap(ub::Kind::from_u8(k).unwrap(), b"\xffMALLORY"));
    }
    for j in &junk {
        std::fs::write(
            relay
                .join(ub::DIR)
                .join(format!("{}.bin", blake3::hash(j).to_hex())),
            j,
        )
        .unwrap();
    }
    for h in [&b, &s] {
        let ev = h.sync(AnchorPolicy::Park).unwrap();
        assert!(
            !ev.iter()
                .any(|e| matches!(e, Event::Rejected { .. } | Event::HandshakeRejected { .. })),
            "{ev:?}"
        );
    }
    b.send(&hex::encode(deal), 0, b"still talking").unwrap();
    let ev = s.sync(AnchorPolicy::Park).unwrap();
    assert!(
        ev.iter().any(|e| matches!(e, Event::Message { .. })),
        "{ev:?}"
    );

    // the profile is corrupted on the relay: b already holds it; a newcomer just does not see it yet
    let prof = blobs(&relay, ub::Kind::Profile)
        .into_iter()
        .find(|p| ub::unwrap(&std::fs::read(p).unwrap()).unwrap().1 != b"\xffMALLORY")
        .unwrap();
    let good = std::fs::read(&prof).unwrap();
    std::fs::write(&prof, b"swapped").unwrap();
    assert_eq!(
        b.nick_of(&s_id).as_deref(),
        Some("seller"),
        "cached after one good read"
    );
    let c = Home::load(&root.join("c"), &relay).unwrap();
    assert_eq!(c.nick_of(&s_id), None);
    let pname = prof.file_name().unwrap().to_string_lossy().to_string();
    assert!(
        !c.directory().iter().any(|r| r.file == pname),
        "a swapped record is skipped, not listed as someone's invalid profile"
    );
    std::fs::write(&prof, &good).unwrap();
    assert_eq!(
        c.nick_of(&s_id).as_deref(),
        Some("seller"),
        "read again, not poisoned"
    );

    // the certificates are corrupted: a newcomer cannot reach s now, and can as soon as the bytes are right again
    let certs: Vec<_> = blobs(&relay, ub::Kind::Cert)
        .into_iter()
        .map(|p| {
            let b = std::fs::read(&p).unwrap();
            (p, b)
        })
        .collect();
    assert!(certs.len() >= 3);
    for (p, good) in &certs {
        let mut bad = good.clone();
        bad[10] ^= 1;
        std::fs::write(p, &bad).unwrap();
    }
    let d = Home::load(&root.join("c"), &relay).unwrap();
    assert!(d.peer_public(&s_id).is_err());
    for (p, good) in &certs {
        std::fs::write(p, good).unwrap();
    }
    assert!(d.peer_public(&s_id).is_ok(), "a bad read is not cached");
    let _ = std::fs::remove_dir_all(&root);
}

/// А-102: a chat request (handshake) is opened only if its blob name carries the proof of work. The same request
/// re-wrapped without work (what a spammer saves by skipping it) is not shown and not even decapsulated.
#[test]
fn request_without_work_is_not_shown() {
    let root = std::env::temp_dir().join(format!("zbond-pow-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let relay = root.join("relay");
    let _b_id = init(&root.join("b"), &relay, Some([1; 32])).unwrap();
    let s_id = init(&root.join("s"), &relay, Some([2; 32])).unwrap();
    let b = Home::load(&root.join("b"), &relay).unwrap();
    let deal = [4u8; 32];
    b.add_deal(&deal, "buyer", &s_id, "x").unwrap();
    b.open(&b.deal(&hex::encode(deal)).unwrap()).unwrap();
    let hs = blobs(&relay, ub::Kind::Handshake);
    assert_eq!(hs.len(), 1);
    let name = hs[0].file_name().unwrap().to_str().unwrap().to_string();
    assert!(
        ub::name_bits(&name) >= zbond_chat::HS_WORK_BITS,
        "the request is mined: {name}"
    );
    let good = std::fs::read(&hs[0]).unwrap();
    let (kind, inner) = ub::unwrap(&good).map(|(k, i)| (k, i.to_vec())).unwrap();
    // the same request without work
    std::fs::remove_file(&hs[0]).unwrap();
    let lazy = loop {
        let w = ub::wrap(kind, &inner);
        if ub::zero_bits(blake3::hash(&w).as_bytes()) < zbond_chat::HS_WORK_BITS {
            break w;
        }
    };
    let lazy_name = format!("{}.bin", blake3::hash(&lazy).to_hex());
    std::fs::write(relay.join(ub::DIR).join(&lazy_name), &lazy).unwrap();
    let fresh = || Home::load(&root.join("s"), &relay).unwrap();
    assert!(
        fresh().invitations().is_empty(),
        "a request without work is shown"
    );
    // with the work: shown
    std::fs::write(relay.join(ub::DIR).join(&name), &good).unwrap();
    assert_eq!(fresh().invitations().len(), 1);
    let _ = std::fs::remove_dir_all(&root);
}

/// А-101/А-103: a request the seller was shown stays acceptable while its blob is gone from the relay (wiped, being
/// put back by the buyer's app); a request never seen, or declined, is not.
#[test]
fn shown_request_survives_a_relay_wipe() {
    let root = std::env::temp_dir().join(format!("zbond-known-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let relay = root.join("relay");
    let b_id = init(&root.join("b"), &relay, Some([21; 32])).unwrap();
    let s_id = init(&root.join("s"), &relay, Some([22; 32])).unwrap();
    let b = Home::load(&root.join("b"), &relay).unwrap();
    let s = Home::load(&root.join("s"), &relay).unwrap();
    let deal = [23u8; 32];
    let dh = hex::encode(deal);
    b.add_deal(&deal, "buyer", &s_id, "x").unwrap();
    b.open(&b.deal(&dh).unwrap()).unwrap();
    assert_eq!(s.invitations().len(), 1);
    for p in blobs(&relay, ub::Kind::Handshake) {
        std::fs::remove_file(p).unwrap();
    }
    assert!(s.invitations().is_empty());
    assert_eq!(
        s.known_invitation(&dh),
        Some((dh.clone(), hex::encode(b_id)))
    );
    assert_eq!(s.known_invitation(&"ab".repeat(32)), None);
    s.decline_invitation(&dh, None).unwrap();
    assert_eq!(s.known_invitation(&dh), None);
    let _ = std::fs::remove_dir_all(&root);
}
