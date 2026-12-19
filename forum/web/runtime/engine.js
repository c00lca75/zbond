// ZBOND in the browser (D-88, docs/architecture/55-web-only-client.md §2): this Worker runs ZBOND-web.wasm — the ZBOND
// daemon itself — and is the only place keys exist. A SharedWorker, so the app tab(s) and the trusted window talk to
// one daemon (as natively: one ZBOND process, a browser tab, the console); a dedicated Worker where SharedWorker is
// missing (then the trusted window is a panel of the same page).
//
// Ports: app  → {t:'http', id, req} ⇒ {t:'http', id, resp}      (the UI's api(): same routes, same JSON, same token)
//        trusted → {t:'create'|'unlock'|'console'|'seed'|'state'} ⇒ {t:'log', line} stream (the ZBOND console) + answers
// The home (/home) is kept only encrypted at rest: AES-256-GCM under Argon2id(password) (computed in the engine);
// the key is a non-extractable CryptoKey of this Worker. The relay (/relay) is the gateway's, over HTTP.

import { Wasi, MemFS, RemoteFS, checkImports } from './wasi.js';

const ports = new Set();
const log = [];            // console backlog for a trusted window that opens later
let engine = null;         // {ex, mem, wasi}
let started = null;        // {pair, port}
let home = null;           // MemFS
let key = null;            // CryptoKey (AES-GCM) of the vault
let salt = null;
let dead = null;           // reason, once the engine trapped
let saving = Promise.resolve();
let dirty = false;

const enc = new TextEncoder(), dec = new TextDecoder();
const isTrusted = (p) => p.role === 'trusted' || p.role === 'both';
const isApp = (p) => p.role === 'app' || p.role === 'both';

// А-62 (11): ZBOND's confirmation blocks as printed (id → the block's lines and, once closed, their SHA-256). A passkey
// challenge for `y <id>` commits to that hash, so the assertion approves exactly the text the trusted window showed.
const blocks = new Map();
let inBlock = null;
function track(line) {
  const c = /^┌── CONFIRM #(\d+) ── fingerprint: /.exec(line);   // anchored: text inside a block cannot open one
  if (c) {
    inBlock = c[1]; blocks.set(inBlock, { lines: [line], h: null, hp: null });
    if (blocks.size > 256) blocks.delete(blocks.keys().next().value);
    return;
  }
  if (!inBlock) return;
  const b = blocks.get(inBlock);
  if (b) b.lines.push(line);
  if (/^└──/.test(line)) {
    inBlock = null;
    b.hp = crypto.subtle.digest('SHA-256', enc.encode(b.lines.join('\n'))).then((h) => { b.h = new Uint8Array(h); return b.h; });
  }
}

function say(line) {
  track(line);
  log.push(line); if (log.length > 2000) log.splice(0, log.length - 2000);
  for (const p of ports) if (isTrusted(p)) p.postMessage({ t: 'log', line });
}

// ------------------------------------------------------------------------------------------- IndexedDB

function db() {
  return new Promise((ok, no) => {
    // Keep the pre-rename database name: an account created before the ZBOND rename must remain reachable.
    const r = indexedDB.open('zkf-web', 1);
    r.onupgradeneeded = () => r.result.createObjectStore('kv');
    r.onsuccess = () => ok(r.result); r.onerror = () => no(r.error);
  });
}
async function kv(mode, f) {
  const d = await db();
  return new Promise((ok, no) => {
    const tx = d.transaction('kv', mode); const st = tx.objectStore('kv'); const r = f(st);
    tx.oncomplete = () => ok(r && r.result); tx.onerror = () => no(tx.error); tx.onabort = () => no(tx.error);
  });
}
const kvGet = (k) => kv('readonly', (s) => s.get(k));
const kvPut = (k, v) => kv('readwrite', (s) => { s.put(v, k); });

// ------------------------------------------------------------------------------------------- engine (wasm)

const wasmUrl = new URL('./zbondd_web.wasm', import.meta.url);

// One engine per browser profile. A page of a newer build starts its own worker (the build is in the worker's name);
// this one then stops, so two builds never write the same vault and a reload always runs the new code. web/build.sh
// writes the build ("<unix seconds>-<hash>") in place of the placeholder.
const BUILD = '__ZBOND_BUILD__';
// newer = later commit time; the same time (uncommitted builds of one commit) = the larger hash, so exactly one wins
const newer = (a, b) => { const [ta, ha] = String(a).split('-'); const [tb, hb] = String(b).split('-'); return Number(ta) > Number(tb) || (Number(ta) === Number(tb) && ha > hb); };
try {
  const bc = new BroadcastChannel('zbondd-engine');
  bc.onmessage = (e) => {
    const b = e.data && e.data.build;
    if (b && b !== BUILD && newer(b, BUILD)) { bc.close(); self.close(); }
    else if (b && b !== BUILD) bc.postMessage({ build: BUILD });   // an older one: let it stop
  };
  bc.postMessage({ build: BUILD });
} catch (e) { /* no BroadcastChannel: one build at a time as before */ }

async function load(gate) {
  // `no-cache`, not `no-store`: the browser still asks the gateway every time, but gets an empty 304 when the build did
  // not change (А-113). `no-store` skipped the HTTP cache and downloaded the 15 MiB engine again on every start.
  const module = await WebAssembly.compileStreaming(fetch(wasmUrl, { cache: 'no-cache', credentials: 'omit' }));
  checkImports(module, { zbond: ['http_call', 'http_take'] });
  const relay = gate ? new RemoteFS(gate + '/relay') : new MemFS();
  const wasi = new Wasi([['/home', home], ['/relay', relay]], say);
  let pending = null;
  const zbond = {
    http_call(p, n) {
      const b = new Uint8Array(wasi.mem.buffer, p, n).slice();
      pending = hostHttp(b);
      return pending.length;
    },
    http_take(p) { new Uint8Array(wasi.mem.buffer, p, pending.length).set(pending); pending = null; },
  };
  const inst = await WebAssembly.instantiate(module, { wasi_snapshot_preview1: wasi.imports(), zbond });
  wasi.mem = inst.exports.memory;
  if (inst.exports._initialize) inst.exports._initialize();
  engine = { ex: inst.exports, wasi };
}

// ------------------------------------------------------------------------------------------- forum-chain block cache
// The forum chain's blocks are public, and ZBOND checks every one itself (own replay: signatures, heights, state).
// Without a cache each sign-in downloads the whole chain again (~28 KB a block). Kept in IndexedDB per chain
// (genesis), served only as a contiguous run from height 1; a different genesis at the gateway drops it.
const bc = { gen: null, list: [] };
const httpMemo = new Map();   // list[i] = hex of block i+1
const BLK = 'blk:';
async function blocksLoad(gate) {
  try {
    const r = await fetch(gate.replace(/\/$/, '') + '/node/genesis', { cache: 'no-store', credentials: 'omit' });
    const gen = r.ok ? (await r.json()).genesis : null;
    if (!gen) return;
    if ((await kvGet('blk-gen')) !== gen) { await blocksDrop(); await kvPut('blk-gen', gen); bc.gen = gen; return; }
    const chunks = await kv('readonly', (st) => st.getAll(IDBKeyRange.bound(BLK, BLK + '\uffff')));
    chunks.sort((a, b) => a.from - b.from);
    const list = [];
    for (const c of chunks) {
      if (c.from > list.length + 1) break;
      c.blocks.forEach((x, i) => { if (c.from - 1 + i === list.length) list.push(x); });
    }
    bc.gen = gen; bc.list = list;
    if (list.length) say('ZBOND-web: ' + list.length + ' forum blocks from this browser\'s cache (ZBOND re-checks each one)');
  } catch (_) { bc.gen = null; bc.list = []; }
}
async function blocksDrop() {
  bc.list = [];
  await kv('readwrite', (st) => { st.delete(IDBKeyRange.bound(BLK, BLK + '\uffff')); }).catch(() => {});
}
/** GET …/node/blocks?from=&limit= from the cache when it has `from`; else from the network, kept for next time. */
function blocksHttp(head, answer) {
  if (head.method !== 'GET' || !bc.gen) return null;
  let u; try { u = new URL(head.url); } catch (_) { return null; }
  if (!u.pathname.endsWith('/node/blocks')) return null;
  const from = +u.searchParams.get('from'), limit = +u.searchParams.get('limit');
  if (!(from >= 1 && limit >= 1)) return null;
  if (from <= bc.list.length) {
    const blocks = bc.list.slice(from - 1, from - 1 + limit);
    return answer(200, [['content-type', 'application/json']], enc.encode(JSON.stringify({ height: bc.list.length, blocks })));
  }
  return { keep: (bytes) => {
    try {
      const v = JSON.parse(dec.decode(bytes));
      if (from !== bc.list.length + 1 || !Array.isArray(v.blocks) || !v.blocks.length) return;
      bc.list.push(...v.blocks);
      const gen = bc.gen;
      kv('readwrite', (st) => { st.put({ from, blocks: v.blocks }, BLK + String(from).padStart(10, '0')); })
        .then(() => (bc.gen !== gen ? blocksDrop() : null)).catch(() => {});
    } catch (_) {}
  } };
}

/** `zbond.http_call`: one synchronous XHR. Request/answer framing: crates/zbond-host/src/lib.rs. */
/** Network requests of the API call in progress: [what, ms] (timing of slow calls only). */
let netLog = null;
function hostHttp(b) {
  const v = new DataView(b.buffer); const hl = v.getUint32(0);
  const head = JSON.parse(dec.decode(b.subarray(4, 4 + hl))); const body = b.subarray(4 + hl);
  const answer = (status, headers, bytes) => {
    const h = enc.encode(JSON.stringify({ headers }));
    const out = new Uint8Array(6 + h.length + bytes.length); const ov = new DataView(out.buffer);
    ov.setUint16(0, status); ov.setUint32(2, h.length); out.set(h, 6); out.set(bytes, 6 + h.length);
    return out;
  };
  const cached = blocksHttp(head, answer);
  if (cached instanceof Uint8Array) return cached;
  // the node's genesis never changes for a session; its status and an empty «no new blocks» are reused for a moment
  let memoKey = null;
  if (head.method === 'GET') {
    const path = (() => { try { return new URL(head.url).pathname; } catch (_) { return ''; } })();
    const ttl = path.endsWith('/node/genesis') ? 60000 : path.endsWith('/node/status') ? 1000 : path.endsWith('/node/blocks') ? 1000 : 0;
    if (ttl) {
      memoKey = head.url; const h = httpMemo.get(memoKey);
      if (h && Date.now() - h.t < ttl) return h.out;
    }
  }
  const tn = performance.now();
  try {
    const x = new XMLHttpRequest();
    x.open(head.method, head.url, false);
    x.responseType = 'arraybuffer'; x.timeout = Math.max(1000, head.timeout_ms | 0);
    for (const [k, val] of head.headers) x.setRequestHeader(k, val);
    x.send(head.method === 'GET' ? null : body);
    const headers = x.getAllResponseHeaders().trim().split(/\r?\n/).filter(Boolean).map((l) => {
      const i = l.indexOf(':'); return [l.slice(0, i).trim().toLowerCase(), l.slice(i + 1).trim()];
    });
    if (x.status === 0) return answer(0, [], enc.encode('no answer (network, CORS or timeout)'));
    const got = new Uint8Array(x.response || new ArrayBuffer(0));
    if (netLog) { let k = head.url; try { const u = new URL(head.url); k = u.pathname.replace(/[0-9a-f]{16,}/g, '…'); } catch (_) { /* */ } netLog.push([head.method + ' ' + k, performance.now() - tn]); }
    if (cached && x.status === 200) cached.keep(got);
    const out = answer(x.status, headers, got);
    // keep only answers worth reusing: not a block list that has blocks in it (those go to the block cache)
    if (memoKey && x.status === 200 && !(/\/node\/blocks/.test(memoKey) && got.length > 64)) httpMemo.set(memoKey, { t: Date.now(), out });
    return out;
  } catch (e) {
    return answer(0, [], enc.encode(String(e && e.name === 'TimeoutError' ? 'timeout' : e)));
  }
}

/** Calls an engine export with bytes; returns the kept answer. A trap kills the engine for this session. */
function call(name, bytes) {
  if (dead) throw new Error(dead);
  const { ex, wasi } = engine;
  const p = ex.zbond_alloc(bytes.length);
  new Uint8Array(wasi.mem.buffer, p, bytes.length).set(bytes);
  let n;
  try { n = ex[name](p, bytes.length); } catch (e) {
    dead = 'ZBOND stopped (' + (e && e.message) + '): reload the page to restart it';
    say('ZBOND: ' + dead);
    // tell every page, so a page still waiting for its pairing code stops waiting (api-web.js pair())
    state().then((st) => { for (const q of ports) q.postMessage({ t: 'state', ...st }); }).catch(() => {});
    throw new Error(dead);
  } finally { try { ex.zbond_free(p, bytes.length); } catch (_) { /* engine dead */ } }
  const out = new Uint8Array(n);
  if (n) { const q = ex.zbond_alloc(n); ex.zbond_take(q); out.set(new Uint8Array(wasi.mem.buffer, q, n)); ex.zbond_free(q, n); }
  return out;
}
const callJson = (name, s) => JSON.parse(dec.decode(call(name, enc.encode(s))));

// ------------------------------------------------------------------------------------------- vault

async function deriveKey(password, s) {
  const pw = enc.encode(password); const b = new Uint8Array(32 + pw.length); b.set(s); b.set(pw, 32);
  const k = call('zbond_kdf', b); b.fill(0);
  if (k.length !== 32) throw new Error('key derivation failed');
  const ck = await crypto.subtle.importKey('raw', k, 'AES-GCM', false, ['encrypt', 'decrypt']); k.fill(0);
  return ck;
}
const AAD = enc.encode('zbond-web home v1');

// ------------------------------------------------------------------------------------------- passkey (А-36.4, А-36.16)
// A port says its own role, so «trusted» proves nothing: a script on this origin can open a port as the trusted window.
// The approvals that move money (`y <id>`), the seed backup and a new pairing link therefore need an assertion of the
// account's passkey (WebAuthn, user verification) over a one-time challenge issued here for exactly that action.
// The passkey record is a file of the encrypted home, so a script cannot swap or delete it in IndexedDB.

let passkey = null;        // null (locked) | {none: true} | {id, rpId, pk: CryptoKey, spki, counter}
const b64u = (u8) => btoa(String.fromCharCode(...u8)).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');
function unb64u(s) {
  s = String(s).replace(/-/g, '+').replace(/_/g, '/');
  while (s.length % 4) s += '=';
  return Uint8Array.from(atob(s), (c) => c.charCodeAt(0));
}
const same = (a, b) => a.length === b.length && a.every((x, i) => x === b[i]);

const PASSKEY_FILE = 'web-passkey.json';   // inside the encrypted home: replaced or removed only with the vault key

function savePasskey() {
  const rec = passkey.none ? { none: true } : { id: passkey.id, rpId: passkey.rpId, spki: passkey.spki, counter: passkey.counter };
  home.write(PASSKEY_FILE, enc.encode(JSON.stringify(rec)));
  return persist();
}

async function setPasskey(rec) {
  if (rec.none === true) { passkey = { none: true }; return; }
  if (!/^[A-Za-z0-9_-]{16,1400}$/.test(rec.id || '') || rec.rpId !== self.location.hostname) throw new Error('passkey: bad record');
  const pk = await crypto.subtle.importKey('spki', unb64u(rec.spki), { name: 'ECDSA', namedCurve: 'P-256' }, false, ['verify']);
  passkey = { id: rec.id, rpId: rec.rpId, spki: rec.spki, pk, counter: rec.counter >>> 0 };
}

async function loadPasskey() {
  let rec;
  // no record = no downgrade: a home without it is refused (an account of a build before passkeys: create it again)
  try { rec = JSON.parse(dec.decode(home.read(PASSKEY_FILE))); } catch (_) { throw new Error('this account has no passkey record: create it again'); }
  await setPasskey(rec);
}

// Challenges live per port: another port (a script) asking for the same action cannot void the trusted window's one.
async function challenge(p, purpose) {
  if (!/^(y:\d{1,15}|seed|pair|ask|forget|net)$/.test(purpose || '')) throw new Error('challenge: unknown action');
  if (!passkey || passkey.none) throw new Error('this account has no passkey');
  const r = crypto.getRandomValues(new Uint8Array(32));
  // y:<id>: c = SHA-256("zbond-approve-v1" ‖ purpose ‖ SHA-256(block) ‖ r) — only for a confirmation zbondd printed
  let bh = null;
  if (purpose.startsWith('y:')) {
    const b = blocks.get(purpose.slice(2));
    if (!b || !b.hp) throw new Error('challenge: no such confirmation shown');
    bh = await b.hp;
  }
  const pre = enc.encode('zbond-approve-v1\0' + purpose + '\0');
  const m = new Uint8Array(pre.length + 64); m.set(pre); if (bh) m.set(bh, pre.length); m.set(r, pre.length + 32);
  const c = new Uint8Array(await crypto.subtle.digest('SHA-256', m));
  p.challenges = p.challenges || new Map();
  if (p.challenges.size >= 32) p.challenges.delete(p.challenges.keys().next().value);
  p.challenges.set(purpose, { c, bh, t: Date.now() });
  return { challenge: b64u(c), credId: passkey.id, rpId: passkey.rpId };
}

/** DER ECDSA signature → r‖s (32 + 32), as WebCrypto wants it. */
function derToRaw(d) {
  let i = 0;
  const take = () => {
    if (d[i++] !== 0x02) throw new Error('passkey: bad signature');
    const n = d[i++]; let v = d.slice(i, i + n); i += n;
    while (v.length > 32 && v[0] === 0) v = v.slice(1);
    if (v.length > 32) throw new Error('passkey: bad signature');
    const o = new Uint8Array(32); o.set(v, 32 - v.length); return o;
  };
  if (d[i++] !== 0x30) throw new Error('passkey: bad signature');
  i++;   // length (< 128 for P-256)
  const r = take(), s = take(), o = new Uint8Array(64); o.set(r); o.set(s, 32); return o;
}

async function verifyPasskey(p, purpose, a) {
  if (!passkey) throw new Error('locked');
  if (passkey.none) return;
  const ch = p.challenges && p.challenges.get(purpose);
  if (p.challenges) p.challenges.delete(purpose);   // one use, whatever the outcome
  if (!ch || Date.now() - ch.t > 180000) throw new Error('passkey: no fresh challenge for this action');
  if (ch.bh) {
    const b = blocks.get(purpose.slice(2));
    if (!b || !b.hp || !same(await b.hp, ch.bh)) throw new Error('passkey: the confirmation changed after the challenge');
  }
  if (!a || a.id !== passkey.id) throw new Error('passkey: this action needs the passkey of this account');
  const ad = unb64u(a.authData), cdj = unb64u(a.clientData), sig = unb64u(a.sig);
  let cd; try { cd = JSON.parse(dec.decode(cdj)); } catch (_) { throw new Error('passkey: bad client data'); }
  if (cd.type !== 'webauthn.get' || cd.challenge !== b64u(ch.c) || cd.origin !== self.location.origin || cd.crossOrigin === true) {
    throw new Error('passkey: the assertion is not for this action or this site');
  }
  const rp = new Uint8Array(await crypto.subtle.digest('SHA-256', enc.encode(passkey.rpId)));
  if (ad.length < 37 || !same(rp, ad.slice(0, 32))) throw new Error('passkey: wrong relying party');
  if ((ad[32] & 0x05) !== 0x05) throw new Error('passkey: user presence and verification are required');
  const h = new Uint8Array(await crypto.subtle.digest('SHA-256', cdj));
  const msg = new Uint8Array(ad.length + 32); msg.set(ad); msg.set(h, ad.length);
  if (!(await crypto.subtle.verify({ name: 'ECDSA', hash: 'SHA-256' }, passkey.pk, derToRaw(sig), msg))) {
    throw new Error('passkey: bad signature');
  }
  const cnt = ((ad[33] << 24) | (ad[34] << 16) | (ad[35] << 8) | ad[36]) >>> 0;
  if (cnt !== 0 || passkey.counter !== 0) {
    if (cnt <= passkey.counter) throw new Error('passkey: the signature counter went back (a cloned authenticator?)');
    passkey.counter = cnt; await savePasskey();
  }
}

function persist() {
  if (!key || !dirty) return saving;
  dirty = false;
  const plain = home.serialize();
  const iv = crypto.getRandomValues(new Uint8Array(12));
  saving = saving.then(async () => {
    const ct = new Uint8Array(await crypto.subtle.encrypt({ name: 'AES-GCM', iv, additionalData: AAD }, key, plain));
    plain.fill(0);
    await kvPut('vault', { v: 1, kdf: 'argon2id-m65536-t3-p1', salt, iv, ct });
  }).catch((e) => say('ZBOND-web: saving the home failed: ' + e));
  return saving;
}

async function startDaemon(cfg) {
  const g = (cfg.gate || '').replace(/\/$/, '');
  const argv = ['zbondd', '--home', '/home', '--relay', '/relay'];
  if (g && cfg.node !== false) argv.push('--node', g + '/node');
  // mainnet goes through the gateway's second lightwalletd route (`/main/lwd`); the forum node and relay stay the same
  if (g && cfg.zcash !== false) argv.push('--zcash-lightwalletd', g + (cfg.network === 'main' ? '/main/lwd' : '/lwd'), '--zcash-network', cfg.network || 'regtest');
  // А-57.3: a second gateway run by someone else; a payment counts only when both chain views show it
  const c = (cfg.check || '').replace(/\/$/, '');
  if (g && c && cfg.zcash !== false) argv.push('--zcash-lightwalletd-check', c + '/lwd');
  if (g && cfg.node !== false) await blocksLoad(g);
  const t0 = performance.now();
  const r = callJson('zbond_start', JSON.stringify(argv));
  say('ZBOND-web: ZBOND started in ' + Math.round(performance.now() - t0) + ' ms');
  await persist();
  if (!r.ok) throw new Error(r.error);
  started = { pair: r.pair, port: r.port };
  for (const p of ports) if (isApp(p)) pairTab(p);
}

/** The first app tab after unlock gets the start code by itself. Any later tab (a reload, a second tab, or a script
 *  on this origin that opened its own port and calls itself «app») waits until the person approves it in the trusted
 *  window with `pair`, signed with the passkey (А-62, item 10). The old token is revoked once the new tab pairs. */
function pairTab(p) {
  if (!started) return;
  if (started.pair) {
    const code = started.pair; started.pair = null;
    p.postMessage({ t: 'pair', code });
    return;
  }
  p.pairWanted = Date.now();
  say('A new app tab asks to connect. To let it in, type `pair` here (signed with your passkey); otherwise ignore it.');
  for (const q of ports) if (isTrusted(q)) q.postMessage({ t: 'pair-request' });
}

/** After a passkey-approved `pair`: the code goes to the newest waiting app tab, not into the console log. */
function pairWaiting(out) {
  const code = (/#pair=([0-9a-f]{32})/.exec(out) || [])[1];
  const w = [...ports].filter((q) => isApp(q) && q.pairWanted).sort((a, b) => b.pairWanted - a.pairWanted)[0];
  if (!code || !w) return out;
  w.pairWanted = 0;
  w.postMessage({ t: 'pair', code });
  return 'paired the app tab that asked to connect (the previous tab is signed out)';
}

// What the person waits for, step by step, with the time each step took (the trusted window draws it).
function stepper(p) {
  let cur = null, t0 = 0;
  const T = () => performance.now();
  return (id) => {
    const now = T();
    if (cur) try { p.postMessage({ t: 'progress', id: cur, done: true, ms: Math.round(now - t0) }); } catch (_) {}
    cur = id; t0 = now;
    if (id) try { p.postMessage({ t: 'progress', id, done: false }); } catch (_) {}
  };
}

async function create(m, p) {
  const step = stepper(p);
  if (await kvGet('vault')) throw new Error('this browser already has an account: unlock it');
  if (!m.password || m.password.length < 10) throw new Error('password: at least 10 characters');
  home = new MemFS(); home.onchange = () => { dirty = true; };
  salt = crypto.getRandomValues(new Uint8Array(32));
  step('load'); await load(m.cfg.gate);
  step('kdf'); key = await deriveKey(m.password, salt);
  if (m.passkey) await setPasskey({ ...m.passkey, counter: 0 });
  else if (m.nopasskey === true) passkey = { none: true };
  else throw new Error('create: a passkey, or an explicit choice to go without one');
  step('keys'); const r = callJson('zbond_init', m.seed || '');
  // a failed init (e.g. a bad seed) must leave nothing behind: a vault written now would make every later
  // create answer "already has an account" and unlock find no passkey record
  if (!r.ok) { home = null; key = null; salt = null; passkey = null; throw new Error(r.error); }
  step('save'); dirty = true; await persist();
  await savePasskey();
  await kvPut('cfg', m.cfg);
  say('ZBOND-web: identity created ' + r.id + ' — write down the seed now (Backup)');
  step('start'); await startDaemon(m.cfg);
  step(null);
}

async function unlock(m, p) {
  const step = stepper(p);
  const v = await kvGet('vault'); if (!v) throw new Error('no account in this browser');
  const cfg = m.cfg || (await kvGet('cfg')) || {};
  home = new MemFS();
  step('load'); await load(cfg.gate);
  step('kdf'); const k = await deriveKey(m.password, v.salt);
  step('decrypt');
  let plain;
  try { plain = new Uint8Array(await crypto.subtle.decrypt({ name: 'AES-GCM', iv: v.iv, additionalData: AAD }, k, v.ct)); } catch (_) {
    throw new Error('wrong password');
  }
  home = MemFS.deserialize(plain); plain.fill(0);
  await loadPasskey();
  home.onchange = () => { dirty = true; };
  engine.wasi.fds.get(3).fs = home;
  key = k; salt = v.salt;
  if (m.cfg) await kvPut('cfg', m.cfg);
  step('start'); await startDaemon(cfg);
  step(null);
}

// ------------------------------------------------------------------------------------------- messages

async function onMessage(p, m) {
  const reply = (x) => p.postMessage({ ...x, re: m.re });
  try {
    switch (m.t) {
      case 'hello':
        // 'both': a dedicated Worker (no SharedWorker): one page is the app and, in a separate panel, the trusted window
        p.role = ['trusted', 'both'].includes(m.role) ? m.role : 'app';
        if (isTrusted(p)) for (const line of log) p.postMessage({ t: 'log', line });
        if (isApp(p) && started) pairTab(p);
        return reply({ t: 'state', ...(await state(p)) });
      case 'state': return reply({ t: 'state', ...(await state(p)) });
      case 'http': {
        if (!isApp(p)) throw new Error('not an app port');
        if (!started) return reply({ t: 'http', id: m.id, resp: { status: 423, content_type: 'application/json', body: '{"error":"locked: unlock ZBOND in the trusted window"}' } });
        const t0 = performance.now();
        netLog = [];
        const resp = callJson('zbond_http', JSON.stringify(m.req));
        const ms = performance.now() - t0;
        // where a slow call spent its time: the network requests it made (by host+path) and the rest (ZBOND itself)
        if (ms > 400) {
          const by = {};
          let net = 0;
          for (const [k, d] of netLog) { net += d; const e = by[k] || (by[k] = [0, 0]); e[0]++; e[1] += d; }
          const top = Object.entries(by).sort((x, y) => y[1][1] - x[1][1]).slice(0, 4).map(([k, [n, d]]) => k + ' ×' + n + ' ' + Math.round(d) + 'ms').join(', ');
          say('ZBOND-web: slow ' + m.req.method + ' ' + m.req.path + ' ' + Math.round(ms) + ' ms (network ' + Math.round(net) + ' ms in ' + netLog.length + ' requests' + (top ? ': ' + top : '') + '; ZBOND ' + Math.round(ms - net) + ' ms)');
        }
        netLog = null;
        persist();
        return reply({ t: 'http', id: m.id, resp });
      }
      case 'create': if (!isTrusted(p)) throw new Error('trusted window only'); await create(m, p); return reply({ t: 'ok' });
      case 'unlock': if (!isTrusted(p)) throw new Error('trusted window only'); await unlock(m, p); return reply({ t: 'ok' });
      case 'challenge': {
        if (!isTrusted(p)) throw new Error('trusted window only');
        if (!started) throw new Error('locked');
        return reply({ t: 'challenge', ...(await challenge(p, m.for)) });
      }
      case 'console': {
        if (!isTrusted(p)) throw new Error('trusted window only');
        if (!started) throw new Error('locked');
        // the same split as ZBOND::cli::console; only its commands pass, and the money/pairing ones need the passkey
        const parts = String(m.line || '').trim().split(/\s+/).filter(Boolean);
        if (!parts.length) return reply({ t: 'ok', out: '' });
        if (!['y', 'n', 'pair', 'help', 'ask'].includes(parts[0])) throw new Error('unknown command: y <id> | n <id> | pair | ask all|money | help');
        if (parts[0] === 'y' && parts.length === 2) await verifyPasskey(p, 'y:' + parts[1], m.assertion);
        if (parts[0] === 'pair') await verifyPasskey(p, 'pair', m.assertion);
        // asking less often is a change in what a script on this site could do in my name: the passkey, as for y
        if (parts[0] === 'ask' && parts.length > 1) await verifyPasskey(p, 'ask', m.assertion);
        const line = parts.join(' ');
        say('> ' + line);
        let out = dec.decode(call('zbond_console', enc.encode(line)));
        if (parts[0] === 'pair') out = pairWaiting(out);
        // panic button approved (the home has no seed any more): drop the whole store and stop this engine
        // only an approved panic erase (its own answer, and the seed really gone): never a missing file by itself
        let gone = false;
        if (parts[0] === 'y' && out.includes('ACCOUNT ERASED FROM THIS DEVICE')) { try { home.read('seed'); } catch (_) { gone = true; } }
        if (gone) {
          home = null; key = null; passkey = null; started = false;
          await kv('readwrite', (st) => st.clear()).catch(() => {});   // the records go now, even while a tab holds the db open
          await new Promise((ok) => { const r = indexedDB.deleteDatabase('zbond-web'); r.onsuccess = r.onerror = r.onblocked = () => ok(); });
          for (const q of ports) try { q.postMessage({ t: 'erased' }); } catch (_) {}
          reply({ t: 'ok', out: out + '\nThis device no longer holds the account.' });
          setTimeout(() => self.close(), 300);
          return;
        }
        persist();
        return reply({ t: 'ok', out });
      }
      case 'set-net': {
        // Zcash network of this account (testnet ↔ mainnet: real ZEC). Same keys and nick; ZBOND restarts on the other
        // network at the next sign-in. Trusted port only; with a passkey, signed like a payment.
        if (!isTrusted(p)) throw new Error('trusted window only');
        if (!['test', 'main'].includes(m.net)) throw new Error('network: test or main');
        if (m.net === 'main' && m.confirm !== 'real-zec') throw new Error('not confirmed');
        if (started && passkey && !passkey.none) await verifyPasskey(p, 'net', m.assertion);
        const cfg = (await kvGet('cfg')) || {};
        cfg.network = m.net;
        await kvPut('cfg', cfg);
        if (home && dirty) await persist().catch(() => {});
        say('ZBOND-web: Zcash network set to ' + (m.net === 'main' ? 'MAINNET (real ZEC)' : 'testnet') + ': sign in again');
        home = null; key = null; started = false;
        for (const q of ports) try { q.postMessage({ t: 'restart' }); } catch (_) {}
        reply({ t: 'ok' });
        setTimeout(() => self.close(), 300);
        return;
      }
      case 'forget': {
        // "Use another account": remove this device's account (the person confirmed in the trusted window, after the
        // recovery-key warning). Trusted port only: a page script cannot reach it. An unlocked account with a passkey
        // signs it too, as a payment would.
        if (!isTrusted(p)) throw new Error('trusted window only');
        if (m.confirm !== 'forget-this-account') throw new Error('not confirmed');
        if (started && passkey && !passkey.none) await verifyPasskey(p, 'forget', m.assertion);
        home = null; key = null; passkey = null; started = false;
        await kv('readwrite', (st) => st.clear()).catch(() => {});
        await new Promise((ok) => { const r = indexedDB.deleteDatabase('zbond-web'); r.onsuccess = r.onerror = r.onblocked = () => ok(); });
        for (const q of ports) try { q.postMessage({ t: 'erased' }); } catch (_) {}
        reply({ t: 'ok' });
        setTimeout(() => self.close(), 300);
        return;
      }
      case 'seed': {
        if (!isTrusted(p)) throw new Error('trusted window only');
        if (!home || !passkey) throw new Error('locked');
        if (passkey.none) {
          // no passkey: the password again (a script on this origin does not know it)
          const v = await kvGet('vault');
          try { await crypto.subtle.decrypt({ name: 'AES-GCM', iv: v.iv, additionalData: AAD }, await deriveKey(m.password || '', v.salt), v.ct); } catch (_) {
            throw new Error('wrong password');
          }
        } else await verifyPasskey(p, 'seed', m.assertion);
        return reply({ t: 'seed', hex: dec.decode(home.read('seed')).trim() });
      }
      default: throw new Error('unknown message');
    }
  } catch (e) { reply({ t: 'error', error: String(e.message || e) }); }
}

async function state(p) {
  return {
    vault: started ? 'open' : (await kvGet('vault')) ? 'locked' : 'none', cfg: (await kvGet('cfg')) || null, dead,
    passkey: passkey ? !passkey.none : null,
  };
}

function attach(p) {
  ports.add(p);
  p.onmessage = (e) => {
    // dedicated Worker (no SharedWorker): the page hands over a second port for its secure-window frame
    if (p === self && e.data && e.data.t === 'attach-port' && e.ports && e.ports[0]) return attach(e.ports[0]);
    onMessage(p, e.data || {});
  };
  if (p.start) p.start();
}

if ('onconnect' in self) self.onconnect = (e) => attach(e.ports[0]);
else attach(self);
