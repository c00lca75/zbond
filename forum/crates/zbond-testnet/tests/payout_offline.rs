//! Treasury payout pipeline without a network: a real Ironwood note of a FROST 2-of-3 treasury in a locally built
//! note commitment tree → PCZT (Builder with anchor) → Halo2 proof → signer `policy_check` → rerandomized FROST
//! (two seats) → Transaction Extractor (verifies proof, spend-auth and binding signatures). Plus the refusals:
//! malicious PCZTs before any FROST round, one share only, wrong branch, a second payout of the same decision,
//! a payout after execution, a seat of another treasury.
//!
//! Run twice: on a local regtest (NU7, the live demo stack) and on the **real testnet parameters**
//! (`zcash_protocol::consensus::TEST_NETWORK`) at a height after the NU8 activation 4 726 000, where the builder picks
//! the NU8 branch `0x42E13092` (tx v6, ZIP-229 sighash) — the PCZT the treasury would sign on today's testnet.

use std::collections::BTreeMap;

use orchard::keys::{FullViewingKey, Scope, SpendingKey};
use orchard::note::{ExtractedNoteCommitment, Note, NoteVersion, RandomSeed, Rho};
use orchard::tree::MerkleHashOrchard;
use orchard::value::NoteValue;
use orchard::Address;
use zbond_gov_core::state::PendingSpend;
use zbond_gov_core::{Genesis, State};
use zbond_gov_zcash::escrow::memo_for;
use zbond_gov_zcash::policy::{policy_check, Approved, PolicyCtx, PolicyError, SignerJournal};
use zbond_testnet::frost_spend::{aggregate_all, apply, sighash, spends_to_sign, SeatSession};
use zbond_testnet::network::{regtest_default, ZNet};
use zbond_testnet::spend::{self, Out, OwnedNote, Tree, Witness, Witnessed};
use zbond_testnet::treasury::{self, Generated};
use zbond_zcash_tx::frost::{KeyPackage, ParticipantId, SignatureShare, SigningCommitments};
use zcash_protocol::consensus::BranchId;

const BALANCE: u64 = 5_000_000;
const AMOUNT: u64 = 1_234_567;
const PID: [u8; 32] = [0x42; 32];
const TIP: u64 = 200;
/// A testnet tip after the NU8 activation (4 726 000) and the treasury birthday (4 741 513).
const NU8_TIP: u64 = 4_750_000;

/// Network, own Zcash tip, treasury birthday and the branch the builder must pick at `tip + 1`.
#[derive(Clone, Copy)]
struct On {
    net: ZNet,
    tip: u64,
    birthday: u64,
    branch: BranchId,
}

fn nu7_regtest() -> On {
    On {
        net: ZNet::Regtest(regtest_default()),
        tip: TIP,
        birthday: 120,
        branch: BranchId::Nu7,
    }
}

fn nu8_testnet() -> On {
    On {
        net: ZNet::Test,
        tip: NU8_TIP,
        birthday: 4_741_513,
        branch: BranchId::Nu8,
    }
}

struct Fx {
    on: On,
    g: Genesis,
    st: State,
    t: Generated,
    fvk: FullViewingKey,
    recipient: Address,
    stranger: Address,
    note: OwnedNote,
    w: Witnessed,
}

fn fx() -> Fx {
    fx_on(nu7_regtest())
}

fn fx_on(on: On) -> Fx {
    let p = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../docs/spec/test-vectors/50-governance/stf-01-method1.json"
    );
    let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap();
    let g = Genesis::from_cbor(&hex::decode(v["genesis"].as_str().unwrap()).unwrap()).unwrap();
    let t = treasury::generate(on.net, on.birthday).unwrap();
    let fvk = t.public.fvk().unwrap();
    let recipient = FullViewingKey::from(&SpendingKey::from_bytes([2; 32]).unwrap())
        .address_at(0u32, Scope::External);
    let stranger = FullViewingKey::from(&SpendingKey::from_bytes([3; 32]).unwrap())
        .address_at(0u32, Scope::External);
    // a V3 (Ironwood) note of the treasury, in a tree with other leaves before and after it
    let rho = Rho::from_bytes(&[9; 32]).unwrap();
    let rseed = RandomSeed::from_bytes([0x5A; 32], &rho).unwrap();
    let note = Note::from_parts(
        fvk.address_at(0u32, Scope::External),
        NoteValue::from_raw(BALANCE),
        rho,
        rseed,
        NoteVersion::V3,
    )
    .unwrap();
    let cmx = ExtractedNoteCommitment::from(note.commitment());
    let mut tree = Tree::empty();
    let leaf = |i: u64| {
        MerkleHashOrchard::from_bytes(&{
            let mut b = [0u8; 32];
            b[..8].copy_from_slice(&i.to_le_bytes());
            b
        })
        .unwrap()
    };
    for i in 0..5 {
        tree.append(leaf(i)).unwrap();
    }
    tree.append(MerkleHashOrchard::from_cmx(&cmx)).unwrap();
    let mut wit = Witness::from_tree(tree.clone()).unwrap();
    for i in 5..9 {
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
    let mut st = State::genesis(&g);
    st.pending.insert(
        PID,
        PendingSpend {
            not_before: 5,
            amount: AMOUNT,
            to: recipient.to_raw_address_bytes().to_vec(),
            confirms: vec![0, 1],
            status: 1,
            exec_ref: None,
        },
    );
    Fx {
        on,
        g,
        st,
        t,
        fvk,
        recipient,
        stranger,
        note: owned,
        w: Witnessed {
            anchor,
            anchor_height: on.tip,
            paths: vec![path],
        },
    }
}

impl Fx {
    fn cid(&self) -> [u8; 32] {
        self.g.chain_id()
    }
    fn payout_memo(&self) -> [u8; 512] {
        memo_for(zbond_gov_core::memo::payout_to(
            &self.cid(),
            &PID,
            AMOUNT,
            &self.recipient.to_raw_address_bytes(),
        ))
    }
    fn change_memo(&self) -> [u8; 512] {
        memo_for(zbond_gov_core::memo::change(&self.cid(), &PID))
    }
    fn build(&self, outs: Vec<Out>, change_memo: [u8; 512]) -> spend::Built {
        spend::build_pczt(
            &self.on.net,
            &self.fvk,
            std::slice::from_ref(&self.note),
            &self.w,
            &outs,
            &self.fvk.address_at(0u32, Scope::External),
            change_memo,
            Some(self.fvk.to_ovk(Scope::External)),
            self.on.tip,
        )
        .unwrap()
    }
    fn honest(&self) -> spend::Built {
        self.build(
            vec![Out {
                to: self.recipient,
                value: AMOUNT,
                memo: self.payout_memo(),
            }],
            self.change_memo(),
        )
    }
    fn ctx(&self, branch: u32) -> PolicyCtx<'_> {
        PolicyCtx {
            chain_id: self.cid(),
            st: &self.st,
            treasury: &self.fvk,
            fee_max: 50_000,
            zc_tip: self.on.tip,
            branch_id: branch,
            max_expiry_delta: 40,
        }
    }
    fn check(&self, pczt: &pczt::Pczt, j: &mut SignerJournal) -> Result<Approved, PolicyError> {
        policy_check(&self.ctx(u32::from(self.on.branch)), &PID, pczt, j)
    }
    fn seat(&self, n: u16) -> KeyPackage {
        self.t
            .shares
            .iter()
            .find(|(s, _)| *s == n)
            .unwrap()
            .1
            .clone()
    }
}

/// Coordinator over in-process seats: round 1, round 2, aggregate.
fn frost_sign(
    pczt: &pczt::Pczt,
    sh: [u8; 32],
    seats: &[KeyPackage],
    pkp: &zbond_zcash_tx::frost::PublicKeyPackage,
) -> Result<Vec<[u8; 64]>, zbond_testnet::Error> {
    let spends = spends_to_sign(pczt)?;
    let mut sessions = vec![];
    let mut comms: Vec<BTreeMap<ParticipantId, SigningCommitments>> =
        vec![BTreeMap::new(); spends.len()];
    for kp in seats {
        let (s, c) = SeatSession::start(kp.clone(), sh, spends.clone())?;
        for (k, c) in c.into_iter().enumerate() {
            comms[k].insert(s.id(), c);
        }
        sessions.push(s);
    }
    let mut shares: Vec<BTreeMap<ParticipantId, SignatureShare>> =
        vec![BTreeMap::new(); spends.len()];
    for s in sessions {
        let id = s.id();
        for (k, sh) in s.sign(&comms)?.into_iter().enumerate() {
            shares[k].insert(id, sh);
        }
    }
    aggregate_all(&sh, &spends, &comms, &shares, pkp)
}

#[test]
fn payout_end_to_end_offline_and_refusals() {
    end_to_end(nu7_regtest());
}

/// Q4 of the NU8 spike: the same pipeline under the testnet's NU8 branch (offline; nothing is broadcast).
#[test]
fn payout_end_to_end_offline_nu8_testnet() {
    let on = nu8_testnet();
    end_to_end(on);
    // the boundary: a seat whose own lightwalletd still reports NU7 refuses an NU8 PCZT (and vice versa, P11)
    let f = fx_on(on);
    let pczt = spend::prove(f.honest().pczt).unwrap();
    assert_eq!(
        policy_check(
            &f.ctx(u32::from(BranchId::Nu7)),
            &PID,
            &pczt,
            &mut SignerJournal::in_memory()
        ),
        Err(PolicyError::Expiry)
    );
    let f7 = fx();
    let p7 = spend::prove(f7.honest().pczt).unwrap();
    assert_eq!(
        policy_check(
            &f7.ctx(u32::from(BranchId::Nu8)),
            &PID,
            &p7,
            &mut SignerJournal::in_memory()
        ),
        Err(PolicyError::Expiry)
    );
}

fn end_to_end(on: On) {
    let f = fx_on(on);
    let built = f.honest();
    assert_eq!(
        built.fee, 10_000,
        "ZIP-317: 1 spend, 2 outputs → 2 logical actions"
    );
    assert_eq!(
        built.expiry_height,
        on.tip + 1 + u64::from(spend::EXPIRY_DELTA)
    );
    let pczt = spend::prove(built.pczt).unwrap();
    assert_eq!(*pczt.global().consensus_branch_id(), u32::from(on.branch));
    assert_eq!(
        *pczt.global().tx_version(),
        6,
        "NU7 and NU8 both build tx v6"
    );

    // signer policy (P1–P11) of two seats, each with its own journal
    let (mut j1, mut j3) = (SignerJournal::in_memory(), SignerJournal::in_memory());
    let a1 = f
        .check(&pczt, &mut j1)
        .expect("honest payout passes the policy");
    let a3 = f.check(&pczt, &mut j3).unwrap();
    assert_eq!(a1.sighash, a3.sighash);
    assert_eq!(a1.sighash, sighash(&pczt).unwrap());
    assert_eq!(a1.fee, 10_000);
    assert_eq!(a1.payout_action, built.output_actions[0]);

    // one share only → cannot sign
    let pkp = &f.t.pkp;
    assert!(
        frost_sign(&pczt, a1.sighash, &[f.seat(1)], pkp).is_err(),
        "one seat is below the 2-of-3 threshold"
    );

    // two seats (1 and 3) sign with the rerandomized key; seat 2 does nothing
    let sigs = frost_sign(&pczt, a1.sighash, &[f.seat(1), f.seat(3)], pkp).expect("2-of-3 FROST");
    let spends = spends_to_sign(&pczt).unwrap();
    for (sp, sig) in spends.iter().zip(&sigs) {
        assert!(
            redpallas_indep::verify(&sp.rk, &a1.sighash, sig),
            "independent RedPallas check under rk"
        );
        let mut bad = *sig;
        bad[40] ^= 1;
        assert!(
            !redpallas_indep::verify(&sp.rk, &a1.sighash, &bad),
            "independent check rejects a tampered signature"
        );
        assert!(
            !redpallas_indep::verify(&sp.rk, &[0xEE; 32], sig),
            "independent check rejects another message"
        );
    }
    assert_eq!(
        spends.len(),
        1,
        "one real treasury spend (the padding action's dummy spend is signed by the IO finalizer)"
    );
    let signed = apply(pczt.clone(), &a1.sighash, &spends, &sigs).unwrap();
    // extraction verifies the Halo2 proof, the spend-auth signature under rk and the binding signature
    let (raw, txid) = spend::extract(signed).expect("fully valid transaction");
    let tx = zbond_testnet::lwd::parse_tx(&raw).unwrap();
    assert_eq!(tx.txid().as_ref(), &txid);
    assert_eq!(tx.consensus_branch_id(), on.branch);
    assert_eq!(
        raw[8..12],
        u32::from(on.branch).to_le_bytes(),
        "nConsensusBranchId in the v6 header"
    );
    // the payout is recoverable with the treasury OVK (what zbond-verify does)
    let rec = zbond_testnet::payout::recover_outputs(&f.t.public, &raw).unwrap();
    assert_eq!(rec.len(), 2);
    let p = rec.iter().find(|r| r.action == a1.payout_action).unwrap();
    assert_eq!(
        (p.recipient, p.value, p.memo),
        (f.recipient.to_raw_address_bytes(), AMOUNT, f.payout_memo())
    );
    let c = rec.iter().find(|r| r.action == a1.change_action).unwrap();
    assert_eq!(
        (c.value, c.memo),
        (BALANCE - AMOUNT - 10_000, f.change_memo())
    );
    // А-56 payout receipt: the OCK of the payout output opens exactly that output, nothing else
    use zbond_testnet::payout::{open_receipt, receipt_ock};
    let ock = receipt_ock(&f.t.public, &raw, a1.payout_action).unwrap();
    assert_eq!(open_receipt(&raw, a1.payout_action, &ock).unwrap(), *p);
    assert!(
        open_receipt(&raw, a1.change_action, &ock).is_err(),
        "one output's key does not open another"
    );
    let mut bad = ock;
    bad[0] ^= 1;
    assert!(open_receipt(&raw, a1.payout_action, &bad).is_err());
    assert!(open_receipt(&raw, 9, &ock).is_err());
    let change_ock = receipt_ock(&f.t.public, &raw, a1.change_action).unwrap();
    assert_ne!(change_ock, ock);
    assert_eq!(
        open_receipt(&raw, a1.change_action, &change_ock).unwrap(),
        *c
    );

    // signatures over another message (a coordinator swapping the sighash) are refused when applied to the PCZT
    let wrong = frost_sign(&pczt, [0xEE; 32], &[f.seat(1), f.seat(2)], pkp).unwrap();
    assert!(apply(pczt.clone(), &a1.sighash, &spends, &wrong).is_err());
    assert!(
        apply(pczt.clone(), &[0xEE; 32], &spends, &wrong).is_err(),
        "sighash must be the PCZT's own"
    );

    // P10: a second, different PCZT for the same decision is refused by a seat that already approved one
    let other = spend::prove(f.honest().pczt).unwrap();
    assert_eq!(f.check(&other, &mut j1), Err(PolicyError::AlreadySigned));
    // replay after execution (exec_ref set by SpendExecuted): P1 refuses even with an empty journal
    let mut f2 = fx_on(on);
    f2.st.pending.get_mut(&PID).unwrap().status = 2;
    f2.st.pending.get_mut(&PID).unwrap().exec_ref = Some([1; 34]);
    let p2 = spend::prove(f2.honest().pczt).unwrap();
    assert_eq!(
        f2.check(&p2, &mut SignerJournal::in_memory()),
        Err(PolicyError::NotApproved)
    );
    // wrong branch: a signer whose own view says another branch refuses (P11)
    assert_eq!(
        policy_check(
            &f.ctx(u32::from(BranchId::Nu6_3)),
            &PID,
            &pczt,
            &mut SignerJournal::in_memory()
        ),
        Err(PolicyError::Expiry)
    );

    // a seat of ANOTHER treasury refuses before round 1 (rk is not ak + [α]G of its key)
    let alien = treasury::generate(on.net, on.birthday).unwrap();
    assert!(SeatSession::start(alien.shares[0].1.clone(), a1.sighash, spends.clone()).is_err());
}

#[test]
fn malicious_pczts_refused_before_any_frost_round() {
    // Only `policy_check` stands between a PCZT and round 1; each of these never reaches SeatSession::start.
    let f = fx();
    let refuse = |b: spend::Built| f.check(&b.pczt, &mut SignerJournal::in_memory());
    // wrong amount
    let r = refuse(f.build(
        vec![Out {
            to: f.recipient,
            value: AMOUNT + 1,
            memo: f.payout_memo(),
        }],
        f.change_memo(),
    ));
    assert_eq!(r, Err(PolicyError::Payout));
    // extra output to a stranger
    let r = refuse(f.build(
        vec![
            Out {
                to: f.recipient,
                value: AMOUNT,
                memo: f.payout_memo(),
            },
            Out {
                to: f.stranger,
                value: 1_000,
                memo: [0; 512],
            },
        ],
        f.change_memo(),
    ));
    assert!(matches!(r, Err(PolicyError::ForeignOutput(_))), "{r:?}");
    // wrong payout memo
    let r = refuse(f.build(
        vec![Out {
            to: f.recipient,
            value: AMOUNT,
            memo: f.change_memo(),
        }],
        f.change_memo(),
    ));
    assert!(matches!(r, Err(PolicyError::Memo(_))), "{r:?}");
    // wrong change memo
    let r = refuse(f.build(
        vec![Out {
            to: f.recipient,
            value: AMOUNT,
            memo: f.payout_memo(),
        }],
        [0; 512],
    ));
    assert!(matches!(r, Err(PolicyError::Memo(_))), "{r:?}");
    // paying a stranger the amount instead of the recipient
    let r = refuse(f.build(
        vec![Out {
            to: f.stranger,
            value: AMOUNT,
            memo: f.payout_memo(),
        }],
        f.change_memo(),
    ));
    assert!(r.is_err(), "{r:?}");
}

#[test]
fn rerandomized_key_matches_orchard() {
    // rk computed by the FROST side equals orchard's own randomization of ak with the same alpha
    let f = fx();
    let built = f.honest();
    let spends = spends_to_sign(&built.pczt).unwrap();
    let ak = f.t.public.group_vk;
    for s in spends {
        assert_eq!(
            zbond_testnet::frost_spend::randomized_key(&ak, &s.alpha).unwrap(),
            s.rk
        );
    }
}

/// Independent RedPallas SpendAuth verifier written from the protocol spec (§5.4.7, §5.4.7.1), not from reddsa:
/// `c = H*(R̲ ‖ vk̲ ‖ M)` with `H* = BLAKE2b-512("Zcash_RedPallasH", ·) mod r`, accept iff `[S]B = R + [c]vk`,
/// where `B` is the SpendAuth basepoint `GroupHash^P("z.cash:Orchard", "G")`. Encodings must be canonical.
mod redpallas_indep {
    use ff014::{FromUniformBytes, PrimeField};
    use group014::GroupEncoding;
    use pasta_curves::pallas;

    /// SpendAuth basepoint encoding (protocol spec §5.4.7.1; same constant as reddsa's `SpendAuth` basepoint).
    pub const SPENDAUTH_B: [u8; 32] = [
        99, 201, 117, 184, 132, 114, 26, 141, 12, 161, 112, 123, 227, 12, 127, 12, 95, 68, 95, 62,
        124, 24, 141, 59, 6, 214, 241, 40, 179, 35, 85, 183,
    ];

    pub fn verify(vk: &[u8; 32], msg: &[u8], sig: &[u8; 64]) -> bool {
        let b = pallas::Point::from_bytes(&SPENDAUTH_B).unwrap();
        let r_enc: [u8; 32] = sig[..32].try_into().unwrap();
        let (Some(r), Some(vkp)) = (
            pallas::Point::from_bytes(&r_enc).into_option(),
            pallas::Point::from_bytes(vk).into_option(),
        ) else {
            return false;
        };
        let Some(s) = pallas::Scalar::from_repr(sig[32..].try_into().unwrap()).into_option() else {
            return false;
        };
        let h = blake2b_simd::Params::new()
            .hash_length(64)
            .personal(b"Zcash_RedPallasH")
            .to_state()
            .update(&r_enc)
            .update(vk)
            .update(msg)
            .finalize();
        let c = pallas::Scalar::from_uniform_bytes(h.as_array());
        b * s == r + vkp * c
    }

    #[test]
    fn basepoint_matches_reddsa() {
        use reddsa::frost::redpallas::{Group, PallasGroup};
        assert_eq!(
            PallasGroup::serialize(&PallasGroup::generator()).unwrap(),
            SPENDAUTH_B
        );
    }
}
