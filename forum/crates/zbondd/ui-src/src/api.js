// The only network code of the page (FE-1 §2–§3). Same origin only; the session token lives in this module's
// variable `token` — never in reactive state (so no devtools/inspector can read it), never in the DOM, never in
// browser storage or cookies. Reloading the page forgets it (new pairing via `pair` in the ZBOND window).

let token = null;
let onRevoked = () => {};
let onReach = () => {};

export function paired() { return token !== null; }

/** Called with a message when ZBOND answers 401 (restarted, or a newer pairing revoked this tab). */
export function setHooks(h) { onRevoked = h.revoked; onReach = h.reach; }

/** No answer in this long is an error the page can show: the engine is single-threaded and one slow call
 *  (the first `/api/sync`) makes every other one wait behind it. `/api/sync` itself is given a longer budget. */
export const TIMEOUT_MS = 45000;
function timeoutError(ms) {
  const s = ms >= 60000 ? Math.round(ms / 60000) + ' minutes' : Math.round(ms / 1000) + ' seconds';
  return new Error('No answer from ZBOND after ' + s + '. Try again.');
}

export async function api(method, path, body, opts) {
  const ms = (opts && opts.timeout) || TIMEOUT_MS;
  const ctl = typeof AbortController === 'function' ? new AbortController() : null;
  const timer = setTimeout(() => { if (ctl) ctl.abort(); }, ms);
  const opt = { method, headers: {}, cache: 'no-store', credentials: 'omit', redirect: 'error' };
  if (ctl) opt.signal = ctl.signal;
  if (token) opt.headers['Authorization'] = 'Bearer ' + token;
  if (body !== undefined) {
    opt.headers['Content-Type'] = 'application/json';
    opt.body = JSON.stringify(body);
  }
  try {
    let r;
    try {
      r = await fetch(path, opt);
    } catch (e) {
      if (ctl && ctl.signal.aborted) throw timeoutError(ms);
      onReach(false);
      throw new Error('ZBOND is not reachable');
    }
    onReach(true);
    let j;
    try {
      j = await r.json();
    } catch (e) {
      if (ctl && ctl.signal.aborted) throw timeoutError(ms);
      j = { error: 'bad response' };
    }
    if (r.status === 401 && path !== '/api/pair') {
      token = null;
      onRevoked('This tab is no longer paired (ZBOND restarted, or a newer pairing revoked it). Type pair in the ZBOND window for a new link.');
    }
    if (!r.ok) throw new Error(j.error || ('HTTP ' + r.status));
    return j;
  } finally {
    clearTimeout(timer);
  }
}

/** Reads the one-time code from #pair=…, erases it from the address bar and history at once (FE-1 §3 p. 2), pairs.
 *  Returns null on success or when there was no code, else an error message. */
export async function pair() {
  const m = /^#pair=([0-9a-f]{32})$/.exec(location.hash);
  if (!m) return null;   // any other hash is a route (#/deals/<deal>): keep it
  history.replaceState(null, '', location.pathname);
  try {
    const r = await api('POST', '/api/pair', { code: m[1] });
    token = r.token;
    return null;
  } catch (e) {
    return 'Pairing failed: ' + e.message + '. Type pair in the ZBOND window for a fresh link.';
  }
}

/** Native ZBOND: approvals are typed in the ZBOND terminal; there is no secure browser window to open. */
export const WEB = false;
/** Native: ZBOND's page shows notifications itself (`new Notification`). */
export async function notifier() { return null; }
export function openTrusted() {}
export function trustedPort() { return null; }
export function openNetSwitch() {}
/** Where approvals happen (web only: a separate secure window, or a panel inside the app page). */
export function approveMode() { return 'native'; }
export function setApproveMode() {}
export function setPanelHook() {}

/** The faucet is a feature of a web gateway; the native ZBOND has none. */
/** Hide-your-IP card: the desktop app hides it with --tor / --proxy (`/api/info` says whether it does). */
export async function privacyInfo() { try { const j = await api('GET', '/api/info'); return { proxied: !!j.proxied }; } catch (_) { return { proxied: false }; } }
// test coins through the gateway zbondd was started with (`--faucet-url`), as the web version's button
export async function faucetInfo() { try { const j = await api('GET', '/api/faucet'); return typeof j.zat === 'number' ? j.zat : null; } catch (_) { return null; } }
export async function faucet(ua) { return api('POST', '/api/faucet', { ua }); }

/** The cached ZEC/USD rate served by the gateway that served this page (`rate.json`), for the web build. The browser
 *  never contacts a price service: the gateway polls it on a timer. Never called in the native build (WEB is false). */
export async function fetchRate(signal) {
  const r = await fetch('./rate.json', { signal, cache: 'no-store' });
  return r.ok ? r.json() : null;
}
