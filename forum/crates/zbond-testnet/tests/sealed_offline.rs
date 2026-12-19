//! D-84 sealed arbiter seat, end to end without a network: buyer and seller run the two-dealer DKG through files
//! in two separate directories (commit → reveal → share → finish), both derive the same setup v2; their seals go
//! to three validator KEM keys; each validator checks its pieces; after the "dispute" the validators release to
//! the arbiter, who reconstructs `s_3`, gets a FROST key package of seat 3, and signs a REFUND with the buyer
//! (Halo2 + rerandomized FROST + Transaction Extractor with full verification). Refusals: arbiter without
//! `ArbiterAssigned`, ruling of another arbiter, ruling for another outcome, a tampered v2 setup, and a buyer +
//! seller release that needs no arbiter at all.

use orchard::keys::{FullViewingKey, Scope, SpendingKey};
use orchard::note::{ExtractedNoteCommitment, Note, NoteVersion, RandomSeed, Rho};
use orchard::tree::MerkleHashOrchard;
use orchard::value::NoteValue;
use reddsa::frost::redpallas as rp;
use zbond_deal_chat::Party as KemParty;
use zbond_escrow_seal as es;
use zbond_gov_core::escrow::{EscBody, EscrowCfg};
use zbond_gov_core::sig::HybridKey;
use zbond_gov_core::state::{Committee, Member, Params};
use zbond_gov_core::Genesis;
use zbond_testnet::escrow::{
    build_outcome, check_outcome, sign_outcome, Consent, EscrowJournal, EscrowSetup, Outcome,
    Party, Refusal, Role, SetupParams, SignerCtx,
};
use zbond_testnet::network::{regtest_default, ZNet};
use zbond_testnet::sealed::{self, AssignedArbiter, DkgInputs, SealedRuling};
use zbond_testnet::spend::{self, OwnedNote, Tree, Witness, Witnessed};
use zcash_protocol::consensus::BranchId;

const DEPOSIT: u64 = 100_000_000;
const TIP: u64 = 200;
const FEE: u64 = 10_000;

fn net() -> ZNet {
    ZNet::Regtest(regtest_default())
}
fn addr(seed: u8) -> orchard::Address {
    FullViewingKey::from(&SpendingKey::from_bytes([seed; 32]).unwrap())
        .address_at(0u32, Scope::External)
}
fn hk(i: u8) -> HybridKey {
    HybridKey::from_seeds([i; 32], [i + 100; 32])
}
fn kem(i: u8) -> KemParty {
    KemParty::from_seed(&[i; 32])
}

/// Forum genesis: 3 validators with KEM keys, 3 arbiters, buyer and seller registered.
fn forum() -> (
    Genesis,
    Vec<HybridKey>,
    Vec<KemParty>,
    Vec<HybridKey>,
    Vec<KemParty>,
) {
    let vk: Vec<HybridKey> = (1..=3).map(hk).collect();
    let vkem: Vec<KemParty> = (1..=3).map(kem).collect();
    let ak: Vec<HybridKey> = (11..=13).map(hk).collect();
    let akem: Vec<KemParty> = (11..=13).map(kem).collect();
    let mut ids: Vec<_> = vk
        .iter()
        .chain(ak.iter())
        .map(|k| (k.ed_pk(), k.mldsa_pk()))
        .collect();
    ids.push((hk(21).ed_pk(), hk(21).mldsa_pk()));
    ids.push((hk(22).ed_pk(), hk(22).mldsa_pk()));
    let pk = zbond_gov_core::group::encode_point(&zbond_gov_core::group::gen());
    let cfg = EscrowCfg {
        t_seal: 2,
        kem: vkem
            .iter()
            .map(|p| (p.public().ek.clone(), p.public().x_pk))
            .collect(),
        arbiters: ak
            .iter()
            .zip(&akem)
            .map(|(k, p)| (k.id(), p.public().ek.clone(), p.public().x_pk))
            .collect(),
        stake: None,
        t_case: None,
        beacon_k: None,
        epoch_len: None,
        elect: None,
    };
    let g = Genesis::build_with_escrow(
        Params::default(),
        ids,
        vk.iter().map(|k| k.id()).collect(),
        Committee {
            t: 1,
            pk,
            members: vec![Member {
                index: 1,
                id: vk[0].id(),
                pk_i: pk,
            }],
        },
        vec![],
        "uview-test",
        "uivk-test",
        "zbond-sealed-test",
        Some(&cfg),
    )
    .unwrap();
    (g, vk, vkem, ak, akem)
}

fn tmp(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!(
        "zbond-sealed-{name}-{}-{}",
        std::process::id(),
        rand_u64()
    ));
    std::fs::create_dir_all(&d).unwrap();
    d
}
fn rand_u64() -> u64 {
    use rand::RngCore;
    rand::rngs::OsRng.next_u64()
}

struct Deal {
    g: Genesis,
    setup: EscrowSetup,
    shares: [zbond_testnet::zcash_frost::KeyPackage; 2],
    seals: [EscBody; 2],
    vkem: Vec<KemParty>,
    ak: Vec<HybridKey>,
    akem: Vec<KemParty>,
}

/// The DKG between two directories, rerun on odd ỹ, as two processes would.
fn deal() -> Deal {
    deal_with(0)
}

fn deal_with(arb_fee_cap: u64) -> Deal {
    let (g, _vk, vkem, ak, akem) = forum();
    let n = net();
    let inp = DkgInputs {
        net: n,
        params: SetupParams {
            deal32: [0xD1; 32],
            terms_hash: [0x7E; 32],
            amount: DEPOSIT,
            collateral: 0,
            fee_cap: 50_000,
            arb_fee_cap,
            birthday: 120,
            seller_ua: zbond_testnet::treasury::encode_ua(&n, &addr(2)).unwrap(),
            buyer_ua: zbond_testnet::treasury::encode_ua(&n, &addr(1)).unwrap(),
            arbiter_id: [0; 32],
        },
        chain_id: g.chain_id(),
        buyer_id: hk(21).id(),
        seller_id: hk(22).id(),
    };
    let (bd, sd) = (tmp("buyer"), tmp("seller"));
    let (b, s) = (Role::Buyer, Role::Seller);
    for _ in 0..64 {
        sealed::dkg_start(&bd, b, &inp).unwrap();
        sealed::dkg_start(&sd, s, &inp).unwrap();
        sealed::dkg_reveal(&bd, b, &sd.join("seller.dkg-commit.json")).unwrap();
        sealed::dkg_reveal(&sd, s, &bd.join("buyer.dkg-commit.json")).unwrap();
        let r1 = sealed::dkg_share(&bd, b, &sd.join("seller.dkg-reveal.json"));
        let r2 = sealed::dkg_share(&sd, s, &bd.join("buyer.dkg-reveal.json"));
        match (r1, r2) {
            (Ok(_), Ok(_)) => {}
            (Err(e1), Err(e2))
                if e1.to_string().contains("ODD_Y") && e2.to_string().contains("ODD_Y") =>
            {
                continue
            }
            (a, c) => panic!("{:?} {:?}", a.err(), c.err()),
        }
        let fb = sealed::dkg_finish(
            &bd,
            b,
            &sd.join("seller.dkg-to-buyer.share.json"),
            &sd.join("seller.dkg-reveal.json"),
            &g,
            None,
        )
        .unwrap();
        let fs = sealed::dkg_finish(
            &sd,
            s,
            &bd.join("buyer.dkg-to-seller.share.json"),
            &bd.join("buyer.dkg-reveal.json"),
            &g,
            None,
        )
        .unwrap();
        assert_eq!(
            fb.setup.setup_hash().unwrap(),
            fs.setup.setup_hash().unwrap(),
            "both parties derive the same setup"
        );
        assert!(
            !bd.join("buyer.dkg-secret.json").exists(),
            "polynomial deleted after finish"
        );
        // the seal files round-trip to the same bodies
        assert_eq!(sealed::load_seal(&fb.seal_path).unwrap().0, fb.seal);
        let setup = zbond_testnet::escrow::load_setup(&bd).unwrap();
        assert_eq!(setup.setup_hash().unwrap(), fb.setup.setup_hash().unwrap());
        let kb = zbond_testnet::escrow::load_share(&fb.share_path, &setup, b).unwrap();
        let ks = zbond_testnet::escrow::load_share(&fs.share_path, &setup, s).unwrap();
        return Deal {
            g,
            setup,
            shares: [kb, ks],
            seals: [fb.seal, fs.seal],
            vkem,
            ak,
            akem,
        };
    }
    panic!("no even key");
}

#[test]
fn sealed_generator_is_reddsa() {
    use rp::frost::Group as _;
    let g = <rp::PallasBlake2b512 as rp::frost::Ciphersuite>::Group::generator();
    let gb = <rp::PallasBlake2b512 as rp::frost::Ciphersuite>::Group::serialize(&g).unwrap();
    assert_eq!(
        gb.as_ref(),
        &es::enc_p(&es::g())[..],
        "ES-1 G = reddsa FROST(Pallas) generator"
    );
}

fn seal_parts(b: &EscBody) -> (es::SealPub, Vec<Vec<u8>>) {
    let EscBody::Seal { c, d, enc, .. } = b else {
        panic!()
    };
    (es::SealPub::from_bytes(c, d).unwrap(), enc.clone())
}

/// Validators open and check, then release to `arb`; the arbiter reconstructs and gets seat 3's key package.
fn unseal(d: &Deal, arb: usize) -> zbond_testnet::zcash_frost::KeyPackage {
    let sh = d.setup.setup_hash().unwrap();
    let cid = d.g.chain_id();
    let (p1, e1) = seal_parts(&d.seals[0]);
    let (p2, e2) = seal_parts(&d.seals[1]);
    let pubs = [p1, p2];
    let aid = d.ak[arb].id();
    let mut rel = vec![];
    for seat in 0..3u64 {
        let pieces = es::validator_open(
            &d.vkem[seat as usize],
            &cid,
            &sh,
            seat,
            &pubs,
            [&e1[seat as usize], &e2[seat as usize]],
        )
        .unwrap();
        rel.push((
            seat,
            es::release_to_arbiter(
                &pieces,
                &d.akem[arb].public().ek,
                &d.akem[arb].public().x_pk,
                &aid,
                &cid,
                &sh,
                seat,
                &mut rand::rngs::OsRng,
            )
            .unwrap(),
        ));
    }
    let gr = d.setup.sealed.as_ref().unwrap().group().unwrap();
    // another registered arbiter (not assigned) cannot open the releases
    let other = (arb + 1) % 3;
    assert!(es::arbiter_reconstruct(
        &d.akem[other],
        &d.ak[other].id(),
        &cid,
        &sh,
        &gr,
        &pubs,
        2,
        &rel
    )
    .is_err());
    let (s3, rej) =
        es::arbiter_reconstruct(&d.akem[arb], &aid, &cid, &sh, &gr, &pubs, 2, &rel[1..]).unwrap();
    assert!(rej.is_empty());
    sealed::key_package(&d.setup, Role::Arbiter, &s3).unwrap()
}

fn note_fixture(setup: &EscrowSetup) -> (OwnedNote, Witnessed) {
    let fvk = setup.fvk().unwrap();
    let rho = Rho::from_bytes(&[9; 32]).unwrap();
    let rseed = RandomSeed::from_bytes([0x5A; 32], &rho).unwrap();
    let note = Note::from_parts(
        setup.escrow_addr().unwrap(),
        NoteValue::from_raw(DEPOSIT),
        rho,
        rseed,
        NoteVersion::V3,
    )
    .unwrap();
    let cmx = ExtractedNoteCommitment::from(note.commitment());
    let mut tree = Tree::empty();
    tree.append(MerkleHashOrchard::from_cmx(&cmx)).unwrap();
    let wit = Witness::from_tree(tree.clone()).unwrap();
    let path: orchard::tree::MerklePath = wit.path().unwrap().into();
    let anchor = spend::anchor_of(&tree);
    let owned = OwnedNote {
        height: 150,
        txid: [7; 32],
        action_idx: 0,
        note,
        scope: Scope::External,
        cmx: cmx.to_bytes(),
        nullifier: note.nullifier(&fvk).to_bytes(),
    };
    (
        owned,
        Witnessed {
            anchor,
            anchor_height: TIP,
            paths: vec![path],
        },
    )
}

fn assigned(k: &HybridKey) -> AssignedArbiter {
    AssignedArbiter {
        id: k.id(),
        ed_pk: k.ed_pk(),
        mldsa_pk: k.mldsa_pk(),
        fee: 0,
        payout: String::new(),
        slashed: false,
    }
}

#[test]
fn sealed_dispute_refund_by_arbiter_and_buyer() {
    let d = deal();
    let setup = &d.setup;
    assert!(setup.sealed.is_some() && setup.arbiter_id == [0; 32]);
    // v2 JSON round trip; a tampered commitment breaks validation
    let j = setup.to_json().unwrap();
    assert_eq!(
        EscrowSetup::from_json(&j).unwrap().setup_hash().unwrap(),
        setup.setup_hash().unwrap()
    );
    let mut bad = j.clone();
    bad["sealed"]["vss"][0][1] = serde_json::json!(hex::encode(es::enc_p(&es::g())));
    assert!(EscrowSetup::from_json(&bad).is_err());

    let (note, w) = note_fixture(setup);
    let own = vec![note];
    let o = Outcome::Refund;
    // proven as `prepare` hands it out: the policy checks the Halo 2 proof (А-62 (7))
    let pczt = spend::prove(
        build_outcome(setup, &own, &w, o, TIP, 0, None)
            .unwrap()
            .pczt,
    )
    .unwrap();
    let ctx = |c: Consent| SignerCtx {
        setup,
        outcome: o,
        consent: c,
        zc_tip: TIP,
        branch_id: u32::from(BranchId::Nu7),
        own_notes: &own,
        buyer_paid: 0,
        arb_fee: None,
    };
    let chk = |c: Consent| check_outcome(&ctx(c), &pczt, &mut EscrowJournal::in_memory());
    let arb = 1usize;
    let ruling = SealedRuling::sign(&d.ak[arb], setup, Outcome::Refund).unwrap();
    // arbiter before ArbiterAssigned (seat still sealed in its own forum replay): refused
    assert!(matches!(
        chk(Consent::ArbiterSealed {
            ruling: Some(ruling.clone()),
            assigned: None
        }),
        Err(Refusal::Consent(_))
    ));
    // a ruling signed by an arbiter other than the assigned one: refused
    let other = SealedRuling::sign(&d.ak[0], setup, Outcome::Refund).unwrap();
    assert!(matches!(
        chk(Consent::ArbiterSealed {
            ruling: Some(other),
            assigned: Some(assigned(&d.ak[arb]))
        }),
        Err(Refusal::Consent(_))
    ));
    // a ruling for the other outcome: refused
    let rel = SealedRuling::sign(&d.ak[arb], setup, Outcome::Release).unwrap();
    assert!(matches!(
        chk(Consent::ArbiterSealed {
            ruling: Some(rel),
            assigned: Some(assigned(&d.ak[arb]))
        }),
        Err(Refusal::Consent(_))
    ));
    // the D-83 consent (Ed25519 ruling) is refused on a sealed setup
    assert!(matches!(
        chk(Consent::Arbiter { ruling: None }),
        Err(Refusal::Consent(_))
    ));
    // ruling JSON round trip
    assert_eq!(SealedRuling::from_json(&ruling.to_json()).unwrap(), ruling);
    // the right ruling of the assigned arbiter: approved
    chk(Consent::ArbiterSealed {
        ruling: Some(ruling.clone()),
        assigned: Some(assigned(&d.ak[arb])),
    })
    .unwrap();

    // unseal seat 3 for the assigned arbiter and sign the refund with the buyer
    let kp3 = unseal(&d, arb);
    let proven = pczt.clone();
    let (mut j1, mut j2) = (EscrowJournal::in_memory(), EscrowJournal::in_memory());
    let parties = vec![
        Party {
            kp: kp3,
            ctx: ctx(Consent::ArbiterSealed {
                ruling: Some(ruling),
                assigned: Some(assigned(&d.ak[arb])),
            }),
            journal: &mut j1,
        },
        Party {
            kp: d.shares[0].clone(),
            ctx: ctx(Consent::Buyer {
                confirms_receipt: false,
            }),
            journal: &mut j2,
        },
    ];
    let (signed, appr) = sign_outcome(&proven, setup, parties).unwrap();
    assert!(appr.iter().all(|a| a.value == DEPOSIT - FEE));
    let (raw, _) = spend::extract(signed).expect("fully valid transaction");
    let rec = zbond_testnet::payout::recover_outputs(&setup.as_treasury(), &raw).unwrap();
    let v: Vec<_> = rec.iter().filter(|r| r.value > 0).collect();
    assert_eq!(v.len(), 1);
    assert_eq!(
        v[0].recipient,
        setup.buyer_addr().unwrap().to_raw_address_bytes()
    );
}

#[test]
fn sealed_happy_path_needs_no_arbiter() {
    let d = deal();
    let setup = &d.setup;
    let (note, w) = note_fixture(setup);
    let own = vec![note];
    let o = Outcome::Release;
    let proven = spend::prove(
        build_outcome(setup, &own, &w, o, TIP, 0, None)
            .unwrap()
            .pczt,
    )
    .unwrap();
    let ctx = |c: Consent| SignerCtx {
        setup,
        outcome: o,
        consent: c,
        zc_tip: TIP,
        branch_id: u32::from(BranchId::Nu7),
        own_notes: &own,
        buyer_paid: 0,
        arb_fee: None,
    };
    let (mut j1, mut j2) = (EscrowJournal::in_memory(), EscrowJournal::in_memory());
    let parties = vec![
        Party {
            kp: d.shares[0].clone(),
            ctx: ctx(Consent::Buyer {
                confirms_receipt: true,
            }),
            journal: &mut j1,
        },
        Party {
            kp: d.shares[1].clone(),
            ctx: ctx(Consent::Seller {
                agrees_refund: false,
            }),
            journal: &mut j2,
        },
    ];
    let (signed, _) = sign_outcome(&proven, setup, parties).unwrap();
    spend::extract(signed).expect("fully valid transaction");
    // seat-3 key package from a wrong scalar is refused (does not match Y_3)
    assert!(sealed::key_package(setup, Role::Arbiter, &es::Scalar::from(5u64)).is_err());
    // a seller share presented as seat 3 is refused
    assert!(sealed::key_package(
        setup,
        Role::Arbiter,
        &es::dec_s(&d.shares[1].signing_share().serialize().try_into().unwrap()).unwrap()
    )
    .is_err());
}

/// D-86: an outcome the sealed arbiter signs pays its fee out of the price recipient's share; every signer checks
/// the fee output against its own snapshot (`ArbFee`); the coordinator cannot drop, change or redirect it.
#[test]
fn sealed_refund_pays_the_arbiter_fee() {
    use zbond_testnet::escrow::{ArbFee, DOM_ARB_FEE};
    let d = deal_with(1_000);
    let setup = &d.setup;
    assert_eq!(setup.arb_fee_cap, 1_000);
    assert_eq!(
        EscrowSetup::from_json(&setup.to_json().unwrap())
            .unwrap()
            .setup_hash()
            .unwrap(),
        setup.setup_hash().unwrap()
    );
    let (note, w) = note_fixture(setup);
    let own = vec![note];
    let o = Outcome::Refund;
    let fee = ArbFee {
        fee: 500,
        to: addr(3),
    };
    let avail = DEPOSIT - FEE;
    let f = (avail.min(DEPOSIT) * 500).div_ceil(10_000);
    let mut prep = build_outcome(setup, &own, &w, o, TIP, 0, Some(&fee)).unwrap();
    prep.pczt = spend::prove(prep.pczt).unwrap();
    assert_eq!(
        prep.payouts.iter().map(|p| p.2).collect::<Vec<_>>(),
        vec![avail - f, f]
    );
    let ctx = |c: Consent, a: Option<ArbFee>| SignerCtx {
        setup,
        outcome: o,
        consent: c,
        zc_tip: TIP,
        branch_id: u32::from(BranchId::Nu7),
        own_notes: &own,
        buyer_paid: 0,
        arb_fee: a,
    };
    let buyer = || Consent::Buyer {
        confirms_receipt: false,
    };
    let chk = |p: &pczt::Pczt, a: Option<ArbFee>| {
        check_outcome(&ctx(buyer(), a), p, &mut EscrowJournal::in_memory())
    };
    chk(&prep.pczt, Some(fee)).unwrap();
    // a signer whose own snapshot has no fee (no arbiter outcome) sees a foreign output
    assert!(matches!(
        chk(&prep.pczt, None),
        Err(Refusal::ForeignOutput(_)) | Err(Refusal::Payout(_))
    ));
    // a signer whose snapshot says 4 % refuses a 5 % output
    assert!(matches!(
        chk(
            &prep.pczt,
            Some(ArbFee {
                fee: 400,
                to: addr(3)
            })
        ),
        Err(Refusal::Payout(_))
    ));
    // the fee to another address than the snapshot's
    let other = build_outcome(
        setup,
        &own,
        &w,
        o,
        TIP,
        0,
        Some(&ArbFee {
            fee: 500,
            to: addr(4),
        }),
    )
    .unwrap();
    assert!(chk(&other.pczt, Some(fee)).is_err());
    // the coordinator dropped the fee output
    let none = build_outcome(setup, &own, &w, o, TIP, 0, None).unwrap();
    assert!(matches!(
        chk(&none.pczt, Some(fee)),
        Err(Refusal::Payout(_))
    ));
    // above the agreed cap: the coordinator cannot even build it; an arbiter address = a party's: refused
    assert!(build_outcome(
        setup,
        &own,
        &w,
        o,
        TIP,
        0,
        Some(&ArbFee {
            fee: 1_001,
            to: addr(3)
        })
    )
    .is_err());
    assert!(build_outcome(
        setup,
        &own,
        &w,
        o,
        TIP,
        0,
        Some(&ArbFee {
            fee: 500,
            to: addr(1)
        })
    )
    .is_err());
    // an unusable payout UA in the snapshot forfeits the fee (same answer for every party)
    let mut a = assigned(&d.ak[1]);
    a.fee = 500;
    a.payout = "not-a-ua".into();
    assert_eq!(a.arb_fee(setup).unwrap(), None);
    a.payout = zbond_testnet::treasury::encode_ua(&net(), &addr(3)).unwrap();
    assert_eq!(a.arb_fee(setup).unwrap(), Some(fee));
    // sign with the unsealed arbiter and the buyer; both outputs recover with the escrow OVK and their memos
    let arb = 1usize;
    let ruling = SealedRuling::sign(&d.ak[arb], setup, o).unwrap();
    let kp3 = unseal(&d, arb);
    let proven = prep.pczt;
    let (mut j1, mut j2) = (EscrowJournal::in_memory(), EscrowJournal::in_memory());
    let parties = vec![
        Party {
            kp: kp3,
            ctx: ctx(
                Consent::ArbiterSealed {
                    ruling: Some(ruling),
                    assigned: Some(assigned(&d.ak[arb])),
                },
                Some(fee),
            ),
            journal: &mut j1,
        },
        Party {
            kp: d.shares[0].clone(),
            ctx: ctx(buyer(), Some(fee)),
            journal: &mut j2,
        },
    ];
    let (signed, _) = sign_outcome(&proven, setup, parties).unwrap();
    let (raw, _) = spend::extract(signed).expect("fully valid transaction");
    let rec = zbond_testnet::payout::recover_outputs(&setup.as_treasury(), &raw).unwrap();
    let v: Vec<_> = rec.iter().filter(|r| r.value > 0).collect();
    assert_eq!(v.len(), 2);
    let to_arb = v
        .iter()
        .find(|r| r.recipient == addr(3).to_raw_address_bytes())
        .expect("fee output");
    assert_eq!(to_arb.value, f);
    assert_eq!(
        &to_arb.memo[..32],
        &zbond_testnet::escrow::h_esc(
            DOM_ARB_FEE,
            &[&setup.setup_hash().unwrap(), &f.to_le_bytes()]
        )
    );
}
