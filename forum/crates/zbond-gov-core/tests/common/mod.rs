#![allow(dead_code)]
//! Test harness: a tiny devnet driving the STF with unsigned envelopes.

use std::collections::BTreeMap;

use zbond_gov_core::ballot::{self, Choice};
use zbond_gov_core::cbor::Value;
use zbond_gov_core::group::{encode_point, gen, Scalar};
use zbond_gov_core::hash::{h, h_parts};
use zbond_gov_core::memo;
use zbond_gov_core::state::{identity_id, Committee, Member, Params};
use zbond_gov_core::stf::{self, unsigned_envelope, Envelope, FeeRef};
use zbond_gov_core::*;

#[derive(Clone)]
pub struct User {
    pub ed: [u8; 32],
    pub ml: Vec<u8>,
    pub id: [u8; 32],
}

pub fn user(name: &str) -> User {
    let ed = h("test_ed", name.as_bytes());
    let seed = h("test_ml", name.as_bytes());
    let ml: Vec<u8> = (0..2592).map(|i| seed[i % 32] ^ (i as u8)).collect();
    let id = identity_id(&ed, &ml);
    User { ed, ml, id }
}

pub fn name_key(name: &str) -> [u8; 32] {
    h("ZKF_NameKey_v1", name.as_bytes())
}

pub fn test_params() -> Params {
    Params {
        t_d: 1,
        t_v: 4,
        t_r: 3,
        snap_d: 1,
        exec_delay: 2,
        ..Params::default()
    }
}

pub struct Net {
    pub g: Genesis,
    pub st: State,
    pub cid: [u8; 32],
    ctr: u64,
    pub s: Scalar,
    pub shares: Vec<Scalar>,
    pub validators: Vec<User>,
    pub members: Vec<User>,
    pub queued_in: Vec<ZcIn>,
    pub queued_spent: Vec<([u8; 32], u16)>,
}

pub const USERS: [&str; 7] = ["alice", "bob", "carol", "dave", "eve", "frank", "grace"];

impl Net {
    /// 3 validators, committee t = 2 of 3, users from `USERS` pre-registered in genesis; `dave` banned.
    pub fn new(params: Params) -> Net {
        Self::with_committee(params, 2, 3)
    }

    pub fn with_committee(params: Params, t: u64, n: u64) -> Net {
        let validators: Vec<User> = (0..3).map(|i| user(&format!("validator{i}"))).collect();
        let members: Vec<User> = (1..=n).map(|i| user(&format!("member{i}"))).collect();
        let s = Scalar::from(0x5eed_1234u64);
        let coeffs: Vec<Scalar> = (1..t).map(|k| Scalar::from(1000 + k)).collect();
        let shares = ballot::shamir_split(&s, &coeffs, n);
        let mut ids: Vec<([u8; 32], Vec<u8>)> = vec![];
        for u in validators.iter().chain(members.iter()) {
            ids.push((u.ed, u.ml.clone()));
        }
        for n in USERS {
            let u = user(n);
            ids.push((u.ed, u.ml.clone()));
        }
        let committee = Committee {
            t,
            pk: encode_point(&(gen() * s)),
            members: members
                .iter()
                .enumerate()
                .map(|(k, u)| Member {
                    index: k as u64 + 1,
                    id: u.id,
                    pk_i: encode_point(&(gen() * shares[k])),
                })
                .collect(),
        };
        let g = Genesis::build(
            params,
            ids,
            validators.iter().map(|u| u.id).collect(),
            committee,
            vec![user("dave").id],
            "uview1test",
            "uivk1anchor",
            "zbond-devnet-test",
        )
        .expect("genesis");
        let st = State::genesis(&g);
        let cid = chain_id(&g);
        Net {
            g,
            st,
            cid,
            ctr: 0,
            s,
            shares,
            validators,
            members,
            queued_in: vec![],
            queued_spent: vec![],
        }
    }

    pub fn h(&self) -> u64 {
        self.st.height
    }

    pub fn next_txid(&mut self) -> [u8; 32] {
        self.ctr += 1;
        h("test_txid", &self.ctr.to_le_bytes())
    }

    /// Queues a treasury output for the next block; returns `(txid, idx)`.
    pub fn zc_out(&mut self, value: u64, memo_hash: Option<[u8; 32]>) -> ([u8; 32], u64) {
        let txid = self.next_txid();
        self.queued_in.push(ZcIn {
            txid,
            action_idx: 0,
            height: 0,
            value,
            memo_hash,
        });
        (txid, 0)
    }

    pub fn fund_treasury(&mut self, value: u64) {
        self.zc_out(value, None);
    }

    /// Queues a fee payment output with the right memo; returns its FeeRef.
    pub fn fee(&mut self, author: &[u8; 32], typ: u16, ctx: &[u8; 32], value: u64) -> FeeRef {
        let nonce = self.next_txid();
        let m = memo::fee_pay(&self.cid, author, typ, ctx, &nonce);
        let (txid, idx) = self.zc_out(value, Some(m));
        FeeRef {
            txid,
            action_idx: idx,
            nonce,
        }
    }

    /// Produces the next block with queued Zcash data and the given messages.
    pub fn block(&mut self, msgs: Vec<Vec<u8>>) -> Vec<Result<[u8; 32], u16>> {
        let height = self.st.height + 1;
        let zc_tip = 1000 + height;
        let mut zc_in: Vec<ZcIn> = std::mem::take(&mut self.queued_in);
        for z in zc_in.iter_mut() {
            z.height = zc_tip - self.g.params.zc_conf;
        }
        zc_in.sort_by_key(|z| stf::zk(&z.txid, z.action_idx as u16));
        let mut spent = std::mem::take(&mut self.queued_spent);
        spent.sort_by_key(|(t, i)| stf::zk(t, *i));
        let prev = self.st.prev_hash;
        begin_block(&mut self.st, &self.g, height, prev, zc_tip, &zc_in, &spent)
            .expect("begin_block");
        let out = msgs
            .iter()
            .map(|m| apply_msg(&mut self.st, &self.g, m))
            .collect();
        finish_block(&mut self.st);
        out
    }

    /// One message in its own block; returns the result.
    pub fn one(&mut self, m: Vec<u8>) -> Result<[u8; 32], u16> {
        self.block(vec![m]).pop().unwrap()
    }

    pub fn until(&mut self, h: u64) {
        while self.st.height + 1 < h {
            self.block(vec![]);
        }
    }

    pub fn env(&self, typ: u64, author: &[u8; 32], body: Value) -> Vec<u8> {
        unsigned_envelope(typ, *author, body).to_cbor()
    }

    pub fn msg_id_of(&self, env: &[u8]) -> [u8; 32] {
        Envelope::from_cbor(env).unwrap().msg_id(&self.cid)
    }

    // ---- message builders ----

    pub fn name_commit(&self, who: &User, name: &str, salt: [u8; 32]) -> Vec<u8> {
        let c = h_parts(
            "ZKF_NameCommit",
            &[&self.cid, &name_key(name), &who.id, &salt],
        );
        self.env(
            stf::T_NAME_COMMIT,
            &who.id,
            Value::umap(vec![(0, Value::bytes(&c))]),
        )
    }

    pub fn name_reveal(&self, who: &User, name: &str, salt: [u8; 32], commit: [u8; 32]) -> Vec<u8> {
        self.env(
            stf::T_NAME_REVEAL,
            &who.id,
            Value::umap(vec![
                (0, Value::text(name)),
                (1, Value::bytes(&salt)),
                (2, Value::bytes(&commit)),
            ]),
        )
    }

    /// Commit + reveal nicks for the given users (`name` = user name); 2 blocks.
    pub fn nicks(&mut self, names: &[&str]) {
        let commits: Vec<Vec<u8>> = names
            .iter()
            .map(|n| self.name_commit(&user(n), n, [7; 32]))
            .collect();
        let ids: Vec<[u8; 32]> = self
            .block(commits)
            .into_iter()
            .map(|r| r.expect("commit"))
            .collect();
        let reveals: Vec<Vec<u8>> = names
            .iter()
            .zip(ids)
            .map(|(n, id)| self.name_reveal(&user(n), n, [7; 32], id))
            .collect();
        for r in self.block(reveals) {
            r.expect("reveal");
        }
    }

    pub fn proposal_body(
        &self,
        amount: u64,
        to: &[u8],
        method: u64,
        fee: Option<&FeeRef>,
    ) -> Value {
        let mut e = vec![
            (
                0,
                Value::Array(vec![Value::Uint(6), Value::Uint(amount), Value::bytes(to)]),
            ),
            (1, Value::text("Fund the demo")),
            (2, Value::text("Pay for a devnet server.")),
            (3, Value::Uint(self.g.params.b_p)),
            (4, Value::Uint(method)),
        ];
        if let Some(f) = fee {
            e.push((5, f.to_value()));
        }
        Value::umap(e)
    }

    /// Proposal paid with a fresh fee output (queued into the same block).
    pub fn propose(&mut self, who: &str, amount: u64, method: u64) -> Result<[u8; 32], u16> {
        let u = user(who);
        let f = self.fee(&u.id, 0x0030, &[0; 32], self.g.params.b_p);
        let b = self.proposal_body(amount, b"u1recipient", method, Some(&f));
        let m = self.env(stf::T_PROPOSAL, &u.id, b);
        self.one(m)
    }

    pub fn vote_commit_c(
        &self,
        pid: &[u8; 32],
        name: &str,
        choice: u64,
        salt: [u8; 32],
    ) -> [u8; 32] {
        h_parts(
            "ZKF_VoteCmt_v1",
            &[
                &self.cid,
                pid,
                &name_key(name),
                &choice.to_le_bytes(),
                &salt,
            ],
        )
    }

    pub fn vote_commit(
        &self,
        who: &User,
        name: &str,
        pid: &[u8; 32],
        choice: u64,
        salt: [u8; 32],
        fee: Option<&FeeRef>,
    ) -> Vec<u8> {
        let c = self.vote_commit_c(pid, name, choice, salt);
        let mut e = vec![
            (0, Value::bytes(pid)),
            (1, Value::bytes(&c)),
            (2, Value::bytes(&name_key(name))),
        ];
        if let Some(f) = fee {
            e.push((3, f.to_value()));
        }
        self.env(stf::T_VOTE_COMMIT, &who.id, Value::umap(e))
    }

    /// Vote commit by `name` (own nick) with a fresh fee output.
    pub fn vote1(&mut self, name: &str, pid: &[u8; 32], choice: u64) -> Vec<u8> {
        let u = user(name);
        let f = self.fee(&u.id, 0x0033, pid, self.g.params.f_v);
        self.vote_commit(&u, name, pid, choice, [choice as u8 + 1; 32], Some(&f))
    }

    pub fn vote_reveal(
        &self,
        who: &User,
        name: &str,
        pid: &[u8; 32],
        choice: u64,
        salt: [u8; 32],
    ) -> Vec<u8> {
        self.env(
            stf::T_VOTE_REVEAL,
            &who.id,
            Value::umap(vec![
                (0, Value::bytes(pid)),
                (1, Value::Uint(choice)),
                (2, Value::bytes(&salt)),
                (3, Value::bytes(&name_key(name))),
            ]),
        )
    }

    pub fn reveal1(&self, name: &str, pid: &[u8; 32], choice: u64) -> Vec<u8> {
        self.vote_reveal(&user(name), name, pid, choice, [choice as u8 + 1; 32])
    }

    pub fn vote_enc_body(
        &self,
        pid: &[u8; 32],
        name: &str,
        b: &ballot::EncBallot,
        fee: Option<&FeeRef>,
    ) -> Value {
        let mut e = vec![
            (0, Value::bytes(pid)),
            (1, Value::bytes(&name_key(name))),
            (
                2,
                Value::Array(b.ct.iter().map(|x| Value::bytes(x)).collect()),
            ),
            (3, Value::bytes(&b.proof)),
        ];
        if let Some(f) = fee {
            e.push((4, f.to_value()));
        }
        Value::umap(e)
    }

    /// Encrypted vote by `name`; `pay` = attach a fresh fee output.
    pub fn vote3(&mut self, name: &str, pid: &[u8; 32], choice: Choice, pay: bool) -> Vec<u8> {
        let u = user(name);
        let b = ballot::make_ballot_rand(
            self.g.committee_pk(),
            &self.cid,
            pid,
            &name_key(name),
            choice,
        );
        let f = if pay {
            Some(self.fee(&u.id, 0x0036, pid, self.g.params.f_v))
        } else {
            None
        };
        let body = self.vote_enc_body(pid, name, &b, f.as_ref());
        self.env(stf::T_VOTE_ENC, &u.id, body)
    }

    pub fn tally_share(&self, member: u64, pid: &[u8; 32]) -> Vec<u8> {
        let (sa_y, sa_n) = stf::proposal_sums(&self.st, pid).expect("method 3");
        let (d, pf) = ballot::tally_share_rand(
            &self.cid,
            pid,
            member,
            &self.shares[member as usize - 1],
            &sa_y,
            &sa_n,
        );
        self.tally_share_raw(&self.members[member as usize - 1].id, member, pid, d, &pf)
    }

    pub fn tally_share_raw(
        &self,
        author: &[u8; 32],
        member: u64,
        pid: &[u8; 32],
        d: [[u8; 32]; 2],
        pf: &[u8],
    ) -> Vec<u8> {
        self.env(
            stf::T_TALLY_SHARE,
            author,
            Value::umap(vec![
                (0, Value::bytes(pid)),
                (1, Value::Uint(member)),
                (
                    2,
                    Value::Array(vec![Value::bytes(&d[0]), Value::bytes(&d[1])]),
                ),
                (3, Value::bytes(pf)),
            ]),
        )
    }

    pub fn confirm(&self, seat: u64, author: &[u8; 32], pid: &[u8; 32]) -> Vec<u8> {
        self.env(
            stf::T_VALIDATOR_CONFIRM,
            author,
            Value::umap(vec![(0, Value::bytes(pid)), (1, Value::Uint(seat))]),
        )
    }

    pub fn spend_executed(
        &self,
        author: &[u8; 32],
        pid: &[u8; 32],
        txid: [u8; 32],
        idx: u64,
    ) -> Vec<u8> {
        self.env(
            stf::T_SPEND_EXECUTED,
            author,
            Value::umap(vec![
                (0, Value::bytes(pid)),
                (1, Value::Array(vec![Value::bytes(&txid), Value::Uint(idx)])),
            ]),
        )
    }

    pub fn balance(&self, name: &str) -> u64 {
        self.st.balances.get(&user(name).id).copied().unwrap_or(0)
    }
}

pub fn map_of(v: &[(u64, Value)]) -> BTreeMap<u64, Value> {
    v.iter().cloned().collect()
}
