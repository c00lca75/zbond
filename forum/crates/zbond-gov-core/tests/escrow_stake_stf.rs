//! STF-50G §15.7–15.11: arbiter fee (D-86) and stake (D-87) on the forum chain — registration, stake lock and
//! committee acks, seals with terms, the lottery by fee cap, stake and open-case capacity, the slash by two rulings
//! and the committee's penalty signatures, with every refusal. Writes / checks the vector
//! `docs/spec/test-vectors/50-governance/stf-05-escrow-stake.json` (`ZKF_WRITE_VECTORS=1`).

use zbond_gov_core::cbor::encode;
use zbond_gov_core::codes::*;
use zbond_gov_core::escrow::*;
use zbond_gov_core::group::{encode_point, gen, Scalar};
use zbond_gov_core::sig::HybridKey;
use zbond_gov_core::state::{identity_id, Committee, Member, Params};
use zbond_gov_core::stf::unsigned_envelope;
use zbond_gov_core::{apply_msg, begin_block, finish_block, state_root, Genesis, State};

// identities: validators 1..3 and buyer/seller/outsider are dummy keys; arbiters 11..14 are real hybrid keys (their
// rulings are the slash evidence).
fn ed(i: u8) -> [u8; 32] {
    [i; 32]
}
fn ml(i: u8) -> Vec<u8> {
    vec![i; 2592]
}
fn arb_key(i: u8) -> HybridKey {
    HybridKey::from_seeds([i; 32], [i.wrapping_add(100); 32])
}
fn idn(i: u8) -> [u8; 32] {
    if A.contains(&i) {
        arb_key(i).id()
    } else {
        identity_id(&ed(i), &ml(i))
    }
}
const V: [u8; 3] = [1, 2, 3];
const A: [u8; 4] = [11, 12, 13, 14];
const BUYER: u8 = 21;
const SELLER: u8 = 22;
const OUT: u8 = 23;

const S_MIN: u64 = 50_000_000;
const ZEC: u64 = 100_000_000;
const SH: [u8; 32] = [0x5E; 32];
const SH2: [u8; 32] = [0x6E; 32];
const SH3: [u8; 32] = [0x7F; 32];
const SH4: [u8; 32] = [0x8F; 32];
const SH5: [u8; 32] = [0x9F; 32];

fn pt(k: u64) -> [u8; 32] {
    encode_point(&(gen() * Scalar::from(k)))
}

fn committee_key(i: u8) -> [u8; 33] {
    let mut k = [i; 33];
    k[0] = 2 + (i & 1);
    k
}

fn stake_cfg() -> StakeCfg {
    StakeCfg {
        s_min: S_MIN,
        rho: 2_000,
        fee_max: 1_000,
        committee: V.iter().map(|i| committee_key(*i)).collect(),
        min_lock: 10,
    }
}

fn genesis(stake: bool) -> Genesis {
    genesis_t(stake, None)
}

fn genesis_t(stake: bool, t_case: Option<u64>) -> Genesis {
    genesis_b(stake, t_case, None)
}

fn genesis_b(stake: bool, t_case: Option<u64>, beacon_k: Option<u64>) -> Genesis {
    let mut ids: Vec<([u8; 32], Vec<u8>)> = V
        .iter()
        .chain([BUYER, SELLER, OUT].iter())
        .map(|i| (ed(*i), ml(*i)))
        .collect();
    ids.extend(
        A.iter()
            .map(|i| (arb_key(*i).ed_pk(), arb_key(*i).mldsa_pk())),
    );
    let cfg = EscrowCfg {
        t_seal: 2,
        kem: V.iter().map(|i| (vec![*i; KEM_EK_LEN], [*i; 32])).collect(),
        arbiters: A
            .iter()
            .map(|i| (idn(*i), vec![*i; KEM_EK_LEN], [*i; 32]))
            .collect(),
        stake: if stake { Some(stake_cfg()) } else { None },
        t_case,
        beacon_k,
        epoch_len: None,
        elect: None,
    };
    Genesis::build_with_escrow(
        Params::default(),
        ids,
        V.iter().map(|i| idn(*i)).collect(),
        Committee {
            t: 1,
            pk: pt(9),
            members: vec![Member {
                index: 1,
                id: idn(1),
                pk_i: pt(9),
            }],
        },
        vec![],
        "uview-test",
        "uivk-test",
        "zbond-escrow-stake-test",
        Some(&cfg),
    )
    .unwrap()
}

fn seal(sh: [u8; 32], dealer: u64, peer: u8, k: u64, terms: Option<(u64, u64)>) -> EscBody {
    EscBody::Seal {
        setup_hash: sh,
        dealer,
        peer: idn(peer),
        c: [pt(k), pt(k + 1)],
        d: vec![pt(k + 2)],
        enc: vec![vec![dealer as u8; SEALED_PIECE_LEN]; 3],
        terms,
        named: None,
        epoch: None,
    }
}
fn named(b: EscBody, a: u8) -> EscBody {
    match b {
        EscBody::Seal {
            setup_hash,
            dealer,
            peer,
            c,
            d,
            enc,
            terms,
            ..
        } => EscBody::Seal {
            setup_hash,
            dealer,
            peer,
            c,
            d,
            enc,
            terms,
            named: Some(idn(a)),
            epoch: None,
        },
        x => x,
    }
}
fn accept(sh: [u8; 32], fee: u64) -> EscBody {
    EscBody::ArbAccept {
        setup_hash: sh,
        fee,
    }
}
fn reg(fee: u64) -> EscBody {
    EscBody::ArbRegister {
        payout: "uregtest1arbiterpayout".into(),
        fee,
    }
}
fn lock(value: u64) -> EscBody {
    EscBody::StakeLock {
        txid: [0x7A; 32],
        vout: 0,
        value,
        refund_after: 900,
        arb_pk: committee_key(0x41),
        penalties: [vec![1; 200], vec![2; 200], vec![3; 180]],
    }
}
fn sack(arb: u8, seat: u64, ok: bool) -> EscBody {
    EscBody::StakeAck {
        arbiter: idn(arb),
        seat,
        ok,
    }
}
fn ruling(arb: u8, g: &Genesis, sh: &[u8; 32], outcome: &[u8]) -> RulingEv {
    use ed25519_dalek::Signer as _;
    use ml_dsa::signature::Signer as _;
    let k = arb_key(arb);
    let d = ruling_digest(sh, &g.chain_id(), &k.id(), outcome);
    RulingEv {
        outcome: outcome.to_vec(),
        ed_sig: k.ed.sign(&d).to_bytes(),
        mldsa_sig: k.ml.sign(&d).encode().to_vec(),
    }
}

struct Run {
    g: Genesis,
    s: State,
    log: Vec<serde_json::Value>,
    block: Vec<serde_json::Value>,
    prev: [u8; 32],
}

impl Run {
    fn new(stake: bool) -> Run {
        Run::with(genesis(stake))
    }
    fn with(g: Genesis) -> Run {
        let s = State::genesis(&g);
        Run {
            g,
            s,
            log: vec![],
            block: vec![],
            prev: [0; 32],
        }
    }
    fn begin(&mut self) {
        let zc = self.s.zc_tip;
        self.begin_at(zc);
    }
    /// A block whose header carries the Zcash tip `zc`.
    fn begin_at(&mut self, zc: u64) {
        let h = self.s.height + 1;
        let prev = self.s.prev_hash;
        self.prev = prev;
        begin_block(&mut self.s, &self.g, h, prev, zc, &[], &[]).unwrap();
    }
    fn end(&mut self) {
        let hd = finish_block(&mut self.s);
        let esc: serde_json::Map<String, serde_json::Value> = self
            .s
            .escrows
            .iter()
            .map(|(k, r)| {
                (
                    hex::encode(k),
                    serde_json::json!(hex::encode(encode(&r.to_value()))),
                )
            })
            .collect();
        let arbs: serde_json::Map<String, serde_json::Value> = self
            .s
            .arbs
            .iter()
            .map(|(k, r)| {
                (
                    hex::encode(k),
                    serde_json::json!(hex::encode(encode(&r.to_value()))),
                )
            })
            .collect();
        self.log.push(serde_json::json!({
            "height": hd.height,
            "prev": hex::encode(self.prev),
            "zc_tip": self.s.zc_tip,
            "msgs": std::mem::take(&mut self.block),
            "block_hash": hex::encode(zbond_gov_core::block_hash(&hd)),
            "state_root": hex::encode(state_root(&self.s)),
            "escrows": esc,
            "arbs": arbs,
        }));
    }
    fn msg(&mut self, who: u8, b: &EscBody, want: u16, note: &str) {
        let env = unsigned_envelope(b.typ(), idn(who), b.to_value()).to_cbor();
        let got = apply_msg(&mut self.s, &self.g, &env).err().unwrap_or(0);
        assert_eq!(got, want, "{note}: got 0x{got:04X}, want 0x{want:04X}");
        // the slash evidence: whether each ruling's hybrid signature verifies (for checkers without ML-DSA)
        let ev = match b {
            EscBody::StakeSlash { setup_hash, ev } => {
                let a = self
                    .s
                    .escrows
                    .get(setup_hash)
                    .and_then(|r| r.arbiter)
                    .map(|x| x.0);
                serde_json::json!(ev
                    .iter()
                    .map(|e| a.and_then(|a| self.s.ids.get(&a).map(|(edk, mlk)| {
                        let d = ruling_digest(setup_hash, &self.g.chain_id(), &a, &e.outcome);
                        zbond_gov_core::sig::verify_ed25519(edk, &d, &e.ed_sig)
                            && zbond_gov_core::sig::verify_mldsa87(mlk, &d, &e.mldsa_sig)
                    })))
                    .collect::<Vec<_>>())
            }
            _ => serde_json::Value::Null,
        };
        self.block.push(serde_json::json!({
            "note": note, "author": who, "type": b.typ(), "env": hex::encode(&env),
            "result": if want == 0 { serde_json::json!("ok") } else { serde_json::json!(want) },
            "code_name": code_name(want).unwrap_or(if want == 0 { "ok" } else { "slice code" }),
            "msg_id": hex::encode(zbond_gov_core::stf::Envelope::from_cbor(&env).unwrap().msg_id(&self.g.chain_id())),
            "ev_sig_ok": ev,
        }));
    }
}

fn scenario() -> Run {
    let mut r = Run::new(true);
    let terms = Some((ZEC, 600));
    let terms2 = Some((3 * ZEC, 1_000));
    // block 1: registrations and stake locks
    r.begin();
    r.msg(
        OUT,
        &reg(500),
        E_ARB_NOT_ARBITER,
        "ArbRegister by a non-arbiter",
    );
    r.msg(11, &reg(0), E_ARB_FEE, "fee 0");
    r.msg(11, &reg(1_001), E_ARB_FEE, "fee above fee_max");
    r.msg(
        11,
        &EscBody::ArbRegister {
            payout: String::new(),
            fee: 500,
        },
        E_ESC_FORM,
        "empty payout",
    );
    r.msg(11, &reg(500), 0, "arbiter 11: fee 5 %");
    r.msg(12, &reg(800), 0, "arbiter 12: fee 8 %");
    r.msg(13, &reg(100), 0, "arbiter 13: fee 1 % (no stake)");
    r.msg(
        OUT,
        &lock(ZEC),
        E_ARB_NOT_ARBITER,
        "StakeLock by a non-arbiter",
    );
    r.msg(11, &lock(S_MIN - 1), E_STAKE_LOW, "stake below s_min");
    let mut bad = lock(ZEC);
    if let EscBody::StakeLock { refund_after, .. } = &mut bad {
        *refund_after = 500_000_000;
    }
    r.msg(
        11,
        &bad,
        E_ESC_FORM,
        "refund_after is a unix time, not a height",
    );
    let mut bad = lock(ZEC);
    if let EscBody::StakeLock { arb_pk, .. } = &mut bad {
        arb_pk[0] = 4;
    }
    r.msg(11, &bad, E_ESC_FORM, "uncompressed key prefix");
    let mut bad = lock(ZEC);
    if let EscBody::StakeLock { penalties, .. } = &mut bad {
        penalties[2].clear();
    }
    r.msg(11, &bad, E_ESC_FORM, "empty penalty");
    r.msg(11, &lock(60_000_000), 0, "arbiter 11 locks 0.6 ZEC");
    r.msg(11, &lock(ZEC), E_STAKE_DUP, "second stake");
    r.msg(12, &lock(70_000_000), 0, "arbiter 12 locks 0.7 ZEC");
    let mut l14 = lock(ZEC);
    if let EscBody::StakeLock { refund_after, .. } = &mut l14 {
        *refund_after = 2_000;
    }
    r.msg(
        14,
        &l14,
        0,
        "arbiter 14 locks 1 ZEC until Zcash height 2000 (no fee yet)",
    );
    r.end();
    // block 2: committee acks; seals with terms
    r.begin();
    r.msg(
        BUYER,
        &sack(11, 0, true),
        E_ESC_SEAT,
        "StakeAck by a non-validator",
    );
    r.msg(
        V[0],
        &sack(13, 0, true),
        E_STAKE_UNKNOWN,
        "ack of an arbiter without stake",
    );
    r.msg(
        V[0],
        &sack(11, 0, true),
        0,
        "seat 0 checked arbiter 11's stake",
    );
    r.msg(V[0], &sack(11, 0, false), E_ESC_DUP, "seat 0 again");
    r.msg(
        V[2],
        &sack(11, 2, false),
        0,
        "seat 2: nak (its own check failed)",
    );
    assert!(r.s.arbs[&idn(11)].stake.as_ref().unwrap().active.is_none());
    r.msg(
        V[1],
        &sack(11, 1, true),
        0,
        "seat 1 → arbiter 11's stake active (2 of 3)",
    );
    r.msg(V[0], &sack(12, 0, true), 0, "arbiter 12: seat 0");
    r.msg(V[2], &sack(12, 2, true), 0, "arbiter 12: seat 2 → active");
    r.msg(V[0], &sack(14, 0, true), 0, "arbiter 14: seat 0");
    r.msg(V[1], &sack(14, 1, true), 0, "arbiter 14: seat 1 → active");
    r.msg(
        BUYER,
        &seal(SH, 1, SELLER, 10, None),
        E_ESC_FORM,
        "seal without terms under a stake config",
    );
    r.msg(
        BUYER,
        &seal(SH, 1, SELLER, 10, Some((0, 600))),
        E_ESC_FORM,
        "amount 0",
    );
    r.msg(
        BUYER,
        &seal(SH, 1, SELLER, 10, Some((ZEC, 10_001))),
        E_ESC_FORM,
        "fee cap above 100 %",
    );
    r.msg(
        BUYER,
        &seal(SH, 1, SELLER, 10, terms),
        0,
        "buyer's seal: 1 ZEC, cap 6 %",
    );
    r.msg(
        SELLER,
        &seal(SH, 2, BUYER, 20, Some((ZEC, 700))),
        E_ESC_TERMS,
        "seller's seal names another cap",
    );
    r.msg(
        SELLER,
        &seal(SH, 2, BUYER, 20, terms),
        0,
        "seller's seal, same terms",
    );
    r.msg(
        BUYER,
        &seal(SH2, 1, SELLER, 30, terms2),
        0,
        "second deal: 3 ZEC, cap 10 %",
    );
    r.msg(
        SELLER,
        &seal(SH2, 2, BUYER, 40, terms2),
        0,
        "second deal: seller",
    );
    r.end();
    // block 3: both escrows open
    r.begin();
    for sh in [SH, SH2] {
        r.msg(
            V[0],
            &EscBody::Ack {
                setup_hash: sh,
                seat: 0,
                ok: true,
            },
            0,
            "seal ack seat 0",
        );
        r.msg(
            V[1],
            &EscBody::Ack {
                setup_hash: sh,
                seat: 1,
                ok: true,
            },
            0,
            "seal ack seat 1 → opened",
        );
    }
    let ev = [ruling(11, &r.g, &SH, &[2]), ruling(11, &r.g, &SH, &[1])];
    r.msg(
        OUT,
        &EscBody::StakeSlash {
            setup_hash: SH,
            ev: ev.clone(),
        },
        E_ESC_NO_ARBITER,
        "slash before an arbiter is assigned",
    );
    r.end();
    // block 4: both disputes
    r.begin();
    r.msg(
        BUYER,
        &EscBody::Dispute {
            setup_hash: SH,
            by: 1,
            evidence: [0xEE; 32],
        },
        0,
        "dispute, deal 1",
    );
    r.msg(
        BUYER,
        &EscBody::Dispute {
            setup_hash: SH2,
            by: 1,
            evidence: [0xEF; 32],
        },
        0,
        "dispute, deal 2",
    );
    r.end();
    // block 5: the lottery (begin_block). Deal 1 (1 ZEC, cap 6 %): only arbiter 11 (5 %, 0.6 ≥ max(0.5, 0.2)); 12 is
    // above the cap, 13 has no stake, 14 no fee. Deal 2 (3 ZEC, cap 10 %), drawn after deal 1: arbiter 11 now needs
    // 0.2·(1 + 3) = 0.8 > 0.6; arbiter 12 needs max(0.5, 0.6) ≤ 0.7 → arbiter 12.
    r.begin();
    let rec = &r.s.escrows[&SH];
    assert_eq!(rec.arbiter.map(|x| x.0), Some(idn(11)));
    assert_eq!(
        rec.arb_terms,
        Some((500, "uregtest1arbiterpayout".to_string()))
    );
    assert_eq!(r.s.escrows[&SH2].arbiter.map(|x| x.0), Some(idn(12)));
    r.msg(
        11,
        &reg(900),
        0,
        "arbiter 11 raises its fee: the snapshot of deal 1 stays 5 %",
    );
    assert_eq!(r.s.escrows[&SH].arb_terms.as_ref().map(|t| t.0), Some(500));
    r.msg(
        V[0],
        &EscBody::StakeSlashSig {
            arbiter: idn(11),
            seat: 0,
            sig: vec![0x30; 71],
        },
        E_ESC_STATE,
        "committee signature before a slash",
    );
    r.msg(
        OUT,
        &EscBody::StakeSlash {
            setup_hash: SH,
            ev: [ev[0].clone(), ev[0].clone()],
        },
        E_SLASH_EVIDENCE,
        "the same ruling twice",
    );
    let mut forged = ev.clone();
    forged[1].ed_sig[0] ^= 1;
    r.msg(
        OUT,
        &EscBody::StakeSlash {
            setup_hash: SH,
            ev: forged,
        },
        E_SLASH_EVIDENCE,
        "forged Ed25519 half",
    );
    let mut forged = ev.clone();
    forged[1].mldsa_sig[5] ^= 1;
    r.msg(
        OUT,
        &EscBody::StakeSlash {
            setup_hash: SH,
            ev: forged,
        },
        E_SLASH_EVIDENCE,
        "forged ML-DSA half",
    );
    let zero = [
        ev[0].clone(),
        ruling(11, &r.g, &SH, &[3, 0, 0, 0, 0, 0, 0, 0, 0]),
    ];
    r.msg(
        OUT,
        &EscBody::StakeSlash {
            setup_hash: SH,
            ev: zero,
        },
        E_SLASH_EVIDENCE,
        "compensate:0 is not an outcome",
    );
    let other = [ruling(11, &r.g, &SH2, &[2]), ruling(11, &r.g, &SH2, &[1])];
    r.msg(
        OUT,
        &EscBody::StakeSlash {
            setup_hash: SH2,
            ev: other,
        },
        E_SLASH_EVIDENCE,
        "rulings of arbiter 11 on deal 2 (assigned: 12)",
    );
    r.msg(
        OUT,
        &EscBody::StakeSlash {
            setup_hash: SH,
            ev: ev.clone(),
        },
        0,
        "refund and release signed by arbiter 11 → slashed",
    );
    r.msg(
        BUYER,
        &EscBody::StakeSlash {
            setup_hash: SH,
            ev: [
                ev[1].clone(),
                ruling(11, &r.g, &SH, &[3, 1, 0, 0, 0, 0, 0, 0, 0]),
            ],
        },
        E_STAKE_DUP,
        "second slash",
    );
    r.end();
    // block 6: committee signatures under the 100 % penalty
    r.begin();
    r.msg(
        BUYER,
        &EscBody::StakeSlashSig {
            arbiter: idn(11),
            seat: 0,
            sig: vec![0x30; 71],
        },
        E_ESC_SEAT,
        "penalty signature by a non-validator",
    );
    r.msg(
        V[0],
        &EscBody::StakeSlashSig {
            arbiter: idn(11),
            seat: 0,
            sig: vec![0x30; 8],
        },
        E_ESC_FORM,
        "signature too short",
    );
    r.msg(
        V[0],
        &EscBody::StakeSlashSig {
            arbiter: idn(11),
            seat: 0,
            sig: vec![0x30; 71],
        },
        0,
        "seat 0 signs the 100 % penalty",
    );
    r.msg(
        V[0],
        &EscBody::StakeSlashSig {
            arbiter: idn(11),
            seat: 0,
            sig: vec![0x31; 71],
        },
        E_ESC_DUP,
        "seat 0 again",
    );
    r.msg(
        V[2],
        &EscBody::StakeSlashSig {
            arbiter: idn(11),
            seat: 2,
            sig: vec![0x30; 72],
        },
        0,
        "seat 2 signs (t = 2 signatures)",
    );
    r.end();
    // blocks 7–10: a stake close to its refund backs no new case (А-34.24). Deal 3 (0.5 ZEC, cap 10 %) is drawn at
    // Zcash tip 895: arbiter 12 has the capacity (0.2·(3 + 0.5) = 0.7 ≤ 0.7) but refund_after 900 < 895 + min_lock 10,
    // so only arbiter 14 (refund_after 2000) is eligible.
    let terms3 = Some((ZEC / 2, 1_000));
    r.begin_at(880);
    r.msg(14, &reg(300), 0, "arbiter 14: fee 3 %");
    r.msg(
        BUYER,
        &seal(SH3, 1, SELLER, 50, terms3),
        0,
        "third deal: 0.5 ZEC, cap 10 %",
    );
    r.msg(
        SELLER,
        &seal(SH3, 2, BUYER, 60, terms3),
        0,
        "third deal: seller",
    );
    r.end();
    r.begin_at(885);
    for seat in [0u64, 1] {
        r.msg(
            V[seat as usize],
            &EscBody::Ack {
                setup_hash: SH3,
                seat,
                ok: true,
            },
            0,
            "third deal: seal ack",
        );
    }
    r.end();
    r.begin_at(890);
    r.msg(
        BUYER,
        &EscBody::Dispute {
            setup_hash: SH3,
            by: 1,
            evidence: [0xED; 32],
        },
        0,
        "dispute, deal 3",
    );
    r.end();
    r.begin_at(895);
    assert_eq!(r.s.escrows[&SH3].arbiter.map(|x| x.0), Some(idn(14)));
    r.end();
    // blocks 11–14: the parties name the arbiter (§15.12, D-25/D-31). Deal 4 (1 ZEC, cap 5 %) names arbiter 14, which
    // accepts at its 3 % and then raises its fee to 9 %: the lottery could not take it (9 % > 5 %), the named path
    // assigns it with the accepted 3 %. Deal 5 (1 ZEC, cap 10 %) names arbiter 12, which accepts, but its stake is
    // too close to refund_after (900 < 896 + 10): the lottery takes over and draws 14 at its new 9 %.
    let t4 = Some((ZEC, 500));
    let t5 = Some((ZEC, 1_000));
    r.begin_at(896);
    r.msg(
        BUYER,
        &named(seal(SH4, 1, SELLER, 70, t4), OUT),
        E_ARB_NOT_ARBITER,
        "named arbiter is not in the registry",
    );
    r.msg(
        BUYER,
        &named(seal(SH4, 1, SELLER, 70, t4), 14),
        0,
        "deal 4: buyer names arbiter 14",
    );
    r.msg(
        SELLER,
        &named(seal(SH4, 2, BUYER, 80, t4), 12),
        E_ESC_TERMS,
        "seller names another arbiter",
    );
    r.msg(
        SELLER,
        &seal(SH4, 2, BUYER, 80, t4),
        E_ESC_TERMS,
        "seller names none (the lottery)",
    );
    r.msg(
        SELLER,
        &named(seal(SH4, 2, BUYER, 80, t4), 14),
        0,
        "deal 4: seller names arbiter 14 too",
    );
    r.msg(
        12,
        &accept(SH4, 800),
        E_ARB_NOT_NAMED,
        "accept by an arbiter not named",
    );
    r.msg(
        14,
        &accept(SH3, 300),
        E_ARB_NOT_NAMED,
        "accept on a lottery deal",
    );
    r.msg(
        14,
        &accept(SH4, 400),
        E_ARB_FEE,
        "accept at a fee other than registered",
    );
    r.msg(14, &accept(SH4, 300), 0, "arbiter 14 accepts deal 4 at 3 %");
    r.msg(14, &accept(SH4, 301), E_ESC_DUP, "second accept (any fee)");
    r.msg(
        BUYER,
        &named(seal(SH5, 1, SELLER, 90, t5), 12),
        0,
        "deal 5: buyer names arbiter 12",
    );
    r.msg(
        SELLER,
        &named(seal(SH5, 2, BUYER, 100, t5), 12),
        0,
        "deal 5: seller names arbiter 12",
    );
    r.msg(12, &accept(SH5, 800), 0, "arbiter 12 accepts deal 5 at 8 %");
    r.end();
    r.begin();
    for sh in [SH4, SH5] {
        for seat in [0u64, 1] {
            r.msg(
                V[seat as usize],
                &EscBody::Ack {
                    setup_hash: sh,
                    seat,
                    ok: true,
                },
                0,
                "seal ack",
            );
        }
    }
    r.msg(14, &reg(900), 0, "arbiter 14 raises its fee to 9 %");
    r.end();
    r.begin();
    for (sh, e) in [(SH4, 0xE4), (SH5, 0xE5)] {
        r.msg(
            BUYER,
            &EscBody::Dispute {
                setup_hash: sh,
                by: 1,
                evidence: [e; 32],
            },
            0,
            "dispute",
        );
    }
    r.msg(
        14,
        &accept(SH4, 302),
        E_ESC_DUP,
        "accept after the dispute (already given)",
    );
    r.end();
    r.begin();
    let (r4, r5) = (&r.s.escrows[&SH4], &r.s.escrows[&SH5]);
    assert_eq!(r4.arbiter.map(|x| x.0), Some(idn(14)), "named path");
    assert_eq!(r4.arb_terms.as_ref().map(|t| t.0), Some(300));
    assert_eq!(r5.arbiter.map(|x| x.0), Some(idn(14)), "fallback lottery");
    assert_eq!(r5.arb_terms.as_ref().map(|t| t.0), Some(900));
    r.end();
    r
}

#[test]
fn accept_rules() {
    let mut r = scenario();
    let (sh, t) = ([0xAF; 32], Some((ZEC, 200)));
    r.begin();
    r.msg(
        BUYER,
        &named(seal(sh, 1, SELLER, 110, t), 14),
        0,
        "named 14, cap 2 %",
    );
    r.msg(SELLER, &named(seal(sh, 2, BUYER, 120, t), 14), 0, "seller");
    r.msg(14, &accept(sh, 900), E_ARB_FEE, "fee 9 % above the cap");
    r.msg(
        13,
        &accept(sh, 100),
        E_ARB_NOT_NAMED,
        "arbiter 13 (registered, not named)",
    );
    r.msg(
        BUYER,
        &named(seal([0xBF; 32], 1, SELLER, 130, t), BUYER),
        E_ARB_NOT_ARBITER,
        "a party is not an arbiter",
    );
    r.end();
    // an arbiter that never accepted is not assigned by the named path
    assert!(named_arbiter(&r.g, &r.s, &sh).is_none());
}

#[test]
fn expiring_stake_is_not_drawn() {
    let r = scenario();
    // deal 3 as it was before the lottery, at Zcash tips around the boundary refund_after − min_lock = 890
    let mut s = r.s.clone();
    let rec = s.escrows.get_mut(&SH3).unwrap();
    rec.arbiter = None;
    rec.arb_terms = None;
    let drawn = |s: &State| -> std::collections::BTreeSet<[u8; 32]> {
        (0..64u8)
            .filter_map(|i| lottery(&r.g, s, &[i; 32], &SH3))
            .collect()
    };
    s.zc_tip = 890;
    assert_eq!(
        drawn(&s),
        [idn(12), idn(14)].into_iter().collect(),
        "at 890 both stakes back the case"
    );
    s.zc_tip = 891;
    assert_eq!(drawn(&s), [idn(14)].into_iter().collect(), "12 expires");
    s.zc_tip = 1_991;
    assert!(drawn(&s).is_empty(), "no stake left");
}

#[test]
fn stake_fee_lifecycle_and_refusals() {
    let r = scenario();
    let st = r.s.arbs[&idn(11)].stake.as_ref().unwrap();
    assert!(st.slashed.is_some());
    assert_eq!(st.sigs.keys().copied().collect::<Vec<_>>(), vec![0, 2]);
    // a slashed arbiter is never drawn again, whatever the terms
    let mut s = r.s.clone();
    let k = [0x7E; 32];
    s.escrows.insert(
        k,
        EscrowRec {
            buyer: idn(BUYER),
            seller: idn(SELLER),
            terms: Some((1_000, 1_000)),
            ..Default::default()
        },
    );
    for i in 0..32u8 {
        let a = lottery(&r.g, &s, &[i; 32], &k);
        assert!(a.is_some() && a != Some(idn(11)), "slashed arbiter drawn");
    }
}

#[test]
fn without_stake_config_new_messages_refused() {
    let mut r = Run::new(false);
    r.begin();
    r.msg(
        11,
        &reg(500),
        E_ESC_CONFIG,
        "ArbRegister without a stake config",
    );
    r.msg(
        11,
        &lock(ZEC),
        E_ESC_CONFIG,
        "StakeLock without a stake config",
    );
    r.msg(
        BUYER,
        &seal(SH, 1, SELLER, 10, Some((ZEC, 600))),
        E_ESC_FORM,
        "seal with terms without a stake config",
    );
    r.msg(BUYER, &seal(SH, 1, SELLER, 10, None), 0, "v0.2 seal");
}

#[test]
fn stake_cfg_genesis_checks() {
    let n = 3;
    assert_eq!(stake_cfg().check(n), Ok(()));
    let mut c = stake_cfg();
    c.committee.pop();
    assert_eq!(c.check(n), Err(E_RANGE), "one key per seat");
    let mut c = stake_cfg();
    c.committee[1] = c.committee[0];
    assert_eq!(c.check(n), Err(E_RANGE), "distinct keys");
    let mut c = stake_cfg();
    c.committee[0][0] = 4;
    assert_eq!(c.check(n), Err(E_RANGE), "compressed keys");
    let mut c = stake_cfg();
    c.fee_max = 0;
    assert_eq!(c.check(n), Err(E_RANGE));
    let mut c = stake_cfg();
    c.rho = 10_001;
    assert_eq!(c.check(n), Err(E_RANGE));
    // redeem_stake = 83 + 34·n bytes must fit P2SH's 520: 12 seats pass, 13 are refused.
    let big = |m: usize| zbond_gov_core::escrow::StakeCfg {
        committee: (0..m)
            .map(|i| {
                let mut k = [2u8; 33];
                k[1] = i as u8;
                k
            })
            .collect(),
        ..stake_cfg()
    };
    assert_eq!(big(12).check(12), Ok(()));
    assert_eq!(
        big(13).check(13),
        Err(E_RANGE),
        "redeem script over 520 bytes"
    );
    // field 3 round-trips through the genesis encoding
    let g = genesis(true);
    let g2 = Genesis::from_cbor(g.to_cbor()).unwrap();
    assert_eq!(g2.escrow.unwrap().stake, Some(stake_cfg()));
}

#[test]
fn stake_needed_is_the_capacity_rule() {
    let sc = stake_cfg();
    let mut m = std::collections::BTreeMap::new();
    let a = idn(11);
    assert_eq!(
        stake_needed(&sc, &m, &a, &SH, ZEC),
        S_MIN as u128,
        "0.2 ZEC < s_min"
    );
    m.insert(
        SH2,
        EscrowRec {
            arbiter: Some((a, 1)),
            terms: Some((3 * ZEC, 1)),
            ..Default::default()
        },
    );
    assert_eq!(stake_needed(&sc, &m, &a, &SH, ZEC), 80_000_000);
    m.get_mut(&SH2).unwrap().done = Some(([0; 32], 2));
    assert_eq!(
        stake_needed(&sc, &m, &a, &SH, ZEC),
        S_MIN as u128,
        "done cases do not count"
    );
    assert_eq!(stake_needed(&sc, &m, &a, &SH, 3), S_MIN as u128);
    // ceiling: 0.2 · 3 zat = 0.6 → 1
    let sc0 = StakeCfg {
        s_min: 0,
        ..stake_cfg()
    };
    assert_eq!(
        stake_needed(&sc0, &std::collections::BTreeMap::new(), &a, &SH, 3),
        1
    );
}

#[test]
fn outcome_encodings() {
    assert!(outcome_ok(&[1]) && outcome_ok(&[2]) && outcome_ok(&[3, 1, 0, 0, 0, 0, 0, 0, 0]));
    for bad in [
        &[][..],
        &[0],
        &[4],
        &[1, 0],
        &[3, 0, 0, 0, 0, 0, 0, 0, 0],
        &[3, 1, 0, 0, 0, 0, 0, 0],
    ] {
        assert!(!outcome_ok(bad), "{bad:?}");
    }
}

#[test]
fn vector_stf_05() {
    let r = scenario();
    let v = serde_json::json!({
        "name": "stf-05-escrow-stake",
        "file": "stf-05-escrow-stake.json",
        "spec": "50-governance.md §15.7–15.11 (D-86 arbiter fee, D-87 arbiter stake)",
        "note": "envelopes carry the dummy signature (STF vectors do not check envelope signatures, §4.1); the slash evidence carries real hybrid rulings; ev_sig_ok = whether each ruling's Ed25519 + ML-DSA-87 signature verifies under the assigned arbiter's keys (for checkers without ML-DSA)",
        "genesis": hex::encode(r.g.to_cbor()),
        "chain_id": hex::encode(r.g.chain_id()),
        "ids": {
            "validators": V.iter().map(|i| hex::encode(idn(*i))).collect::<Vec<_>>(),
            "arbiters": A.iter().map(|i| hex::encode(idn(*i))).collect::<Vec<_>>(),
            "buyer": hex::encode(idn(BUYER)), "seller": hex::encode(idn(SELLER)), "outsider": hex::encode(idn(OUT)),
        },
        "authors": "author n < 11 or > 20: ed_pk = [n]*32, mldsa_pk = [n]*2592; arbiters 11..14: HybridKey::from_seeds([n]*32, [n+100]*32)",
        "blocks": r.log,
    });
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../docs/spec/test-vectors/50-governance/stf-05-escrow-stake.json");
    let text = serde_json::to_string_pretty(&v).unwrap() + "\n";
    if std::env::var("ZKF_WRITE_VECTORS").is_ok() {
        std::fs::write(&path, &text).unwrap();
    } else {
        let have =
            std::fs::read_to_string(&path).expect("vector file (run with ZKF_WRITE_VECTORS=1)");
        assert_eq!(have, text, "stf-05-escrow-stake.json is stale");
    }
}

const T_CASE: u64 = 4;

/// §15.13 (А-34.9, А-34.25, А-31.12): the case timeout. Deal 1 takes arbiter 11's whole capacity; deal 2's dispute
/// finds no eligible arbiter, is retried every block, and gets arbiter 11 once deal 1's case is `T_CASE` blocks old.
/// A seal without its pair is dropped after `T_CASE` blocks.
fn scenario_tcase() -> Run {
    let mut r = Run::with(genesis_t(true, Some(T_CASE)));
    let (t1, t2) = (Some((5 * ZEC / 2, 600)), Some((ZEC, 600)));
    // block 1
    r.begin();
    r.msg(11, &reg(500), 0, "arbiter 11: fee 5 %");
    r.msg(11, &lock(60_000_000), 0, "arbiter 11 locks 0.6 ZEC");
    r.end();
    // block 2
    r.begin();
    r.msg(V[0], &sack(11, 0, true), 0, "seat 0");
    r.msg(V[1], &sack(11, 1, true), 0, "seat 1 → active");
    r.msg(BUYER, &seal(SH, 1, SELLER, 10, t1), 0, "deal 1: 2.5 ZEC");
    r.msg(SELLER, &seal(SH, 2, BUYER, 20, t1), 0, "deal 1: seller");
    r.msg(BUYER, &seal(SH2, 1, SELLER, 30, t2), 0, "deal 2: 1 ZEC");
    r.msg(SELLER, &seal(SH2, 2, BUYER, 40, t2), 0, "deal 2: seller");
    r.msg(
        BUYER,
        &seal(SH3, 1, SELLER, 50, t2),
        0,
        "deal 3: the buyer's seal waits for its pair",
    );
    r.end();
    // block 3
    r.begin();
    for sh in [SH, SH2] {
        for seat in [0u64, 1] {
            r.msg(
                V[seat as usize],
                &EscBody::Ack {
                    setup_hash: sh,
                    seat,
                    ok: true,
                },
                0,
                "seal ack",
            );
        }
    }
    r.end();
    // block 4
    r.begin();
    for (sh, e) in [(SH, 0xEE), (SH2, 0xEF)] {
        r.msg(
            BUYER,
            &EscBody::Dispute {
                setup_hash: sh,
                by: 1,
                evidence: [e; 32],
            },
            0,
            "dispute",
        );
    }
    r.end();
    // block 5: deal 1 → arbiter 11 (needs max(0.5, 0.2·2.5) = 0.5 ≤ 0.6); deal 2 would need 0.2·(2.5 + 1) = 0.7
    r.begin();
    assert_eq!(r.s.escrows[&SH].arbiter, Some((idn(11), 5)));
    assert_eq!(r.s.escrows[&SH2].arbiter, None);
    r.end();
    // blocks 6..8: deal 2 is retried and still has no arbiter; the waiting seal of block 2 is dropped at 2 + 4 = 6
    for h in 6..=8 {
        r.begin();
        assert_eq!(r.s.escrows[&SH2].arbiter, None, "h {h}");
        assert_eq!(
            r.s.seal_wait.len(),
            usize::from(h > 6),
            "the stale seal is dropped at 6"
        );
        if h == 6 {
            r.msg(
                SELLER,
                &seal(SH3, 2, BUYER, 60, t2),
                0,
                "deal 3: the seller's late seal now waits alone",
            );
            r.msg(
                V[0],
                &EscBody::Ack {
                    setup_hash: SH3,
                    seat: 0,
                    ok: true,
                },
                E_ESC_UNKNOWN,
                "no deal 3",
            );
        }
        r.end();
    }
    // block 9: deal 1's case is T_CASE blocks old (5 + 4) and no longer holds arbiter 11's capacity
    r.begin();
    assert_eq!(r.s.escrows[&SH2].arbiter, Some((idn(11), 9)));
    r.end();
    r
}

#[test]
fn case_timeout_and_retry() {
    let r = scenario_tcase();
    let sc = stake_cfg();
    let a = idn(11);
    let need = |h| stake_needed_at(&sc, &r.s.escrows, &a, &[0; 32], 3 * ZEC, h, Some(T_CASE));
    // a new 3 ZEC case: deal 1 (ah 5, 2.5 ZEC) is past its timeout; deal 2 (ah 9, 1 ZEC) counts while h < 13
    assert_eq!(need(8), 130_000_000, "at 8 both cases count");
    assert_eq!(need(9), 80_000_000, "at 9 deal 1 no longer counts");
    assert_eq!(need(12), 80_000_000);
    assert_eq!(need(13), 60_000_000);
    assert_eq!(
        stake_needed(&sc, &r.s.escrows, &a, &[0; 32], 3 * ZEC),
        130_000_000,
        "no timeout: both count"
    );
    assert_eq!(
        r.s.seal_wait.len(),
        1,
        "deal 3's late seal still waits at 9"
    );
    // t_case round-trips through the genesis encoding; 0 is refused
    let g2 = Genesis::from_cbor(r.g.to_cbor()).unwrap();
    assert_eq!(g2.escrow.unwrap().t_case, Some(T_CASE));
}

#[test]
fn vector_stf_06() {
    let r = scenario_tcase();
    let v = serde_json::json!({
        "name": "stf-06-escrow-case-timeout",
        "file": "stf-06-escrow-case-timeout.json",
        "spec": "50-governance.md §15.13 (t_case: case timeout, assignment retry, stale waiting seals)",
        "note": "as stf-05; the genesis escrow config carries t_case = 4",
        "genesis": hex::encode(r.g.to_cbor()),
        "chain_id": hex::encode(r.g.chain_id()),
        "ids": {
            "validators": V.iter().map(|i| hex::encode(idn(*i))).collect::<Vec<_>>(),
            "arbiters": A.iter().map(|i| hex::encode(idn(*i))).collect::<Vec<_>>(),
            "buyer": hex::encode(idn(BUYER)), "seller": hex::encode(idn(SELLER)), "outsider": hex::encode(idn(OUT)),
        },
        "authors": "author n < 11 or > 20: ed_pk = [n]*32, mldsa_pk = [n]*2592; arbiters 11..14: HybridKey::from_seeds([n]*32, [n+100]*32)",
        "blocks": r.log,
    });
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../docs/spec/test-vectors/50-governance/stf-06-escrow-case-timeout.json");
    let text = serde_json::to_string_pretty(&v).unwrap() + "\n";
    if std::env::var("ZKF_WRITE_VECTORS").is_ok() {
        std::fs::write(&path, &text).unwrap();
    } else {
        let have =
            std::fs::read_to_string(&path).expect("vector file (run with ZKF_WRITE_VECTORS=1)");
        assert_eq!(have, text, "stf-06-escrow-case-timeout.json is stale");
    }
}

/// А-39.2: with the Zcash beacon the lottery draws from the arbiters eligible at the dispute's block. Arbiter 12 is
/// above the cap at the dispute and lowers its fee once the seed is public: it is not drawn; arbiter 11, the only
/// candidate, raises its fee above the cap: the walk over all arbiters then finds arbiter 12 (liveness).
#[test]
fn beacon_draw_uses_dispute_snapshot() {
    for drop_out in [false, true] {
        let mut r = Run::with(genesis_b(true, None, Some(3)));
        let terms = Some((ZEC, 600));
        r.begin();
        r.msg(11, &reg(500), 0, "arbiter 11: 5 %");
        r.msg(12, &reg(800), 0, "arbiter 12: 8 % (above the cap)");
        r.msg(11, &lock(60_000_000), 0, "lock 11");
        r.msg(12, &lock(70_000_000), 0, "lock 12");
        r.end();
        r.begin();
        for a in [11, 12] {
            r.msg(V[0], &sack(a, 0, true), 0, "ack 0");
            r.msg(V[1], &sack(a, 1, true), 0, "ack 1");
        }
        r.msg(BUYER, &seal(SH, 1, SELLER, 10, terms), 0, "buyer");
        r.msg(SELLER, &seal(SH, 2, BUYER, 20, terms), 0, "seller");
        r.end();
        r.begin();
        for seat in [0u64, 1] {
            let b = EscBody::Ack {
                setup_hash: SH,
                seat,
                ok: true,
            };
            r.msg(V[seat as usize], &b, 0, "seal ack");
        }
        r.end();
        r.begin();
        let d = EscBody::Dispute {
            setup_hash: SH,
            by: 1,
            evidence: [0xEE; 32],
        };
        r.msg(BUYER, &d, 0, "dispute");
        r.end();
        let bc = r.s.escrows[&SH].beacon.clone().unwrap();
        assert_eq!(
            bc.cands,
            vec![0],
            "only arbiter 11 is eligible at the dispute"
        );
        r.begin();
        for seat in [0u64, 1] {
            let b = EscBody::BeaconVote {
                setup_hash: SH,
                seat,
                z: bc.z,
                hash: [0x77; 32],
            };
            r.msg(V[seat as usize], &b, 0, "beacon vote");
        }
        // the seed is public now; the arbiters react before the draw
        r.msg(12, &reg(500), 0, "arbiter 12 lowers its fee under the cap");
        if drop_out {
            r.msg(11, &reg(900), 0, "arbiter 11 raises its fee above the cap");
        }
        r.end();
        r.begin();
        let want = if drop_out { 12 } else { 11 };
        assert_eq!(r.s.escrows[&SH].arbiter.map(|x| x.0), Some(idn(want)));
        r.end();
    }
}
