//! Deal escrow without a network: a real Ironwood note of a per-deal FROST 2-of-3 escrow (buyer=1, seller=2,
//! arbiter=3) in a locally built note commitment tree → outcome PCZT (all notes, one output, no change) → Halo2
//! → each party's own `check_outcome` on its own PCZT copy → rerandomized FROST of two parties → Transaction
//! Extractor (proof, spend-auth and binding signatures verified) → OVK recovery. Plus the refusals.
//! The happy path and the dispute also run on the real testnet parameters after the NU8 activation (branch
//! `0x42E13092`, tx v6): the escrow PCZT the parties would sign on today's testnet (offline; nothing is broadcast).

use orchard::keys::{FullViewingKey, Scope, SpendingKey};
use orchard::note::{ExtractedNoteCommitment, Note, NoteVersion, RandomSeed, Rho};
use orchard::tree::MerkleHashOrchard;
use orchard::value::NoteValue;
use orchard::Address;
use zbond_testnet::escrow::{
    self, build_outcome, check_outcome, sign_outcome, Consent, EscrowJournal, EscrowSetup,
    Generated, Outcome, Party, Refusal, Role, Ruling, SetupParams, SignError, SignerCtx,
};
use zbond_testnet::network::{regtest_default, ZNet};
use zbond_testnet::spend::{self, Out, OwnedNote, Tree, Witness, Witnessed};
use zcash_protocol::consensus::BranchId;

const DEPOSIT: u64 = 100_000_000;
const AMOUNT: u64 = 100_000_000;
const TIP: u64 = 200;
const FEE: u64 = 10_000;

fn net() -> ZNet {
    ZNet::Regtest(regtest_default())
}

/// Network, own Zcash tip, escrow birthday and the branch the builder must pick at `tip + 1`.
#[derive(Clone, Copy)]
struct On {
    net: ZNet,
    tip: u64,
    birthday: u64,
    branch: BranchId,
}

fn nu7_regtest() -> On {
    On {
        net: net(),
        tip: TIP,
        birthday: 120,
        branch: BranchId::Nu7,
    }
}

/// A testnet tip after the NU8 activation (4 726 000).
fn nu8_testnet() -> On {
    On {
        net: ZNet::Test,
        tip: 4_750_000,
        birthday: 4_741_513,
        branch: BranchId::Nu8,
    }
}

fn addr(seed: u8) -> Address {
    FullViewingKey::from(&SpendingKey::from_bytes([seed; 32]).unwrap())
        .address_at(0u32, Scope::External)
}

struct Fx {
    on: On,
    g: Generated,
    arbiter: ed25519_dalek::SigningKey,
    note: OwnedNote,
    w: Witnessed,
    stranger: Address,
    /// D-85: what the buyer paid in (deposit-memo notes) in every party's own view; set by the fixture.
    paid: u64,
}

fn arbiter_key(seed: u8) -> ed25519_dalek::SigningKey {
    ed25519_dalek::SigningKey::from_bytes(&[seed; 32])
}

fn fx_with(amount: u64, deposit: u64) -> Fx {
    fx_full(amount, 0, deposit)
}

fn fx_on(on: On, amount: u64, deposit: u64) -> Fx {
    fx_full_on(on, amount, 0, deposit)
}

/// `collateral` > 0: a D-85 setup; the single escrow note of `deposit` zat stands for payment + collateral.
fn fx_full(amount: u64, collateral: u64, deposit: u64) -> Fx {
    fx_full_on(nu7_regtest(), amount, collateral, deposit)
}

fn fx_full_on(on: On, amount: u64, collateral: u64, deposit: u64) -> Fx {
    let n = on.net;
    let arbiter = arbiter_key(0xA7);
    let g = escrow::generate(
        n,
        SetupParams {
            deal32: [0xD1; 32],
            terms_hash: [0x7E; 32],
            amount,
            collateral,
            fee_cap: 50_000,
            arb_fee_cap: 0,
            birthday: on.birthday,
            seller_ua: zbond_testnet::treasury::encode_ua(&n, &addr(2)).unwrap(),
            buyer_ua: zbond_testnet::treasury::encode_ua(&n, &addr(1)).unwrap(),
            arbiter_id: arbiter.verifying_key().to_bytes(),
        },
    )
    .unwrap();
    let fvk = g.setup.fvk().unwrap();
    // a V3 (Ironwood) deposit note of the escrow, in a tree with other leaves before and after it
    let rho = Rho::from_bytes(&[9; 32]).unwrap();
    let rseed = RandomSeed::from_bytes([0x5A; 32], &rho).unwrap();
    let note = Note::from_parts(
        g.setup.escrow_addr().unwrap(),
        NoteValue::from_raw(deposit),
        rho,
        rseed,
        NoteVersion::V3,
    )
    .unwrap();
    let cmx = ExtractedNoteCommitment::from(note.commitment());
    let leaf = |i: u64| {
        let mut b = [0u8; 32];
        b[..8].copy_from_slice(&i.to_le_bytes());
        MerkleHashOrchard::from_bytes(&b).unwrap()
    };
    let mut tree = Tree::empty();
    for i in 0..3 {
        tree.append(leaf(i)).unwrap();
    }
    tree.append(MerkleHashOrchard::from_cmx(&cmx)).unwrap();
    let mut wit = Witness::from_tree(tree.clone()).unwrap();
    for i in 3..6 {
        tree.append(leaf(i)).unwrap();
        wit.append(leaf(i)).unwrap();
    }
    let path: orchard::tree::MerklePath = wit.path().unwrap().into();
    let anchor = spend::anchor_of(&tree);
    assert_eq!(path.root(cmx), anchor);
    let owned = OwnedNote {
        height: on.tip - 50,
        txid: [7; 32],
        action_idx: 0,
        note,
        scope: Scope::External,
        cmx: cmx.to_bytes(),
        nullifier: note.nullifier(&fvk).to_bytes(),
    };
    // with a collateral the single note stands for "price paid by the buyer + the seller's collateral"
    let paid = if collateral > 0 {
        deposit.min(amount)
    } else {
        0
    };
    Fx {
        on,
        g,
        arbiter,
        note: owned,
        w: Witnessed {
            anchor,
            anchor_height: on.tip,
            paths: vec![path],
        },
        stranger: addr(3),
        paid,
    }
}

fn fx() -> Fx {
    fx_with(AMOUNT, DEPOSIT)
}

impl Fx {
    fn setup(&self) -> &EscrowSetup {
        &self.g.setup
    }
    fn notes(&self) -> Vec<OwnedNote> {
        vec![self.note.clone()]
    }
    /// The coordinator's PCZT as `prepare` hands it out: built and proven (the policy checks the proof, А-62 (7)).
    fn outcome(&self, o: Outcome) -> pczt::Pczt {
        spend::prove(self.outcome_unproven(o)).unwrap()
    }
    fn outcome_unproven(&self, o: Outcome) -> pczt::Pczt {
        build_outcome(
            self.setup(),
            &self.notes(),
            &self.w,
            o,
            self.on.tip,
            self.paid,
            None,
        )
        .unwrap()
        .pczt
    }
    /// A coordinator-built PCZT with arbitrary outputs (for the malicious cases).
    fn custom(&self, outs: Vec<Out>, change: Option<(Address, [u8; 512])>) -> pczt::Pczt {
        let fvk = self.setup().fvk().unwrap();
        spend::build_pczt_with(
            &self.on.net,
            &fvk,
            &self.notes(),
            &self.w,
            &outs,
            change.as_ref().map(|(a, m)| (a, *m)),
            Some(fvk.to_ovk(Scope::External)),
            self.on.tip,
        )
        .unwrap()
        .pczt
    }
    fn ctx<'a>(&'a self, o: Outcome, consent: Consent, own: &'a [OwnedNote]) -> SignerCtx<'a> {
        SignerCtx {
            setup: self.setup(),
            outcome: o,
            consent,
            zc_tip: self.on.tip,
            branch_id: u32::from(self.on.branch),
            own_notes: own,
            buyer_paid: self.paid,
            arb_fee: None,
        }
    }
    fn ruling(&self, o: Outcome) -> Ruling {
        Ruling::sign(&self.arbiter, self.setup().setup_hash().unwrap(), o)
    }
    fn check(
        &self,
        o: Outcome,
        consent: Consent,
        p: &pczt::Pczt,
    ) -> Result<escrow::Approved, Refusal> {
        let own = self.notes();
        check_outcome(
            &self.ctx(o, consent, &own),
            p,
            &mut EscrowJournal::in_memory(),
        )
    }
}

fn buyer(confirms_receipt: bool) -> Consent {
    Consent::Buyer { confirms_receipt }
}
fn seller(agrees_refund: bool) -> Consent {
    Consent::Seller { agrees_refund }
}

/// Signs with the given parties (fresh in-memory journals), extracts with full verification, returns raw tx.
fn sign_and_extract(f: &Fx, o: Outcome, consents: Vec<Consent>) -> Result<Vec<u8>, SignError> {
    let pczt = f.outcome(o);
    assert_eq!(*pczt.global().consensus_branch_id(), u32::from(f.on.branch));
    assert_eq!(
        *pczt.global().tx_version(),
        6,
        "NU7 and NU8 both build tx v6"
    );
    let own = f.notes();
    let mut journals: Vec<EscrowJournal> = consents
        .iter()
        .map(|_| EscrowJournal::in_memory())
        .collect();
    let parties: Vec<Party> = consents
        .into_iter()
        .zip(journals.iter_mut())
        .map(|(c, j)| Party {
            kp: f.g.share(c.role()),
            ctx: f.ctx(o, c, &own),
            journal: j,
        })
        .collect();
    let (signed, approvals) = sign_outcome(&pczt, f.setup(), parties)?;
    assert!(approvals
        .iter()
        .all(|a| a.fee == FEE && a.value == DEPOSIT - FEE && a.total_in == DEPOSIT));
    let (raw, _) = spend::extract(signed).expect("fully valid transaction");
    assert_eq!(
        zbond_testnet::lwd::parse_tx(&raw)
            .unwrap()
            .consensus_branch_id(),
        f.on.branch
    );
    Ok(raw)
}

fn check_recovered(f: &Fx, raw: &[u8], o: Outcome) {
    let rec = zbond_testnet::payout::recover_outputs(&f.setup().as_treasury(), raw).unwrap();
    let valued: Vec<_> = rec.iter().filter(|r| r.value > 0).collect();
    assert_eq!(valued.len(), 1, "exactly one non-zero output, no change");
    assert_eq!(
        valued[0].recipient,
        f.setup().payouts(o, DEPOSIT - FEE, 0, None).unwrap()[0]
            .0
            .to_raw_address_bytes()
    );
    assert_eq!(valued[0].value, DEPOSIT - FEE);
    assert_eq!(valued[0].memo, f.setup().outcome_memo(o).unwrap());
}

#[test]
fn happy_path_buyer_and_seller_release() {
    happy_path(nu7_regtest());
}

#[test]
fn happy_path_nu8_testnet() {
    happy_path(nu8_testnet());
}

fn happy_path(on: On) {
    let f = fx_on(on, AMOUNT, DEPOSIT);
    let raw = sign_and_extract(&f, Outcome::Release, vec![buyer(true), seller(false)]).unwrap();
    check_recovered(&f, &raw, Outcome::Release);
    // the recipient sees it with its own key (IVK of the seller's spending key)
    let tx = zbond_testnet::lwd::parse_tx(&raw).unwrap();
    let ivk = orchard::keys::PreparedIncomingViewingKey::new(
        &FullViewingKey::from(&SpendingKey::from_bytes([2; 32]).unwrap()).to_ivk(Scope::External),
    );
    let got: u64 = tx
        .ironwood_bundle()
        .unwrap()
        .actions()
        .iter()
        .filter_map(|a| {
            zcash_note_encryption::try_note_decryption(
                &orchard::note_encryption::IronwoodDomain::for_action(a),
                &ivk,
                a,
            )
        })
        .map(|(n, _, _)| n.value().inner())
        .sum();
    assert_eq!(got, DEPOSIT - FEE);
}

#[test]
fn dispute_arbiter_rules_release_and_refund() {
    dispute(nu7_regtest());
}

#[test]
fn dispute_nu8_testnet() {
    let on = nu8_testnet();
    dispute(on);
    // a party whose own lightwalletd still reports NU7 refuses the NU8 outcome PCZT (P11)
    let f = fx_on(on, AMOUNT, DEPOSIT);
    let own = f.notes();
    let mut c = f.ctx(Outcome::Release, seller(false), &own);
    c.branch_id = u32::from(BranchId::Nu7);
    assert_eq!(
        check_outcome(
            &c,
            &f.outcome(Outcome::Release),
            &mut EscrowJournal::in_memory()
        ),
        Err(Refusal::Expiry)
    );
}

fn dispute(on: On) {
    let f = fx_on(on, AMOUNT, DEPOSIT);
    let r = f.ruling(Outcome::Release);
    let raw = sign_and_extract(
        &f,
        Outcome::Release,
        vec![Consent::Arbiter { ruling: Some(r) }, seller(false)],
    )
    .unwrap();
    check_recovered(&f, &raw, Outcome::Release);
    let r = f.ruling(Outcome::Refund);
    let raw = sign_and_extract(
        &f,
        Outcome::Refund,
        vec![Consent::Arbiter { ruling: Some(r) }, buyer(false)],
    )
    .unwrap();
    check_recovered(&f, &raw, Outcome::Refund);
    // buyer + seller can also agree on a refund
    sign_and_extract(&f, Outcome::Refund, vec![buyer(false), seller(true)]).unwrap();
}

#[test]
fn one_share_cannot_sign() {
    let f = fx();
    let e = sign_and_extract(&f, Outcome::Release, vec![buyer(true)]).unwrap_err();
    assert!(matches!(e, SignError::Frost(_)), "{e}");
    let e = sign_and_extract(
        &f,
        Outcome::Refund,
        vec![Consent::Arbiter {
            ruling: Some(f.ruling(Outcome::Refund)),
        }],
    )
    .unwrap_err();
    assert!(matches!(e, SignError::Frost(_)), "{e}");
}

#[test]
fn consent_rules() {
    let f = fx();
    let rel = f.outcome(Outcome::Release);
    let refd = f.outcome(Outcome::Refund);
    // buyer: release only with confirmation of receipt
    assert!(matches!(
        f.check(Outcome::Release, buyer(false), &rel),
        Err(Refusal::Consent(_))
    ));
    assert!(f.check(Outcome::Release, buyer(true), &rel).is_ok());
    assert!(f.check(Outcome::Refund, buyer(false), &refd).is_ok());
    // seller: refund only when it agrees
    assert!(matches!(
        f.check(Outcome::Refund, seller(false), &refd),
        Err(Refusal::Consent(_))
    ));
    assert!(f.check(Outcome::Refund, seller(true), &refd).is_ok());
    assert!(f.check(Outcome::Release, seller(false), &rel).is_ok());
    // arbiter: no ruling → refused
    assert!(matches!(
        f.check(Outcome::Release, Consent::Arbiter { ruling: None }, &rel),
        Err(Refusal::Consent(_))
    ));
    // ruling for the other outcome → refused
    let r = Some(f.ruling(Outcome::Refund));
    assert!(matches!(
        f.check(Outcome::Release, Consent::Arbiter { ruling: r }, &rel),
        Err(Refusal::Consent(_))
    ));
    // ruling signed by someone else → refused
    let forged = Ruling::sign(
        &arbiter_key(0x01),
        f.setup().setup_hash().unwrap(),
        Outcome::Release,
    );
    assert!(matches!(
        f.check(
            Outcome::Release,
            Consent::Arbiter {
                ruling: Some(forged)
            },
            &rel
        ),
        Err(Refusal::Consent(_))
    ));
    // ruling of another escrow (same arbiter key) → refused
    let other = Ruling::sign(&f.arbiter, [0x55; 32], Outcome::Release);
    assert!(matches!(
        f.check(
            Outcome::Release,
            Consent::Arbiter {
                ruling: Some(other)
            },
            &rel
        ),
        Err(Refusal::Consent(_))
    ));
    // tampered outcome in a valid ruling → signature fails
    let mut t = f.ruling(Outcome::Refund);
    t.outcome = Outcome::Release;
    assert!(matches!(
        f.check(Outcome::Release, Consent::Arbiter { ruling: Some(t) }, &rel),
        Err(Refusal::Consent(_))
    ));
    // valid ruling → accepted
    assert!(f
        .check(
            Outcome::Release,
            Consent::Arbiter {
                ruling: Some(f.ruling(Outcome::Release))
            },
            &rel
        )
        .is_ok());
    // a party asked to sign "release" but handed the refund PCZT: the recipient does not match its decision
    assert!(matches!(
        f.check(Outcome::Release, seller(false), &refd),
        Err(Refusal::Payout(_))
    ));
}

#[test]
fn malicious_pczts_refused_before_frost() {
    let f = fx();
    let s = f.setup();
    let (seller_a, rel_memo) = (
        s.seller_addr().unwrap(),
        s.outcome_memo(Outcome::Release).unwrap(),
    );
    let ok = |c| f.check(Outcome::Release, c, &f.outcome(Outcome::Release));
    assert!(ok(seller(false)).is_ok());
    // А-62 (7): the same PCZT without its Halo 2 proof gets no share
    let r = f.check(
        Outcome::Release,
        seller(false),
        &f.outcome_unproven(Outcome::Release),
    );
    assert!(
        matches!(&r, Err(Refusal::Malformed(e)) if e.contains("no Halo 2 proof")),
        "{r:?}"
    );
    let chk = |p: &pczt::Pczt| f.check(Outcome::Release, seller(false), p);
    // release paid to a stranger instead of the seller
    let r = chk(&f.custom(
        vec![Out {
            to: f.stranger,
            value: DEPOSIT - FEE,
            memo: rel_memo,
        }],
        None,
    ));
    assert!(matches!(r, Err(Refusal::ForeignOutput(_))), "{r:?}");
    // extra output to a stranger (seller gets less)
    let fee3 = spend::zip317_fee(1, 2);
    let r = chk(&f.custom(
        vec![
            Out {
                to: seller_a,
                value: DEPOSIT - fee3 - 1_000,
                memo: rel_memo,
            },
            Out {
                to: f.stranger,
                value: 1_000,
                memo: [0; 512],
            },
        ],
        None,
    ));
    assert!(matches!(r, Err(Refusal::ForeignOutput(_))), "{r:?}");
    // wrong amount: seller gets less, the remainder goes back to the escrow as change
    let r = chk(&f.custom(
        vec![Out {
            to: seller_a,
            value: AMOUNT / 2,
            memo: rel_memo,
        }],
        Some((s.escrow_addr().unwrap(), [0; 512])),
    ));
    assert!(matches!(r, Err(Refusal::ForeignOutput(_))), "{r:?}");
    // the right total split into two outputs to the seller
    let r = chk(&f.custom(
        vec![
            Out {
                to: seller_a,
                value: 1_000,
                memo: rel_memo,
            },
            Out {
                to: seller_a,
                value: DEPOSIT - fee3 - 1_000,
                memo: rel_memo,
            },
        ],
        None,
    ));
    assert!(matches!(r, Err(Refusal::Payout(_))), "{r:?}");
    // wrong memo: zeros, the refund memo, the deposit memo
    for m in [
        [0u8; 512],
        s.outcome_memo(Outcome::Refund).unwrap(),
        s.deposit_memo().unwrap(),
    ] {
        let r = chk(&f.custom(
            vec![Out {
                to: seller_a,
                value: DEPOSIT - FEE,
                memo: m,
            }],
            None,
        ));
        assert!(matches!(r, Err(Refusal::Memo(_))), "{r:?}");
    }
    // notes: the PCZT spends a note my own view does not have / does not spend one I have
    let own: Vec<OwnedNote> = vec![];
    let r = check_outcome(
        &f.ctx(Outcome::Release, seller(false), &own),
        &f.outcome(Outcome::Release),
        &mut EscrowJournal::in_memory(),
    );
    assert!(matches!(r, Err(Refusal::Spend(..))), "{r:?}");
    let mut extra = f.note.clone();
    extra.nullifier = [0x33; 32];
    let own = vec![f.note.clone(), extra];
    let r = check_outcome(
        &f.ctx(Outcome::Release, seller(false), &own),
        &f.outcome(Outcome::Release),
        &mut EscrowJournal::in_memory(),
    );
    assert_eq!(r, Err(Refusal::NotAllNotes));
    // wrong branch / tip far behind the expiry window
    let own = f.notes();
    let mut c = f.ctx(Outcome::Release, seller(false), &own);
    c.branch_id = u32::from(BranchId::Nu6_3);
    assert_eq!(
        check_outcome(
            &c,
            &f.outcome(Outcome::Release),
            &mut EscrowJournal::in_memory()
        ),
        Err(Refusal::Expiry)
    );
    let mut c = f.ctx(Outcome::Release, seller(false), &own);
    c.zc_tip = TIP - 30;
    assert_eq!(
        check_outcome(
            &c,
            &f.outcome(Outcome::Release),
            &mut EscrowJournal::in_memory()
        ),
        Err(Refusal::Expiry)
    );
    let mut c = f.ctx(Outcome::Release, seller(false), &own);
    c.zc_tip = TIP + 1 + u64::from(spend::EXPIRY_DELTA);
    assert_eq!(
        check_outcome(
            &c,
            &f.outcome(Outcome::Release),
            &mut EscrowJournal::in_memory()
        ),
        Err(Refusal::Expiry)
    );
}

#[test]
fn underfunded_release_refused_refund_allowed() {
    let f = fx_with(AMOUNT, AMOUNT / 2);
    assert!(matches!(
        f.check(
            Outcome::Release,
            seller(false),
            &f.outcome(Outcome::Release)
        ),
        Err(Refusal::Underfunded { .. })
    ));
    assert!(f
        .check(Outcome::Refund, buyer(false), &f.outcome(Outcome::Refund))
        .is_ok());
}

#[test]
fn outcome_flip_refused_by_journal() {
    let f = fx();
    let own = f.notes();
    let refd = f.outcome(Outcome::Refund);
    let rel = f.outcome(Outcome::Release);
    // buyer signs a refund (with the arbiter), then is asked to confirm a release: refused
    let mut jb = EscrowJournal::in_memory();
    let mut ja = EscrowJournal::in_memory();
    let parties = vec![
        Party {
            kp: f.g.share(Role::Arbiter),
            ctx: f.ctx(
                Outcome::Refund,
                Consent::Arbiter {
                    ruling: Some(f.ruling(Outcome::Refund)),
                },
                &own,
            ),
            journal: &mut ja,
        },
        Party {
            kp: f.g.share(Role::Buyer),
            ctx: f.ctx(Outcome::Refund, buyer(false), &own),
            journal: &mut jb,
        },
    ];
    sign_outcome(&refd, f.setup(), parties).unwrap();
    let r = check_outcome(&f.ctx(Outcome::Release, buyer(true), &own), &rel, &mut jb);
    assert_eq!(r, Err(Refusal::OutcomeFlip(Outcome::Refund)));
    // ... and through the signing path too
    let mut js = EscrowJournal::in_memory();
    let parties = vec![
        Party {
            kp: f.g.share(Role::Buyer),
            ctx: f.ctx(Outcome::Release, buyer(true), &own),
            journal: &mut jb,
        },
        Party {
            kp: f.g.share(Role::Seller),
            ctx: f.ctx(Outcome::Release, seller(false), &own),
            journal: &mut js,
        },
    ];
    assert!(matches!(
        sign_outcome(&rel, f.setup(), parties),
        Err(SignError::Refused(
            Role::Buyer,
            Refusal::OutcomeFlip(Outcome::Refund)
        ))
    ));
    // the same outcome again (e.g. a rebuilt PCZT after expiry) is fine
    assert!(check_outcome(
        &f.ctx(Outcome::Refund, buyer(false), &own),
        &f.outcome(Outcome::Refund),
        &mut jb
    )
    .is_ok());

    // file journal: survives a restart, refuses the flip after reopening
    let p = std::env::temp_dir().join(format!("zbond-escrow-journal-{}", std::process::id()));
    let _ = std::fs::remove_file(&p);
    let mut j = EscrowJournal::open(&p).unwrap();
    check_outcome(&f.ctx(Outcome::Release, seller(false), &own), &rel, &mut j).unwrap();
    drop(j);
    let mut j = EscrowJournal::open(&p).unwrap();
    assert_eq!(
        j.signed(&f.setup().setup_hash().unwrap()),
        Some(Outcome::Release)
    );
    let r = check_outcome(
        &f.ctx(Outcome::Refund, seller(true), &own),
        &f.outcome(Outcome::Refund),
        &mut j,
    );
    assert_eq!(r, Err(Refusal::OutcomeFlip(Outcome::Release)));
    // a corrupted journal is an error, not an empty journal
    std::fs::write(&p, "zz release 00\n").unwrap();
    assert!(EscrowJournal::open(&p).is_err());
    let sh = hex::encode(f.setup().setup_hash().unwrap());
    std::fs::write(
        &p,
        format!(
            "{sh} release {}\n{sh} refund {}\n",
            "11".repeat(32),
            "22".repeat(32)
        ),
    )
    .unwrap();
    assert!(
        EscrowJournal::open(&p).is_err(),
        "two outcomes for one escrow"
    );
    let _ = std::fs::remove_file(&p);
}

#[test]
fn shares_of_another_escrow_refused() {
    let f = fx();
    let alien = fx();
    let own = f.notes();
    let rel = f.outcome(Outcome::Release);
    // a seller share of another deal's escrow, presented as this escrow's seller
    let (mut j1, mut j2) = (EscrowJournal::in_memory(), EscrowJournal::in_memory());
    let parties = vec![
        Party {
            kp: f.g.share(Role::Buyer),
            ctx: f.ctx(Outcome::Release, buyer(true), &own),
            journal: &mut j1,
        },
        Party {
            kp: alien.g.share(Role::Seller),
            ctx: f.ctx(Outcome::Release, seller(false), &own),
            journal: &mut j2,
        },
    ];
    assert!(matches!(
        sign_outcome(&rel, f.setup(), parties),
        Err(SignError::Refused(Role::Seller, _))
    ));
    // a share of this escrow under the wrong role
    assert!(escrow::check_share(f.setup(), Role::Seller, &f.g.share(Role::Buyer)).is_err());
    assert!(escrow::check_share(f.setup(), Role::Seller, &alien.g.share(Role::Seller)).is_err());
    // the FROST seat itself refuses before round 1: rk is not ak + [α]G of its group
    let spends = zbond_testnet::frost_spend::spends_to_sign(&rel).unwrap();
    assert!(zbond_testnet::frost_spend::SeatSession::start(
        alien.g.share(Role::Seller),
        [0; 32],
        spends
    )
    .is_err());
    // another escrow's PCZT is refused by this escrow's policy (spend not of this group)
    let other_pczt = alien.outcome(Outcome::Release);
    assert!(f
        .check(Outcome::Release, seller(false), &other_pczt)
        .is_err());

    // files: a share file of another escrow, wrong role or loose permissions is refused
    let d = std::env::temp_dir().join(format!("zbond-escrow-files-{}", std::process::id()));
    let d2 = std::env::temp_dir().join(format!("zbond-escrow-files2-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let _ = std::fs::remove_dir_all(&d2);
    escrow::write_dir(&d, &f.g).unwrap();
    escrow::write_dir(&d2, &alien.g).unwrap();
    let setup = escrow::load_setup(&d).unwrap();
    assert_eq!(setup.setup_hash().unwrap(), f.setup().setup_hash().unwrap());
    escrow::load_share(&d.join("seller.share.json"), &setup, Role::Seller).unwrap();
    assert!(
        escrow::load_share(&d2.join("seller.share.json"), &setup, Role::Seller).is_err(),
        "share of another escrow"
    );
    assert!(
        escrow::load_share(&d.join("buyer.share.json"), &setup, Role::Seller).is_err(),
        "wrong role"
    );
    assert!(escrow::write_dir(&d, &f.g).is_err(), "never overwrite");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = |p: &std::path::Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&d.join("arbiter.share.json")), 0o600);
        assert_eq!(mode(&d), 0o700);
        std::fs::set_permissions(
            d.join("arbiter.share.json"),
            std::fs::Permissions::from_mode(0o644),
        )
        .unwrap();
        assert!(escrow::load_share(&d.join("arbiter.share.json"), &setup, Role::Arbiter).is_err());
    }
    let _ = std::fs::remove_dir_all(&d);
    let _ = std::fs::remove_dir_all(&d2);
}

#[test]
fn setup_record_canonical_and_tamper_evident() {
    let f = fx();
    let j = f.setup().to_json().unwrap();
    let back = EscrowSetup::from_json(&j).unwrap();
    assert_eq!(back.setup_hash().unwrap(), f.setup().setup_hash().unwrap());
    assert_eq!(back.canonical().unwrap(), f.setup().canonical().unwrap());
    // any field change without recomputing the hash is caught; swapping seller and buyer too
    for (k, v) in [
        ("amount_zat", serde_json::json!(AMOUNT + 1)),
        ("fee_cap_zat", serde_json::json!(40_000)),
        ("terms_hash", serde_json::json!(hex::encode([0x7F; 32]))),
        ("seller_payout_ua", j["buyer_refund_ua"].clone()),
        (
            "arbiter_id",
            serde_json::json!(hex::encode(arbiter_key(9).verifying_key().to_bytes())),
        ),
    ] {
        let mut t = j.clone();
        t[k] = v;
        t["buyer_refund_ua"] = if k == "seller_payout_ua" {
            j["seller_payout_ua"].clone()
        } else {
            j["buyer_refund_ua"].clone()
        };
        assert!(EscrowSetup::from_json(&t).is_err(), "{k}");
    }
    // escrow UA of another group / UFVK of another group / public package of another group
    let other = fx();
    let oj = other.setup().to_json().unwrap();
    for k in ["escrow_ua", "escrow_ufvk", "public_key_package", "group_vk"] {
        let mut t = j.clone();
        t[k] = oj[k].clone();
        assert!(EscrowSetup::from_json(&t).is_err(), "{k}");
    }
    // the hash covers the network
    let mut t = j.clone();
    t["network"] = serde_json::json!("test");
    t.as_object_mut().unwrap().remove("activations");
    assert!(EscrowSetup::from_json(&t).is_err());
    // distinct deals, distinct memos
    assert_ne!(
        f.setup().deposit_memo_hash().unwrap(),
        other.setup().deposit_memo_hash().unwrap()
    );
    assert_ne!(
        f.setup().outcome_memo_hash(Outcome::Release).unwrap(),
        f.setup().outcome_memo_hash(Outcome::Refund).unwrap()
    );
    // seller = buyer refused at setup
    let n = net();
    let r = escrow::generate(
        n,
        SetupParams {
            deal32: [1; 32],
            terms_hash: [2; 32],
            amount: AMOUNT,
            collateral: 0,
            fee_cap: 50_000,
            arb_fee_cap: 0,
            birthday: 120,
            seller_ua: zbond_testnet::treasury::encode_ua(&n, &addr(1)).unwrap(),
            buyer_ua: zbond_testnet::treasury::encode_ua(&n, &addr(1)).unwrap(),
            arbiter_id: f.arbiter.verifying_key().to_bytes(),
        },
    );
    assert!(r.is_err());
}

// ------------------------------------------------------------------------------------------ D-85 seller collateral

const COLL: u64 = 50_000_000;
const DAMAGE: u64 = 20_000_000;

/// Signs `o` with `consents`, extracts (full verification), returns the recovered non-zero (recipient, value, memo).
/// (raw recipient, value, memo) of a recovered output.
type Paid = ([u8; 43], u64, [u8; 512]);

fn sign_collateral(f: &Fx, o: Outcome, consents: Vec<Consent>) -> Result<Vec<Paid>, SignError> {
    let pczt = f.outcome(o);
    let own = f.notes();
    let mut journals: Vec<EscrowJournal> = consents
        .iter()
        .map(|_| EscrowJournal::in_memory())
        .collect();
    let parties: Vec<Party> = consents
        .into_iter()
        .zip(journals.iter_mut())
        .map(|(c, j)| Party {
            kp: f.g.share(c.role()),
            ctx: f.ctx(o, c, &own),
            journal: j,
        })
        .collect();
    let (signed, _) = sign_outcome(&pczt, f.setup(), parties)?;
    let (raw, _) = spend::extract(signed).expect("fully valid transaction");
    let rec = zbond_testnet::payout::recover_outputs(&f.setup().as_treasury(), &raw).unwrap();
    Ok(rec
        .iter()
        .filter(|r| r.value > 0)
        .map(|r| (r.recipient, r.value, r.memo))
        .collect())
}

fn raw(a: Address) -> [u8; 43] {
    a.to_raw_address_bytes()
}

#[test]
fn collateral_compensation_by_ruling_pays_buyer_from_seller_collateral() {
    let f = fx_full(AMOUNT, COLL, AMOUNT + COLL);
    let o = Outcome::Compensate(DAMAGE);
    let memo = f.setup().outcome_memo(o).unwrap();
    let mut got = sign_collateral(
        &f,
        o,
        vec![
            Consent::Arbiter {
                ruling: Some(f.ruling(o)),
            },
            buyer(false),
        ],
    )
    .unwrap();
    got.sort_by_key(|g| g.1);
    let (b, s) = (
        raw(f.setup().buyer_addr().unwrap()),
        raw(f.setup().seller_addr().unwrap()),
    );
    // buyer: the price back + the damage out of the collateral; seller: the rest of its collateral − fee
    assert_eq!(
        got,
        vec![(s, COLL - DAMAGE - FEE, memo), (b, AMOUNT + DAMAGE, memo)]
    );
}

#[test]
fn collateral_refund_and_release_split() {
    let f = fx_full(AMOUNT, COLL, AMOUNT + COLL);
    let (b, s) = (
        raw(f.setup().buyer_addr().unwrap()),
        raw(f.setup().seller_addr().unwrap()),
    );
    let m = f.setup().outcome_memo(Outcome::Refund).unwrap();
    let mut got = sign_collateral(&f, Outcome::Refund, vec![buyer(false), seller(true)]).unwrap();
    got.sort_by_key(|g| g.1);
    assert_eq!(
        got,
        vec![(s, COLL - FEE, m), (b, AMOUNT, m)],
        "refund: price → buyer, collateral − fee → seller"
    );
    let f = fx_full(AMOUNT, COLL, AMOUNT + COLL);
    let m = f.setup().outcome_memo(Outcome::Release).unwrap();
    let got = sign_collateral(&f, Outcome::Release, vec![buyer(true), seller(false)]).unwrap();
    assert_eq!(
        got,
        vec![(s, AMOUNT + COLL - FEE, m)],
        "release: price + collateral back → seller"
    );
}

#[test]
fn collateral_compensation_refusals() {
    let f = fx_full(AMOUNT, COLL, AMOUNT + COLL);
    let o = Outcome::Compensate(DAMAGE);
    let p = f.outcome(o);
    // the seller never co-signs a compensation (only arbiter + buyer)
    assert!(matches!(
        f.check(o, seller(true), &p),
        Err(Refusal::Consent(_))
    ));
    // the arbiter's ruling must name the same damage
    let r = f.ruling(Outcome::Compensate(DAMAGE + 1));
    assert!(matches!(
        f.check(o, Consent::Arbiter { ruling: Some(r) }, &p),
        Err(Refusal::Consent(_))
    ));
    // a refund ruling does not authorize a compensation, and vice versa
    assert!(matches!(
        f.check(
            o,
            Consent::Arbiter {
                ruling: Some(f.ruling(Outcome::Refund))
            },
            &p
        ),
        Err(Refusal::Consent(_))
    ));
    assert!(matches!(
        f.check(
            Outcome::Refund,
            Consent::Arbiter {
                ruling: Some(f.ruling(o))
            },
            &f.outcome(Outcome::Refund)
        ),
        Err(Refusal::Consent(_))
    ));
    assert!(f
        .check(
            o,
            Consent::Arbiter {
                ruling: Some(f.ruling(o))
            },
            &p
        )
        .is_ok());
    assert!(f.check(o, buyer(false), &p).is_ok());
    // damage above the collateral: no PCZT, and refused by every signer
    let big = Outcome::Compensate(COLL + 1);
    assert!(build_outcome(f.setup(), &f.notes(), &f.w, big, TIP, f.paid, None).is_err());
    assert!(matches!(
        f.check(
            big,
            Consent::Arbiter {
                ruling: Some(f.ruling(big))
            },
            &p
        ),
        Err(Refusal::Consent(_))
    ));
    // the PCZT of another damage, or of a refund, is not this compensation
    assert!(matches!(
        f.check(o, buyer(false), &f.outcome(Outcome::Compensate(DAMAGE + 5))),
        Err(Refusal::Payout(_) | Refusal::Memo(_))
    ));
    assert!(matches!(
        f.check(o, buyer(false), &f.outcome(Outcome::Refund)),
        Err(Refusal::Payout(_) | Refusal::Memo(_))
    ));
    // a coordinator paying the buyer more (everything) under the compensation memo
    let memo = f.setup().outcome_memo(o).unwrap();
    let all = f.custom(
        vec![Out {
            to: f.setup().buyer_addr().unwrap(),
            value: AMOUNT + COLL - FEE,
            memo,
        }],
        None,
    );
    assert!(matches!(
        f.check(o, buyer(false), &all),
        Err(Refusal::Payout(_))
    ));
    // right values, but the seller's part redirected to a stranger
    let stolen = f.custom(
        vec![
            Out {
                to: f.setup().buyer_addr().unwrap(),
                value: AMOUNT + DAMAGE,
                memo,
            },
            Out {
                to: f.stranger,
                value: COLL - DAMAGE - FEE,
                memo,
            },
        ],
        None,
    );
    assert!(matches!(
        f.check(o, buyer(false), &stolen),
        Err(Refusal::ForeignOutput(_))
    ));
    // the seller's part split in two outputs to the seller
    let s = f.setup().seller_addr().unwrap();
    let split = f.custom(
        vec![
            Out {
                to: f.setup().buyer_addr().unwrap(),
                value: AMOUNT + DAMAGE,
                memo,
            },
            Out {
                to: s,
                value: 1_000,
                memo,
            },
            Out {
                to: s,
                value: COLL - DAMAGE - FEE - 1_000 - 5_000,
                memo,
            },
        ],
        None,
    );
    assert!(matches!(
        f.check(o, buyer(false), &split),
        Err(Refusal::Payout(_) | Refusal::Fee(_))
    ));
    // no compensation in an escrow without collateral
    let g = fx();
    let p0 = g.outcome(Outcome::Refund);
    assert!(build_outcome(
        g.setup(),
        &g.notes(),
        &g.w,
        Outcome::Compensate(1),
        TIP,
        g.paid,
        None
    )
    .is_err());
    assert!(matches!(
        g.check(Outcome::Compensate(1), buyer(false), &p0),
        Err(Refusal::Consent(_))
    ));
}

#[test]
fn collateral_compensation_capped_by_funds() {
    // the seller's collateral was not fully paid in: the buyer gets everything there is, never more
    let f = fx_full(AMOUNT, COLL, AMOUNT + 5_000_000);
    let o = Outcome::Compensate(DAMAGE);
    let memo = f.setup().outcome_memo(o).unwrap();
    let got = sign_collateral(
        &f,
        o,
        vec![
            Consent::Arbiter {
                ruling: Some(f.ruling(o)),
            },
            buyer(false),
        ],
    )
    .unwrap();
    assert_eq!(
        got,
        vec![(
            raw(f.setup().buyer_addr().unwrap()),
            AMOUNT + 5_000_000 - FEE,
            memo
        )]
    );
}

#[test]
fn collateral_is_bound_into_the_setup() {
    let f = fx_full(AMOUNT, COLL, AMOUNT + COLL);
    let g = fx();
    let (cf, cg) = (
        f.setup().canonical().unwrap(),
        g.setup().canonical().unwrap(),
    );
    assert_eq!(
        cg[0],
        escrow::SETUP_VERSION,
        "no collateral: encoding unchanged"
    );
    assert_eq!(cf[0], escrow::SETUP_VERSION | escrow::COLLATERAL_FLAG);
    assert_eq!(cf[cf.len() - 8..], COLL.to_le_bytes());
    let j = f.setup().to_json().unwrap();
    assert_eq!(EscrowSetup::from_json(&j).unwrap().collateral, COLL);
    let mut t = j.clone();
    t["collateral_zat"] = serde_json::json!(COLL - 1);
    assert!(
        EscrowSetup::from_json(&t).is_err(),
        "collateral is under setup_hash"
    );
    let mut t = j.clone();
    t["collateral_zat"] = serde_json::json!(0);
    assert!(EscrowSetup::from_json(&t).is_err());
    assert_ne!(
        f.setup().collateral_memo_hash().unwrap(),
        f.setup().deposit_memo_hash().unwrap()
    );
    assert_ne!(
        f.setup().outcome_memo_hash(Outcome::Compensate(1)).unwrap(),
        f.setup().outcome_memo_hash(Outcome::Compensate(2)).unwrap()
    );
    // rulings bind the damage
    let (a, b) = (
        f.ruling(Outcome::Compensate(1)),
        f.ruling(Outcome::Compensate(2)),
    );
    assert_ne!(a.sig, b.sig);
    let mut forged = a.clone();
    forged.outcome = Outcome::Compensate(2);
    assert!(forged.verify(f.setup()).is_err());
}

#[test]
fn collateral_buyer_share_follows_its_own_payment() {
    let parties = |f: &Fx| {
        (
            raw(f.setup().buyer_addr().unwrap()),
            raw(f.setup().seller_addr().unwrap()),
        )
    };
    let o = Outcome::Compensate(DAMAGE);
    // (1) the buyer never paid (only the seller's collateral is in): no compensation, no release; a refund gives it nothing
    let mut g = fx_full(AMOUNT, COLL, COLL);
    g.paid = 0;
    let (_, sl) = parties(&g);
    assert!(
        build_outcome(g.setup(), &g.notes(), &g.w, o, TIP, 0, None).is_err(),
        "coordinator refuses: unpaid buyer"
    );
    // a coordinator that claims the buyer paid: every signer re-derives the payment from its own scan
    let lie = build_outcome(g.setup(), &g.notes(), &g.w, o, TIP, AMOUNT, None)
        .unwrap()
        .pczt;
    assert!(matches!(
        g.check(
            o,
            Consent::Arbiter {
                ruling: Some(g.ruling(o))
            },
            &lie
        ),
        Err(Refusal::Underfunded { total: 0, .. })
    ));
    assert!(matches!(
        g.check(o, buyer(false), &lie),
        Err(Refusal::Underfunded { .. })
    ));
    let rel = build_outcome(
        g.setup(),
        &g.notes(),
        &g.w,
        Outcome::Release,
        TIP,
        AMOUNT,
        None,
    )
    .unwrap()
    .pczt;
    assert!(matches!(
        g.check(Outcome::Release, buyer(true), &rel),
        Err(Refusal::Underfunded { .. })
    ));
    let m = g.setup().outcome_memo(Outcome::Refund).unwrap();
    let got = sign_collateral(&g, Outcome::Refund, vec![buyer(false), seller(true)]).unwrap();
    assert_eq!(
        got,
        vec![(sl, COLL - FEE, m)],
        "unpaid buyer: refund returns the collateral to the seller, nothing to the buyer"
    );
    // (2) the buyer overpaid: a refund returns everything it paid
    let mut h = fx_full(AMOUNT, COLL, AMOUNT + COLL + 3_000_000);
    h.paid = AMOUNT + 3_000_000;
    let (bb, ss) = parties(&h);
    let mut got = sign_collateral(&h, Outcome::Refund, vec![buyer(false), seller(true)]).unwrap();
    got.sort_by_key(|g| g.1);
    let m = h.setup().outcome_memo(Outcome::Refund).unwrap();
    assert_eq!(got, vec![(ss, COLL - FEE, m), (bb, AMOUNT + 3_000_000, m)]);
    // (3) a signer whose own scan differs from the coordinator's assumption refuses the PCZT
    let mut k = fx_full(AMOUNT, COLL, AMOUNT + COLL);
    let p = k.outcome(o); // built with paid = AMOUNT
    k.paid = AMOUNT - 1;
    assert!(matches!(
        k.check(o, buyer(false), &p),
        Err(Refusal::Underfunded { .. })
    ));
    k.paid = AMOUNT + 1;
    assert!(matches!(
        k.check(o, buyer(false), &p),
        Err(Refusal::Payout(_))
    ));
    // (4) a claimed payment above the escrow's own notes is malformed
    let refund = k.outcome(Outcome::Refund);
    k.paid = AMOUNT + COLL + 1;
    assert!(matches!(
        k.check(Outcome::Refund, buyer(false), &refund),
        Err(Refusal::Malformed(_))
    ));
}
