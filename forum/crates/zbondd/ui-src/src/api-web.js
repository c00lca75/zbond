// Web build (D-88, docs/architecture/55-web-only-client.md §2) of api.js: the same exports and the same contract, but
// the daemon is ZBOND itself in a SharedWorker (forum/web/runtime/engine.js) instead of a native daemon on 127.0.0.1. Requests
// carry the same method, path, JSON body and pairing token; the engine hands them to the same Daemon::handle.
// The token lives in this module's variable only, as natively. The one-time pairing code comes from the engine
// (natively: the link printed in the ZBOND window).

// Trusted Types (require-trusted-types-for 'script'): one policy, which admits exactly the engine script.
const ttPolicy = globalThis.trustedTypes
  ? trustedTypes.createPolicy('zbondd-worker', { createScriptURL: (u) => { if (u !== './engine.js' && u !== './notify-sw.js') throw new Error('engine URL only'); return u; } })
  : { createScriptURL: (u) => u };
const ENGINE = ttPolicy.createScriptURL('./engine.js');

let token = null;
let onRevoked = () => {};
let onReach = () => {};
let worker = null;
let port = null;
let seq = 0;
const waiting = new Map();
let codeWaiter = null;
let lastCode = null;

export const WEB = true;
export const engineState = { vault: null, dead: null };
let onState = () => {};
export function setStateHook(f) { onState = f; }

function connect() {
  if (port) return port;
  if (typeof SharedWorker === 'function') {
    worker = new SharedWorker(ENGINE, { type: 'module', name: 'zbondd@__ZBOND_BUILD__' });   // a new build = a new engine
    port = worker.port;
  } else {
    // no SharedWorker (e.g. Android Chrome): the daemon lives in this page; the trusted window is not available
    worker = new Worker(ENGINE, { type: 'module', name: 'zbondd' });
    port = worker;
  }
  port.onmessage = (e) => {
    const m = e.data || {};
    if (m.t === 'pair') {
      lastCode = m.code;
      if (codeWaiter) { const w = codeWaiter; codeWaiter = null; w(m.code); }
    } else if (m.t === 'http' && waiting.has(m.id)) {
      const w = waiting.get(m.id); waiting.delete(m.id); w(m.resp);
    } else if (m.t === 'state') {
      engineState.vault = m.vault; engineState.dead = m.dead; onState({ ...engineState });
      // the engine stopped: no pairing code will ever come, so stop waiting for one (pair() reports it)
      if (m.dead && codeWaiter) { const w = codeWaiter; codeWaiter = null; w({ dead: m.dead }); }
    } else if (m.t === 'restart') {
      // the account switched its Zcash network: the engine stopped; sign in again
      setTimeout(() => location.reload(), 600);
    } else if (m.t === 'erased') {
      // panic button: the engine dropped the account; nothing of it is left in this tab either
      location.replace(location.pathname);
    } else if (m.t === 'error' && m.re && waiting.has(m.re)) {
      const w = waiting.get(m.re); waiting.delete(m.re); w({ status: 503, body: JSON.stringify({ error: m.error }) });
    }
  };
  if (port.start) port.start();
  port.postMessage({ t: 'hello', role: typeof SharedWorker === 'function' ? 'app' : 'both' });
  return port;
}

/** No SharedWorker: a second port into this page's dedicated engine, for the secure-window frame (null otherwise). */
export function trustedPort() {
  connect();
  if (typeof SharedWorker === 'function') return null;
  const ch = new MessageChannel();
  worker.postMessage({ t: 'attach-port' }, [ch.port1]);
  return ch.port2;
}

export function paired() { return token !== null; }

export function setHooks(h) { onRevoked = h.revoked; onReach = h.reach; }

// Network pages read the forum node through ZBOND's read-only proxy, shown as unverified text. In the browser that proxy
// waits behind ZBOND's own work (the chain replay can take seconds), so the page asks the gateway's node itself: the
// same unverified answers, same origin, no keys and no token involved.
async function chainDirect(query) {
  const q = new URLSearchParams(query);
  const p = q.get('path') || '';
  q.delete('path');
  if (!/^\/[A-Za-z0-9_\/-]{0,80}$/.test(p) || p.includes('..')) throw new Error('bad node path');
  const r = await fetch('./node' + p + (q.toString() ? '?' + q : ''), { cache: 'no-store', credentials: 'omit', headers: { accept: 'application/json' } });
  onReach(true);
  let j; try { j = await r.json(); } catch (_) { j = { error: 'bad response' }; }
  if (!r.ok) throw new Error(j.error || ('HTTP ' + r.status));
  return j;
}

/** No answer in this long is an error the page can show: the engine is single-threaded and one slow call
 *  (the first `/api/sync`) makes every other one wait behind it. `/api/sync` itself is given a longer budget. */
export const TIMEOUT_MS = 45000;
function timeoutError(ms) {
  const s = ms >= 60000 ? Math.round(ms / 60000) + ' minutes' : Math.round(ms / 1000) + ' seconds';
  return new Error('No answer from ZBOND after ' + s + '. Try again.');
}

export async function api(method, path, body, opts) {
  const [pth0, query0 = ''] = path.split('?');
  if (method === 'GET' && pth0 === '/api/chain' && token !== null) return chainDirect(query0);
  const p = connect();
  const [pth, query = ''] = path.split('?');
  const id = ++seq;
  const ms = (opts && opts.timeout) || TIMEOUT_MS;
  const resp = await new Promise((ok, fail) => {
    const timer = setTimeout(() => {
      // the engine never answered: forget this one so a late answer is not delivered twice
      waiting.delete(id);
      fail(timeoutError(ms));
    }, ms);
    waiting.set(id, (r) => { clearTimeout(timer); ok(r); });
    p.postMessage({ t: 'http', id, re: id, req: { method, path: pth, query, auth: token, body: body === undefined ? '' : JSON.stringify(body) } });
  });
  onReach(resp.status !== 503);
  let j;
  try { j = JSON.parse(resp.body); } catch (_) { j = { error: 'bad response' }; }
  if (resp.status === 401 && path !== '/api/pair') {
    token = null;
    onRevoked('This tab is no longer paired (a newer tab paired with ZBOND). Reload the page to pair it again.');
  }
  if (resp.status < 200 || resp.status > 299) throw new Error(j.error || ('HTTP ' + resp.status));
  // А-36.14: the engine's `release` is the native ui.lock hash. Here the page itself came from the server, which can
  // serve any build. Show the hash of this build's release.json instead and say that it must be compared by hand.
  if (pth === '/api/info' && j && typeof j === 'object') {
    const rel = await webRelease();
    j.release = rel || 'unknown';
    j.release_kind = 'web';
  }
  return j;
}

let relP = null;
function webRelease() {
  if (!relP) {
    relP = fetch('./release.json', { cache: 'no-store' })
      .then((r) => (r.ok ? r.json() : null))
      .then((x) => (x && typeof x.release === 'string' ? x.release.replace(/^sha256:/, '') : null))
      .catch(() => null);
  }
  return relP;
}

/** Waits for the engine's one-time code (sent once ZBOND is unlocked in the trusted window), then pairs. */
export async function pair() {
  connect();
  const code = lastCode || (await new Promise((ok) => {
    codeWaiter = ok;
    if (worker) worker.onerror = () => { if (codeWaiter) { codeWaiter = null; ok({ dead: 'the ZBOND engine did not start' }); } };
  }));
  lastCode = null;
  if (code && code.dead) return 'The ZBOND engine stopped (' + code.dead + '). Reload the page; if it happens again, open the secure window to see why.';
  try {
    const r = await api('POST', '/api/pair', { code });
    token = r.token;
    return null;
  } catch (e) {
    return 'Pairing failed: ' + e.message + '. Reload the page for a fresh code.';
  }
}

/** D-103 (operator: «only a simple popup window, the password in a nice little form»): the secure window is a dialog
 *  over this page — the trusted page in a same-origin frame, centred, the page dimmed behind it. No second browser
 *  window, no tab. The frame has its own port to the engine; the passkey works as before. */
export function approveMode() { return 'page'; }
let onPanel = () => {};
export function setPanelHook(f) { onPanel = f; }
export function setApproveMode() { onPanel({ mode: 'page' }); }

/** Opens the secure window (unlock, approvals, the ZBOND console) over this page. */
export function openTrusted(restore) { onPanel({ mode: 'page', open: true, restore: restore === true }); }
/** Opens the secure window at its Zcash-network switch (testnet ↔ mainnet). */
export function openNetSwitch() { onPanel({ mode: 'page', open: true, net: true }); }

/** А-58.4: test coins from the gateway that served this page, if it runs a faucet (its /gate.json says how many). */
export async function faucetInfo() {
  try {
    const r = await fetch('./gate.json', { cache: 'no-store' });
    const g = r.ok ? await r.json() : null;
    return g && typeof g.faucet_zat === 'number' ? g.faucet_zat : null;
  } catch (_) { return null; }
}
/** Hide-your-IP card: is this page open over Tor, and does its gateway publish an onion address (`--onion`)? */
export async function privacyInfo() {
  const onTor = /\.onion$/.test(location.hostname);
  try {
    const r = await fetch('./gate.json', { cache: 'no-store' });
    const g = r.ok ? await r.json() : null;
    const onion = g && typeof g.onion === 'string' && /^[a-z2-7]{56}\.onion$/.test(g.onion) ? g.onion : null;
    return { onTor, onion };
  } catch (_) { return { onTor, onion: null }; }
}
export async function faucet(ua) {
  const r = await fetch('./faucet', { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ ua }) });
  const t = await r.text();
  if (!r.ok) throw new Error(t || ('HTTP ' + r.status));
  return JSON.parse(t);
}

/** The notifications-only service worker (web/pages/notify-sw.js, scope ./notify/: it controls no page). Phones show
 *  a notification only through one. */
export async function notifier() {
  if (!('serviceWorker' in navigator)) return null;
  try { return await navigator.serviceWorker.register(ttPolicy.createScriptURL('./notify-sw.js'), { scope: './notify/' }); } catch (e) { return null; }
}

/** The cached ZEC/USD rate served by the gateway that served this page (`rate.json`), for the web build. The browser
 *  never contacts a price service: the gateway polls it on a timer. Never called in the native build (WEB is false). */
export async function fetchRate(signal) {
  const r = await fetch('./rate.json', { signal, cache: 'no-store' });
  return r.ok ? r.json() : null;
}
