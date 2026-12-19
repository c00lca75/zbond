//! А-113: a reload reads only what is new on the relay. The blob folder hides the kind of every record (UB-1), so a
//! client sorts it by reading blobs one by one: in the browser one HTTP round trip each (447 blobs on the test relay,
//! about 430 ms per request, minutes per page reload). The kinds a home has seen are kept in the home, together with
//! the certificates and disclosures it already took in, so a reload reads none of the old blobs.
use std::path::{Path, PathBuf};

use zbond_chat::{blob_reads, init, ub, AnchorPolicy, Home};

/// The kind index and the blob cache of a process serve one home at a time (as in the app), so these tests, which
/// open several homes in one binary, take turns.
static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn serial() -> std::sync::MutexGuard<'static, ()> {
    ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner())
}

fn root(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("zbond-index-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    d
}

/// Buyer and seller with an open chat, one message each way and a profile, all synced: the relay is settled and the
/// seller's home has the index of it.
fn settled(root: &Path) -> (PathBuf, Home, [u8; 32]) {
    let relay = root.join("relay");
    let b_id = init(&root.join("b"), &relay, Some([31; 32])).unwrap();
    let s_id = init(&root.join("s"), &relay, Some([32; 32])).unwrap();
    let b = Home::load(&root.join("b"), &relay).unwrap();
    let s = Home::load(&root.join("s"), &relay).unwrap();
    let deal = [33u8; 32];
    b.add_deal(&deal, "buyer", &s_id, "x").unwrap();
    b.open(&b.deal(&hex::encode(deal)).unwrap()).unwrap();
    s.add_deal(&deal, "seller", &b_id, "x").unwrap();
    s.sync(AnchorPolicy::Park).unwrap();
    s.publish_profile("seller").unwrap();
    b.sync(AnchorPolicy::Park).unwrap();
    b.send(&hex::encode(deal), 0, b"hello").unwrap();
    s.sync(AnchorPolicy::Park).unwrap();
    s.send(&hex::encode(deal), 0, b"hi").unwrap();
    b.sync(AnchorPolicy::Park).unwrap();
    b.publish_profile("buyer").unwrap();
    s.sync(AnchorPolicy::Park).unwrap(); // the seller has seen everything on the relay now
    (relay, s, s_id)
}

fn blobs_of(relay: &Path, kind: ub::Kind) -> Vec<PathBuf> {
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
fn a_reload_reads_no_blob() {
    let root = root("reload");
    let _g = serial();
    let (relay, s, _s_id) = settled(&root);
    // the relay has every kind of record: nothing of it must be read again
    assert!(!blobs_of(&relay, ub::Kind::Cert).is_empty());
    assert!(!blobs_of(&relay, ub::Kind::Envelope).is_empty());
    assert!(!blobs_of(&relay, ub::Kind::Profile).is_empty());

    let before = blob_reads();
    let again = Home::load(&root.join("s"), &relay).unwrap();
    let ev = again.sync(AnchorPolicy::Park).unwrap();
    assert!(ev.is_empty(), "{ev:?}");
    assert_eq!(blob_reads() - before, 0, "a reload read old blobs again");
    // and the same for the calls the UI makes right after a reload
    let before = blob_reads();
    assert_eq!(again.invitations(), vec![]);
    assert_eq!(again.nick_of(&s.me.id()).as_deref(), Some("seller"));
    let _ = again.peer_public(&s.me.id());
    assert_eq!(blob_reads() - before, 0);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn one_new_message_costs_one_read() {
    let root = root("new");
    let _g = serial();
    let (relay, _s, _s_id) = settled(&root);
    let b = Home::load(&root.join("b"), &relay).unwrap();
    let deal = [33u8; 32];
    b.send(&hex::encode(deal), 0, b"one more").unwrap();

    let again = Home::load(&root.join("s"), &relay).unwrap();
    let before = blob_reads();
    let ev = again.sync(AnchorPolicy::Park).unwrap();
    assert_eq!(blob_reads() - before, 1, "exactly the new envelope is read");
    assert!(
        ev.iter()
            .any(|e| matches!(e, zbond_chat::Event::Message { .. })),
        "{ev:?}"
    );
    // a second sync sees nothing new at all
    let before = blob_reads();
    again.sync(AnchorPolicy::Park).unwrap();
    assert_eq!(blob_reads() - before, 0);
    let _ = std::fs::remove_dir_all(&root);
}

/// The index says what a name should hold; the bytes are still checked. Swapped bytes are dropped even though the
/// home "knows" the name (the reader has no local copy of that certificate yet).
#[test]
fn swapped_bytes_are_still_dropped() {
    let root = root("swap");
    let _g = serial();
    let (relay, _s, _s_id) = settled(&root);
    let b_id = Home::load(&root.join("b"), &relay).unwrap().me.id();
    // a third party that never read the relay: it sorts the folder and reads every certificate now
    init(&root.join("c"), &relay, Some([34; 32])).unwrap();
    let c = Home::load(&root.join("c"), &relay).unwrap();

    // b's certificate and another one, each put where the other was
    let certs = blobs_of(&relay, ub::Kind::Cert);
    let holds = |p: &PathBuf, id: &[u8; 32]| {
        ub::unwrap(&std::fs::read(p).unwrap())
            .map(|(_, inner)| inner.windows(32).any(|w| w == id))
            .unwrap_or(false)
    };
    let mine = certs.iter().find(|p| holds(p, &b_id)).unwrap().clone();
    let other = certs.iter().find(|p| !holds(p, &b_id)).unwrap().clone();
    let (bm, bo) = (
        std::fs::read(&mine).unwrap(),
        std::fs::read(&other).unwrap(),
    );
    std::fs::write(&mine, &bo).unwrap();
    std::fs::write(&other, &bm).unwrap();
    // the names are in the index, so they are listed; their bytes do not hash to them, so nothing is taken in
    assert!(
        c.peer_public(&b_id).is_err(),
        "swapped bytes must not be used as a certificate"
    );
    std::fs::write(&mine, &bm).unwrap();
    std::fs::write(&other, &bo).unwrap();
    assert!(c.peer_public(&b_id).is_ok(), "restored, not poisoned");
    let _ = std::fs::remove_dir_all(&root);
}

/// The index follows the folder: a blob the relay no longer has is forgotten, so its file does not grow forever.
#[test]
fn the_index_follows_the_relay() {
    let root = root("prune");
    let _g = serial();
    let (relay, s, _s_id) = settled(&root);
    let index = root.join("s").join("relay-kinds.json");
    let read = || -> std::collections::BTreeMap<String, u8> {
        let v: serde_json::Value = serde_json::from_slice(&std::fs::read(&index).unwrap()).unwrap();
        v["kinds"]
            .as_object()
            .unwrap()
            .iter()
            .map(|(k, x)| (k.clone(), x.as_u64().unwrap() as u8))
            .collect()
    };
    assert!(!read().is_empty(), "the home kept the kinds");
    // a handshake for nobody in particular, then gone from the relay again
    let junk = ub::wrap(ub::Kind::Handshake, b"anyone");
    let name = format!("{}.bin", blake3::hash(&junk).to_hex());
    std::fs::write(relay.join(ub::DIR).join(&name), &junk).unwrap();
    s.sync(AnchorPolicy::Park).unwrap();
    assert_eq!(read().get(&name), Some(&1));
    std::fs::remove_file(relay.join(ub::DIR).join(&name)).unwrap();
    s.sync(AnchorPolicy::Park).unwrap();
    assert_eq!(read().get(&name), None, "a gone blob is not kept");
    let _ = std::fs::remove_dir_all(&root);
}
