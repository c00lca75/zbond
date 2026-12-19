//! FE-1 §9: the home directory, the seed and every session file (k_root) are owner-only on every OS
//! (Unix 0700/0600, Windows protected owner-only DACL), on both sides of a deal.
use zbond_chat::platform::is_private;
use zbond_chat::{init, AnchorPolicy, Home};

#[test]
fn home_seed_and_sessions_are_owner_only() {
    let root = std::env::temp_dir().join(format!("zbond-chat-keyfiles-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let relay = root.join("relay");
    let (b, s) = (root.join("buyer"), root.join("seller"));
    let bid = init(&b, &relay, Some([1; 32])).unwrap();
    let sid = init(&s, &relay, Some([2; 32])).unwrap();
    for h in [&b, &s] {
        assert!(is_private(h).unwrap(), "{}", h.display());
        assert!(is_private(&h.join("seed")).unwrap());
        assert!(!h.join("seed.tmp").exists());
    }
    let deal = [7u8; 32];
    let (hb, hs) = (
        Home::load(&b, &relay).unwrap(),
        Home::load(&s, &relay).unwrap(),
    );
    hb.add_deal(&deal, "buyer", &sid, "t").unwrap();
    hs.add_deal(&deal, "seller", &bid, "t").unwrap();
    hb.open(&hb.deal(&hex::encode(deal)).unwrap()).unwrap();
    hs.sync(AnchorPolicy::Park).unwrap();
    for h in [&b, &s] {
        let f = h
            .join("sessions")
            .join(format!("{}.bin", hex::encode(deal)));
        assert!(f.exists(), "{}", f.display());
        assert!(is_private(&f).unwrap(), "{}", f.display());
    }
    let _ = std::fs::remove_dir_all(&root);
}
