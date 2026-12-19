//! ZK-REP v0: honest proofs verify, every cheat is refused, and the proof shows nothing beyond its statement.
use zbond_zkrep::Ring;
use zbond_zkrep::*;

fn d(tag: &str) -> Dg {
    digest(b"test", tag.as_bytes())
}

struct World {
    tree: Tree,
    s: Dg,
    mine: Vec<(usize, Dg, Dg, u32, u32)>, // (leaf index, n, cp, w, ep)
}

fn world() -> World {
    let s = d("alice secret");
    let mut tree = Tree::default();
    let mut mine = Vec::new();
    // other people's leaves around ours
    for i in 0..5 {
        tree.leaves.push(leaf(&d(&format!("other {i}")), 1000, 0));
    }
    for (k, (w, ep)) in [(2000u32, 0u32), (1500, 1), (3000, 1)].iter().enumerate() {
        let n = d(&format!("deal {k}"));
        let cp = d(&format!("partner {k}"));
        let cm = cm_of(&s, &n, &cp);
        mine.push((tree.leaves.len(), n, cp, *w, *ep));
        tree.leaves.push(leaf(&cm, *w, *ep));
        tree.leaves.push(leaf(&d(&format!("x {k}")), 500, 0));
    }
    World { tree, s, mine }
}

fn slots(w: &World, take: usize) -> Vec<Slot> {
    w.mine
        .iter()
        .take(take)
        .map(|(i, n, cp, ww, ep)| Slot {
            n: *n,
            cp: *cp,
            w: *ww,
            ep: *ep,
            path: w.tree.path(*i),
        })
        .collect()
}

#[test]
fn tree_paths_reach_the_root() {
    let w = world();
    let root = w.tree.root();
    for (i, l) in w.tree.leaves.iter().enumerate() {
        let mut c = *l;
        for (sib, right) in w.tree.path(i) {
            c = if right {
                compress(&sib, &c)
            } else {
                compress(&c, &sib)
            };
        }
        assert_eq!(c, root, "leaf {i}");
    }
}

#[test]
fn bind_proof() {
    let s = d("s");
    let (n, cp, msg) = (d("n"), d("cp"), d("msg"));
    let (tau, cm, pf) = prove_bind(&s, &n, &cp, &msg);
    assert_eq!(tau, tau_of(&s));
    assert_eq!(cm, cm_of(&s, &n, &cp));
    println!("bind proof: {} bytes", pf.len());
    assert!(verify_bind(&tau, &n, &cp, &cm, &msg, &pf));
    // another tau, another deal, another commitment, another envelope: refused
    assert!(!verify_bind(&tau_of(&d("t")), &n, &cp, &cm, &msg, &pf));
    assert!(!verify_bind(&tau, &d("n2"), &cp, &cm, &msg, &pf));
    assert!(!verify_bind(&tau, &n, &d("cp2"), &cm, &msg, &pf));
    assert!(!verify_bind(&tau, &n, &cp, &d("cm2"), &msg, &pf));
    assert!(!verify_bind(&tau, &n, &cp, &cm, &d("msg2"), &pf));
    let mut bad = pf.clone();
    let k = bad.len() / 2;
    bad[k] ^= 1;
    assert!(!verify_bind(&tau, &n, &cp, &cm, &msg, &bad));
}

#[test]
fn vote_proof_and_cheats() {
    let w = world();
    let root = w.tree.root();
    let pid = d("poll 1");
    let msg = d("ballot");
    let excl: Vec<F> = (0..11)
        .map(|i| fingerprint(&tau_of(&d(&format!("partner tau {i}")))))
        .collect();
    let epoch = 2u32;
    let used = slots(&w, 3);
    let t0 = std::time::Instant::now();
    let (out, pf) = prove_vote(&w.s, &pid, &root, epoch, &excl, &msg, 4, &used).expect("prove");
    println!("vote proof: {} bytes, {:?}", pf.len(), t0.elapsed());
    // weights 2000>>2 + 1500>>1 + 3000>>1 = 500 + 750 + 1500
    assert_eq!(out.wsum, 2750);
    assert_eq!(out.lams.len(), 3);
    assert_eq!(out.nu, nu_of(&w.s, &pid));
    let t1 = std::time::Instant::now();
    assert!(verify_vote(&pid, &root, epoch, &excl, &msg, 4, &out, &pf));
    println!("verify: {:?}", t1.elapsed());

    // a larger weight, another nullifier, a dropped lam, another root, poll, epoch, message or exclusion list: refused
    let mut o2 = out.clone();
    o2.wsum += 1;
    assert!(!verify_vote(&pid, &root, epoch, &excl, &msg, 4, &o2, &pf));
    let mut o3 = out.clone();
    o3.nu = d("other nu");
    assert!(!verify_vote(&pid, &root, epoch, &excl, &msg, 4, &o3, &pf));
    let mut o4 = out.clone();
    o4.lams.pop();
    o4.kaps.pop();
    assert!(!verify_vote(&pid, &root, epoch, &excl, &msg, 4, &o4, &pf));
    assert!(!verify_vote(
        &pid,
        &d("root"),
        epoch,
        &excl,
        &msg,
        4,
        &out,
        &pf
    ));
    assert!(!verify_vote(
        &d("poll 2"),
        &root,
        epoch,
        &excl,
        &msg,
        4,
        &out,
        &pf
    ));
    assert!(!verify_vote(
        &pid,
        &root,
        epoch + 1,
        &excl,
        &msg,
        4,
        &out,
        &pf
    ));
    assert!(!verify_vote(
        &pid,
        &root,
        epoch,
        &excl,
        &d("m"),
        4,
        &out,
        &pf
    ));
    assert!(!verify_vote(
        &pid,
        &root,
        epoch,
        &excl[..10],
        &msg,
        4,
        &out,
        &pf
    ));
    let mut ex2 = excl.clone();
    ex2[3] += F::ONE;
    assert!(!verify_vote(&pid, &root, epoch, &ex2, &msg, 4, &out, &pf));
    assert!(!verify_vote(&pid, &root, epoch, &excl, &msg, 5, &out, &pf));

    // the same leaves for another poll give unlinkable nullifiers and lams
    let (out2, _) = prove_vote(&w.s, &d("poll 2"), &root, epoch, &excl, &msg, 4, &used).unwrap();
    assert_ne!(out2.nu, out.nu);
    assert!(out2.lams.iter().all(|l| !out.lams.contains(l)));
    assert!(out2.kaps.iter().all(|k| !out.kaps.contains(k)));
}

#[test]
fn excluded_voter_cannot_prove() {
    let w = world();
    let mut excl: Vec<F> = vec![fingerprint(&tau_of(&d("target")))];
    excl.push(fingerprint(&tau_of(&w.s)));
    let r = prove_vote(
        &w.s,
        &d("p"),
        &w.tree.root(),
        1,
        &excl,
        &d("m"),
        2,
        &slots(&w, 1),
    );
    assert!(matches!(r, Err(ProveError::Excluded)));
}

#[test]
fn foreign_leaf_is_refused() {
    let w = world();
    // a leaf of someone else: the prover does not know its secret
    let mut sl = slots(&w, 1);
    sl[0].path = w.tree.path(0);
    let r = prove_vote(&w.s, &d("p"), &w.tree.root(), 1, &[], &d("m"), 1, &sl);
    assert!(matches!(r, Err(ProveError::BadSlot(0))));
    // a weight larger than the leaf holds does not reach the root either
    let mut sl = slots(&w, 1);
    sl[0].w += 1;
    let r = prove_vote(&w.s, &d("p"), &w.tree.root(), 1, &[], &d("m"), 1, &sl);
    assert!(matches!(r, Err(ProveError::BadSlot(0))));
}

#[test]
fn proofs_are_randomized() {
    let s = d("s");
    let (n, cp, msg) = (d("n"), d("cp"), d("msg"));
    let (_, _, p1) = prove_bind(&s, &n, &cp, &msg);
    let (_, _, p2) = prove_bind(&s, &n, &cp, &msg);
    assert_ne!(
        p1, p2,
        "zero-knowledge mode salts commitments and randomizes the trace"
    );
}

/// A dishonest prover: in debug builds Plonky3 checks every constraint and panics while proving; in release builds
/// the proof is produced and the verifier must refuse it.
fn refused(f: impl FnOnce() -> bool + std::panic::UnwindSafe) {
    let debug = cfg!(debug_assertions);
    match std::panic::catch_unwind(f) {
        Err(_) => assert!(debug, "release prover does not check constraints"),
        Ok(ok) => assert!(!ok, "a forged proof verified"),
    }
}

#[test]
fn forged_proofs_are_refused() {
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let w = world();
    let root = w.tree.root();
    let (pid, msg) = (d("p"), d("m"));
    let used = slots(&w, 2);
    // weight sum larger than the leaves give
    refused(|| {
        let (out, pf) =
            forge_vote(&w.s, &pid, &root, 1, &[], &msg, 2, &used, Forge::WSum(9999)).unwrap();
        verify_vote(&pid, &root, 1, &[], &msg, 2, &out, &pf)
    });
    // an excluded member (the target or its partner)
    let excl = vec![fingerprint(&tau_of(&w.s))];
    refused(|| {
        let (out, pf) =
            forge_vote(&w.s, &pid, &root, 1, &excl, &msg, 2, &used, Forge::Excluded).unwrap();
        verify_vote(&pid, &root, 1, &excl, &msg, 2, &out, &pf)
    });
    // leaves that are not in the tree (another weight than the chain wrote)
    let mut fake = used.clone();
    fake[0].w = 4000;
    refused(|| {
        let (out, pf) = forge_vote(
            &w.s,
            &pid,
            &root,
            1,
            &[],
            &msg,
            2,
            &fake,
            Forge::ForeignLeaf,
        )
        .unwrap();
        verify_vote(&pid, &root, 1, &[], &msg, 2, &out, &pf)
    });
    std::panic::set_hook(prev);
}
