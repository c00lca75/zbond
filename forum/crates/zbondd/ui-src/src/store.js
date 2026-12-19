// App state and the refresh loop (FE-1 v0.2 + §8b). Plain reactive data from ZBOND's JSON; no keys, no crypto.
// Privileged actions are only *requested* here; they become real after `y <id>` in the ZBOND window.
// The pairing token is NOT here: it stays in api.js's module variable.
import { notify } from './notify.js';
import { reactive, computed, ref } from 'vue';
import { api, pair, paired, setHooks } from './api.js';
import { hiddenLink, escLabel, personName } from './util.js';

export const st = reactive({
  paired: false,
  sent: {},        // approved actions the shown state does not reflect yet: 'path|deal' → { id, done }
  withheld: [],
  repin: null,     // the node serves a new forum chain, this device still follows the old one   // А-99: my messages the forum chain took (signed receipt) but has not put in a block
  pairError: null,
  info: null,
  route: { name: 'home', params: {}, key: '/home' },
  cases: [],              // /api/escrow/cases — buyers asking me to be the arbiter
  invites: [],            // /api/invitations — verified deal invitations (DC-1 §2.2a)
  deals: [],
  dealsLoaded: false,
  dealsError: null,       // the deal list could not be read: say so and offer Retry instead of a skeleton
  current: null,          // selected deal id (hex)
  dstate: null,           // /api/state of the selected deal
  msgs: null,             // { deal, list } — /api/messages of the selected deal
  detailsTab: false,      // narrow screens: "Safe & terms" tab selected
  viewChat: false,        // narrow screens: the chat is shown instead of the list
  pendings: [],
  pendingLoaded: false,
  pendingError: null,
  prof: null,             // /api/profile
  profError: null,
  search: { q: null, input: '', data: null, loading: false, seq: 0 },
  offline: false,
  seen: {},               // deal -> count of the other side's visible messages already shown (unread hint)
  previews: {},           // deal -> { total, last }
  dismissed: {},          // pending ids whose toast the user closed
  toast: { id: null, until: 0 },
  buyFrom: null,          // Search → "Start deal": prefill Home's buy form with this seller
  now: Date.now(),        // ticks the toast's 5-second "after" window
  notice: null,           // { msg, bad, seq }
  dialog: { deal: null, terms: null, present: null, arbitrate: null }, // open requests (watched by the dialog components)
  esc: null,              // /api/escrow of the selected deal (its main deal for an escrow link chat)
  wallet: null,           // /api/wallet (Zcash member wallet in the ZBOND home; read-only here)
  walletError: null,
  syncing: false,         // the long /api/sync is running right now
  syncSec: 0,             // how long it has been running, for the visible progress line
  syncStarted: 0,
  syncDone: false,        // one sync finished: later ones are quiet unless they take a while
  syncError: null,        // the last sync failed: show it with a Retry, never a skeleton
  syncRetryAt: 0,         // do not hammer a stalled engine: automatic retry only after this time
});

// ------------------------------------------------------------------------------------------ routing (hash)

export const NET_VIEWS = ['overview', 'proposals', 'proposal', 'members', 'member', 'treasury', 'arbiters', 'blocks', 'block'];
const NET_NAV = { proposal: 'proposals', member: 'members', block: 'blocks' };
const MY_VIEWS = ['home', 'deals', 'search', 'profile', 'confirms'];

/** #/home, #/deals, #/deals/<deal> (opens that chat), #/search?q=, #/profile, #/confirms; network: #/overview, #/proposals?f=, #/proposal/<id>, #/members,
 *  #/member/<id>, #/treasury, #/arbiters?setup=<hash>, #/blocks?before=N, #/block/<h>. Anything else → #/home. */
export function parseRoute(hash) {
  const h = hash.replace(/^#/, '') || '/home';
  const qi = h.indexOf('?');
  const path = qi >= 0 ? h.slice(0, qi) : h;
  const params = {};
  if (qi >= 0) {
    for (const kv of h.slice(qi + 1).split('&')) {
      const i = kv.indexOf('=');
      if (i > 0) { try { params[kv.slice(0, i)] = decodeURIComponent(kv.slice(i + 1)); } catch (e) { /* ignore */ } }
    }
  }
  const seg = path.split('/').filter(Boolean);
  const hex = (x) => /^[0-9a-f]{64}$/.test(x || '');
  const name = seg[0] || 'home';
  if (MY_VIEWS.includes(name) && seg.length === 1) return { name, params, key: h };
  if (name === 'deals' && hex(seg[1])) return { name, params: { deal: seg[1] }, key: h };
  if (['overview', 'proposals', 'members', 'treasury', 'arbiters', 'blocks'].includes(name) && seg.length === 1) return { name, params, key: h };
  if (name === 'proposal' && hex(seg[1])) return { name, params: { id: seg[1] }, key: h };
  if (name === 'member' && hex(seg[1])) return { name, params: { id: seg[1] }, key: h };
  if (name === 'block' && /^\d{1,15}$/.test(seg[1] || '')) return { name, params: { h: seg[1] }, key: h };
  return { name: 'home', params: {}, key: '/home' };
}

export const view = computed(() => (NET_VIEWS.includes(st.route.name) ? 'net' : st.route.name));
export const navView = computed(() => NET_NAV[st.route.name] || st.route.name);

export function go(v) {
  const h = '#/' + v;
  if (location.hash === h) onRoute(); else location.hash = h;
}

function onRoute() {
  if (!st.paired) return;
  const r = parseRoute(location.hash);
  const prev = view.value;
  st.route = r;
  const v = view.value;
  if (v !== 'net') document.title = 'ZBOND';
  if (v === 'search') {
    if (typeof r.params.q === 'string' && r.params.q !== st.search.input) { st.search.input = r.params.q; runSearch(r.params.q); }
    else if (prev !== 'search' && st.search.q === null) runSearch(st.search.input);
  }
  if (v === 'profile') loadProfile().catch(() => {});
  if (v === 'deals' && r.params.deal && st.current !== r.params.deal) select(r.params.deal);   // a link to one deal
}

// ------------------------------------------------------------------------------------------ notices, copy

let noticeTimer = null;
let noticeSeq = 0;
export function notice(msg, bad, ms) {
  st.notice = { msg, bad: !!bad, seq: ++noticeSeq };
  clearTimeout(noticeTimer);
  noticeTimer = setTimeout(() => { st.notice = null; }, ms || (bad ? 6000 : 3200));
}

export async function copy(text, what) {
  try { await navigator.clipboard.writeText(text); notice(what + ' copied'); } catch (e) { notice('Copy failed: ' + text, true); }
}

// ------------------------------------------------------------------------------------------ deals

export function dealTotal(d) { return (d.n0 || 0) + (d.n1 || 0); }
/** Messages from the other side that the chat shows (not the safe's hidden key/signing plumbing). */
function lastShown(list) {
  for (let i = list.length - 1; i >= 0; i--) {
    const m = list[i];
    if (m.kind !== 6 || escLabel(m)) {
      // a second dispute statement answers the first one
      if (escLabel(m) === 'opened a dispute' && list.slice(0, i).some((x) => escLabel(x) === 'opened a dispute')) return { ...m, answered: true };
      return m;
    }
  }
  return null;
}
function shownIn(list) { return list.filter((m) => !m.mine && (m.kind !== 6 || escLabel(m))).length; }
/** Unread messages of a deal: what the other side wrote since I last looked at the chat. */
export function unreadOf(d) {
  const p = st.previews[d.deal];
  if (d.deal === st.current || !p || p.shown == null) return 0;
  return Math.max(0, p.shown - (st.seen[d.deal] ?? p.shown));
}
export const curDeal = computed(() => st.deals.find((x) => x.deal === st.current) || null);

/** The seller pressed “I've sent the item” in the open deal's chat (a plain chat message, from either view). */
/** The dispute form is open in the safe panel: the chat banner then hides "pay the seller" so a wrong click can't pay. */
export const disputing = ref(false);
export const itemSent = computed(() => !!(st.msgs && st.msgs.list.some((m) => ![1, 4, 5, 6].includes(m.kind) && /^I’ve sent the item/.test(m.safe_text || ''))));
export const waitingCount = computed(() => st.pendings.filter((x) => x.state === 'waiting').length);
export const unreadCount = computed(() => {
  let n = 0;
  for (const d of st.deals) if (!hiddenLink(d)) n += unreadOf(d);
  return n;
});

export function select(deal) {
  if (st.current !== deal) { st.dstate = null; st.detailsTab = false; st.msgs = null; st.esc = null; }
  st.current = deal;
  st.viewChat = true;
  msgsDirty = true;          // the person opened this chat: read it now, even if its count looks unchanged
  refresh();
}

let previewsLoaded = false;
/** The open chat must be read on the next tick whatever its count says (the person opened it, or acted in it). */
let msgsDirty = true;
async function loadPreviews() {
  const firstLoad = !previewsLoaded;
  for (const d of st.deals) {
    // the open chat is read by loadMessages (once): reading it here too was a second request per tick
    if (d.deal === st.current) continue;
    const total = dealTotal(d);
    const p = st.previews[d.deal];
    if (d.session && (!p || p.total !== total)) {
      try {
        const msgs = await api('GET', '/api/messages?deal=' + encodeURIComponent(d.deal));
        const shown = shownIn(msgs);
        if (!(d.deal in st.seen)) st.seen[d.deal] = firstLoad ? shown : 0;   // what was there when the app opened is not news; a chat that appears later is
        st.previews[d.deal] = { total, shown, last: lastShown(msgs) };
      } catch (e) { /* keep the old preview */ }
    }
  }
  previewsLoaded = true;
}

/** Reads the open chat. The message count (from the deal list, on this device) says whether anything can be new:
 *  a tick with the same count does not ask for the whole list again (А-113). `force` after the person opened the
 *  chat or did something in it, where a count can lag behind what the chat should show. */
/** After the person sent a message: show it now, without waiting for the next tick's sync. */
export function showSent() { return loadMessages(true).catch(() => {}); }

async function loadMessages(force) {
  const d = curDeal.value;
  if (!d || !d.session) return;
  const total = dealTotal(d);
  const p = st.previews[d.deal];
  if (!force && st.msgs && st.msgs.deal === d.deal && p && p.total === total) return;
  const list = await api('GET', '/api/messages?deal=' + encodeURIComponent(d.deal));
  if (d.deal !== st.current) return;
  const shown = shownIn(list);
  st.seen[d.deal] = shown;
  st.previews[d.deal] = { total, shown, last: lastShown(list) };
  if (!st.msgs || st.msgs.deal !== d.deal || JSON.stringify(st.msgs.list) !== JSON.stringify(list)) st.msgs = { deal: d.deal, list };
}

// ------------------------------------------------------------------------------------------ privileged requests

/** Asks ZBOND for a privileged action; it only becomes real after `y <id>` in the ZBOND window. */
const DONE_NOW = { '/api/accept': 'Price accepted', '/api/invitation/accept': 'Chat opened' };
const PREPARING = 'Preparing… you will be asked to approve in a moment';
const inflight = new Set();   // a second click while the first request is on its way does nothing
export async function request(path, body) {
  const key = path + ' ' + JSON.stringify(body || {});
  if (inflight.has(key)) return null;
  inflight.add(key);
  try { return await requestOnce(path, body); } finally { inflight.delete(key); }
}
async function requestOnce(path, body) {
  // building a payout to check takes a while in the browser engine (А-77.17): say so instead of looking stuck
  const slow = setTimeout(() => notice(PREPARING, false, 60000), 1500);
  try {
    const r = await api('POST', path, body);
    clearTimeout(slow);
    if (st.notice && st.notice.msg === PREPARING) st.notice = null;
    if (r && r.pending == null) { notice(DONE_NOW[path] || 'Done'); msgsDirty = true; refresh(); return r; }   // done at once, no window (А-58.5/6)
    if (r.again) notice('Already waiting for your approval in the secure window');
    st.sent[sentKey(path, body)] = { id: r.pending, done: 0 };
    announced(r.pending);
    await loadPending();
    return r;
  } catch (e) {
    clearTimeout(slow);
    notice(e.message, true);
    return null;
  }
}

/** A new pending id: show its toast even if an older one was dismissed. */
export function announced(id) {
  delete st.dismissed[id];
  st.toast = { id, until: 0 };
}

// After the secure window approves an action, its result reaches the forum chain only a few blocks later, and the
// state shown here changes only after that. Until then the button is hidden and the page says the action was sent;
// a refusal or an expired request shows the button again, and so does a state that never changed (3 min).
const SENT_KEEP_MS = 180000;
function sentKey(path, body) { return path + '|' + ((body && (body.deal || body.target)) || ''); }
/** An approved (or still waiting) request for `path` of this deal or target. */
export function sent(path, deal) { return !!st.sent[path + '|' + (deal || '')]; }
/** Escrow actions whose button an approved request hides (path → the `can` flags it answers). */
const ESC_HIDE = { join: ['join'], 'confirm-setup': ['confirm_setup'], seal: ['seal'], deposit: ['deposit', 'deposit_collateral'],
  cosign: ['cosign'], outcome: ['release', 'rule', 'agree_refund'], disclose: ['disclose'], dispute: ['dispute'] };
/** The escrow's `can` flags without the actions already approved and on their way to the chain. */
export function maskCan(c, deal) {
  const m = { ...(c || {}) };
  for (const [p, keys] of Object.entries(ESC_HIDE)) if (sent('/api/escrow/' + p, deal)) for (const k of keys) m[k] = false;
  return m;
}
/** An approved request of this deal waits for the chain. */
export function sentDone(deal) { return Object.entries(st.sent).some(([k, v]) => v.done && k.endsWith('|' + deal)); }
function syncSent() {
  const now = Date.now();
  for (const [k, v] of Object.entries(st.sent)) {
    const p = (st.pendings || []).find((x) => x.id === v.id);
    if (!p || p.state === 'declined' || p.state === 'failed' || p.state === 'expired') delete st.sent[k];
    else if (p.state === 'done' && !v.done) v.done = now;
    else if (v.done && now - v.done > SENT_KEEP_MS) delete st.sent[k];
  }
}
/** The shown state of a deal changed: approved actions of it are reflected now. */
function clearSent(deal) {
  for (const [k, v] of Object.entries(st.sent)) if (v.done && k.endsWith('|' + deal)) delete st.sent[k];
}

export async function loadPending() {
  const before = st.pendings.filter((x) => x.state === 'done').length;
  try {
    st.pendings = await api('GET', '/api/pending');
    st.pendingError = null;
    st.pendingLoaded = true;
  } catch (e) {
    if (!st.pendingLoaded) st.pendingError = e.message;
  }
  syncSent();
  if (st.pendings.filter((x) => x.state === 'done').length !== before) { profDirty = true; again = true; }
}

export async function loadProfile() {
  try {
    st.prof = await api('GET', '/api/profile');
    st.profError = null;
  } catch (e) {
    if (!st.prof) st.profError = e.message;
  }
}

/** The Zcash member wallet; a failed read keeps `walletError` so Home can explain it and offer Retry. */
export async function loadWallet() {
  try {
    st.wallet = await api('GET', '/api/wallet');
    st.walletError = null;
  } catch (e) {
    if (!st.wallet) st.walletError = e.message;
  }
}

/** Reads the deal list (kept on this device): its error is shown instead of a skeleton only before the first read. */
async function loadDeals() {
  try {
    const deals = await api('GET', '/api/deals');
    if (JSON.stringify(deals) !== JSON.stringify(st.deals)) st.deals = deals;
    st.dealsLoaded = true;
    st.dealsError = null;
  } catch (e) {
    if (!st.dealsLoaded) st.dealsError = e.message;
  }
}

/** "Start deal" with someone from Search or the directory: the simple path on Home (one approval adds the deal, opens
 *  the chat and sends the price, so the seller gets the request at once). Without a peer: the advanced dialog, which
 *  only adds the deal here and sends nothing yet. */
export function openDealDialog(peer) {
  if (peer && peer.id) { st.buyFrom = { seller: peer.nick || peer.id, n: Date.now() }; go('home'); return; }
  st.dialog.deal = { peer: peer || null, n: Date.now() };
}
export function openTermsDialog(prefill) { st.dialog.terms = { prefill: prefill || null, n: Date.now() }; }
export function openPresentDialog() { st.dialog.present = { n: Date.now() }; }
export function openArbitrateDialog() { st.dialog.arbitrate = { n: Date.now() }; }

// ------------------------------------------------------------------------------------------ escrow (DC-1 §12, FE-1 §8d)

/** Escrow is in this build and ZBOND was started with a lightwalletd. */
export const escrowOn = computed(() => !!(st.info && st.info.escrow && st.info.escrow.available));
/** The deal whose escrow the selected chat shows: the deal itself, or the main deal of an escrow link chat. */
export const escDeal = computed(() => {
  const d = curDeal.value;
  if (!d) return null;
  return d.link && d.link.main ? d.link.main : d.deal;
});

async function loadEscrow() {
  if (!escrowOn.value) { st.esc = null; st.wallet = null; return; }
  await loadWallet();
  const deal = escDeal.value;
  if (!deal) { st.esc = null; return; }
  let e;
  try { e = await api('GET', '/api/escrow?deal=' + encodeURIComponent(deal)); } catch (err) { e = { deal, error: err.message }; }
  if (escDeal.value !== deal) return;
  // what a button depends on: a change here means the chain took the approved action
  const sig = (x) => JSON.stringify(x && [x.can, x.phase, x.shared, x.request, x.disputes, x.ruling, x.result,
    x.forum && x.forum.appeal && [x.forum.appeal.can_appeal, x.forum.appeal.appeal, x.forum.appeal.cover]]);
  if (st.esc && st.esc.deal === deal && sig(e) !== sig(st.esc)) clearSent(deal);
  if (JSON.stringify(e) !== JSON.stringify(st.esc)) st.esc = e;
}

/** Opening a dispute only sends a chat message (no money moves): no window approval. With a sealed arbiter seat
 *  (А-60.3) it is also posted on the forum chain, signed by my ID: then ZBOND answers `{pending}` and the secure window
 *  asks first. Returns 'sent', 'pending' or false. */
export async function openDispute(deal, reason) {
  try {
    const r = await api('POST', '/api/escrow/dispute', { deal, reason });
    if (r && r.pending != null) { st.sent['/api/escrow/dispute|' + deal] = { id: r.pending, done: 0 }; announced(r.pending); await loadPending(); return 'pending'; }
    notice('Sent to the other side and the arbiter.'); refresh(); return 'sent';
  } catch (e) { notice(e.message, true); return false; }
}

// ------------------------------------------------------------------------------------------ search (deal directory)

export async function runSearch(q) {
  const s = st.search;
  const seq = ++s.seq;
  s.q = q;
  s.loading = true;
  try {
    const r = await api('GET', '/api/search?q=' + encodeURIComponent(q));
    if (seq !== s.seq) return;
    s.data = r;
  } catch (e) {
    if (seq === s.seq) s.data = { error: e.message };
  } finally {
    if (seq === s.seq) s.loading = false;
  }
}

// ------------------------------------------------------------------------------------------ refresh loop

const EVENTS = {
  session_opened: ['Private chat opened', false], anchor_accepted: ['Chat sealed by both of you', false],
  anchor_cosigned: ['You co-signed the chat seal', false], anchor_proposed: ['The other person asks you to co-sign the chat seal', false],
  rejected: ['Rejected an invalid message', true], dropped: ['Dropped a message', true],
  anchor_rejected: ['Rejected a chat seal', true], handshake_rejected: ['Rejected a handshake', true],
};

let busy = false;
let profDirty = false;   // an approval just finished: the name may have changed
let again = false;
let tick = 0;

/** The first `/api/sync` after sign-in can take minutes and blocks the engine's single thread, so it gets a longer
 *  budget than ordinary calls and a visible state: elapsed seconds while it runs, an error with Retry if it fails. */
const SYNC_TIMEOUT = 300000;
let syncTimer = null;
function syncBegin() {
  st.syncing = true;
  st.syncStarted = Date.now();
  st.syncSec = 0;
  clearInterval(syncTimer);
  syncTimer = setInterval(() => { if (st.syncing) st.syncSec = Math.round((Date.now() - st.syncStarted) / 1000); }, 1000);
}
function syncEnd(err) {
  st.syncing = false;
  clearInterval(syncTimer);
  syncTimer = null;
  if (err) {
    st.syncError = err;
    st.syncRetryAt = Date.now() + 60000;   // the engine may still be busy: do not call it again at once
  } else {
    st.syncDone = true;
    st.syncError = null;
    st.syncRetryAt = 0;
  }
}
/** The person pressed Retry: clear the error and start a fresh refresh now. */
export function retrySync() {
  st.syncError = null;
  st.syncRetryAt = 0;
  st.syncSec = 0;
  refresh();
}

export async function refresh() {
  if (!paired()) return;
  if (busy) { again = true; return; }
  if (st.syncError && Date.now() < st.syncRetryAt) return;   // the Retry button (or the cooldown) decides
  busy = true;
  try {
    // Fast local reads first: the deal list, the name card and the wallet render while the long sync is still running.
    if (!st.dealsLoaded) await loadDeals();
    if (!st.prof) await loadProfile();
    if (!st.wallet && escrowOn.value) await loadWallet();
    // The chats: the first sync after sign-in can take minutes, and while it runs every other request waits behind it.
    syncBegin();
    let s;
    try {
      s = await api('POST', '/api/sync', {}, { timeout: SYNC_TIMEOUT });
      syncEnd(null);
    } catch (e) {
      syncEnd(e.message);
      throw e;
    }
    for (const e of s.events || []) {
      const ev = EVENTS[e.type];
      // name the deal, so a notice seen on another page says which one
      const d = e.deal && (st.deals || []).find((x) => x.deal === e.deal);
      const inDeal = d && d.title ? ' · ' + d.title : '';
      if (ev) notice(ev[0] + (e.code ? ' (' + e.code + ')' : '') + (e.k && !/^anchor_/.test(e.type) ? ' #' + e.k : '') + inDeal, ev[1]);
      if (e.type === 'message' && e.kind === 1 && e.deal !== st.current) notice('New message about the price' + (inDeal || ' in a deal'));
      // a message from the other person (not a system line): a notification when this page is not in front, or
      // another chat is open
      if (e.type === 'message' && e.kind !== 4 && (document.hidden || e.deal !== st.current)) {
        const who = d ? personName(d.peer_nick, d.peer) : 'someone';
        notify('New message from ' + who, d && d.title ? 'In the deal “' + d.title + '”. Open ZBOND to read it.' : 'Open ZBOND to read it.', 'msg-' + e.deal, '#/deals');
      }
      if (e.type === 'message' && e.kind === 5) notice('A counterparty presented their deal history');
      if (e.type === 'censorship_proven') notice('Your proof went through: ' + e.what + ' is in the forum chain now, and validator #' + e.seat + ' has ' + e.faults + ' proven censorship fault' + (e.faults === 1 ? '' : 's') + ' on record.', false, 15000);
      if (e.type === 'censored') notice('The forum chain is holding back ' + e.what + ': validator #' + e.seat + ' took it at block ' + e.taken_at + ', still not in a block at ' + e.now + '. Proof kept.', true, 15000);
      if (e.type === 'escrow_broadcast') notice('Sent to the Zcash network. It shows on chain within a few minutes.');
    }
    await loadDeals();
    if (st.current && !curDeal.value) st.current = null;
    if (!st.current && st.deals.length && !matchMedia('(max-width: 860px)').matches) st.current = st.deals[0].deal;
    // chats first: a new message shows as soon as the sync has it, not after the slower calls below (А-114)
    const force = msgsDirty;
    msgsDirty = false;
    await loadMessages(force);
    const before = unreadCount.value;
    await loadPreviews();
    if (unreadCount.value > before) notice('New message' + (unreadCount.value > 1 ? 's' : '') + ': ' + unreadCount.value + ' unread in My deals', false, 6000);
    // what rarely changes is read every 4th tick (about 10 s)
    const slow = tick % 4 === 0;
    if (!st.prof || profDirty || slow || view.value === 'profile') { profDirty = false; await loadProfile(); }
    tick++;
    const d = curDeal.value;
    if (d) {
      const sd = await api('GET', '/api/state?deal=' + encodeURIComponent(d.deal));
      if (sd.deal === st.current && JSON.stringify(sd) !== JSON.stringify(st.dstate)) st.dstate = sd;
    }
    await loadEscrow();
    try {
      const iv = await api('GET', '/api/invitations');
      if (JSON.stringify(iv) !== JSON.stringify(st.invites)) {
        // a new request (a deal offer, or "be my arbiter") is news on every page, not only on Home
        for (const x of iv || []) if (!knownInvites.has(x.deal)) {
          notice(personName(x.nick, x.buyer) + ' sent you a private request: open Home to see it', false, 9000);
          notify(personName(x.nick, x.buyer) + ' sent you a private request', 'Open ZBOND to see it.', 'inv-' + x.deal, '#/home');
        }
        st.invites = iv;
      }
      for (const x of iv || []) knownInvites.add(x.deal);
    } catch (e) { /* older ZBOND */ }
    try { const cs = ((await api('GET', '/api/escrow/cases')) || {}).cases || []; if (JSON.stringify(cs) !== JSON.stringify(st.cases)) st.cases = cs; } catch (e) { /* escrow off */ }
    if (slow) {
      try { const p = await api('GET', '/api/forum/pin'); st.repin = p && p.differs ? p : null; } catch (e) { /* no forum chain */ }
      try { const w = ((await api('GET', '/api/chain/withheld')) || {}).withheld || []; if (JSON.stringify(w) !== JSON.stringify(st.withheld)) st.withheld = w; } catch (e) { /* no forum chain */ }
    }
    const n = unreadCount.value + (st.invites || []).length;
    if (typeof document !== 'undefined') document.title = (n ? '(' + n + ') ' : '') + baseTitle;
    await loadPending();
  } catch (e) {
    if (paired() && !st.offline) notice(e.message, true);
  } finally {
    busy = false;
    if (again) { again = false; refresh(); }
  }
}

// ------------------------------------------------------------------------------------------ start

const knownInvites = new Set();   // requests already announced (and those there when the app opened: notified on Home)
const baseTitle = typeof document !== 'undefined' ? document.title.replace(/^\(\d+\) /, '') : '';

export async function loadInfo() {
  st.info = await api('GET', '/api/info');
}

export async function start() {
  setHooks({
    revoked: (msg) => { st.paired = false; st.pairError = msg; },
    reach: (ok) => { st.offline = !ok; },
  });
  window.addEventListener('hashchange', onRoute);
  const err = await pair();
  if (err) st.pairError = err;
  st.paired = paired();
  if (!st.paired) return;
  onRoute();
  try { await loadInfo(); } catch (e) { notice(e.message, true); }
  await refresh();
  setInterval(refresh, 2500);
  setInterval(() => { if (st.toast.until) st.now = Date.now(); }, 1000);
}
