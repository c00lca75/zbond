//! D-84 on the devnet, in-process: seals posted, validators ack from their own replay, dispute → lottery arbiter at
//! the next block, validators release only after `ArbiterAssigned`, the assigned arbiter reconstructs `s_3`
//! (`[s_3]G = Y_3`), another arbiter cannot; refusals of the STF (`--unchecked`) and of the validators' own checks;
//! `zbond-verify` reports the lifecycle as consistent. The demo genesis has the Zcash beacon (§15.14) and seat-key
//! epochs (§15.15): the lottery waits for `t_seal` equal `BeaconVote`s; a seat rotates its key, re-seals its pieces and
//! destroys the old key, after which only the re-sealed pieces open.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use rand_core::OsRng;
use serde_json::json;
use zbond_devnet::client::{signed_env, submit_wait, InProc};
use zbond_devnet::keys::{kem_party, load_genesis, load_validator_keys, KeyFile};
use zbond_devnet::node::{Node, NodeCfg};
use zbond_devnet::{cli, escrow};
use zbond_escrow_seal as es;
use zbond_gov_core::cbor::encode;
use zbond_gov_core::escrow::EscBody;

struct Env {
    demo: PathBuf,
    data: PathBuf,
    api: InProc,
}

impl Env {
    fn new(tag: &str) -> Env {
        Env::with(tag, zbond_devnet::keys::EscrowGenesis::Sealed)
    }
    fn with(tag: &str, mode: zbond_devnet::keys::EscrowGenesis) -> Env {
        let root =
            std::env::temp_dir().join(format!("zbond-devnet-esc-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let demo = root.join("demo");
        let data = root.join("node");
        cli::cmd_genesis_with(&demo, &format!("seed-{tag}"), false, mode).unwrap();
        let g = load_genesis(&demo.join("genesis.cbor")).unwrap();
        assert!(g.escrow.is_some());
        let keys = load_validator_keys(&demo, &g);
        let gb = std::fs::read(demo.join("genesis.cbor")).unwrap();
        let node = Node::open_leader(
            &data,
            Some(&gb),
            keys,
            NodeCfg {
                anchor_every: 0,
                mine_per_block: 1,
                censor_types: vec![],
            },
        )
        .unwrap();
        Env {
            demo,
            data,
            api: InProc {
                node: Arc::new(Mutex::new(node)),
            },
        }
    }
    fn try_run(&self, args: &str) -> Result<String, String> {
        let argv: Vec<String> = args.split_whitespace().map(str::to_string).collect();
        cli::run(&self.api, &self.demo, &argv)
    }
    fn run(&self, args: &str) -> String {
        self.try_run(args)
            .unwrap_or_else(|e| panic!("`zbond {args}` failed: {e}"))
    }
    /// A message from a key file, straight to the node (no own-replay checks of the CLI).
    fn submit(&self, who: &str, body: &EscBody) -> Result<u64, String> {
        let g = load_genesis(&self.demo.join("genesis.cbor")).unwrap();
        let k = KeyFile::load(&self.demo, who).unwrap().key();
        submit_wait(
            &self.api,
            &signed_env(&k, &g.chain_id(), body.typ(), body.to_value()),
        )
        .map(|x| x.1)
    }
    /// Produces blocks until the next one is at least `h`.
    fn wait_to(&self, h: u64) {
        let mut node = self.api.node.lock().unwrap();
        while node.chain.st.height + 1 < h {
            node.produce_block().unwrap();
        }
    }
    /// `t_seal` seats vote the Zcash beacon of a disputed escrow (a wrong z first: refused).
    fn beacon(&self, sh: [u8; 32], z: u64) {
        let vote = |seat: u64, z: u64| EscBody::BeaconVote {
            setup_hash: sh,
            seat,
            z,
            hash: [0x7A; 32],
        };
        let e = self.submit("validator0", &vote(0, z + 1)).unwrap_err();
        assert!(e.contains("E_BEACON_Z"), "{e}");
        let e = self.submit("validator0", &vote(1, z)).unwrap_err();
        assert!(e.contains("E_ESC_SEAT"), "{e}");
        self.submit("validator0", &vote(0, z)).unwrap();
        let mut again = vote(0, z);
        if let EscBody::BeaconVote { hash, .. } = &mut again {
            *hash = [0x7B; 32]; // a second vote of the seat (another hash, so another MsgId)
        }
        let e = self.submit("validator0", &again).unwrap_err();
        assert!(e.contains("E_ESC_DUP"), "{e}");
        self.submit("validator2", &vote(2, z)).unwrap();
    }
}

fn z_of(status: &str) -> u64 {
    status
        .lines()
        .find_map(|l| l.strip_prefix("BEACON_Z="))
        .expect("BEACON_Z")
        .parse()
        .unwrap()
}

#[test]
fn sealed_escrow_lifecycle_on_devnet() {
    let env = Env::new("life");
    let g = load_genesis(&env.demo.join("genesis.cbor")).unwrap();
    let cid = g.chain_id();
    for u in ["alice", "bob", "carol"] {
        env.run(&format!("id register --user {u}"));
    }
    let id = |u: &str| KeyFile::load(&env.demo, u).unwrap().key().id();
    let (buyer, seller) = (id("alice"), id("bob"));

    // two-dealer DKG (in-test), then each dealer's seal of f_i(3) to the validators' KEM keys
    let ctx = es::ctx_hash(&cid, &[1; 32], &[2; 32], &buyer, &seller);
    let (d1, d2, gr) = loop {
        let d1 = es::Dealer::new(1, ctx, &mut OsRng).unwrap();
        let d2 = es::Dealer::new(2, ctx, &mut OsRng).unwrap();
        if let Ok(gr) = es::Group::new(&d1.reveal, &d2.reveal) {
            break (d1, d2, gr);
        }
    };
    let sh = [0x5E; 32]; // stands for the setup v2 hash (the devnet does not need the Zcash setup)
    let cfg = g.escrow.clone().unwrap();
    let kem: Vec<_> = cfg.kem.clone();
    let shx = hex::encode(sh);
    for (u, d, peer) in [("alice", &d1, seller), ("bob", &d2, buyer)] {
        let mut body =
            es::build_seal(d, &gr, &peer, &cid, &sh, cfg.t_seal, &kem, None, &mut OsRng).unwrap();
        if let EscBody::Seal { epoch, .. } = &mut body {
            *epoch = Some(0); // §15.15: genesis keys are the keys of epoch 0
        }
        let f = env.demo.join(format!("{u}.escrow-seal.json"));
        // А-39.3: the CLI posts a seal only if the seat keys it records are the chain's (own replay)
        let bad = zbond_gov_core::escrow::seat_keys_digest(1, &kem);
        std::fs::write(&f, json!({"format": "zbond-escrow-seal-v1", "setup_hash": shx, "body_cbor": hex::encode(encode(&body.to_value())), "seat_keys_digest": hex::encode(bad)}).to_string()).unwrap();
        let e = env
            .try_run(&format!("escrow seal --user {u} --seal {}", f.display()))
            .unwrap_err();
        assert!(e.contains("not the chain's keys"), "{e}");
        let dg = zbond_gov_core::escrow::seat_keys_digest(0, &kem);
        std::fs::write(&f, json!({"format": "zbond-escrow-seal-v1", "setup_hash": shx, "body_cbor": hex::encode(encode(&body.to_value())), "seat_keys_digest": hex::encode(dg)}).to_string()).unwrap();
        env.run(&format!("escrow seal --user {u} --seal {}", f.display()));
    }
    assert!(env
        .run(&format!("escrow status --setup {shx}"))
        .contains("PHASE=sealing"));

    // before any dispute: the validator's own check refuses; --unchecked is refused by the STF
    let e = env
        .try_run(&format!(
            "escrow release --validator validator0 --setup {shx}"
        ))
        .unwrap_err();
    assert!(e.contains("no ArbiterAssigned"), "{e}");
    let e = env
        .try_run(&format!(
            "escrow release --validator validator0 --setup {shx} --unchecked"
        ))
        .unwrap_err();
    assert!(e.contains("E_ESC_NO_ARBITER"), "{e}");
    // dispute before EscrowOpened: STF refuses
    let e = env
        .try_run(&format!("escrow dispute --user alice --setup {shx}"))
        .unwrap_err();
    assert!(e.contains("E_ESC_STATE"), "{e}");

    for v in 0..3 {
        assert!(env
            .run(&format!(
                "escrow ack --validator validator{v} --setup {shx}"
            ))
            .contains("SealAck(ok)"));
    }
    assert!(env
        .run(&format!("escrow status --setup {shx}"))
        .contains("PHASE=opened"));
    let e = env
        .try_run(&format!("escrow ack --validator validator0 --setup {shx}"))
        .unwrap_err();
    assert!(e.contains("already answered"), "{e}");

    // a non-party cannot open a dispute
    let e = env
        .try_run(&format!("escrow dispute --user carol --setup {shx}"))
        .unwrap_err();
    assert!(e.contains("E_ESC_NOT_PARTY"), "{e}");
    let d = env.run(&format!("escrow dispute --user alice --setup {shx}"));
    assert!(d.contains("waits for the hash of Zcash block"), "{d}");
    let e = env
        .try_run(&format!("escrow dispute --user bob --setup {shx}"))
        .unwrap_err();
    assert!(e.contains("E_ESC_STATE"), "{e}");
    // §15.14: no lottery until t_seal seats agree on the hash of Zcash block z
    env.run("wait --blocks 2");
    let st = env.run(&format!("escrow status --setup {shx}"));
    assert!(st.contains("PHASE=disputed"), "{st}");
    env.beacon(sh, z_of(&st));
    env.run("wait --blocks 1");
    let st = env.run(&format!("escrow status --setup {shx}"));
    assert!(
        st.contains("BEACON=") && st.contains("BEACON_VOTES=2"),
        "{st}"
    );
    assert!(st.contains("PHASE=assigned"), "{st}");
    let arb = st
        .lines()
        .find_map(|l| l.strip_prefix("ARBITER="))
        .unwrap()
        .to_string();

    // a release addressed to another arbiter is refused by the validator's own check
    let other = if arb == "arbiter0" {
        "arbiter1"
    } else {
        "arbiter0"
    };
    let e = env
        .try_run(&format!(
            "escrow release --validator validator0 --setup {shx} --to {other}"
        ))
        .unwrap_err();
    assert!(e.contains("only to the assigned arbiter"), "{e}");
    env.run(&format!(
        "escrow release --validator validator0 --setup {shx}"
    ));
    let e = env
        .try_run(&format!(
            "escrow release --validator validator0 --setup {shx} --unchecked"
        ))
        .unwrap_err();
    assert!(e.contains("E_ESC_DUP"), "{e}");
    env.run(&format!(
        "escrow release --validator validator2 --setup {shx}"
    ));
    assert!(env
        .run(&format!("escrow status --setup {shx}"))
        .contains("PHASE=released"));

    // the assigned arbiter reconstructs s_3 from the on-chain releases; another arbiter cannot
    let c = escrow::replay(&env.api, &g).unwrap();
    let rec = c.st.escrows.get(&sh).unwrap();
    let (pubs, _) = escrow::seal_parts(&c, rec).unwrap();
    let rel: Vec<_> = rec
        .releases
        .values()
        .map(|m| match escrow::find_body(&c, m).unwrap().1 {
            zbond_gov_core::escrow::EscBody::Release { seat, enc, .. } => (seat, enc),
            _ => unreachable!(),
        })
        .collect();
    let ak = KeyFile::load(&env.demo, &arb).unwrap();
    let (s3, rej) = es::arbiter_reconstruct(
        &kem_party(&ak),
        &ak.key().id(),
        &cid,
        &sh,
        &gr,
        &pubs,
        cfg.t_seal,
        &rel,
    )
    .unwrap();
    assert!(rej.is_empty());
    assert_eq!(es::g() * s3, gr.verifying_share(3));
    let ok = KeyFile::load(&env.demo, other).unwrap();
    assert!(es::arbiter_reconstruct(
        &kem_party(&ok),
        &ok.key().id(),
        &cid,
        &sh,
        &gr,
        &pubs,
        cfg.t_seal,
        &rel
    )
    .is_err());

    // done: t_seal equal votes; afterwards no release (own check and STF)
    let tx = hex::encode([0xAB; 32]);
    env.run(&format!(
        "escrow done --validator validator0 --setup {shx} --txid {tx}"
    ));
    env.run(&format!(
        "escrow done --validator validator1 --setup {shx} --txid {tx}"
    ));
    assert!(env
        .run(&format!("escrow status --setup {shx}"))
        .contains("PHASE=done"));
    let e = env
        .try_run(&format!(
            "escrow release --validator validator1 --setup {shx}"
        ))
        .unwrap_err();
    assert!(e.contains("escrow is done"), "{e}");
    let e = env
        .try_run(&format!(
            "escrow release --validator validator1 --setup {shx} --unchecked"
        ))
        .unwrap_err();
    assert!(e.contains("E_ESC_DONE"), "{e}");

    // zbond-verify: lifecycle consistent
    assert!(escrow::check_lifecycle(&c).is_empty());
    let inp = zbond_devnet::load_inputs_dir(&env.data, 0).unwrap();
    let r = zbond_devnet::verify::verify(&inp);
    let txt = zbond_devnet::verify::render_text(&r);
    assert!(txt.contains("escrow lifecycle"), "{txt}");
    assert!(
        !r.checks
            .iter()
            .any(|c| c.level == zbond_devnet::verify::Level::Fail),
        "{txt}"
    );

    // А-80…А-82 (§15.16): secret, reputation-weighted votes of people with completed deals (demo: 1 deal to vote,
    // 2 points of yes weight, 40 blocks; tally committee t = 2 of the validators)
    let e = env.try_run("escrow arb-stand --as carol").unwrap_err();
    assert!(e.contains("E_ARB_REP"), "carol has no completed deal: {e}");
    // А-84 (§15.17): ballots are zero-knowledge; each party binds its completed deal to its secret first
    for who in ["alice", "bob"] {
        let o = env.run(&format!("escrow rep-bind --as {who}"));
        assert!(
            o.contains("RepKey included") && o.contains("RepBind of deal"),
            "{o}"
        );
    }
    let o = env.run("escrow arb-stand --as alice");
    assert!(o.contains("ArbStand included"), "{o}");
    let e = env
        .try_run("escrow arb-vote --as bob --target alice --yes")
        .unwrap_err();
    assert!(e.contains("E_ARB_ELECT"), "bob traded with alice: {e}");
    let e = env
        .try_run("escrow arb-vote --as carol --target alice --yes")
        .unwrap_err();
    assert!(e.contains("E_ARB_REP"), "carol has no completed deal: {e}");
    // the removal of a genesis arbiter: alice and bob (1 point each, 0.1 ZEC by default) vote secretly
    let o = env.run("escrow arb-recall --as alice --arbiter arbiter0");
    assert!(o.contains("ArbRecall opened"), "{o}");
    for who in ["alice", "bob"] {
        let o = env.run(&format!(
            "escrow arb-vote --as {who} --target arbiter0 --yes"
        ));
        assert!(
            o.contains("zero-knowledge ArbVoteZk") && o.contains("throwaway ID"),
            "{o}"
        );
    }
    let el = env.run("escrow elections --json");
    assert!(
        el.contains("\"voters\": 2") && el.contains("\"weight\": 20"),
        "{el}"
    );
    assert!(
        !el.contains("\"yes\": 20"),
        "nothing decrypted while voting: {el}"
    );
    let e = env
        .try_run("escrow arb-tally --member validator0 --target arbiter0")
        .unwrap_err();
    assert!(e.contains("E_WINDOW"), "{e}");
    env.run("wait --blocks 41");
    env.run("escrow arb-tally --member validator0 --target arbiter0");
    env.run("escrow arb-tally --member validator2 --target arbiter0");
    env.run("escrow arb-tally --member validator0 --target alice");
    env.run("escrow arb-tally --member validator2 --target alice");
    env.run("wait --blocks 1");
    let el = env.run("escrow elections");
    assert!(el.contains("removed"), "{el}");
    assert!(
        el.contains("not elected"),
        "nobody could vote for alice: {el}"
    );
    let cat = env.run("escrow arbiters --json");
    assert!(cat.contains("\"recalled\": true"), "{cat}");
    assert!(!cat.contains("\"elected\": true"), "{cat}");
}

/// D-86/D-87 genesis (`--escrow-stake`): committee = the validators' secp256k1 stake keys in seat order; ArbRegister
/// within fee_max is accepted, above it and from a non-arbiter refused by the STF; no stake yet.
#[test]
fn stake_genesis_and_arb_register() {
    use zbond_devnet::keys::{self, EscrowGenesis};
    let e = Env::with("stake", EscrowGenesis::Stake);
    let g = load_genesis(&e.demo.join("genesis.cbor")).unwrap();
    let sc = g
        .escrow
        .as_ref()
        .unwrap()
        .stake
        .clone()
        .expect("stake config");
    let want: Vec<[u8; 33]> = (0..keys::N_VALIDATORS)
        .map(|v| keys::stake_public(&KeyFile::load(&e.demo, &format!("validator{v}")).unwrap()))
        .collect();
    assert_eq!(sc.committee, want);
    assert_eq!(
        (sc.s_min, sc.fee_max),
        (keys::STAKE_S_MIN, keys::STAKE_FEE_MAX)
    );
    let out = e.run("escrow arb-register --arbiter arbiter0 --payout uregtest1demo --fee 500");
    assert!(out.contains("ArbRegister fee 500 bp"), "{out}");
    let err = e
        .try_run("escrow arb-register --arbiter arbiter0 --payout uregtest1demo --fee 1001")
        .unwrap_err();
    assert!(err.contains("E_ARB_FEE"), "{err}");
    let err = e
        .try_run("escrow arb-register --arbiter validator0 --payout uregtest1demo --fee 5")
        .unwrap_err();
    assert!(err.contains("E_ARB_NOT_ARBITER"), "{err}");
    let st = e.run("escrow stake-status --arbiter arbiter0");
    assert!(
        st.contains("fee 500 bp") && st.contains("STAKE=none"),
        "{st}"
    );
}

/// §15.15 (D-93): seats publish next-epoch keys, a deal is sealed to the epoch-1 keys, the seats rotate to their epoch-2
/// keys and destroy the epoch-1 keys; the on-chain seals no longer open, the re-sealed pieces do, the lottery waits for
/// the Zcash beacon, and the assigned arbiter reconstructs `s_3` from releases made out of the re-sealed pieces.
#[test]
fn seat_key_rotation_forward_secrecy() {
    let env = Env::new("rot");
    let g = load_genesis(&env.demo.join("genesis.cbor")).unwrap();
    let cid = g.chain_id();
    let cfg = g.escrow.clone().unwrap();
    let l = cfg.epoch_len.unwrap();
    for u in ["alice", "bob"] {
        env.run(&format!("id register --user {u}"));
    }
    let id = |u: &str| KeyFile::load(&env.demo, u).unwrap().key().id();
    let (buyer, seller) = (id("alice"), id("bob"));

    // epoch-1 keys (the STF takes only the next epoch, once per seat)
    for v in 0..3 {
        let o = env.run(&format!("escrow seat-key --validator validator{v}"));
        assert!(o.contains("SEAT_KEY_EPOCH=1"), "{o}");
    }
    let dup = EscBody::SeatKey {
        seat: 0,
        epoch: 1,
        ek: cfg.kem[0].0.clone(),
        x_pk: cfg.kem[0].1,
    };
    assert!(env
        .submit("validator0", &dup)
        .unwrap_err()
        .contains("E_ESC_DUP"));
    let far = EscBody::SeatKey {
        seat: 0,
        epoch: 3,
        ek: cfg.kem[0].0.clone(),
        x_pk: cfg.kem[0].1,
    };
    assert!(env
        .submit("validator0", &far)
        .unwrap_err()
        .contains("E_EPOCH"));
    let bad = EscBody::SeatKey {
        seat: 0,
        epoch: 1,
        ek: vec![1; 10],
        x_pk: cfg.kem[0].1,
    };
    assert!(env
        .submit("validator1", &bad)
        .unwrap_err()
        .contains("E_ESC_SEAT"));

    env.wait_to(l);
    let kf = env.demo.join("seat-keys.json");
    let o = env.run(&format!(
        "escrow seat-keys --user alice --out {}",
        kf.display()
    ));
    assert!(
        o.contains("EPOCH=1") && o.contains("3 of 3 seats on a rotated key"),
        "{o}"
    );
    let j: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&kf).unwrap()).unwrap();
    let kem: Vec<(Vec<u8>, [u8; 32])> = j["keys"]
        .as_array()
        .unwrap()
        .iter()
        .map(|k| {
            (
                hex::decode(k["ek"].as_str().unwrap()).unwrap(),
                hex::decode(k["x_pk"].as_str().unwrap())
                    .unwrap()
                    .try_into()
                    .unwrap(),
            )
        })
        .collect();
    assert_ne!(kem, cfg.kem);

    let ctx = es::ctx_hash(&cid, &[3; 32], &[4; 32], &buyer, &seller);
    let (d1, d2, gr) = loop {
        let d1 = es::Dealer::new(1, ctx, &mut OsRng).unwrap();
        let d2 = es::Dealer::new(2, ctx, &mut OsRng).unwrap();
        if let Ok(gr) = es::Group::new(&d1.reveal, &d2.reveal) {
            break (d1, d2, gr);
        }
    };
    let sh = [0x6F; 32];
    let shx = hex::encode(sh);
    for (u, d, peer) in [("alice", &d1, seller), ("bob", &d2, buyer)] {
        let mut body =
            es::build_seal(d, &gr, &peer, &cid, &sh, cfg.t_seal, &kem, None, &mut OsRng).unwrap();
        // a seal without its epoch, or with an epoch two back, is refused
        if let EscBody::Seal { epoch, .. } = &mut body {
            *epoch = None;
        }
        assert!(env.submit(u, &body).unwrap_err().contains("E_ESC_FORM"));
        if let EscBody::Seal { epoch, .. } = &mut body {
            *epoch = Some(3);
        }
        assert!(env.submit(u, &body).unwrap_err().contains("E_EPOCH"));
        if let EscBody::Seal { epoch, .. } = &mut body {
            *epoch = Some(1);
        }
        let f = env.demo.join(format!("{u}.rot-seal.json"));
        let dg = zbond_gov_core::escrow::seat_keys_digest(1, &kem);
        std::fs::write(&f, json!({"format": "zbond-escrow-seal-v1", "setup_hash": shx, "body_cbor": hex::encode(encode(&body.to_value())), "seat_keys_digest": hex::encode(dg)}).to_string()).unwrap();
        env.run(&format!("escrow seal --user {u} --seal {}", f.display()));
    }
    for v in 0..3 {
        let o = env.run(&format!(
            "escrow ack --validator validator{v} --setup {shx}"
        ));
        assert!(
            o.contains("SealAck(ok)") && o.contains("epoch-1 key"),
            "{o}"
        );
    }
    // nothing to rotate in the epoch the pieces were sealed in; SealRotate to a past/current piece epoch is refused
    let o = env.run("escrow rotate --validator validator0");
    assert!(o.contains("ROTATED=0"), "{o}");
    let stale = EscBody::SealRotate {
        setup_hash: sh,
        seat: 0,
        epoch: 1,
        enc: [
            vec![0; zbond_gov_core::escrow::SEALED_PIECE_LEN],
            vec![0; zbond_gov_core::escrow::SEALED_PIECE_LEN],
        ],
    };
    assert!(env
        .submit("validator0", &stale)
        .unwrap_err()
        .contains("E_EPOCH"));
    // А-39.9: destroying keys up to a future epoch is refused
    let e = env
        .try_run("escrow forget --validator validator0 --before 2")
        .unwrap_err();
    assert!(e.contains("past the current epoch"), "{e}");
    // А-39.1: a SeatKey that is not a valid KEM address is refused by the STF
    let mut ek = cfg.kem[0].0.clone();
    ek[0] = 0xff;
    ek[1] = 0x0f;
    let unreduced = EscBody::SeatKey {
        seat: 0,
        epoch: 2,
        ek,
        x_pk: cfg.kem[0].1,
    };
    assert!(env
        .submit("validator0", &unreduced)
        .unwrap_err()
        .contains("E_ESC_FORM"));

    for v in 0..3 {
        assert!(env
            .run(&format!("escrow seat-key --validator validator{v}"))
            .contains("SEAT_KEY_EPOCH=2"));
    }
    env.wait_to(2 * l);
    // the epoch-1 key is still in effect for the last epoch (seals to cur − 1 are valid): kept
    let e = env
        .try_run("escrow forget --validator validator0 --before 2")
        .unwrap_err();
    assert!(e.contains("cannot be destroyed yet"), "{e}");
    env.wait_to(3 * l);
    // destroying the epoch-1 key now would strand the open escrow: refused
    let e = env
        .try_run("escrow forget --validator validator0 --before 2")
        .unwrap_err();
    assert!(e.contains("rotate first"), "{e}");
    for v in 0..3 {
        let o = env.run(&format!("escrow rotate --validator validator{v}"));
        assert!(o.contains("ROTATED=1") && o.contains("epoch-2 key"), "{o}");
        let o = env.run(&format!(
            "escrow forget --validator validator{v} --before 2"
        ));
        assert!(o.contains("FORGOTTEN=1"), "{o}");
    }
    let o = env.run(&format!("escrow status --setup {shx}"));
    assert!(o.contains("ROTATIONS=0:3,1:3,2:3"), "{o}");
    // forward secrecy: the seals on chain no longer open with anything the seat holds; the re-sealed pieces do
    let e = env
        .try_run(&format!(
            "escrow open-check --validator validator1 --setup {shx} --from-seals"
        ))
        .unwrap_err();
    assert!(e.contains("no own key opens"), "{e}");
    let o = env.run(&format!(
        "escrow open-check --validator validator1 --setup {shx}"
    ));
    assert!(
        o.contains("OPENS=yes") && o.contains("re-sealed pieces of epoch 3"),
        "{o}"
    );

    // dispute → Zcash beacon → lottery → releases from the re-sealed pieces → s_3
    env.run(&format!("escrow dispute --user bob --setup {shx}"));
    let st = env.run(&format!("escrow status --setup {shx}"));
    env.beacon(sh, z_of(&st));
    env.run("wait --blocks 1");
    let st = env.run(&format!("escrow status --setup {shx}"));
    assert!(st.contains("PHASE=assigned"), "{st}");
    let arb = st
        .lines()
        .find_map(|l| l.strip_prefix("ARBITER="))
        .unwrap()
        .to_string();
    for v in [0, 2] {
        let o = env.run(&format!(
            "escrow release --validator validator{v} --setup {shx}"
        ));
        assert!(o.contains("re-sealed pieces of epoch 3"), "{o}");
    }
    let c = escrow::replay(&env.api, &g).unwrap();
    let rec = c.st.escrows.get(&sh).unwrap();
    let (pubs, _) = escrow::seal_parts(&c, rec).unwrap();
    let rel: Vec<_> = rec
        .releases
        .values()
        .map(|m| match escrow::find_body(&c, m).unwrap().1 {
            EscBody::Release { seat, enc, .. } => (seat, enc),
            _ => unreachable!(),
        })
        .collect();
    let ak = KeyFile::load(&env.demo, &arb).unwrap();
    let (s3, rej) = es::arbiter_reconstruct(
        &kem_party(&ak),
        &ak.key().id(),
        &cid,
        &sh,
        &gr,
        &pubs,
        cfg.t_seal,
        &rel,
    )
    .unwrap();
    assert!(rej.is_empty());
    assert_eq!(es::g() * s3, gr.verifying_share(3));
    assert!(
        escrow::check_lifecycle(&c).is_empty(),
        "{:?}",
        escrow::check_lifecycle(&c)
    );
    // the chain keeps only the keys in effect from the last epoch on (§15.15)
    env.wait_to(4 * l);
    let st = &env.api.node.lock().unwrap().chain.st;
    assert!(st
        .seat_keys
        .values()
        .all(|m| m.keys().copied().collect::<Vec<_>>() == vec![2]));
}
