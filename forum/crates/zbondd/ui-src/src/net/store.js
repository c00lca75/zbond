// Network data only through ZBOND's read-only proxy (FE-1 §8b): GET /api/chain?path=… — same origin, pairing token,
// allowlisted GET routes. The browser never talks to the node. Polls only while a Network page is shown.
import { reactive, shallowRef, computed } from 'vue';
import { api, paired } from '../api.js';
import { st } from '../store.js';
import { model, CAT_LABEL } from './model.js';
import { reveal, shortN, zec, int, nodeBase } from '../util.js';

const POLL_MS = 2000;

export const S = shallowRef(null);   // last /status
export const M = shallowRef(null);   // model derived from S
export const net = reactive({ err: null, active: false, beat: 0, updated: '' });
let lastText = '';
let lastHeight = null;
let inflight = false;
let statusAt = 0;

export const nodeAddr = computed(() => (st.info && st.info.node) || null);
export const nodeUrl = computed(() => nodeBase(st.info && st.info.node_url) || null);

export function fetchJSON(path) {
  const qi = path.indexOf('?');
  const p = qi >= 0 ? path.slice(0, qi) : path;
  return api('GET', '/api/chain?path=' + encodeURIComponent(p) + (qi >= 0 ? '&' + path.slice(qi + 1) : ''));
}

export function pollNow() {
  if (inflight || !nodeUrl.value || !paired()) return Promise.resolve();
  inflight = true;
  return api('GET', '/api/chain?path=%2Fstatus').then((j) => {
    statusAt = Date.now();
    const text = JSON.stringify(j);
    const wasErr = net.err;
    net.err = null;
    if (text !== lastText || wasErr) {
      lastText = text;
      S.value = j;
      M.value = model(j);
    }
    if (lastHeight !== null && j.height !== lastHeight) net.beat++;
    lastHeight = j.height;
    net.updated = new Date().toLocaleTimeString('en-GB');
  }, (e) => {
    net.err = String(e.message || e);
  }).then(() => { inflight = false; });
}

setInterval(() => { if (net.active) pollNow(); }, POLL_MS);

export function setActive(on) {
  net.active = on;
  if (on) pollNow();
}

export function nickOf(id) {
  const r = M.value && M.value.byId[id];
  return r && r.nick !== null ? r.nick : null;
}

// ------------------------------------------------------------------ search (used by the global search box)

const sq = reactive({ remote: [], seq: 0 });
let sqTimer = null;

/** Network result groups for `raw`. Items: { href, glyph: {kind, …}, title, sub, kind }. Pure: reads the current
 *  status and the block-hash lookups (lookupBlocks), both reactive. */
export function searchGroups(raw) {
  if (!nodeUrl.value) return [];
  const q = raw.trim();
  const lq = q.toLowerCase();
  const groups = [];
  const s = S.value, m = M.value;
  if (!q || !s || !m) return groups;
  const isHex = /^[0-9a-f]+$/.test(lq);
  const members = m.members.filter((r) => (r.nick !== null && r.nick.toLowerCase().indexOf(lq.replace(/^@/, '')) === 0) || (isHex && lq.length >= 6 && r.id.indexOf(lq) === 0))
    .slice(0, 6).map((r) => ({ href: '#/member/' + r.id, glyph: { kind: 'ident', id: r.id }, title: r.nick !== null ? '@' + reveal(r.nick) : 'Unnamed identity',
      sub: shortN(r.id, 12, 6) + (r.registered ? ' · since @' + r.registered : ''), kind: 'Governance ID' }));
  if (members.length) groups.push(['Network · Members', members]);
  const props = m.props.filter((x) => (isHex && lq.length >= 4 && x.p.id.indexOf(lq) === 0) || (lq.length >= 2 && typeof x.p.title === 'string' && x.p.title.toLowerCase().indexOf(lq) >= 0))
    .slice(0, 6).map((x) => ({ href: '#/proposal/' + x.p.id, glyph: { kind: 'icon', name: 'doc' }, title: reveal(x.p.title) || '(untitled proposal)',
      sub: shortN(x.p.id, 10, 4) + ' · ' + zec(x.p.amount) + ' · ' + CAT_LABEL[x.cat], kind: 'Proposal' }));
  if (props.length) groups.push(['Network · Proposals', props]);
  const blocks = [];
  const hm = lq.replace(/^#/, '');
  if (/^\d+$/.test(hm) && hm.length < 16) {
    const h = parseInt(hm, 10);
    if (h >= 1 && h <= s.height) blocks.push({ href: '#/block/' + h, glyph: { kind: 'text', text: '#' }, title: 'Block #' + int(h), sub: h === s.height ? 'chain tip' : (s.height - h) + ' blocks below the tip', kind: 'Height' });
  }
  sq.remote.forEach((b) => {
    if (b.prefix !== lq) return;
    b.hits.forEach((x) => {
      if (blocks.some((y) => y.href === '#/block/' + x.height)) return;
      blocks.push({ href: '#/block/' + x.height, glyph: { kind: 'text', text: '#' }, title: 'Block #' + int(x.height), sub: shortN(x.block_hash, 16, 6), kind: 'Hash' });
    });
  });
  if (blocks.length) groups.push(['Network · Blocks', blocks]);
  return groups;
}

/** Refreshes /status for the search when it is missing or older than 10 s. */
export function refreshIfStale() {
  if (nodeUrl.value && (!S.value || Date.now() - statusAt > 10000)) pollNow();
}

/** Starts a debounced block-hash prefix lookup for `raw` (called on input, not from render). */
export function lookupBlocks(raw) {
  if (!nodeUrl.value) return;
  const lq = raw.trim().toLowerCase();
  clearTimeout(sqTimer);
  if (/^[0-9a-f]{6,64}$/.test(lq) && !sq.remote.some((b) => b.prefix === lq)) {
    const my = ++sq.seq;
    sqTimer = setTimeout(() => {
      fetchJSON('/find-block?prefix=' + lq).then((j) => {
        if (my !== sq.seq) return;
        sq.remote = [{ prefix: lq, hits: j.blocks || [] }];
      }, () => {});
    }, 140);
  }
}
