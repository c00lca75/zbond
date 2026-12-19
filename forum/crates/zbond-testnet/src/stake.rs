//! Arbiter stake on Zcash (D-87 = D-72 В-2, ES-1 §14): a P2SH output that the arbiter alone takes back after
//! `refund_after` (CLTV by height) and that the arbiter's pre-signed penalties move to the court pool once `t` seats
//! of the validator committee co-sign them.
//!
//! Everything here is transparent Zcash v5 (no shielded parts) with ECDSA secp256k1: this is what Zcash scripts
//! offer (D-72 В-3, no `pq` mark), and no user data travels under it.
//!
//! ```text
//! redeem_stake = IF num(refund_after) CLTV DROP <arb_pk> CHECKSIG
//!                ELSE <arb_pk> CHECKSIGVERIFY t <pk_0..pk_{n-1}> n CHECKMULTISIG ENDIF
//! redeem_court = t <pk_0..pk_{n-1}> n CHECKMULTISIG
//! pen_k        = 1 input (stake, seq 0xFFFFFFFF) → X_k to P2SH(redeem_court), R_k back to P2SH(redeem_stake)
//! refund       = 1 input (stake, seq 0xFFFFFFFE, lock_time = refund_after) → value − fee_t to the arbiter
//! court_pay    = 1 input (court output of pen_100) → amount to P2PKH(victim), rest to P2SH(redeem_court) (appeal upheld)
//! ```
//!
//! The sighash (ZIP-244, input 0, `script_code = redeem_stake`, `amount = value`) does not cover `scriptSig`, so the
//! arbiter's penalty template (`<sig_arb> OP_0 <redeem>`) and the final penalty (`OP_0 <sig_v…> <sig_arb> OP_0
//! <redeem>`) are the same transaction: seats sign the same sighash, the assembler only rewrites `scriptSig`.

use std::fmt;

use ripemd::Ripemd160;
use secp256k1::{ecdsa, Message, PublicKey, SecretKey};
use sha2::{Digest, Sha256};
use transparent::{
    address::Script,
    bundle::{Authorized as TAuthorized, Bundle, OutPoint, TxIn, TxOut},
    sighash::{SighashType, SignableInput, TransparentSigningContext},
};
use zcash_primitives::transaction::{
    sighash::{PrecomputedSighashData, SignableInput as TxSignableInput},
    Authorized, Transaction, TransactionData, TxVersion,
};
pub use zcash_protocol::consensus::BranchId;
use zcash_protocol::{consensus::BlockHeight, value::Zatoshis};

/// Fee of every stake transaction (penalty and refund): ZIP-317 with 1 transparent input and up to 2 transparent
/// outputs gives `max(2, 1, 2) = 2` logical actions × 5 000 zat.
pub const FEE_T: u64 = 10_000;
/// Penalty levels, in percent of the stake (ES-1 §14.3).
pub const PENALTY_PCTS: [u64; 3] = [10, 50, 100];
/// CLTV: a lock time below this is a block height (Zcash, as Bitcoin).
pub const LOCKTIME_THRESHOLD: u32 = 500_000_000;
/// Base58Check P2SH prefixes (Zcash spec §5.6.1.1).
pub const P2SH_TESTNET: [u8; 2] = [0x1C, 0xBA];
pub const P2SH_MAINNET: [u8; 2] = [0x1C, 0xBD];
/// Sequence of a penalty input (final: CLTV is not on its branch) and of the refund input (not final, so CLTV holds).
pub const SEQ_FINAL: u32 = 0xFFFF_FFFF;
pub const SEQ_REFUND: u32 = 0xFFFF_FFFE;
const SIGHASH_ALL: u8 = 0x01;

const OP_0: u8 = 0x00;
const OP_PUSHDATA1: u8 = 0x4c;
const OP_PUSHDATA2: u8 = 0x4d;
const OP_1NEGATE: u8 = 0x4f;
const OP_1: u8 = 0x51;
const OP_IF: u8 = 0x63;
const OP_ELSE: u8 = 0x67;
const OP_ENDIF: u8 = 0x68;
const OP_DROP: u8 = 0x75;
const OP_EQUAL: u8 = 0x87;
const OP_HASH160: u8 = 0xa9;
const OP_CHECKSIG: u8 = 0xac;
const OP_CHECKSIGVERIFY: u8 = 0xad;
const OP_CHECKMULTISIG: u8 = 0xae;
const OP_CHECKLOCKTIMEVERIFY: u8 = 0xb1;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    Params(String),
    Tx(String),
    Sig(String),
    Mismatch(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Params(s) => write!(f, "stake parameters: {s}"),
            Error::Tx(s) => write!(f, "stake transaction: {s}"),
            Error::Sig(s) => write!(f, "stake signature: {s}"),
            Error::Mismatch(s) => write!(f, "stake check failed: {s}"),
        }
    }
}

impl std::error::Error for Error {}

// ---------------------------------------------------------------- scripts

/// Minimal push of a script number (CScriptNum: little-endian, sign bit in the top byte), with the small-number
/// opcodes for -1 and 0..16 (what MINIMALDATA would demand).
pub fn push_num(n: i64) -> Vec<u8> {
    if n == 0 {
        return vec![OP_0];
    }
    if n == -1 {
        return vec![OP_1NEGATE];
    }
    if (1..=16).contains(&n) {
        return vec![OP_1 + (n as u8) - 1];
    }
    let neg = n < 0;
    let mut a = n.unsigned_abs();
    let mut v = Vec::new();
    while a > 0 {
        v.push((a & 0xff) as u8);
        a >>= 8;
    }
    if v.last().is_some_and(|b| b & 0x80 != 0) {
        v.push(if neg { 0x80 } else { 0 });
    } else if neg {
        *v.last_mut().expect("non-empty") |= 0x80;
    }
    push_data(&v)
}

/// Minimal data push (direct length below 0x4c, then PUSHDATA1 / PUSHDATA2).
pub fn push_data(d: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(d.len() + 3);
    match d.len() {
        n if n < OP_PUSHDATA1 as usize => v.push(n as u8),
        n if n <= 0xff => v.extend([OP_PUSHDATA1, n as u8]),
        n => {
            v.push(OP_PUSHDATA2);
            v.extend((n as u16).to_le_bytes());
        }
    }
    v.extend_from_slice(d);
    v
}

fn check_committee(t: usize, committee: &[[u8; 33]]) -> Result<(), Error> {
    let n = committee.len();
    if t == 0 || t > n || n > 16 {
        return Err(Error::Params(format!(
            "need 1 ≤ t ≤ n ≤ 16, got t={t} n={n}"
        )));
    }
    for pk in committee {
        PublicKey::from_slice(pk)
            .map_err(|_| Error::Params("committee key is not a secp256k1 point".into()))?;
    }
    Ok(())
}

fn multisig_tail(v: &mut Vec<u8>, t: usize, committee: &[[u8; 33]]) {
    v.extend(push_num(t as i64));
    for pk in committee {
        v.extend(push_data(pk));
    }
    v.extend(push_num(committee.len() as i64));
    v.push(OP_CHECKMULTISIG);
}

/// `redeem_stake` (ES-1 §14.1).
pub fn redeem_stake(
    refund_after: u32,
    arb_pk: &[u8; 33],
    t: usize,
    committee: &[[u8; 33]],
) -> Result<Vec<u8>, Error> {
    check_committee(t, committee)?;
    if refund_after == 0 || refund_after >= LOCKTIME_THRESHOLD {
        return Err(Error::Params(
            "refund_after must be a block height in 1..500 000 000".into(),
        ));
    }
    PublicKey::from_slice(arb_pk)
        .map_err(|_| Error::Params("arb_pk is not a secp256k1 point".into()))?;
    let mut v = vec![OP_IF];
    v.extend(push_num(refund_after as i64));
    v.extend([OP_CHECKLOCKTIMEVERIFY, OP_DROP]);
    v.extend(push_data(arb_pk));
    v.extend([OP_CHECKSIG, OP_ELSE]);
    v.extend(push_data(arb_pk));
    v.push(OP_CHECKSIGVERIFY);
    multisig_tail(&mut v, t, committee);
    v.push(OP_ENDIF);
    if v.len() > 520 {
        return Err(Error::Params("redeem script over 520 bytes".into()));
    }
    Ok(v)
}

/// `redeem_court`: the demo court pool, `t`-of-`n` of the committee.
pub fn redeem_court(t: usize, committee: &[[u8; 33]]) -> Result<Vec<u8>, Error> {
    check_committee(t, committee)?;
    let mut v = Vec::new();
    multisig_tail(&mut v, t, committee);
    Ok(v)
}

pub fn hash160(x: &[u8]) -> [u8; 20] {
    Ripemd160::digest(Sha256::digest(x)).into()
}

/// `OP_HASH160 <HASH160(r)> OP_EQUAL`.
pub fn p2sh_script(redeem: &[u8]) -> Vec<u8> {
    let mut v = vec![OP_HASH160];
    v.extend(push_data(&hash160(redeem)));
    v.push(OP_EQUAL);
    v
}

/// P2PKH `OP_DUP OP_HASH160 <HASH160(pk)> OP_EQUALVERIFY OP_CHECKSIG` (the arbiter's refund destination in the demo).
pub fn p2pkh_script(pk: &[u8; 33]) -> Vec<u8> {
    let mut v = vec![0x76, OP_HASH160];
    v.extend(push_data(&hash160(pk)));
    v.extend([0x88, OP_CHECKSIG]);
    v
}

/// Base58Check(prefix ‖ HASH160(redeem)).
pub fn p2sh_address(redeem: &[u8], prefix: [u8; 2]) -> String {
    let mut p = prefix.to_vec();
    p.extend(hash160(redeem));
    bs58::encode(p).with_check().into_string()
}

/// Base58Check P2PKH prefixes (Zcash spec §5.6.1.1): `t1…` on Mainnet, `tm…` on the test networks.
pub const P2PKH_MAINNET: [u8; 2] = [0x1C, 0xB8];
pub const P2PKH_TESTNET: [u8; 2] = [0x1D, 0x25];

/// Base58Check P2PKH address of a compressed public key.
pub fn p2pkh_address(pk: &[u8; 33], prefix: [u8; 2]) -> String {
    let mut p = prefix.to_vec();
    p.extend(hash160(pk));
    bs58::encode(p).with_check().into_string()
}

/// `(X_k, R_k)` of penalty `k` (ES-1 §14.3): `X_k` to the court pool, `R_k` (0 = no output) back to the stake.
pub fn penalty_amounts(value: u64, k: u64) -> Result<(u64, u64), Error> {
    if !PENALTY_PCTS.contains(&k) {
        return Err(Error::Params(format!(
            "penalty level {k} is not 10, 50 or 100"
        )));
    }
    // The 10 % penalty must leave a positive court output after the fee is paid from the remainder.
    if value < 10 * (FEE_T + 1) {
        return Err(Error::Params(format!(
            "stake {value} zat is too small for penalties"
        )));
    }
    let x = if k < 100 {
        (value as u128 * k as u128 / 100) as u64
    } else {
        value - FEE_T
    };
    Ok((x, value - x - FEE_T))
}

// ---------------------------------------------------------------- the stake

/// One locked stake, as `StakeLock` describes it, plus the committee from the genesis `StakeCfg`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stake {
    /// Txid in the transaction encoding's byte order (the reverse of the RPC hex).
    pub txid: [u8; 32],
    pub vout: u32,
    pub value: u64,
    pub refund_after: u32,
    pub arb_pk: [u8; 33],
    pub t: usize,
    pub committee: Vec<[u8; 33]>,
}

impl Stake {
    pub fn redeem(&self) -> Result<Vec<u8>, Error> {
        redeem_stake(self.refund_after, &self.arb_pk, self.t, &self.committee)
    }
    pub fn script_pubkey(&self) -> Result<Vec<u8>, Error> {
        Ok(p2sh_script(&self.redeem()?))
    }
    pub fn court_script(&self) -> Result<Vec<u8>, Error> {
        Ok(p2sh_script(&redeem_court(self.t, &self.committee)?))
    }
}

fn zat(v: u64) -> Result<Zatoshis, Error> {
    Zatoshis::from_u64(v).map_err(|_| Error::Params(format!("{v} zat is not a valid amount")))
}

fn code(b: &[u8]) -> Script {
    Script(zcash_script::script::Code(b.to_vec()))
}

/// The unsigned skeleton of a stake spend: input 0 = the stake, the given outputs.
struct Spend {
    outputs: Vec<(u64, Vec<u8>)>,
    lock_time: u32,
    sequence: u32,
}

impl Stake {
    fn penalty_spend(&self, k: u64) -> Result<Spend, Error> {
        let (x, r) = penalty_amounts(self.value, k)?;
        let mut outputs = vec![(x, self.court_script()?)];
        if r > 0 {
            outputs.push((r, self.script_pubkey()?));
        }
        Ok(Spend {
            outputs,
            lock_time: 0,
            sequence: SEQ_FINAL,
        })
    }

    fn refund_spend(&self, to_script: &[u8]) -> Result<Spend, Error> {
        Ok(Spend {
            outputs: vec![(self.value - FEE_T, to_script.to_vec())],
            lock_time: self.refund_after,
            sequence: SEQ_REFUND,
        })
    }

    fn tx(
        &self,
        s: &Spend,
        script_sig: &[u8],
        branch: BranchId,
    ) -> Result<TransactionData<Authorized>, Error> {
        let vin = vec![TxIn::<TAuthorized>::from_parts(
            OutPoint::new(self.txid, self.vout),
            code(script_sig),
            s.sequence,
        )];
        let vout = s
            .outputs
            .iter()
            .map(|(v, spk)| Ok(TxOut::new(zat(*v)?, code(spk))))
            .collect::<Result<Vec<_>, Error>>()?;
        TransactionData::from_parts(
            TxVersion::V5,
            branch,
            s.lock_time,
            BlockHeight::from_u32(0),
            Some(Bundle::from_legacy_parts(vin, vout, TAuthorized)),
            None,
            None,
            None,
        )
        .map_err(|e| Error::Tx(format!("{e:?}")))
    }

    /// ZIP-244 sighash of input 0 for a given `script_code` (the interpreter asks with the redeem script).
    fn sighash_of(
        &self,
        tx: TransactionData<Authorized>,
        script_code: &[u8],
    ) -> Result<[u8; 32], Error> {
        let spk = code(&self.script_pubkey()?);
        let ctx = TransparentSigningContext::new(
            vec![(
                OutPoint::new(self.txid, self.vout),
                TxOut::new(zat(self.value)?, spk.clone()),
            )],
            vec![],
        );
        let pre = PrecomputedSighashData::new_zip244_with_context(tx, &(), &ctx)
            .map_err(|_| Error::Tx("ZIP-244 digests".into()))?;
        let bundle = pre
            .tx()
            .transparent_bundle()
            .ok_or_else(|| Error::Tx("no transparent bundle".into()))?;
        let sc = code(script_code);
        let input =
            SignableInput::from_parts(bundle, SighashType::ALL, 0, &sc, &spk, zat(self.value)?)
                .map_err(|e| Error::Tx(e.to_string()))?;
        let h = pre
            .signature_hash(&TxSignableInput::Transparent(input))
            .map_err(|e| Error::Tx(format!("sighash: {e:?}")))?;
        Ok(*h.as_ref())
    }

    fn sighash(&self, s: &Spend, branch: BranchId) -> Result<[u8; 32], Error> {
        self.sighash_of(self.tx(s, &[], branch)?, &self.redeem()?)
    }

    /// Sighash of penalty `k`: what the arbiter signs at lock time and each seat signs after `StakeSlash`.
    pub fn penalty_sighash(&self, k: u64, branch: BranchId) -> Result<[u8; 32], Error> {
        self.sighash(&self.penalty_spend(k)?, branch)
    }

    /// Penalty template (ES-1 §14.3): `scriptSig = <sig_arb> OP_0 <redeem_stake>`.
    pub fn penalty_template(
        &self,
        k: u64,
        branch: BranchId,
        arb_sk: &SecretKey,
    ) -> Result<Vec<u8>, Error> {
        let sig = sign(arb_sk, &self.penalty_sighash(k, branch)?);
        self.penalty_from_sigs(k, branch, &sig, &[])
    }

    fn penalty_from_sigs(
        &self,
        k: u64,
        branch: BranchId,
        sig_arb: &[u8],
        seat_sigs: &[Vec<u8>],
    ) -> Result<Vec<u8>, Error> {
        let redeem = self.redeem()?;
        let mut ss = Vec::new();
        if !seat_sigs.is_empty() {
            ss.push(OP_0);
            for s in seat_sigs {
                ss.extend(push_data(s));
            }
        }
        ss.extend(push_data(sig_arb));
        ss.push(OP_0);
        ss.extend(push_data(&redeem));
        write(self.tx(&self.penalty_spend(k)?, &ss, branch)?)
    }

    /// Checks a penalty template as a seat does before `StakeAck(ok)` (ES-1 §14.5): it must be byte-for-byte the
    /// template rebuilt from this stake and `branch` with its own `sig_arb`, and `sig_arb` must verify under
    /// `arb_pk` for the recomputed sighash. Returns `sig_arb`.
    pub fn check_penalty_template(
        &self,
        k: u64,
        branch: BranchId,
        raw: &[u8],
    ) -> Result<Vec<u8>, Error> {
        let tx =
            Transaction::read(raw, branch).map_err(|e| Error::Tx(format!("unreadable: {e}")))?;
        let b = tx
            .transparent_bundle()
            .ok_or_else(|| Error::Mismatch("no transparent bundle".into()))?;
        let [vin] = b.vin() else {
            return Err(Error::Mismatch(
                "penalty must have exactly one input".into(),
            ));
        };
        let ss = &vin.script_sig().0 .0;
        let (sig_arb, _) = read_push(ss)
            .ok_or_else(|| Error::Mismatch("scriptSig does not start with a push".into()))?;
        let rebuilt = self.penalty_from_sigs(k, branch, &sig_arb, &[])?;
        if rebuilt != raw {
            return Err(Error::Mismatch(format!(
                "penalty {k} differs from the template rebuilt from StakeLock"
            )));
        }
        verify(&self.arb_pk, &self.penalty_sighash(k, branch)?, &sig_arb)?;
        Ok(sig_arb)
    }

    /// Final penalty (ES-1 §14.3): the template's `sig_arb` plus the first `t` seat signatures **in seat order**.
    /// Each seat signature is checked against its committee key first.
    pub fn assemble_penalty(
        &self,
        k: u64,
        branch: BranchId,
        template: &[u8],
        seat_sigs: &[(usize, Vec<u8>)],
    ) -> Result<Vec<u8>, Error> {
        let sig_arb = self.check_penalty_template(k, branch, template)?;
        let h = self.penalty_sighash(k, branch)?;
        let mut sigs: Vec<(usize, Vec<u8>)> = seat_sigs.to_vec();
        sigs.sort_by_key(|(v, _)| *v);
        sigs.dedup_by_key(|(v, _)| *v);
        let mut chosen = Vec::new();
        for (v, s) in sigs {
            let pk = self
                .committee
                .get(v)
                .ok_or_else(|| Error::Params(format!("no committee seat {v}")))?;
            if verify(pk, &h, &s).is_ok() {
                chosen.push(s);
            }
            if chosen.len() == self.t {
                break;
            }
        }
        if chosen.len() < self.t {
            return Err(Error::Sig(format!(
                "{} valid seat signatures, need {}",
                chosen.len(),
                self.t
            )));
        }
        self.penalty_from_sigs(k, branch, &sig_arb, &chosen)
    }

    /// The remainder `R_k` of penalty `k` (10 or 50) as a stake of its own (А-34.18): output 1 of the penalty
    /// transaction, at the same P2SH (same `refund_after`, arbiter key and committee). The arbiter can still take it
    /// back after `refund_after`; it is punishable again only after a new `StakeLock` with fresh templates for this
    /// outpoint (the old templates spend the old one). `None` for `pen_100` (no remainder).
    pub fn remainder(&self, k: u64, branch: BranchId) -> Result<Option<Stake>, Error> {
        let (_, r) = penalty_amounts(self.value, k)?;
        if k == 100 || r == 0 {
            return Ok(None);
        }
        // scriptSig is not in the v5 txid, so the template's txid is the final penalty's txid.
        let raw = write(self.tx(&self.penalty_spend(k)?, &[], branch)?)?;
        Ok(Some(Stake {
            txid: txid_of(&raw, branch)?,
            vout: 1,
            value: r,
            ..self.clone()
        }))
    }

    /// Refund after `refund_after` (ES-1 §14.4): `value − fee_t` to `to_script`, arbiter alone.
    pub fn refund(
        &self,
        to_script: &[u8],
        branch: BranchId,
        arb_sk: &SecretKey,
    ) -> Result<Vec<u8>, Error> {
        self.refund_at(to_script, branch, arb_sk, self.refund_after)
    }

    /// [`Self::refund`] with another `lock_time`: only for negative tests (CLTV must refuse an earlier one).
    #[doc(hidden)]
    pub fn refund_at(
        &self,
        to_script: &[u8],
        branch: BranchId,
        arb_sk: &SecretKey,
        lock_time: u32,
    ) -> Result<Vec<u8>, Error> {
        let mut s = self.refund_spend(to_script)?;
        s.lock_time = lock_time;
        let sig = sign(arb_sk, &self.sighash(&s, branch)?);
        let mut ss = push_data(&sig);
        ss.push(OP_1);
        ss.extend(push_data(&self.redeem()?));
        write(self.tx(&s, &ss, branch)?)
    }

    /// Runs the Zcash script interpreter (P2SH + CLTV, as consensus does) on input 0 of a stake spend, with the
    /// sighash recomputed for every `script_code` the interpreter asks for. `Ok(())` = the script accepts.
    pub fn eval_input(&self, raw: &[u8], branch: BranchId) -> Result<(), Error> {
        use zcash_script::{
            interpreter::{CallbackTransactionSignatureChecker, Flags},
            script::Raw,
        };
        let tx =
            Transaction::read(raw, branch).map_err(|e| Error::Tx(format!("unreadable: {e}")))?;
        let b = tx
            .transparent_bundle()
            .ok_or_else(|| Error::Tx("no transparent bundle".into()))?;
        let [vin] = b.vin() else {
            return Err(Error::Tx("stake spend must have one input".into()));
        };
        if *vin.prevout() != OutPoint::new(self.txid, self.vout) {
            return Err(Error::Mismatch("input is not this stake".into()));
        }
        let script_sig = vin.script_sig().0 .0.clone();
        let lock_time = tx.lock_time();
        let is_final = vin.sequence() == SEQ_FINAL;
        // The sighash is over the transaction without scriptSig: rebuild the same data with an empty one.
        let outputs: Vec<(u64, Vec<u8>)> = b
            .vout()
            .iter()
            .map(|o| (o.value().into_u64(), o.script_pubkey().0 .0.clone()))
            .collect();
        let s = Spend {
            outputs,
            lock_time,
            sequence: vin.sequence(),
        };
        let calc = |sc: &zcash_script::script::Code, ht: &zcash_script::signature::HashType| {
            let all =
                zcash_script::signature::HashType::from_bits(SIGHASH_ALL as i32, true).ok()?;
            if *ht != all {
                return None;
            }
            let tx = self.tx(&s, &[], branch).ok()?;
            self.sighash_of(tx, &sc.0).ok()
        };
        let ok = Raw::from_raw_parts(script_sig, self.script_pubkey()?)
            .eval(
                Flags::P2SH | Flags::CHECKLOCKTIMEVERIFY,
                &CallbackTransactionSignatureChecker {
                    sighash: &calc,
                    lock_time: lock_time as i64,
                    is_final,
                },
            )
            .map_err(|(c, e)| Error::Mismatch(format!("script error in {c:?}: {e:?}")))?;
        if ok {
            Ok(())
        } else {
            Err(Error::Mismatch("script evaluated to false".into()))
        }
    }
}

// ---------------------------------------------------------------- court payout (appeal upheld)

/// What the court pool pays a victim out of `value` (the court output `X_100` of a `pen_100`): `owed`, capped so that
/// the fee `FEE_T` is still covered; 0 when `value ≤ FEE_T`.
pub fn court_payout_amount(value: u64, owed: u64) -> u64 {
    if value <= FEE_T {
        return 0;
    }
    owed.min(value - FEE_T)
}

impl Stake {
    /// Txid (encoding byte order) of penalty `k` of this stake under `branch`.
    ///
    /// ZIP-244: the v5 txid commits to the transparent inputs' prevouts and sequences and to the outputs, **not** to
    /// `scriptSig` (that goes only into the authorizing-data commitment / wtxid). So the txid of the pre-signed
    /// template, of the skeleton without any signature and of the final penalty broadcast with `t` seat signatures
    /// are the same: the court output `(penalty_txid, 0)` is known before the penalty is ever assembled.
    pub fn penalty_txid(&self, k: u64, branch: BranchId) -> Result<[u8; 32], Error> {
        let raw = write(self.tx(&self.penalty_spend(k)?, &[], branch)?)?;
        txid_of(&raw, branch)
    }

    /// The court-pool spend that compensates `victim_pk` from the court output of this stake's `pen_100`
    /// (`owed` capped by [`court_payout_amount`]).
    pub fn court_spend(
        &self,
        branch: BranchId,
        victim_pk: [u8; 33],
        owed: u64,
    ) -> Result<CourtSpend, Error> {
        let (x, _) = penalty_amounts(self.value, 100)?;
        let amount = court_payout_amount(x, owed);
        if amount == 0 {
            return Err(Error::Params(format!(
                "court output {x} zat cannot pay anything after the fee"
            )));
        }
        Ok(CourtSpend {
            t: self.t,
            committee: self.committee.clone(),
            pen_txid: self.penalty_txid(100, branch)?,
            pen_vout: 0,
            value: x,
            victim_pk,
            amount,
        })
    }
}

/// Compensation from the court pool (appeal upheld): input 0 = a court output (P2SH of `redeem_court`, `t`-of-`n`
/// of the committee), output 0 = `amount` to P2PKH(`victim_pk`), output 1 (only if positive) = the rest
/// `value − amount − FEE_T` back to the same court P2SH. `lock_time` 0, sequence final, transparent v5.
///
/// ```text
/// court_pay = 1 input (court output, seq 0xFFFFFFFF) → amount to P2PKH(victim), rest to P2SH(redeem_court)
/// scriptSig = OP_0 <sig_v…> (t, in seat order) <redeem_court>
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CourtSpend {
    pub t: usize,
    pub committee: Vec<[u8; 33]>,
    /// Txid (encoding byte order) of the transaction holding the court output, normally `pen_100`.
    pub pen_txid: [u8; 32],
    pub pen_vout: u32,
    /// Value of the court output, zat.
    pub value: u64,
    pub victim_pk: [u8; 33],
    /// Paid to the victim, zat; `amount + FEE_T ≤ value`.
    pub amount: u64,
}

impl CourtSpend {
    pub fn redeem(&self) -> Result<Vec<u8>, Error> {
        redeem_court(self.t, &self.committee)
    }

    pub fn court_script(&self) -> Result<Vec<u8>, Error> {
        Ok(p2sh_script(&self.redeem()?))
    }

    /// The rest that goes back to the court pool (0 = no second output).
    pub fn rest(&self) -> Result<u64, Error> {
        self.value
            .checked_sub(FEE_T)
            .and_then(|v| v.checked_sub(self.amount))
            .ok_or_else(|| {
                Error::Params(format!(
                    "court output {} zat does not cover {} zat plus the fee",
                    self.value, self.amount
                ))
            })
    }

    fn outputs(&self) -> Result<Vec<(u64, Vec<u8>)>, Error> {
        if self.amount == 0 {
            return Err(Error::Params("nothing to pay".into()));
        }
        let rest = self.rest()?;
        let mut o = vec![(self.amount, p2pkh_script(&self.victim_pk))];
        if rest > 0 {
            o.push((rest, self.court_script()?));
        }
        Ok(o)
    }

    fn prevout(&self) -> OutPoint {
        OutPoint::new(self.pen_txid, self.pen_vout)
    }

    fn tx_with(
        &self,
        outputs: &[(u64, Vec<u8>)],
        script_sig: &[u8],
        branch: BranchId,
    ) -> Result<TransactionData<Authorized>, Error> {
        let vin = vec![TxIn::<TAuthorized>::from_parts(
            self.prevout(),
            code(script_sig),
            SEQ_FINAL,
        )];
        let vout = outputs
            .iter()
            .map(|(v, spk)| Ok(TxOut::new(zat(*v)?, code(spk))))
            .collect::<Result<Vec<_>, Error>>()?;
        TransactionData::from_parts(
            TxVersion::V5,
            branch,
            0,
            BlockHeight::from_u32(0),
            Some(Bundle::from_legacy_parts(vin, vout, TAuthorized)),
            None,
            None,
            None,
        )
        .map_err(|e| Error::Tx(format!("{e:?}")))
    }

    fn sighash_of(
        &self,
        tx: TransactionData<Authorized>,
        script_code: &[u8],
    ) -> Result<[u8; 32], Error> {
        let spk = code(&self.court_script()?);
        let ctx = TransparentSigningContext::new(
            vec![(self.prevout(), TxOut::new(zat(self.value)?, spk.clone()))],
            vec![],
        );
        let pre = PrecomputedSighashData::new_zip244_with_context(tx, &(), &ctx)
            .map_err(|_| Error::Tx("ZIP-244 digests".into()))?;
        let bundle = pre
            .tx()
            .transparent_bundle()
            .ok_or_else(|| Error::Tx("no transparent bundle".into()))?;
        let sc = code(script_code);
        let input =
            SignableInput::from_parts(bundle, SighashType::ALL, 0, &sc, &spk, zat(self.value)?)
                .map_err(|e| Error::Tx(e.to_string()))?;
        let h = pre
            .signature_hash(&TxSignableInput::Transparent(input))
            .map_err(|e| Error::Tx(format!("sighash: {e:?}")))?;
        Ok(*h.as_ref())
    }

    /// ZIP-244 sighash of input 0 (`script_code = redeem_court`, `amount = value`): what each seat signs. A seat
    /// computes it from its own replay (who the victim is, how much is owed), never from a request.
    pub fn sighash(&self, branch: BranchId) -> Result<[u8; 32], Error> {
        self.sighash_of(
            self.tx_with(&self.outputs()?, &[], branch)?,
            &self.redeem()?,
        )
    }

    /// The final transaction: the first `t` valid seat signatures **in seat order** (CHECKMULTISIG matches keys in
    /// order), each checked against its committee key first.
    pub fn assemble(
        &self,
        branch: BranchId,
        seat_sigs: &[(usize, Vec<u8>)],
    ) -> Result<Vec<u8>, Error> {
        let h = self.sighash(branch)?;
        let mut sigs: Vec<(usize, Vec<u8>)> = seat_sigs.to_vec();
        sigs.sort_by_key(|(v, _)| *v);
        sigs.dedup_by_key(|(v, _)| *v);
        let mut chosen = Vec::new();
        for (v, s) in sigs {
            let pk = self
                .committee
                .get(v)
                .ok_or_else(|| Error::Params(format!("no committee seat {v}")))?;
            if verify(pk, &h, &s).is_ok() {
                chosen.push(s);
            }
            if chosen.len() == self.t {
                break;
            }
        }
        if chosen.len() < self.t {
            return Err(Error::Sig(format!(
                "{} valid seat signatures, need {}",
                chosen.len(),
                self.t
            )));
        }
        self.raw_with_sigs(branch, &chosen)
    }

    /// [`Self::assemble`] without checking the signatures: only for negative tests (the interpreter must refuse).
    #[doc(hidden)]
    pub fn raw_with_sigs(&self, branch: BranchId, sigs: &[Vec<u8>]) -> Result<Vec<u8>, Error> {
        let mut ss = vec![OP_0];
        for s in sigs {
            ss.extend(push_data(s));
        }
        ss.extend(push_data(&self.redeem()?));
        write(self.tx_with(&self.outputs()?, &ss, branch)?)
    }

    /// Runs the Zcash script interpreter (P2SH, as consensus does) on input 0, with the sighash recomputed for every
    /// `script_code` it asks for, and checks the transaction is exactly this payout (input, outputs, lock time).
    pub fn eval_input(&self, raw: &[u8], branch: BranchId) -> Result<(), Error> {
        use zcash_script::{
            interpreter::{CallbackTransactionSignatureChecker, Flags},
            script::Raw,
        };
        let tx =
            Transaction::read(raw, branch).map_err(|e| Error::Tx(format!("unreadable: {e}")))?;
        let b = tx
            .transparent_bundle()
            .ok_or_else(|| Error::Tx("no transparent bundle".into()))?;
        let [vin] = b.vin() else {
            return Err(Error::Tx("court payout must have one input".into()));
        };
        if *vin.prevout() != self.prevout() {
            return Err(Error::Mismatch("input is not this court output".into()));
        }
        let outputs: Vec<(u64, Vec<u8>)> = b
            .vout()
            .iter()
            .map(|o| (o.value().into_u64(), o.script_pubkey().0 .0.clone()))
            .collect();
        if outputs != self.outputs()? || tx.lock_time() != 0 || vin.sequence() != SEQ_FINAL {
            return Err(Error::Mismatch(
                "outputs or lock time differ from this court payout".into(),
            ));
        }
        let script_sig = vin.script_sig().0 .0.clone();
        let calc = |sc: &zcash_script::script::Code, ht: &zcash_script::signature::HashType| {
            let all =
                zcash_script::signature::HashType::from_bits(SIGHASH_ALL as i32, true).ok()?;
            if *ht != all {
                return None;
            }
            let tx = self.tx_with(&outputs, &[], branch).ok()?;
            self.sighash_of(tx, &sc.0).ok()
        };
        let ok = Raw::from_raw_parts(script_sig, self.court_script()?)
            .eval(
                Flags::P2SH | Flags::CHECKLOCKTIMEVERIFY,
                &CallbackTransactionSignatureChecker {
                    sighash: &calc,
                    lock_time: 0,
                    is_final: true,
                },
            )
            .map_err(|(c, e)| Error::Mismatch(format!("script error in {c:?}: {e:?}")))?;
        if ok {
            Ok(())
        } else {
            Err(Error::Mismatch("script evaluated to false".into()))
        }
    }
}

/// Finds output `vout` of a funding transaction and checks it pays `value` to this stake's P2SH (ES-1 §14.5).
pub fn check_funding(stake: &Stake, raw: &[u8], branch: BranchId) -> Result<(), Error> {
    let tx = Transaction::read(raw, branch).map_err(|e| Error::Tx(format!("unreadable: {e}")))?;
    check_funding_tx(stake, &tx)
}

/// [`check_funding`] on a parsed transaction (e.g. from [`crate::lwd::parse_tx`], which takes the branch from the header).
pub fn check_funding_tx(stake: &Stake, tx: &Transaction) -> Result<(), Error> {
    if <[u8; 32]>::from(tx.txid()) != stake.txid {
        return Err(Error::Mismatch("funding txid differs".into()));
    }
    let o = tx
        .transparent_bundle()
        .and_then(|b| b.vout().get(stake.vout as usize))
        .ok_or_else(|| {
            Error::Mismatch(format!(
                "funding transaction has no transparent output {}",
                stake.vout
            ))
        })?;
    if o.value().into_u64() != stake.value {
        return Err(Error::Mismatch(format!(
            "output holds {} zat, StakeLock says {}",
            o.value().into_u64(),
            stake.value
        )));
    }
    if o.script_pubkey().0 .0 != stake.script_pubkey()? {
        return Err(Error::Mismatch(
            "output is not P2SH(redeem_stake) rebuilt from StakeLock".into(),
        ));
    }
    Ok(())
}

fn write(tx: TransactionData<Authorized>) -> Result<Vec<u8>, Error> {
    let tx = tx.freeze().map_err(|e| Error::Tx(e.to_string()))?;
    let mut v = Vec::new();
    tx.write(&mut v).map_err(|e| Error::Tx(e.to_string()))?;
    Ok(v)
}

/// The transparent outputs of `tx` that pay to `script_pubkey`: `(vout, value)`.
pub fn outputs_to(tx: &Transaction, script_pubkey: &[u8]) -> Vec<(u32, u64)> {
    tx.transparent_bundle()
        .map(|b| {
            b.vout()
                .iter()
                .enumerate()
                .filter(|(_, o)| o.script_pubkey().0 .0 == script_pubkey)
                .map(|(i, o)| (i as u32, o.value().into_u64()))
                .collect()
        })
        .unwrap_or_default()
}

/// Consensus branch of the next block after the tip of `src`: the branch a penalty or refund must be signed under
/// to be valid now.
pub fn next_branch(
    src: &crate::lwd::LightwalletdSource,
    net: &crate::network::ZNet,
) -> Result<(u64, BranchId), Error> {
    let (tip, _) = src
        .latest()
        .map_err(|e| Error::Tx(format!("lightwalletd: {e}")))?;
    let next = u32::try_from(tip + 1).map_err(|_| Error::Tx("height".into()))?;
    Ok((tip, BranchId::for_height(net, BlockHeight::from_u32(next))))
}

/// А-34.17: the sighash commits to the consensus branch, so a network upgrade voids every pre-signed penalty. The
/// penalties signed under `branch` keep working until `refund_after` only if no network upgrade **known to `net`**
/// activates at or below `refund_after`. An upgrade not yet scheduled cannot be checked: then the stake must be
/// re-locked after it (ES-1 §14.5).
pub fn branch_holds_until(
    net: &crate::network::ZNet,
    branch: BranchId,
    refund_after: u32,
) -> Result<(), Error> {
    let at = BranchId::for_height(net, BlockHeight::from_u32(refund_after));
    if at != branch {
        return Err(Error::Mismatch(format!(
            "network upgrade to {at:?} activates by refund_after {refund_after}: penalties signed under {branch:?} \
             would be void before the stake unlocks"
        )));
    }
    Ok(())
}

/// Consensus branch written in a v5+ transaction header (bytes 8..12).
pub fn branch_of(raw: &[u8]) -> Result<BranchId, Error> {
    let b = raw
        .get(8..12)
        .ok_or_else(|| Error::Tx("shorter than a v5 header".into()))?;
    BranchId::try_from(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        .map_err(|_| Error::Tx("unknown consensus branch".into()))
}

/// Txid (encoding byte order) of a raw transaction.
pub fn txid_of(raw: &[u8], branch: BranchId) -> Result<[u8; 32], Error> {
    let tx = Transaction::read(raw, branch).map_err(|e| Error::Tx(format!("unreadable: {e}")))?;
    Ok(tx.txid().into())
}

fn read_push(s: &[u8]) -> Option<(Vec<u8>, usize)> {
    let op = *s.first()?;
    let (len, off) = match op {
        1..=0x4b => (op as usize, 1),
        OP_PUSHDATA1 => (*s.get(1)? as usize, 2),
        OP_PUSHDATA2 => (u16::from_le_bytes([*s.get(1)?, *s.get(2)?]) as usize, 3),
        _ => return None,
    };
    Some((s.get(off..off + len)?.to_vec(), off + len))
}

/// ECDSA over a sighash: DER, low-S, followed by SIGHASH_ALL.
pub fn sign(sk: &SecretKey, sighash: &[u8; 32]) -> Vec<u8> {
    let mut s = ecdsa::sign(Message::from_digest(*sighash), sk);
    s.normalize_s();
    let mut v = s.serialize_der().to_vec();
    v.push(SIGHASH_ALL);
    v
}

/// Verifies `sig` (DER + SIGHASH_ALL, strict DER, low-S) under the compressed key `pk`.
pub fn verify(pk: &[u8; 33], sighash: &[u8; 32], sig: &[u8]) -> Result<(), Error> {
    let (ht, der) = sig
        .split_last()
        .ok_or_else(|| Error::Sig("empty signature".into()))?;
    if *ht != SIGHASH_ALL {
        return Err(Error::Sig("hash type is not SIGHASH_ALL".into()));
    }
    let s = ecdsa::Signature::from_der(der).map_err(|_| Error::Sig("not strict DER".into()))?;
    let mut low = s;
    low.normalize_s();
    if low != s {
        return Err(Error::Sig("high-S signature".into()));
    }
    let pk = PublicKey::from_slice(pk).map_err(|_| Error::Sig("bad public key".into()))?;
    ecdsa::verify(&s, Message::from_digest(*sighash), &pk)
        .map_err(|_| Error::Sig("does not verify".into()))
}

/// Compressed public key of a secret key.
pub fn public(sk: &SecretKey) -> [u8; 33] {
    PublicKey::from_secret_key(sk).serialize()
}
