//! Client side: transport to the node ([`Api`]: HTTP or in-process), envelope signing, fee payment
//! through the mock Zcash wallet, and waiting helpers.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{json, Value as J};
use zbond_gov_core::cbor::Value;
use zbond_gov_core::memo;
use zbond_gov_core::sig::HybridKey;
use zbond_gov_core::state::MsgId;
use zbond_gov_core::stf::{unsigned_envelope, FeeRef};

use crate::http::{self, Request};
use crate::node::Node;
use crate::util::{code_name, hex32, parse_hex32};

pub trait Api {
    fn call(&self, method: &str, path: &str, body: Option<&J>) -> Result<J, String>;
    /// Let the chain progress a little (HTTP: sleep one poll interval; in-process: produce a block).
    fn idle(&self);
    /// How many `idle` calls a wait may take before giving up.
    fn max_idles(&self) -> u64 {
        2_000
    }
}

pub struct HttpApi {
    pub url: String,
    pub poll: Duration,
}

impl Api for HttpApi {
    fn call(&self, method: &str, path: &str, body: Option<&J>) -> Result<J, String> {
        http::call(&self.url, method, path, body)
    }
    fn idle(&self) {
        std::thread::sleep(self.poll);
    }
}

/// In-process transport over the same router as the HTTP server; `idle` produces one block, so
/// flows are deterministic and need no sockets or timers.
pub struct InProc {
    pub node: Arc<Mutex<Node>>,
}

impl Api for InProc {
    fn call(&self, method: &str, path: &str, body: Option<&J>) -> Result<J, String> {
        let (p, qs) = path.split_once('?').unwrap_or((path, ""));
        let query = qs
            .split('&')
            .filter(|s| !s.is_empty())
            .map(|kv| {
                let (k, v) = kv.split_once('=').unwrap_or((kv, ""));
                (k.to_string(), v.to_string())
            })
            .collect();
        let req = Request {
            method: method.into(),
            path: p.into(),
            query,
            body: body.cloned().unwrap_or(J::Null),
        };
        let (code, j) = crate::api::handle(&self.node, &req);
        if !(200..300).contains(&code) {
            return Err(format!(
                "HTTP {code}: {}",
                j["error"].as_str().unwrap_or("")
            ));
        }
        Ok(j)
    }
    fn idle(&self) {
        self.node
            .lock()
            .unwrap()
            .produce_block()
            .expect("produce_block");
    }
    fn max_idles(&self) -> u64 {
        200
    }
}

pub fn random32() -> [u8; 32] {
    let mut b = [0u8; 32];
    getrandom::getrandom(&mut b).expect("OS randomness");
    b
}

/// Signed envelope (hybrid signature, spec §4.1).
pub fn signed_env(key: &HybridKey, cid: &[u8; 32], typ: u64, body: Value) -> Vec<u8> {
    let mut env = unsigned_envelope(typ, key.id(), body);
    key.sign(cid, &mut env);
    env.to_cbor()
}

pub fn status(api: &dyn Api) -> Result<J, String> {
    api.call("GET", "/status", None)
}

/// Polls `/status` until `pred` holds (calling `idle` in between).
pub fn wait_status(
    api: &dyn Api,
    what: &str,
    mut pred: impl FnMut(&J) -> Result<bool, String>,
) -> Result<J, String> {
    for _ in 0..=api.max_idles() {
        let s = status(api)?;
        if pred(&s)? {
            return Ok(s);
        }
        api.idle();
    }
    Err(format!("timeout waiting for {what}"))
}

/// Waits until the next block will have height ≥ `h` (i.e. current height ≥ h − 1).
pub fn wait_next_height(api: &dyn Api, h: u64) -> Result<J, String> {
    wait_status(api, &format!("height {h}"), |s| {
        Ok(s["height"].as_u64().unwrap_or(0) + 1 >= h)
    })
}

/// Submits an envelope and waits for inclusion; rejection → `Err` with the code name.
pub fn submit_wait(api: &dyn Api, env: &[u8]) -> Result<(MsgId, u64), String> {
    let r = api.call("POST", "/submit", Some(&json!({"env": hex::encode(env)})))?;
    let id = parse_hex32(r["msg_id"].as_str().ok_or("msg_id")?)?;
    for _ in 0..=api.max_idles() {
        let m = api.call("GET", &format!("/msg?id={}", hex32(&id)), None)?;
        match m["status"].as_str() {
            Some("included") => return Ok((id, m["height"].as_u64().unwrap_or(0))),
            Some("rejected") => {
                let c = m["code"].as_u64().unwrap_or(0) as u16;
                return Err(format!(
                    "message {} rejected: {} (0x{c:04X})",
                    &hex32(&id)[..16],
                    code_name(c)
                ));
            }
            _ => api.idle(),
        }
    }
    Err("timeout waiting for inclusion".into())
}

/// Pays `value` into the treasury from the (mock) wallet with the `FeePay` memo (§4.3) and waits
/// until the output is in the devnet state. Returns the `FeeRef` for the message body.
pub fn pay_fee(
    api: &dyn Api,
    cid: &[u8; 32],
    author: &[u8; 32],
    msg_type: u16,
    ctx: &[u8; 32],
    value: u64,
) -> Result<FeeRef, String> {
    let nonce = random32();
    let m = memo::fee_pay(cid, author, msg_type, ctx, &nonce);
    let r = api.call(
        "POST",
        "/zc/pay",
        Some(&json!({"value": value, "memo_hash": hex32(&m)})),
    )?;
    let txid = parse_hex32(r["txid"].as_str().ok_or("txid")?)?;
    let idx = r["action_idx"].as_u64().ok_or("action_idx")?;
    wait_output(api, &txid, idx)?;
    Ok(FeeRef {
        txid,
        action_idx: idx,
        nonce,
    })
}

/// Waits until a treasury output is ingested into `State.zc_pool` (after `zc_conf` confirmations).
pub fn wait_output(api: &dyn Api, txid: &[u8; 32], idx: u64) -> Result<(), String> {
    let zk = zbond_gov_core::stf::zk(txid, idx as u16);
    for _ in 0..=api.max_idles() {
        let r = api.call("GET", &format!("/zc/in-state?zk={}", hex::encode(zk)), None)?;
        if r["in_state"].as_bool() == Some(true) {
            return Ok(());
        }
        api.idle();
    }
    Err("timeout waiting for the Zcash output to be confirmed".into())
}

pub fn find_proposal(s: &J, pid: &str) -> Result<J, String> {
    s["proposals"]
        .as_array()
        .and_then(|a| a.iter().find(|p| p["id"].as_str() == Some(pid)))
        .cloned()
        .ok_or_else(|| format!("proposal {pid} not found"))
}

pub fn find_pending(s: &J, pid: &str) -> Option<J> {
    s["pending"]
        .as_array()
        .and_then(|a| a.iter().find(|p| p["proposal"].as_str() == Some(pid)))
        .cloned()
}
