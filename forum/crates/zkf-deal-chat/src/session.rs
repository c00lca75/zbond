//! Session keys (§3), messages and envelopes (§4), transcript anchors (§5), session persistence.

use crate::cbor::{self, Value};
use crate::error::*;
use crate::keys::{HybridSig, Party, SigKeys, HYBRID_SIG_LEN, MLDSA_PK_LEN};
use crate::prim::{
    aead_open, aead_seal, blake3_32, class_len, ct_eq, h, kdf, kdf48, key_commit, mac, pad,
    pick_class, unpad,
};
use zeroize::Zeroizing;

/// Envelope header: `0x01 ‖ tag (16) ‖ [class] (1) ‖ kc (32)`.
pub const ENV_HDR_LEN: usize = 1 + 16 + 1 + 32;
/// AEAD overhead plus raw hybrid signature: `4691 + 16`.
pub const ENV_CT_EXTRA: usize = HYBRID_SIG_LEN + 16;
/// Receive window: tags for `i ∈ [n_p, n_p + 64)`.
pub const WINDOW: u64 = 64;
/// Largest `body_map` that fits class 4.
pub const MAX_BODY_MAP: usize = 16383;
/// Buffered (GAP) envelopes: at most this many candidates per index and in total.
pub const PENDING_PER_INDEX: usize = 4;
pub const PENDING_MAX: usize = 256;

pub type Head = [u8; 48];

// ---------------------------------------------------------------------------------------------
// §3 key schedule

/// `chain_d = MAC(MAC(k_root, "dir" ‖ [d]), "dev" ‖ LE32(dev))`, `dev = 0` in this slice.
pub fn chain_key(k_root: &[u8; 32], d: u8) -> [u8; 32] {
    let dir = Zeroizing::new(mac(k_root, &[b"dir", &[d]]));
    mac(&dir, &[b"dev", &0u32.to_le_bytes()])
}

/// `mk_{d,i} = KDF("ZKF v1 deal msg", chain_d ‖ deal32 ‖ LE64(i))`.
pub fn msg_key(chain: &[u8; 32], deal32: &[u8; 32], i: u64) -> [u8; 32] {
    kdf("ZKF v1 deal msg", &[chain, deal32, &i.to_le_bytes()])
}

/// `MAC(chain_d, "tag")`: the per-direction tag key.
fn tag_key(chain: &[u8; 32]) -> [u8; 32] {
    mac(chain, &[b"tag"])
}

fn tag_from_key(tk: &[u8; 32], i: u64) -> [u8; 16] {
    let full = mac(tk, &[b"ZKF tag", &i.to_le_bytes()]);
    let mut t = [0u8; 16];
    t.copy_from_slice(&full[..16]);
    t
}

/// `tag_{d,i} = MAC(MAC(chain_d, "tag"), "ZKF tag" ‖ LE64(i))[0..16]`.
pub fn msg_tag(chain: &[u8; 32], i: u64) -> [u8; 16] {
    tag_from_key(&tag_key(chain), i)
}

/// `h_{d,0} = KDF48("ZKF v1 deal transcript init", deal32 ‖ [d])`.
pub fn head_init(deal32: &[u8; 32], d: u8) -> Head {
    kdf48("ZKF v1 deal transcript init", &[deal32, &[d]])
}

/// `h_{d,i+1} = KDF48("ZKF v1 deal transcript", h_{d,i} ‖ BLAKE3(env_{d,i}))`.
pub fn head_next(h: &Head, env: &[u8]) -> Head {
    kdf48("ZKF v1 deal transcript", &[h, &blake3_32(env)])
}

/// `head = KDF48("ZKF v1 deal anchor head", deal32 ‖ LE64(n_0) ‖ h_{0,n_0} ‖ LE64(n_1) ‖ h_{1,n_1})`.
pub fn anchor_head(deal32: &[u8; 32], n0: u64, h0: &Head, n1: u64, h1: &Head) -> Head {
    kdf48(
        "ZKF v1 deal anchor head",
        &[deal32, &n0.to_le_bytes(), h0, &n1.to_le_bytes(), h1],
    )
}

/// `a_msg = H("ZKF_DcAnchor_v1", chain_id ‖ deal32 ‖ LE64(k) ‖ head)`.
pub fn anchor_msg(chain_id: &[u8; 32], deal32: &[u8; 32], k: u64, head: &Head) -> [u8; 32] {
    h(
        "ZKF_DcAnchor_v1",
        &[chain_id, deal32, &k.to_le_bytes(), head],
    )
}

pub(crate) fn msg_sig_digest(chain_id: &[u8; 32], body_map: &[u8]) -> [u8; 32] {
    h("ZKF_DcMsgSig_v1", &[chain_id, &blake3_32(body_map)])
}

// ---------------------------------------------------------------------------------------------
// §4 envelope parsing shared by the receiver and the juror

pub(crate) struct EnvHdr<'a> {
    pub tag: [u8; 16],
    pub class: u8,
    pub kc: [u8; 32],
    pub ct: &'a [u8],
}

/// Could these bytes be an envelope at all (§4.4 step 1)? Junk is told apart without any key (А-59).
pub fn is_envelope(env: &[u8]) -> bool {
    parse_env(env).is_ok()
}

/// §4.4 step 1.
pub(crate) fn parse_env(env: &[u8]) -> Result<EnvHdr<'_>> {
    if env.len() < ENV_HDR_LEN || env[0] != 0x01 {
        return err(E_DC_FORMAT);
    }
    let class = env[17];
    let Some(c) = class_len(class) else {
        return err(E_DC_FORMAT);
    };
    let ct = &env[ENV_HDR_LEN..];
    if ct.len() != c + ENV_CT_EXTRA {
        return err(E_DC_FORMAT);
    }
    let mut tag = [0u8; 16];
    tag.copy_from_slice(&env[1..17]);
    let mut kc = [0u8; 32];
    kc.copy_from_slice(&env[18..50]);
    Ok(EnvHdr { tag, class, kc, ct })
}

/// `ad = "ZKF-DC1" ‖ 0x01 ‖ tag ‖ [class] ‖ kc` — the envelope header prefixed by the label.
fn env_ad(env_hdr: &[u8]) -> Vec<u8> {
    let mut ad = Vec::with_capacity(7 + ENV_HDR_LEN);
    ad.extend_from_slice(b"ZKF-DC1");
    ad.extend_from_slice(&env_hdr[..ENV_HDR_LEN]);
    ad
}

/// Decoded plaintext of a message (§4.2).
#[derive(Clone, Debug)]
pub(crate) struct Body {
    pub deal32: [u8; 32],
    pub d: u64,
    pub dev: u64,
    pub i: u64,
    pub prev: Head,
    pub ack_n: u64,
    pub ack_h: Head,
    pub kind: u64,
    pub time: u64,
    pub body: Vec<u8>,
    pub map_bytes: Vec<u8>,
    pub sig: HybridSig,
}

/// §4.4 steps 3 (AEAD part) and 4: decrypt, unpad, decode `body_map` (keys 0..8 with proper types).
pub(crate) fn open_body(mk: &[u8; 32], env: &[u8], hdr: &EnvHdr<'_>) -> Result<Body> {
    let pt = Zeroizing::new(aead_open(mk, &env_ad(env), hdr.ct)?);
    let c = class_len(hdr.class).unwrap_or(0);
    if pt.len() != c + HYBRID_SIG_LEN {
        return err(E_DC_FORMAT);
    }
    let map_bytes = unpad(&pt[..c])?.to_vec();
    let sig = HybridSig::from_raw(&pt[c..]).ok_or(DcError::new(E_DC_FORMAT))?;
    let v = cbor::decode(&map_bytes)?;
    let f = cbor::umap_fields(&v, &[0, 1, 2, 3, 4, 5, 6, 7, 8], &[])?;
    let fmt = || DcError::new(E_DC_FORMAT);
    let ack = f[&5].as_array().filter(|a| a.len() == 2).ok_or_else(fmt)?;
    Ok(Body {
        deal32: f[&0].as_bytes_n::<32>().ok_or_else(fmt)?,
        d: f[&1].as_uint().ok_or_else(fmt)?,
        dev: f[&2].as_uint().ok_or_else(fmt)?,
        i: f[&3].as_uint().ok_or_else(fmt)?,
        prev: f[&4].as_bytes_n::<48>().ok_or_else(fmt)?,
        ack_n: ack[0].as_uint().ok_or_else(fmt)?,
        ack_h: ack[1].as_bytes_n::<48>().ok_or_else(fmt)?,
        kind: f[&6].as_uint().ok_or_else(fmt)?,
        time: f[&7].as_uint().ok_or_else(fmt)?,
        body: f[&8].as_bytes().ok_or_else(fmt)?.to_vec(),
        map_bytes,
        sig,
    })
}

/// §4.4 step 5.
pub(crate) fn check_bind(b: &Body, deal32: &[u8; 32], d: u8, i: u64) -> Result<()> {
    if b.deal32 != *deal32 || b.d != d as u64 || b.dev != 0 || b.i != i {
        return err(E_DC_BIND);
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// §5 anchors

#[derive(Clone, Debug)]
pub(crate) struct ParsedAnchor {
    pub deal32: [u8; 32],
    pub k: u64,
    pub n: [u64; 2],
    pub head: Head,
    pub sigs: [Option<HybridSig>; 2],
}

impl ParsedAnchor {
    pub fn to_value(&self) -> Value {
        let s = |x: &Option<HybridSig>| x.as_ref().map(HybridSig::to_value).unwrap_or(Value::Null);
        Value::umap(vec![
            (0, Value::bytes(&self.deal32)),
            (1, Value::Uint(self.k)),
            (2, Value::Uint(self.n[0])),
            (3, Value::Uint(self.n[1])),
            (4, Value::bytes(&self.head)),
            (5, Value::Array(vec![s(&self.sigs[0]), s(&self.sigs[1])])),
        ])
    }
    pub fn encode(&self) -> Vec<u8> {
        cbor::encode(&self.to_value())
    }
    pub fn from_value(v: &Value) -> Result<ParsedAnchor> {
        let f = cbor::umap_fields(v, &[0, 1, 2, 3, 4, 5], &[])?;
        let fmt = || DcError::new(E_DC_FORMAT);
        let sa = f[&5].as_array().filter(|a| a.len() == 2).ok_or_else(fmt)?;
        let sig = |x: &Value| -> Result<Option<HybridSig>> {
            match x {
                Value::Null => Ok(None),
                other => Ok(Some(HybridSig::from_value(other).ok_or_else(fmt)?)),
            }
        };
        Ok(ParsedAnchor {
            deal32: f[&0].as_bytes_n::<32>().ok_or_else(fmt)?,
            k: f[&1].as_uint().ok_or_else(fmt)?,
            n: [
                f[&2].as_uint().ok_or_else(fmt)?,
                f[&3].as_uint().ok_or_else(fmt)?,
            ],
            head: f[&4].as_bytes_n::<48>().ok_or_else(fmt)?,
            sigs: [sig(&sa[0])?, sig(&sa[1])?],
        })
    }
    pub fn decode(bytes: &[u8]) -> Result<ParsedAnchor> {
        Self::from_value(&cbor::decode(bytes)?)
    }
}

/// Reads an anchor (proposal or fully signed) without checking it: for display in a confirmation
/// window before [`Session::anchor_cosign`] checks it against the session. Returns (k, n0, n1) and the head.
pub fn anchor_info(bytes: &[u8]) -> Result<(AnchorInfo, Head)> {
    let a = ParsedAnchor::decode(bytes)?;
    Ok((
        AnchorInfo {
            k: a.k,
            n0: a.n[0],
            n1: a.n[1],
        },
        a.head,
    ))
}

/// Anchor state stored in the session (last fully signed anchor).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AnchorInfo {
    pub k: u64,
    pub n0: u64,
    pub n1: u64,
}

// ---------------------------------------------------------------------------------------------
// Session

/// A message handed to the application.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Delivered {
    pub i: u64,
    pub kind: u64,
    pub time: u64,
    pub body: Vec<u8>,
}

/// Result of [`Session::receive`]: messages accepted in order (the received one plus released
/// buffered successors) and buffered successors dropped on release (§4.4 step 11).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Received {
    pub delivered: Vec<Delivered>,
    pub dropped: Vec<(u64, DcError)>,
}

/// A deal chat session. `Clone` copies the full state (used e.g. to model a forked device in tests).
///
/// **Contains secrets** (`k_root`, from which every message key of the deal is derived); see
/// [`Session::to_bytes`].
#[derive(Clone)]
pub struct Session {
    pub(crate) chain_id: [u8; 32],
    pub(crate) deal32: [u8; 32],
    pub(crate) role: u8,
    k_root: Zeroizing<[u8; 32]>,
    chain: [Zeroizing<[u8; 32]>; 2],
    tag_keys: [Zeroizing<[u8; 32]>; 2],
    /// Signing keys by role (0 buyer, 1 seller).
    pub(crate) keys: [SigKeys; 2],
    /// Full envelopes by direction (own and peer).
    pub(crate) envs: [Vec<Vec<u8>>; 2],
    /// `h_{d,0..=n_d}`.
    pub(crate) heads: [Vec<Head>; 2],
    /// Buffered (GAP) peer envelopes with their index.
    pending: Vec<(u64, Vec<u8>)>,
    /// Last fully signed anchor (canonical bytes) and its parsed form.
    pub(crate) anchor: Option<(Vec<u8>, ParsedAnchor)>,
}

impl core::fmt::Debug for Session {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Session")
            .field("deal32", &self.deal32)
            .field("role", &self.role)
            .field("n", &self.counts())
            .field("pending", &self.pending.len())
            .field("anchor_k", &self.anchor.as_ref().map(|a| a.1.k))
            .finish_non_exhaustive()
    }
}

impl Session {
    pub(crate) fn new(
        chain_id: [u8; 32],
        deal32: [u8; 32],
        role: u8,
        k_root: [u8; 32],
        keys: [SigKeys; 2],
    ) -> Session {
        let k_root = Zeroizing::new(k_root);
        let c0 = Zeroizing::new(chain_key(&k_root, 0));
        let c1 = Zeroizing::new(chain_key(&k_root, 1));
        let tag_keys = [Zeroizing::new(tag_key(&c0)), Zeroizing::new(tag_key(&c1))];
        Session {
            chain_id,
            deal32,
            role,
            k_root,
            chain: [c0, c1],
            tag_keys,
            keys,
            envs: [Vec::new(), Vec::new()],
            heads: [vec![head_init(&deal32, 0)], vec![head_init(&deal32, 1)]],
            pending: Vec::new(),
            anchor: None,
        }
    }

    pub fn deal32(&self) -> &[u8; 32] {
        &self.deal32
    }
    pub fn chain_id(&self) -> &[u8; 32] {
        &self.chain_id
    }
    pub fn role(&self) -> u8 {
        self.role
    }
    /// The session root key (secret).
    pub fn k_root(&self) -> &[u8; 32] {
        &self.k_root
    }
    fn peer(&self) -> u8 {
        1 - self.role
    }
    fn n(&self, d: u8) -> u64 {
        self.envs[d as usize].len() as u64
    }
    pub fn counts(&self) -> (u64, u64) {
        (self.n(0), self.n(1))
    }
    /// `(n_0, n_1, h_{0,n_0}, h_{1,n_1})`.
    pub fn heads(&self) -> (u64, u64, Head, Head) {
        (self.n(0), self.n(1), *self.head(0), *self.head(1))
    }
    fn head(&self, d: u8) -> &Head {
        let v = &self.heads[d as usize];
        &v[v.len() - 1]
    }
    /// Envelopes of direction `d` in order.
    pub fn envelopes(&self, d: u8) -> &[Vec<u8>] {
        &self.envs[(d & 1) as usize]
    }
    pub fn pending_len(&self) -> usize {
        self.pending.len()
    }
    pub fn last_anchor(&self) -> Option<AnchorInfo> {
        self.anchor.as_ref().map(|(_, a)| AnchorInfo {
            k: a.k,
            n0: a.n[0],
            n1: a.n[1],
        })
    }
    /// Canonical bytes of the last fully signed anchor.
    pub fn last_anchor_bytes(&self) -> Option<&[u8]> {
        self.anchor.as_ref().map(|(b, _)| b.as_slice())
    }
    pub(crate) fn msg_key(&self, d: u8, i: u64) -> Zeroizing<[u8; 32]> {
        Zeroizing::new(msg_key(&self.chain[d as usize], &self.deal32, i))
    }

    fn check_me(&self, me: &Party) -> Result<()> {
        if me.public().sig != self.keys[self.role as usize] {
            return err(E_DC_PEER);
        }
        Ok(())
    }

    // ---------------- §4 send

    /// Builds the next envelope of my direction and records it. Fails with `E_DC_TOO_LONG` if
    /// `body_map` exceeds 16 383 bytes; a failed send changes nothing.
    pub fn send(&mut self, me: &Party, kind: u64, time: u64, body: &[u8]) -> Result<Vec<u8>> {
        self.send_min(me, kind, time, body, 1)
    }

    /// [`Self::send`] padded to at least class `min_class`. A receiver accepts any class the body fits (§4 does not
    /// require the smallest), so a sender may pad more: with `min_class = 2` a short text and the safe's protocol
    /// messages look the same on the relay (А-54.6). Vectors use `send` (smallest class).
    pub fn send_min(
        &mut self,
        me: &Party,
        kind: u64,
        time: u64,
        body: &[u8],
        min_class: u8,
    ) -> Result<Vec<u8>> {
        self.check_me(me)?;
        let d = self.role;
        let p = self.peer();
        let i = self.n(d);
        let n_peer = self.n(p);
        let map = Value::umap(vec![
            (0, Value::bytes(&self.deal32)),
            (1, Value::Uint(d as u64)),
            (2, Value::Uint(0)),
            (3, Value::Uint(i)),
            (4, Value::bytes(self.head(d))),
            (
                5,
                Value::Array(vec![Value::Uint(n_peer), Value::bytes(self.head(p))]),
            ),
            (6, Value::Uint(kind)),
            (7, Value::Uint(time)),
            (8, Value::bytes(body)),
        ]);
        let body_map = cbor::encode(&map);
        if body_map.len() > MAX_BODY_MAP {
            return err(E_DC_TOO_LONG);
        }
        let class = pick_class(body_map.len())?.max(min_class);
        let sig = me.sign(&msg_sig_digest(&self.chain_id, &body_map));
        let mut pt = Zeroizing::new(pad(&body_map, class)?);
        pt.extend_from_slice(&sig.to_raw());
        let mk = self.msg_key(d, i);
        let tag = tag_from_key(&self.tag_keys[d as usize], i);
        let kc = key_commit(&mk);
        let mut env = Vec::with_capacity(ENV_HDR_LEN + pt.len() + 16);
        env.push(0x01);
        env.extend_from_slice(&tag);
        env.push(class);
        env.extend_from_slice(&kc);
        let ct = aead_seal(&mk, &env_ad(&env), &pt);
        env.extend_from_slice(&ct);
        let nh = head_next(self.head(d), &env);
        self.heads[d as usize].push(nh);
        self.envs[d as usize].push(env.clone());
        Ok(env)
    }

    // ---------------- §4.4 receive

    /// Steps 1–5: returns the index and decoded body.
    fn check_pre(&self, env: &[u8]) -> Result<(u64, Body)> {
        let p = self.peer();
        let hdr = parse_env(env)?;
        if self.envs[p as usize].iter().any(|e| e[1..17] == hdr.tag) {
            return err(E_DC_REPLAY);
        }
        let n_p = self.n(p);
        let tk = &self.tag_keys[p as usize];
        let Some(i) = (n_p..n_p + WINDOW).find(|&i| tag_from_key(tk, i) == hdr.tag) else {
            return err(E_DC_UNKNOWN_TAG);
        };
        let mk = self.msg_key(p, i);
        if !ct_eq(&key_commit(&mk), &hdr.kc) {
            return err(E_DC_KC);
        }
        let body = open_body(&mk, env, &hdr)?;
        check_bind(&body, &self.deal32, p, i)?;
        Ok((i, body))
    }

    /// Steps 7–9 for a message with index `n_p`.
    fn check_accept(&self, b: &Body) -> Result<()> {
        let p = self.peer();
        let me = self.role;
        if b.prev != *self.head(p) {
            return err(E_DC_CHAIN);
        }
        if !self.keys[p as usize].verify(&msg_sig_digest(&self.chain_id, &b.map_bytes), &b.sig) {
            return err(E_DC_SIG);
        }
        if b.ack_n > self.n(me) || self.heads[me as usize][b.ack_n as usize] != b.ack_h {
            return err(E_DC_ACK);
        }
        Ok(())
    }

    fn accept(&mut self, env: &[u8], b: Body) -> Delivered {
        let p = self.peer() as usize;
        let nh = head_next(&self.heads[p][self.heads[p].len() - 1], env);
        self.heads[p].push(nh);
        self.envs[p].push(env.to_vec());
        Delivered {
            i: b.i,
            kind: b.kind,
            time: b.time,
            body: b.body,
        }
    }

    /// Processes a peer envelope (§4.4). On `E_DC_GAP` the envelope is buffered and released once
    /// its predecessors arrive. Any other error leaves the session unchanged.
    pub fn receive(&mut self, env: &[u8]) -> Result<Received> {
        let (i, body) = self.check_pre(env)?;
        let p = self.peer();
        if i > self.n(p) {
            // SPEC-AMBIGUITY: §4.4 does not bound the buffer. We keep at most PENDING_PER_INDEX
            // distinct candidates per index and PENDING_MAX in total; an exact duplicate or an
            // envelope beyond the bound is not stored again. Either way the answer is E_DC_GAP.
            let same_idx = self.pending.iter().filter(|(j, _)| *j == i).count();
            let dup = self.pending.iter().any(|(_, e)| e.as_slice() == env);
            if !dup && same_idx < PENDING_PER_INDEX && self.pending.len() < PENDING_MAX {
                self.pending.push((i, env.to_vec()));
            }
            return err(E_DC_GAP);
        }
        self.check_accept(&body)?;
        let mut out = Received::default();
        out.delivered.push(self.accept(env, body));
        // Step 11: release buffered successors in order.
        loop {
            let next = self.n(p);
            let (cands, rest): (Vec<_>, Vec<_>) = core::mem::take(&mut self.pending)
                .into_iter()
                .partition(|(j, _)| *j == next);
            self.pending = rest;
            if cands.is_empty() {
                break;
            }
            let mut progressed = false;
            for (j, e) in cands {
                if progressed {
                    // SPEC-AMBIGUITY: another candidate for an index already accepted is a replay of
                    // that tag; it is dropped and reported as E_DC_REPLAY.
                    out.dropped.push((j, DcError::new(E_DC_REPLAY)));
                    continue;
                }
                match self
                    .check_pre(&e)
                    .and_then(|(_, b)| self.check_accept(&b).map(|_| b))
                {
                    Ok(b) => {
                        out.delivered.push(self.accept(&e, b));
                        progressed = true;
                    }
                    Err(er) => out.dropped.push((j, er)),
                }
            }
            if !progressed {
                break;
            }
        }
        Ok(out)
    }

    // ---------------- §5 anchors

    fn compute_head(&self, n0: u64, n1: u64) -> Option<Head> {
        let h0 = self.heads[0].get(usize::try_from(n0).ok()?)?;
        let h1 = self.heads[1].get(usize::try_from(n1).ok()?)?;
        Some(anchor_head(&self.deal32, n0, h0, n1, h1))
    }

    /// Validates an anchor against my copy (§5). SPEC-AMBIGUITY: "n_0, n_1 and both heads match my
    /// copy" is read as "match my chains at prefix (n_0, n_1)", i.e. `n_d ≤ my n_d` and the head
    /// equals the one recomputed from my prefixes; so a party that already received further
    /// messages can still co-sign. Plus: `k = last k + 1`, `n_d ≥` last anchor's `n_d`.
    fn check_anchor(&self, a: &ParsedAnchor) -> Result<()> {
        if a.deal32 != self.deal32 {
            return err(E_DC_ANCHOR);
        }
        let (last_k, last_n) = match &self.anchor {
            Some((_, l)) => (l.k, l.n),
            None => (0, [0, 0]),
        };
        if Some(a.k) != last_k.checked_add(1) || a.n[0] < last_n[0] || a.n[1] < last_n[1] {
            return err(E_DC_ANCHOR);
        }
        match self.compute_head(a.n[0], a.n[1]) {
            Some(hd) if hd == a.head => Ok(()),
            _ => err(E_DC_ANCHOR),
        }
    }

    fn anchor_sig_ok(&self, a: &ParsedAnchor, r: u8) -> bool {
        match &a.sigs[r as usize] {
            Some(s) => self.keys[r as usize]
                .verify(&anchor_msg(&self.chain_id, &self.deal32, a.k, &a.head), s),
            None => false,
        }
    }

    /// Proposes anchor `k = last + 1` over my current counts, signed by me (other slot `null`).
    pub fn anchor_propose(&self, me: &Party) -> Result<Vec<u8>> {
        self.check_me(me)?;
        let Some(k) = self
            .anchor
            .as_ref()
            .map(|(_, a)| a.k)
            .unwrap_or(0)
            .checked_add(1)
        else {
            return err(E_DC_ANCHOR);
        };
        let (n0, n1, h0, h1) = self.heads();
        let head = anchor_head(&self.deal32, n0, &h0, n1, &h1);
        let sig = me.sign(&anchor_msg(&self.chain_id, &self.deal32, k, &head));
        let mut sigs = [None, None];
        sigs[self.role as usize] = Some(sig);
        Ok(ParsedAnchor {
            deal32: self.deal32,
            k,
            n: [n0, n1],
            head,
            sigs,
        }
        .encode())
    }

    /// Co-signs a peer proposal: checks it against my copy and the peer signature, adds mine,
    /// stores and returns the fully signed anchor.
    pub fn anchor_cosign(&mut self, me: &Party, bytes: &[u8]) -> Result<Vec<u8>> {
        self.check_me(me)?;
        let mut a = ParsedAnchor::decode(bytes)?;
        self.check_anchor(&a)?;
        if a.sigs[self.role as usize].is_some() || !self.anchor_sig_ok(&a, self.peer()) {
            return err(E_DC_ANCHOR);
        }
        a.sigs[self.role as usize] =
            Some(me.sign(&anchor_msg(&self.chain_id, &self.deal32, a.k, &a.head)));
        let out = a.encode();
        self.anchor = Some((out.clone(), a));
        Ok(out)
    }

    /// Accepts a fully signed anchor (both signatures verified, contents checked against my copy).
    pub fn anchor_accept(&mut self, bytes: &[u8]) -> Result<AnchorInfo> {
        let a = ParsedAnchor::decode(bytes)?;
        self.check_anchor(&a)?;
        if !self.anchor_sig_ok(&a, 0) || !self.anchor_sig_ok(&a, 1) {
            return err(E_DC_ANCHOR);
        }
        let info = AnchorInfo {
            k: a.k,
            n0: a.n[0],
            n1: a.n[1],
        };
        self.anchor = Some((a.encode(), a));
        Ok(info)
    }

    // ---------------- persistence

    /// Serializes the whole session as canonical CBOR.
    ///
    /// **The output contains secrets**: `k_root` (all message keys of this deal derive from it) and
    /// the plaintext-equivalent envelope history. Store it only in encrypted client storage.
    pub fn to_bytes(&self) -> Vec<u8> {
        let envs = |d: usize| Value::Array(self.envs[d].iter().map(|e| Value::bytes(e)).collect());
        let pend = Value::Array(
            self.pending
                .iter()
                .map(|(i, e)| Value::Array(vec![Value::Uint(*i), Value::bytes(e)]))
                .collect(),
        );
        cbor::encode(&Value::umap(vec![
            (0, Value::Uint(1)),
            (1, Value::bytes(&self.chain_id)),
            (2, Value::bytes(&self.deal32)),
            (3, Value::Uint(self.role as u64)),
            (4, Value::bytes(&self.k_root[..])),
            (
                5,
                Value::Array(vec![
                    Value::bytes(&self.keys[0].ed_pk),
                    Value::bytes(&self.keys[0].mldsa_pk),
                    Value::bytes(&self.keys[1].ed_pk),
                    Value::bytes(&self.keys[1].mldsa_pk),
                ]),
            ),
            (6, envs(0)),
            (7, envs(1)),
            (8, pend),
            (
                9,
                self.anchor
                    .as_ref()
                    .map(|(b, _)| Value::bytes(b))
                    .unwrap_or(Value::Null),
            ),
        ]))
    }

    /// Inverse of [`Session::to_bytes`]. Heads are recomputed from the stored envelopes.
    pub fn from_bytes(bytes: &[u8]) -> Result<Session> {
        let v = cbor::decode(bytes)?;
        let f = cbor::umap_fields(&v, &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9], &[])?;
        let fmt = || DcError::new(E_DC_FORMAT);
        if f[&0].as_uint() != Some(1) {
            return err(E_DC_FORMAT);
        }
        let chain_id = f[&1].as_bytes_n::<32>().ok_or_else(fmt)?;
        let deal32 = f[&2].as_bytes_n::<32>().ok_or_else(fmt)?;
        let role = f[&3].as_uint().filter(|r| *r <= 1).ok_or_else(fmt)? as u8;
        let k_root = Zeroizing::new(f[&4].as_bytes_n::<32>().ok_or_else(fmt)?);
        let ks = f[&5].as_array().filter(|a| a.len() == 4).ok_or_else(fmt)?;
        let sk = |e: &Value, m: &Value| -> Result<SigKeys> {
            Ok(SigKeys {
                ed_pk: e.as_bytes_n::<32>().ok_or_else(fmt)?,
                mldsa_pk: m
                    .as_bytes()
                    .filter(|b| b.len() == MLDSA_PK_LEN)
                    .ok_or_else(fmt)?
                    .to_vec(),
            })
        };
        let keys = [sk(&ks[0], &ks[1])?, sk(&ks[2], &ks[3])?];
        let mut s = Session::new(chain_id, deal32, role, *k_root, keys);
        for d in 0..2u8 {
            let arr = f[&(6 + d as u64)].as_array().ok_or_else(fmt)?;
            for e in arr {
                let e = e.as_bytes().ok_or_else(fmt)?;
                parse_env(e)?;
                let nh = head_next(s.head(d), e);
                s.heads[d as usize].push(nh);
                s.envs[d as usize].push(e.to_vec());
            }
        }
        for pe in f[&8].as_array().ok_or_else(fmt)? {
            let a = pe.as_array().filter(|a| a.len() == 2).ok_or_else(fmt)?;
            s.pending.push((
                a[0].as_uint().ok_or_else(fmt)?,
                a[1].as_bytes().ok_or_else(fmt)?.to_vec(),
            ));
        }
        s.anchor = match f[&9] {
            Value::Null => None,
            Value::Bytes(b) => Some((b.clone(), ParsedAnchor::decode(b)?)),
            _ => return err(E_DC_FORMAT),
        };
        Ok(s)
    }
}
