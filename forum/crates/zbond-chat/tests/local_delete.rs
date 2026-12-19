//! `45` §1: clear and delete a chat on this device, and the panic erase. Local only: the other side keeps its copy.
use zbond_chat::{init, AnchorPolicy, Home};

#[test]
fn clear_delete_erase() {
    let root = std::env::temp_dir().join(format!("zbond-localdel-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let relay = root.join("relay");
    let b_id = init(&root.join("b"), &relay, Some([11; 32])).unwrap();
    let s_id = init(&root.join("s"), &relay, Some([12; 32])).unwrap();
    let b = Home::load(&root.join("b"), &relay).unwrap();
    let s = Home::load(&root.join("s"), &relay).unwrap();
    let deal = [13u8; 32];
    let dh = hex::encode(deal);
    b.add_deal(&deal, "buyer", &s_id, "laptop").unwrap();
    b.open(&b.deal(&dh).unwrap()).unwrap();
    s.add_deal(&deal, "seller", &b_id, "").unwrap();
    s.sync(AnchorPolicy::Park).unwrap();
    b.propose_terms(&dh, 100_000_000, 1_900_000_000, "laptop")
        .unwrap();
    b.send(&dh, 0, b"secret pickup code 4711").unwrap();
    s.sync(AnchorPolicy::Park).unwrap();
    let log = s.log(&dh);
    assert!(log.iter().any(|l| l.text.contains("4711")), "{log:?}");
    assert!(log.iter().any(|l| l.kind == 1));

    // clear: the text goes, the price stays (the deal runs on it)
    assert_eq!(s.clear_chat(&dh).unwrap(), 1);
    let log = s.log(&dh);
    assert!(!log.iter().any(|l| l.text.contains("4711")));
    assert!(log.iter().any(|l| l.kind == 1));
    assert!(
        !std::fs::read_to_string(root.join("s/log").join(format!("{dh}.jsonl")))
            .unwrap()
            .contains("4711")
    );
    s.sync(AnchorPolicy::Park).unwrap();
    assert!(
        !s.log(&dh).iter().any(|l| l.text.contains("4711")),
        "a sync brought the cleared text back"
    );
    // the buyer keeps their copy
    assert!(b.log(&dh).iter().any(|l| l.text.contains("4711")));

    // delete: the chat, its keys and its request are gone, and a sync does not bring them back
    s.delete_chat(&dh).unwrap();
    assert!(s.deals().is_empty());
    assert!(s.session(&dh).unwrap().is_none());
    assert!(s.log(&dh).is_empty());
    b.send(&dh, 0, b"are you there").unwrap();
    s.sync(AnchorPolicy::Park).unwrap();
    assert!(s.deals().is_empty() && s.log(&dh).is_empty());
    assert!(s.invitations().is_empty());
    assert!(s.delete_chat(&dh).is_err());

    // panic: nothing of the account is left on the device
    let money = s.money_seed().unwrap();
    assert_ne!(money, [12; 32], "the money seed is not the identity seed");
    s.erase_all().unwrap();
    let left: Vec<_> = walkdir(&root.join("s"));
    assert!(left.is_empty(), "left after erase: {left:?}");
    assert!(Home::load(&root.join("s"), &relay).is_err());
    let _ = std::fs::remove_dir_all(&root);
}

fn walkdir(d: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut v = vec![];
    if let Ok(rd) = std::fs::read_dir(d) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                v.extend(walkdir(&p));
            } else {
                v.push(p);
            }
        }
    }
    v
}
