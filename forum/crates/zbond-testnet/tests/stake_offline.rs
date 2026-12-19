//! Arbiter stake on Zcash (D-87, ES-1 §14), offline: penalty templates, seat signatures, assembly and refund are
//! run through the consensus script interpreter (`zcash_script`, P2SH + CLTV) with the ZIP-244 sighash, including
//! the refusals that protect the money. Also writes / checks `53-escrow-sealed/es-stake.json`
//! (`ZKF_WRITE_VECTORS=1` rewrites it; independent check: `docs/spec/tools/check_escrow_stake.py`).

use secp256k1::SecretKey;
use serde_json::json;
use sha2::{Digest, Sha256};
use zbond_testnet::stake::{self, Stake, FEE_T};
use zcash_primitives::transaction::{Authorized, TransactionData, TxVersion};
use zcash_protocol::{
    consensus::{BlockHeight, BranchId},
    value::Zatoshis,
};

const BR: BranchId = BranchId::Nu7;
const VALUE: u64 = 60_000_000;
const REFUND_AFTER: u32 = 1_234;

fn sk(label: &str) -> SecretKey {
    SecretKey::from_secret_bytes(Sha256::digest(label.as_bytes()).into()).unwrap()
}

fn committee_sks() -> Vec<SecretKey> {
    (0..4)
        .map(|i| sk(&format!("zbond-stake-seat-{i}")))
        .collect()
}

fn base() -> Stake {
    Stake {
        txid: [0xA5; 32],
        vout: 1,
        value: VALUE,
        refund_after: REFUND_AFTER,
        arb_pk: stake::public(&sk("zbond-stake-arbiter")),
        t: 3,
        committee: committee_sks().iter().map(stake::public).collect(),
    }
}

/// A v5 funding transaction: one dummy input, output 0 = change, output 1 = `value` to the stake P2SH.
fn funding(st: &Stake) -> Vec<u8> {
    use transparent::{
        address::Script,
        bundle::{Authorized as TA, Bundle, OutPoint, TxIn, TxOut},
    };
    let c = |b: Vec<u8>| Script(zcash_script::script::Code(b));
    let vin = vec![TxIn::<TA>::from_parts(
        OutPoint::new([7; 32], 0),
        c(vec![0x51]),
        0xFFFF_FFFF,
    )];
    let vout = vec![
        TxOut::new(Zatoshis::from_u64(5_000).unwrap(), c(vec![0x51])),
        TxOut::new(
            Zatoshis::from_u64(st.value).unwrap(),
            c(st.script_pubkey().unwrap()),
        ),
    ];
    let tx: TransactionData<Authorized> = TransactionData::from_parts(
        TxVersion::V5,
        BR,
        0,
        BlockHeight::from_u32(0),
        Some(Bundle::from_legacy_parts(vin, vout, TA)),
        None,
        None,
        None,
    )
    .unwrap();
    let mut v = Vec::new();
    tx.freeze().unwrap().write(&mut v).unwrap();
    v
}

/// The stake with its real funding txid.
fn funded() -> (Stake, Vec<u8>) {
    let mut st = base();
    let raw = funding(&st);
    st.txid = stake::txid_of(&raw, BR).unwrap();
    (st, raw)
}

fn seat_sigs(st: &Stake, k: u64, seats: &[usize]) -> Vec<(usize, Vec<u8>)> {
    let h = st.penalty_sighash(k, BR).unwrap();
    let sks = committee_sks();
    seats
        .iter()
        .map(|&v| (v, stake::sign(&sks[v], &h)))
        .collect()
}

#[test]
fn funding_output_is_checked() {
    let (st, raw) = funded();
    stake::check_funding(&st, &raw, BR).unwrap();
    let mut other = st.clone();
    other.value += 1;
    assert!(
        stake::check_funding(&other, &raw, BR).is_err(),
        "value mismatch"
    );
    let mut other = st.clone();
    other.vout = 0;
    assert!(
        stake::check_funding(&other, &raw, BR).is_err(),
        "wrong output"
    );
    let mut other = st.clone();
    other.refund_after += 1;
    assert!(
        stake::check_funding(&other, &raw, BR).is_err(),
        "redeem rebuilt from other terms"
    );
}

#[test]
fn penalties_need_arbiter_and_t_seats() {
    let (st, _) = funded();
    let arb = sk("zbond-stake-arbiter");
    for k in stake::PENALTY_PCTS {
        let tpl = st.penalty_template(k, BR, &arb).unwrap();
        st.check_penalty_template(k, BR, &tpl).unwrap();
        // The template alone does not spend: the committee branch needs t seats.
        assert!(
            st.eval_input(&tpl, BR).is_err(),
            "template must not spend (k={k})"
        );
        // Seats given out of order: assembly sorts by seat.
        let full = st
            .assemble_penalty(k, BR, &tpl, &seat_sigs(&st, k, &[3, 0, 2]))
            .unwrap();
        st.eval_input(&full, BR).unwrap();
        // Same txid as the template: scriptSig is not in the txid of v5 (ZIP-244).
        assert_eq!(
            stake::txid_of(&full, BR).unwrap(),
            stake::txid_of(&tpl, BR).unwrap()
        );
    }
    let tpl = st.penalty_template(100, BR, &arb).unwrap();
    // t−1 seats are not enough.
    assert!(st
        .assemble_penalty(100, BR, &tpl, &seat_sigs(&st, 100, &[1, 2]))
        .is_err());
    // A signature for another penalty level is ignored.
    let mut s = seat_sigs(&st, 100, &[0, 1]);
    s.extend(seat_sigs(&st, 50, &[2]));
    assert!(st.assemble_penalty(100, BR, &tpl, &s).is_err());
    // A seat key outside the committee is ignored.
    let h = st.penalty_sighash(100, BR).unwrap();
    let mut s = seat_sigs(&st, 100, &[0, 1]);
    s.push((2, stake::sign(&sk("intruder"), &h)));
    assert!(st.assemble_penalty(100, BR, &tpl, &s).is_err());
}

#[test]
fn bad_templates_are_refused() {
    let (st, _) = funded();
    let arb = sk("zbond-stake-arbiter");
    // Signed by someone else.
    let forged = st
        .penalty_template(100, BR, &sk("not-the-arbiter"))
        .unwrap();
    assert!(st.check_penalty_template(100, BR, &forged).is_err());
    // Another level presented as pen_100.
    let p10 = st.penalty_template(10, BR, &arb).unwrap();
    assert!(st.check_penalty_template(100, BR, &p10).is_err());
    // Signed under another branch (would be void on this chain).
    let nu8 = st.penalty_template(100, BranchId::Nu8, &arb).unwrap();
    assert!(st.check_penalty_template(100, BR, &nu8).is_err());
    // A template for another stake output.
    let mut other = st.clone();
    other.vout = 0;
    let wrong = other.penalty_template(100, BR, &arb).unwrap();
    assert!(st.check_penalty_template(100, BR, &wrong).is_err());
}

#[test]
fn refund_only_after_refund_after() {
    let (st, _) = funded();
    let arb = sk("zbond-stake-arbiter");
    let to = stake::p2sh_script(&[0x51]);
    let r = st.refund(&to, BR, &arb).unwrap();
    st.eval_input(&r, BR).unwrap();
    // A lock time before refund_after fails CLTV even with a valid arbiter signature.
    let early = st.refund_at(&to, BR, &arb, REFUND_AFTER - 1).unwrap();
    let e = st.eval_input(&early, BR).unwrap_err();
    assert!(format!("{e}").contains("script error"), "{e}");
    // Someone else cannot take the refund.
    assert!(st
        .eval_input(&st.refund(&to, BR, &sk("thief")).unwrap(), BR)
        .is_err());
}

#[test]
fn amounts_and_scripts() {
    assert_eq!(
        stake::penalty_amounts(VALUE, 10).unwrap(),
        (6_000_000, VALUE - 6_000_000 - FEE_T)
    );
    assert_eq!(
        stake::penalty_amounts(VALUE, 50).unwrap(),
        (30_000_000, VALUE - 30_000_000 - FEE_T)
    );
    assert_eq!(
        stake::penalty_amounts(VALUE, 100).unwrap(),
        (VALUE - FEE_T, 0)
    );
    assert!(stake::penalty_amounts(VALUE, 20).is_err());
    assert!(stake::penalty_amounts(100_000, 10).is_err());
    let c = base().committee;
    assert!(stake::redeem_stake(0, &base().arb_pk, 3, &c).is_err());
    assert!(stake::redeem_stake(500_000_000, &base().arb_pk, 3, &c).is_err());
    assert!(stake::redeem_stake(10, &base().arb_pk, 5, &c).is_err());
    assert!(stake::redeem_stake(10, &[4; 33], 3, &c).is_err());
    // |redeem_stake| = 83 + 34·n (refund_after in 4 bytes): 12 seats fit P2SH's 520 bytes, 13 do not.
    let seats = |m: usize| {
        (0..m)
            .map(|i| stake::public(&sk(&format!("s{i}"))))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        stake::redeem_stake(499_999_999, &base().arb_pk, 7, &seats(12))
            .unwrap()
            .len(),
        83 + 34 * 12
    );
    assert!(stake::redeem_stake(499_999_999, &base().arb_pk, 7, &seats(13)).is_err());
    for (n, hex) in [
        (0i64, "00"),
        (1, "51"),
        (16, "60"),
        (17, "0111"),
        (128, "028000"),
        (1234, "02d204"),
        (-1, "4f"),
        (-128, "028080"),
        (499_999_999, "04ff64cd1d"),
    ] {
        assert_eq!(hex::encode(stake::push_num(n)), hex, "push_num({n})");
    }
}

#[test]
fn es_stake_vectors() {
    let st = base();
    let redeem = st.redeem().unwrap();
    let court = stake::redeem_court(st.t, &st.committee).unwrap();
    let pens: Vec<_> = stake::PENALTY_PCTS
        .iter()
        .map(|&k| {
            let (x, r) = stake::penalty_amounts(VALUE, k).unwrap();
            json!({"k": k, "to_court": x, "back_to_stake": r})
        })
        .collect();
    let nums: Vec<_> = [
        0i64,
        1,
        16,
        17,
        127,
        128,
        255,
        256,
        1234,
        32767,
        32768,
        499_999_999,
    ]
    .iter()
    .map(|&n| json!({"n": n, "push": hex::encode(stake::push_num(n))}))
    .collect();
    let v = json!({
        "file": "es-stake.json",
        "spec": "docs/spec/escrow/ES-1.md §14 (D-87)",
        "keys": "secret keys = SHA-256(label): arbiter 'zbond-stake-arbiter', seat v 'zbond-stake-seat-<v>'",
        "arb_pk": hex::encode(st.arb_pk),
        "committee": st.committee.iter().map(hex::encode).collect::<Vec<_>>(),
        "t": st.t,
        "refund_after": REFUND_AFTER,
        "value": VALUE,
        "fee_t": FEE_T,
        "redeem_stake": hex::encode(&redeem),
        "redeem_stake_hash160": hex::encode(stake::hash160(&redeem)),
        "stake_script_pubkey": hex::encode(stake::p2sh_script(&redeem)),
        "stake_address_testnet": stake::p2sh_address(&redeem, stake::P2SH_TESTNET),
        "stake_address_mainnet": stake::p2sh_address(&redeem, stake::P2SH_MAINNET),
        "redeem_court": hex::encode(&court),
        "court_address_testnet": stake::p2sh_address(&court, stake::P2SH_TESTNET),
        "penalties": pens,
        "push_num": nums,
    });
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../docs/spec/test-vectors/53-escrow-sealed/es-stake.json");
    let text = serde_json::to_string_pretty(&v).unwrap() + "\n";
    if std::env::var("ZKF_WRITE_VECTORS").is_ok() {
        std::fs::write(&path, &text).unwrap();
    } else {
        assert_eq!(
            std::fs::read_to_string(&path).expect("run with ZKF_WRITE_VECTORS=1"),
            text,
            "es-stake.json is stale"
        );
    }
}

/// А-34.17: a known network upgrade at or below refund_after voids the penalties before the stake unlocks.
#[test]
fn penalties_must_outlive_refund_after() {
    use zbond_testnet::network::{parse_regtest_activations, regtest_default, ZNet};
    let no_nu8 = ZNet::Regtest(regtest_default());
    stake::branch_holds_until(&no_nu8, BR, 1_000_000).unwrap();
    let nu8 = ZNet::Regtest(parse_regtest_activations("nu8=1300").unwrap());
    stake::branch_holds_until(&nu8, BR, 1_299).unwrap();
    let e = stake::branch_holds_until(&nu8, BR, 1_300).unwrap_err();
    assert!(format!("{e}").contains("Nu8"), "{e}");
    // After the upgrade, penalties signed under the new branch hold.
    stake::branch_holds_until(&nu8, BranchId::Nu8, 5_000).unwrap();
}

/// А-34.18: after `pen_50` the remainder sits at the same P2SH. It is not lost (the arbiter refunds it after
/// `refund_after`, not before) and a fresh `StakeLock` on it gives working penalties again.
#[test]
fn partial_penalty_remainder_is_a_stake() {
    let (st, _) = funded();
    let arb = sk("zbond-stake-arbiter");
    let tpl = st.penalty_template(50, BR, &arb).unwrap();
    let pen = st
        .assemble_penalty(50, BR, &tpl, &seat_sigs(&st, 50, &[0, 1, 3]))
        .unwrap();
    st.eval_input(&pen, BR).unwrap();
    let r = st
        .remainder(50, BR)
        .unwrap()
        .expect("pen_50 leaves a remainder");
    let (x, rv) = stake::penalty_amounts(VALUE, 50).unwrap();
    assert_eq!((x, rv), (30_000_000, 29_990_000));
    assert_eq!(r.txid, stake::txid_of(&pen, BR).unwrap());
    assert_eq!((r.vout, r.value), (1, rv));
    // The penalty transaction itself funds the remainder stake: output 1 = R_50 to the same P2SH.
    stake::check_funding(&r, &pen, BR).unwrap();
    assert_eq!(r.script_pubkey().unwrap(), st.script_pubkey().unwrap());
    // Old templates do not spend the remainder.
    assert!(r.eval_input(&tpl, BR).is_err());
    // Refund of the remainder: CLTV holds before refund_after, the arbiter alone takes it after.
    let to = stake::p2pkh_script(&r.arb_pk);
    assert!(r
        .eval_input(&r.refund_at(&to, BR, &arb, REFUND_AFTER - 1).unwrap(), BR)
        .is_err());
    r.eval_input(&r.refund(&to, BR, &arb).unwrap(), BR).unwrap();
    // Re-lock: fresh pen_100 on the remainder, signed by the arbiter, assembled with t seats.
    let tpl2 = r.penalty_template(100, BR, &arb).unwrap();
    r.check_penalty_template(100, BR, &tpl2).unwrap();
    let pen2 = r
        .assemble_penalty(100, BR, &tpl2, &seat_sigs(&r, 100, &[1, 2, 3]))
        .unwrap();
    r.eval_input(&pen2, BR).unwrap();
    assert!(r.remainder(100, BR).unwrap().is_none());
    assert!(st.remainder(100, BR).unwrap().is_none());
}

// ------------------------------------------------------------ court payout (appeal upheld)

/// A 2-of-3 committee stake and the victim's key.
fn court_case() -> (Stake, [u8; 33]) {
    let mut st = funded().0;
    st.t = 2;
    st.committee = committee_sks()[..3].iter().map(stake::public).collect();
    (st, stake::public(&sk("zbond-court-victim")))
}

fn court_sigs(c: &stake::CourtSpend, seats: &[usize]) -> Vec<(usize, Vec<u8>)> {
    let h = c.sighash(BR).unwrap();
    let sks = committee_sks();
    seats
        .iter()
        .map(|&v| (v, stake::sign(&sks[v], &h)))
        .collect()
}

#[test]
fn penalty_txid_is_known_before_assembly() {
    let (st, _) = court_case();
    let arb = sk("zbond-stake-arbiter");
    let tpl = st.penalty_template(100, BR, &arb).unwrap();
    let full = st
        .assemble_penalty(100, BR, &tpl, &seat_sigs(&st, 100, &[0, 2]))
        .unwrap();
    let want = st.penalty_txid(100, BR).unwrap();
    assert_eq!(stake::txid_of(&tpl, BR).unwrap(), want);
    assert_eq!(stake::txid_of(&full, BR).unwrap(), want);
    // and the court output the payout spends is output 0 of that transaction, X_100, to the court P2SH
    let tx = zcash_primitives::transaction::Transaction::read(&full[..], BR).unwrap();
    let (x, _) = stake::penalty_amounts(st.value, 100).unwrap();
    assert_eq!(
        stake::outputs_to(&tx, &st.court_script().unwrap()),
        vec![(0, x)]
    );
    let c = st.court_spend(BR, court_case().1, 1).unwrap();
    assert_eq!((c.pen_txid, c.pen_vout, c.value), (want, 0, x));
}

#[test]
fn court_payout_needs_t_seats_and_pays_the_victim() {
    let (st, victim) = court_case();
    let owed = 25_000_000;
    let c = st.court_spend(BR, victim, owed).unwrap();
    assert_eq!(c.amount, owed);
    // seats out of order: assembled in seat order
    let raw = c.assemble(BR, &court_sigs(&c, &[2, 0])).unwrap();
    c.eval_input(&raw, BR).unwrap();
    let tx = zcash_primitives::transaction::Transaction::read(&raw[..], BR).unwrap();
    assert_eq!(
        stake::outputs_to(&tx, &stake::p2pkh_script(&victim)),
        vec![(0, owed)]
    );
    assert_eq!(
        stake::outputs_to(&tx, &c.court_script().unwrap()),
        vec![(1, c.value - owed - FEE_T)]
    );
    // one seat is not enough
    assert!(c.assemble(BR, &court_sigs(&c, &[1])).is_err());
    // a wrong signature (outside the committee) is skipped by assembly, and refused by the interpreter if forced in
    let h = c.sighash(BR).unwrap();
    let mut s = court_sigs(&c, &[0]);
    s.push((1, stake::sign(&sk("intruder"), &h)));
    assert!(c.assemble(BR, &s).is_err());
    let forced = c
        .raw_with_sigs(BR, &[s[0].1.clone(), s[1].1.clone()])
        .unwrap();
    assert!(c.eval_input(&forced, BR).is_err());
    // signatures over another payout (other victim) do not spend this one
    let other = st
        .court_spend(BR, stake::public(&sk("someone-else")), owed)
        .unwrap();
    let theirs: Vec<Vec<u8>> = court_sigs(&other, &[0, 1])
        .into_iter()
        .map(|x| x.1)
        .collect();
    let mixed = c.raw_with_sigs(BR, &theirs).unwrap();
    assert!(c.eval_input(&mixed, BR).is_err());
    // the interpreter's check also binds the outputs: another victim's transaction is not this payout
    let raw_other = other.assemble(BR, &court_sigs(&other, &[0, 1])).unwrap();
    other.eval_input(&raw_other, BR).unwrap();
    assert!(c.eval_input(&raw_other, BR).is_err());
}

#[test]
fn court_payout_amount_is_capped() {
    assert_eq!(stake::court_payout_amount(FEE_T, 1), 0);
    assert_eq!(stake::court_payout_amount(FEE_T + 5, 100), 5);
    assert_eq!(stake::court_payout_amount(1_000_000, 300), 300);
    let (st, victim) = court_case();
    let (x, _) = stake::penalty_amounts(st.value, 100).unwrap();
    // owed more than the court output holds: everything but the fee, and no rest output
    let c = st.court_spend(BR, victim, u64::MAX).unwrap();
    assert_eq!(c.amount, x - FEE_T);
    assert_eq!(c.rest().unwrap(), 0);
    let raw = c.assemble(BR, &court_sigs(&c, &[0, 1])).unwrap();
    c.eval_input(&raw, BR).unwrap();
    let tx = zcash_primitives::transaction::Transaction::read(&raw[..], BR).unwrap();
    assert_eq!(tx.transparent_bundle().unwrap().vout().len(), 1);
    // nothing owed: refused
    assert!(st.court_spend(BR, victim, 0).is_err());
}
