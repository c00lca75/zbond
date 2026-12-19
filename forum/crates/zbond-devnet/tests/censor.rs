//! А-100: a censoring leader takes a message, signs a receipt and never includes it; the `CensorshipProof` rule.
//! Negative cases first (too early, forged receipt, wrong seat, message already in, proof of a proof), then the
//! proof through the node: the withheld message is in the chain and the seat has the fault on record.

use zbond_devnet::cli;
use zbond_devnet::keys::{load_genesis, load_validator_keys};
use zbond_devnet::node::{MsgStatus, Node, NodeCfg};
use zbond_gov_core::cbor::Value;
use zbond_gov_core::censor::{Proof, CENSOR_WAIT, T_CENSOR_PROOF};
use zbond_gov_core::codes::*;
use zbond_gov_core::sig::HybridKey;
use zbond_gov_core::stf::{self, unsigned_envelope};

fn env(k: &HybridKey, cid: &[u8; 32], typ: u64, body: Value) -> Vec<u8> {
    let mut e = unsigned_envelope(typ, k.id(), body);
    k.sign(cid, &mut e);
    e.to_cbor()
}

fn id_register(k: &HybridKey, cid: &[u8; 32]) -> Vec<u8> {
    env(
        k,
        cid,
        stf::T_ID_REGISTER,
        Value::umap(vec![
            (0, Value::bytes(&k.ed_pk())),
            (1, Value::bytes(&k.mldsa_pk())),
        ]),
    )
}

#[test]
fn censorship_proof_rule_and_flow() {
    let root = std::env::temp_dir().join(format!("zbond-censor-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let demo = root.join("demo");
    cli::cmd_genesis(&demo, "seed-censor", false).unwrap();
    let g = load_genesis(&demo.join("genesis.cbor")).unwrap();
    let keys = load_validator_keys(&demo, &g);
    let mut n = Node::in_memory(
        g.clone(),
        keys,
        NodeCfg {
            anchor_every: 0,
            mine_per_block: 1,
            censor_types: vec![stf::T_NAME_COMMIT],
        },
    );
    let cid = n.chain.cid;
    let alice = HybridKey::from_seeds([1; 32], [2; 32]);
    let carol = HybridKey::from_seeds([3; 32], [4; 32]);
    for k in [&alice, &carol] {
        n.submit(id_register(k, &cid)).unwrap();
    }
    n.produce_block().unwrap();

    // the leader takes alice's name commitment, signs a receipt, and keeps it out of every block
    let commit = env(
        &alice,
        &cid,
        stf::T_NAME_COMMIT,
        Value::umap(vec![(0, Value::bytes(&[7; 32]))]),
    );
    let cid_id = stf::Envelope::from_cbor(&commit).unwrap().msg_id(&cid);
    n.submit(commit.clone()).unwrap();
    let (rh, rc) = n.receipt(&cid_id).expect("a receipt");
    assert!(zbond_devnet::block::verify_receipt(
        &g, &cid, &cid_id, rh, &rc
    ));
    let proof = |author: &HybridKey, seat: u64, ed: &[u8], height: u64, inner: &[u8]| {
        let p = Proof {
            env: inner.to_vec(),
            height,
            seat,
            ed_sig: ed.to_vec(),
            mldsa_sig: rc.mldsa_sig.clone(),
        };
        env(author, &cid, T_CENSOR_PROOF, p.to_value())
    };
    let try_apply = |n: &Node, e: &[u8]| {
        let mut s = n.chain.st.clone();
        zbond_gov_core::apply_msg(&mut s, &n.chain.g, e).map(|_| s)
    };

    // too early: fewer than CENSOR_WAIT blocks after the receipt
    n.produce_block().unwrap();
    assert_eq!(
        try_apply(&n, &proof(&carol, rc.seat, &rc.ed_sig, rh, &commit)).err(),
        Some(E_CENSOR_EARLY)
    );
    for _ in 0..CENSOR_WAIT {
        n.produce_block().unwrap();
    }
    assert_eq!(
        n.status_of(&cid_id),
        Some(&MsgStatus::Pending),
        "the censor kept it out"
    );

    // a forged receipt, another seat's name on it, another height: refused
    let mut bad = rc.ed_sig.clone();
    bad[0] ^= 1;
    assert_eq!(
        try_apply(&n, &proof(&carol, rc.seat, &bad, rh, &commit)).err(),
        Some(E_CENSOR_RECEIPT)
    );
    assert_eq!(
        try_apply(&n, &proof(&carol, rc.seat + 1, &rc.ed_sig, rh, &commit)).err(),
        Some(E_CENSOR_RECEIPT)
    );
    assert_eq!(
        try_apply(
            &n,
            &proof(&carol, rc.seat, &rc.ed_sig, rh.saturating_sub(1), &commit)
        )
        .err(),
        Some(E_CENSOR_RECEIPT)
    );
    // a proof cannot carry another proof
    let p1 = proof(&carol, rc.seat, &rc.ed_sig, rh, &commit);
    assert_eq!(
        try_apply(&n, &proof(&alice, rc.seat, &rc.ed_sig, rh, &p1)).err(),
        Some(E_CENSOR_INNER)
    );

    // the valid proof, through the node (proofs are not censored here): the commitment is in, the seat is marked
    let pid = stf::Envelope::from_cbor(&p1).unwrap().msg_id(&cid);
    n.submit(p1).unwrap();
    n.produce_block().unwrap();
    assert!(
        matches!(n.status_of(&pid), Some(MsgStatus::Included(_))),
        "{:?}",
        n.status_of(&pid)
    );
    assert!(
        n.chain.st.seen.contains_key(&cid_id),
        "the withheld message is in the chain"
    );
    assert!(n.chain.st.ncommits.contains_key(&cid_id));
    assert_eq!(n.chain.st.censor.get(&rc.seat).map(|x| x.0), Some(1));

    // once it is in, a second proof (another author) is refused: nothing is withheld any more
    let p2 = proof(&alice, rc.seat, &rc.ed_sig, rh, &commit);
    assert_eq!(try_apply(&n, &p2).err(), Some(E_CENSOR_INCLUDED));
    let _ = std::fs::remove_dir_all(&root);
}
