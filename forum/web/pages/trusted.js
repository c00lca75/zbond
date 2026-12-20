// The trusted window of the web version (D-88, docs/architecture/55-web-only-client.md §2): the ZBOND console. It shows
// what ZBOND prints (stderr) and sends console lines (`y <id>`, `n <id>`, `pair`), as the terminal of the native ZBOND.
// Text only (textContent); no framework; the app page has no access to what is typed here except through ZBOND itself.

import * as pk from './passkey.js';

const $ = (id) => document.getElementById(id);
// D-99: the person may approve inside the app page; then this page is a same-origin frame of it (the gateway allows
// framing of this page by its own origin only) and tells the app when it needs the person, so the panel opens.
const EMBED = window.parent !== window;
let locked = false;   // the console view is hidden until the password (or passkey) is given again
// D-101: opened as a popup; the gateway's COOP header already cut the opener off, this covers other servers
if (window.opener) try { window.opener = null; } catch (_) {}
if (EMBED) document.documentElement.classList.add('embed');
function need(v, setup) { if (EMBED) window.parent.postMessage({ t: 'zbond-trusted', need: !!v, setup: !!setup, locked }, location.origin); }
// The dialog in the app is as tall as this page: the idle console is short, a request or the recovery key makes it
// grow (the app caps the frame at the viewport). Only the body's own height is sent, never the frame's viewport.
let reportedH = 0;
function reportHeight() {
  if (!EMBED) return;
  const h = Math.ceil(document.body.scrollHeight) || 0;
  if (h > 40 && h !== reportedH) { reportedH = h; window.parent.postMessage({ t: 'zbond-trusted', height: h }, location.origin); }
}
if (EMBED) {
  if (typeof ResizeObserver === 'function') new ResizeObserver(reportHeight).observe(document.body);
  addEventListener('load', reportHeight); setTimeout(reportHeight, 60);
}
// A page served over plain http from another address is not a secure context: the browser hides WebCrypto and passkeys,
// and "Create account" would fail with a bare TypeError. Say what to do instead, and stop here.
if (!window.isSecureContext || !globalThis.crypto || !crypto.subtle) {
  const host = location.hostname;
  const name = /^\d+(\.\d+){3}$/.test(host) ? host.replace(/\./g, '-') + '.sslip.io' : host;
  const origin = location.protocol + '//' + name + (location.port ? ':' + location.port : '');
  const sub = $('sub');
  if (sub) sub.textContent = 'This browser does not treat ' + location.origin + ' as a secure page, so it gives it no encryption '
    + 'and no passkeys. Open it over HTTPS, or on the computer that runs it as http://localhost' + (location.port ? ':' + location.port : '')
    + '. On another device in Chrome or Edge: chrome://flags/#unrestricted-insecure-origins-treated-as-secure, add '
    + origin + ', Relaunch, then open ' + origin + '/ (by this name, not the bare IP).';
  throw new Error('not a secure context');
}
// D-101: the secure window is only ever the app's small popup (or its panel, D-99). Opened as a plain tab — a typed
// or bookmarked address — it goes to the app, whose "Get started" opens it as a popup. On a phone a popup is a tab anyway.
const PHONE = matchMedia('(max-width: 600px), (pointer: coarse)').matches;
if (!EMBED && location.hash !== '#w' && location.hash !== '#restore' && !PHONE) {
  location.replace('./');
  throw new Error('the secure window opens from the app');
}
let hasPasskey = false;   // the unlocked account has a passkey: approvals, seed and pairing are signed with it
// Trusted Types (require-trusted-types-for 'script'): one policy, which admits exactly the engine script.
const ttPolicy = globalThis.trustedTypes
  ? trustedTypes.createPolicy('zbondd-worker', { createScriptURL: (u) => { if (u !== './engine.js') throw new Error('engine URL only'); return u; } })
  : { createScriptURL: (u) => u };
const ENGINE = ttPolicy.createScriptURL('./engine.js');
// No SharedWorker (Android Chrome): the app page runs the engine in a dedicated Worker and hands this frame its own
// MessagePort to it (the page is trusted in that mode anyway: role 'both'). Messages wait until the port arrives.
let port;
if (typeof SharedWorker === 'function') port = new SharedWorker(ENGINE, { type: 'module', name: 'zbondd@__ZBOND_BUILD__' }).port;   // same name as the app page's
else {
  const queue = []; let real = null;
  port = { postMessage: (m) => (real ? real.postMessage(m) : queue.push(m)), start() {}, onmessage: null };
  window.addEventListener('message', (e) => {
    if (real || e.origin !== location.origin || e.source !== window.parent || !e.data || e.data.t !== 'zbond-port' || !e.ports[0]) return;
    real = e.ports[0]; real.onmessage = (x) => port.onmessage && port.onmessage(x); real.start();
    for (const m of queue.splice(0)) real.postMessage(m);
  });
  if (EMBED) window.parent.postMessage({ t: 'zbond-trusted', wantPort: true }, location.origin);
}
let seq = 0;
const waiting = new Map();
const open = new Map();   // pending confirmations seen in the log: id → {fp, zat, lines}
// The first line of ZBOND's CONFIRM block, in plain words (the full block stays under "Details").
const TITLES = [
  [/^START A DEAL/, 'Start a deal'], [/^ACCEPT A DEAL INVITATION/, 'Open a private chat'],
  [/^ACCEPT DEAL TERMS/, 'Accept the price'], [/^PROPOSE DEAL TERMS/, 'Propose a price'],
  [/^PUBLISH DIRECTORY PROFILE/, 'Save your name'], [/^CREATE ZCASH MEMBER WALLET/, 'Create your wallet'],
  [/^CREATE DEAL ESCROW/, 'Set up the safe and pay'], [/^JOIN DEAL ESCROW/, 'Join the safe for this deal'],
  [/^APPROVE ESCROW SETUP/, 'Confirm the safe'], [/^DEPOSIT YOUR SELLER COLLATERAL/, 'Put down your guarantee'],
  [/^DEPOSIT INTO THE ESCROW/, 'Pay into the safe'], [/^CO-SIGN ESCROW (REFUND|COMPENSATE)/, 'Get your money back'], [/^CO-SIGN ESCROW/, 'Receive the money'],
  [/^ARBITER RULING.*assigned arbiter/, 'Your decision as the drawn arbiter'], [/^ARBITER RULING/, 'Your decision in the dispute'], [/^BUYER: I CONFIRM RECEIPT/, 'Pay the seller'], [/^SELLER: I AGREE TO REFUND/, 'Refund the buyer'], [/^ACT AS ARBITER/, 'Be the arbiter for a deal'],
  [/^OPEN PQ SESSION/, 'Open a private chat'], [/^ADD DEAL/, 'Add a deal'],
  [/TRANSCRIPT ANCHOR/, 'Seal the chat as proof'], [/^PRESENT VERIFIABLE/, 'Show your deal history'],
  [/^SHOW OUR CHAT TO THE ARBITER/, 'Show your chat to the arbiter'],
  [/^SEAL THE ARBITER'S KEY PIECE/, 'Seal the arbiter seat'], [/^OPEN A DISPUTE/, 'Open a dispute'], [/^SEND YOUR SIDE OF THE DISPUTE/, 'Send your side'],
];
function plainTitle(first) { for (const [re, t] of TITLES) if (re.test(first)) return t; return first.toLowerCase().replace(/^./, (c) => c.toUpperCase()); }
// D-89: web_wallet_soft_cap. Above it the web version warns (does not forbid). With a passkey a script on this origin
// cannot approve; without one it could (А-36.4), so the warning stays either way.
const WEB_WALLET_SOFT_CAP_ZAT = 1_000_000_000;   // 10 ZEC
let inConfirm = null;
let seedHex = '';     // id of the CONFIRM block being printed

function send(m) {
  const re = ++seq;
  return new Promise((ok, no) => { waiting.set(re, { ok, no }); port.postMessage({ ...m, re }); });
}

port.onmessage = (e) => {
  const m = e.data || {};
  if (m.t === 'log') return addLine(m.line);
  if (m.t === 'progress') return progress(m);
  if (m.t === 'pair-request') return askPair();
  if (m.t === 'restart') { setTimeout(() => location.reload(), 600); return; }
  if (m.t === 'erased') { setTimeout(() => location.replace(location.pathname), 2500); return; }
  const w = m.re && waiting.get(m.re);
  if (w) { waiting.delete(m.re); if (m.t === 'error') w.no(new Error(m.error)); else w.ok(m); }
};
port.start();

/** А-62 (10): another app tab asked to connect. Only the person lets it in, with the passkey. */
let pairAsk = null;   // the «new tab» card survives redraws of the approvals list
function askPair() {
  let d = pairAsk;
  if (!d) {
    d = el('div', 'confirm'); d.id = 'pair-ask';
    d.append(el('h3', null, 'A new tab wants to open your account'));
    d.append(el('p', null, 'You opened the app in another tab, or reloaded it? Let it in. If you did not, ignore this: a page you did not open may be trying to read your chats.'));
    const y = el('button', 'big', 'Let the new tab in'); y.type = 'button'; y.id = 'pair-yes';
    const n = el('button', 'ghost', 'Ignore'); n.type = 'button';
    y.onclick = async () => { d.remove(); pairAsk = null; syncIdle(); await run('pair'); };
    n.onclick = () => { d.remove(); pairAsk = null; syncIdle(); };
    const row = el('div', 'row'); row.append(y, n); d.append(row);
    pairAsk = d;
  }
  $('confirms').prepend(d);
  syncIdle();
}

function addLine(line) {
  const log = $('log');
  const atEnd = log.scrollTop + log.clientHeight >= log.scrollHeight - 4;
  log.append(document.createTextNode(line + '\n'));
  if (atEnd) log.scrollTop = log.scrollHeight;
  // A CONFIRM block (zbondd `confirm_block`): its header, lines that each start with `│ `, and its footer. Only the
  // header and footer are ZBOND's own lines: text of the other person inside the block is never one, so a deal title
  // or a dispute reason cannot close the real block or open a fake one. A request already shown is never replaced.
  const c = /^┌── CONFIRM #(\d+) ── fingerprint: ([a-z]+-[a-z]+(?: [a-z]+-[a-z]+)*)$/.exec(line);
  if (c) {
    inConfirm = open.has(c[1]) ? null : c[1];
    if (inConfirm) { open.set(c[1], { fp: c[2], zat: 0, lines: [] }); drawConfirms(); }
  } else if (inConfirm) {
    if (line === '└── type `y ' + inConfirm + '` to approve or `n ' + inConfirm + '` to decline') inConfirm = null;
    else if (line.startsWith('│ ') && open.has(inConfirm)) {
      const l = line.slice(2);
      const b = open.get(inConfirm);
      b.lines.push(l);
      const a = /^\s+amount\s+[\d.]+ ZEC \((\d+) zat/.exec(l);   // the amount line of ZBOND's money confirmations
      if (a && !b.zat) b.zat = Number(a[1]);
      drawConfirms();
    }
  }
  const done = /^#(\d+): (?:done|FAILED|declined|expired|already|no such)/.exec(line);   // ZBOND's confirm() answers
  if (done && open.has(done[1])) { open.delete(done[1]); drawConfirms(); }
}

/** One plain sentence: what happens if I approve, and whether money moves. Built from ZBOND's own block. */
function summary(first, rest) {
  const f = {};
  for (const l of rest) { const m = /^\s+([a-z][a-z ]*?)\s{2,}(.+)$/i.exec(l); if (m && !(m[1] in f)) f[m[1].trim()] = m[2].trim(); }
  const clean = (v) => (v || '').replace(/\s*\((?:signed profile verified|\d+ zat(?:oshi)?|unix \d+)\)/g, '').trim();
  const amt = (/[\d.]+ ZEC/.exec(f.amount || f.price || '') || [''])[0];
  const nick = (rest.map((l) => /^\s+nick\s+(@\S+)/.exec(l)).find(Boolean) || [])[1] || 'this';
  // the payout lines of a signing block: "payout  0.9999 ZEC (99990000 zat) → the buyer"
  const pays = rest.map((l) => /^\s+payout\s+([\d.]+ ZEC) \(\d+ zat\) → the (buyer|seller)/.exec(l)).filter(Boolean).map((m) => ({ amt: m[1], to: m[2] }));
  // names from the block's own "buyer  @alice" lines (ZBOND's verified directory names), else the role
  const nm = (role) => (/^@\w+(~[0-9a-f]+)?$/.test(f[role] || '') ? `${f[role]} (${role})` : `the ${role}`);
  const paysText = pays.map((p) => `${p.amt} to ${nm(p.to)}`).join(' and ');
  const feeZat = (/fee (\d+) zat/.exec(rest.find((l) => /^\s+total\s/.test(l)) || '') || [])[1];
  const feeText = feeZat ? ` (a network fee of ${(Number(feeZat) / 1e8).toFixed(4).replace(/0+$/, '').replace(/\.$/, '')} ZEC is taken out of the safe)` : '';
  if (/^START A DEAL/.test(first)) return `Start buying “${f.item}” from ${clean(f.seller)} for ${amt}${f.deadline ? `, delivered by ${clean(f.deadline)}` : ''}. No money moves yet: you pay later, into the safe.`;
  if (/^ACCEPT A DEAL INVITATION/.test(first)) return `Open a private chat with ${clean(f.buyer)}. You see what they propose next. Nothing is agreed or paid yet.`;
  if (/^PUBLISH DIRECTORY PROFILE/.test(first)) return `Save ${nick} as your public name, so others can find you.` + (rest.some((l) => /WARNING/.test(l)) ? ' Warning: someone else already uses this name.' : '');
  if (/^CREATE ZCASH MEMBER WALLET/.test(first)) return 'Create your wallet on this device. No money moves.';
  if (/^ACCEPT DEAL TERMS/.test(first)) return `Agree to the price: ${amt}${f.text ? ` for “${f.text}”` : ''}${f.deadline ? `, delivered by ${clean(f.deadline)}` : ''}. No money moves yet.`;
  if (/^PROPOSE DEAL TERMS/.test(first)) return `Offer ${amt}${f.text ? ` for “${f.text}”` : ''}. No money moves yet.`;
  const what = `${f.item ? ` for “${f.item}”` : ''}${f.deadline ? `, delivered by ${clean(f.deadline)}` : ''}`;
  // А-60.1: a sealed arbiter seat: nobody is named; the forum network draws an arbiter by lot only after a dispute
  const noArb = 'No arbiter is chosen now: if one of you opens a dispute, the forum network draws one by lot. Until then nobody else holds a key to this safe.';
  // А-103 one button: this approval also pays, by itself, once the safe is ready
  const paysSelf = rest.some((l) => /PAYS BY ITSELF/.test(l));
  if (/^CREATE DEAL ESCROW/.test(first) && paysSelf && /SEALED arbiter seat/.test(first)) return `Pay ${amt} safely${what}. The money goes into the safe by itself once the seller joins. ${noArb}`;
  if (/^CREATE DEAL ESCROW/.test(first) && paysSelf) return `Pay ${amt} safely${what}. The money goes into the safe by itself once the seller joins.`;
  if (/^CREATE DEAL ESCROW/.test(first) && /SEALED arbiter seat/.test(first)) return `Set up the ${amt} safe${what}. ${noArb} No money moves yet.`;
  if (/^JOIN DEAL ESCROW/.test(first) && /SEALED arbiter seat/.test(first)) return `Join the ${amt} safe the buyer set up${what}. ${noArb} This is your deal: check the price, item and date. No money moves yet.`;
  if (/^SEAL THE ARBITER'S KEY PIECE/.test(first)) {
    const n = (/sealed to (\d+) validators/.exec(f.fact || '') || [])[1];
    return `Seal the arbiter seat of your ${amt} safe: its key piece goes, locked, to ${n ? n + ' ' : 'the '}forum validators. Nobody can use it unless one of you opens a dispute. This is posted on the forum chain, signed by you. No money moves.`;
  }
  if (/^(OPEN A DISPUTE|SEND YOUR SIDE OF THE DISPUTE)/.test(first)) {
    // the person's own words go last, as written (no punctuation of ours after them)
    const why = f.reason ? ` Your words: “${f.reason}”` : '';
    if (/ALREADY OPEN/.test(rest.join('\n'))) return `Send your side of the dispute. The dispute is already on the forum chain; the arbiter drawn by lot reads both sides. No money moves now.${why}`;
    return `Open a dispute. It is recorded on the forum chain (anyone can see that this deal is disputed, not why). The forum network then draws one arbiter by lot to decide who gets the money. No money moves now.${why}`;
  }
  if (/^CREATE DEAL ESCROW/.test(first)) return `Set up the ${amt} safe${what} with arbiter ${(/\((@[\w~]+)\)/.exec(f.arbiter || '') || [])[1] || 'you chose'}. No money moves yet.`;
  if (/^JOIN DEAL ESCROW/.test(first)) {
    const who = (v) => (/(@[\w~]+)/.exec(v || '') || [])[1];
    const arb = who(f.arbiter);
    return /as the arbiter/.test(first)
      ? `Join the ${amt} safe as its arbiter. Money leaves it only when 2 of the 3 of you agree; you can’t move it alone. No money moves.`
      : `Join the ${amt} safe the buyer set up${what}${arb ? `, with ${arb} as the arbiter` : ''}. This is your deal: check the price, item and date. Money leaves it only when 2 of the 3 of you agree. No money moves yet.`;
  }
  if (/^APPROVE ESCROW SETUP/.test(first)) return `Confirm the safe for ${amt}. After this ${/you = buyer/.test(first) ? 'you' : 'the buyer'} can pay into it.`;
  if (/^DEPOSIT YOUR SELLER COLLATERAL/.test(first)) return `Pay your guarantee from your wallet into the safe.`;
  if (/^DEPOSIT INTO THE ESCROW/.test(first)) return `Pay ${amt || 'the price'} from your wallet into the safe, plus a tiny network fee (about 0.0001 ZEC). It stays locked until 2 of 3 people agree.`;
  if (/^BUYER: I CONFIRM RECEIPT/.test(first)) return 'You confirm you received what you bought. The money in the safe goes to the seller: their app adds the second signature by itself. This cannot be undone.';
  if (/^SELLER: I AGREE TO REFUND/.test(first)) return 'You agree to give the buyer their money back from the safe. This cannot be undone.';
  if (/^CO-SIGN ESCROW/.test(first)) {
    const why = /requested by the arbiter/.test(rest.join('\n')) ? 'The arbiter decided for you and already signed.' : /BUYER CONFIRMED RECEIPT/.test(rest.join('\n')) ? `${nm('buyer')} confirmed they received it and already signed.` : /SELLER AGREED TO REFUND/.test(rest.join('\n')) ? `${nm('seller')} agreed to give your money back and already signed.` : '';
    const get = pays.length ? `Get ${pays.map((p) => p.amt).join(' + ')} into your wallet${feeText}.` : 'Sign the payout from the safe.';
    if (/COMPENSATION TO YOU/.test(first)) return `${why} ${get} That is your payment back plus compensation from the seller’s guarantee. Your signature sends it; this cannot be undone.`.trim();
    return `${why} ${get} Your signature sends it; this cannot be undone.`.trim();
  }
  if (/^ACT AS ARBITER/.test(first)) {
    const who = (v) => (/\((@[\w~]+)/.exec(v || '') || [])[1] || 'a party';
    return `Be the arbiter between ${who(f.buyer)} (buyer) and ${who(f.seller)} (seller)${amt ? ` and join their ${amt} safe` : ''}. If they disagree, you decide who gets the money in it. You never hold it and can’t move it alone. No money moves.`;
  }
  if (/^SHOW OUR CHAT TO THE ARBITER/.test(first)) {
    const to = (/(@[\w~]+)/.exec(f.to || '') || [])[1] || 'the arbiter';
    return `Let ${to}, the arbiter of your safe, read your whole deal chat (every message, signed by both of you), so the decision rests on what was really said. Once shown, you can’t take it back. No money moves now; ${to} decides who gets the money in the safe.`;
  }
  if (/TRANSCRIPT ANCHOR/.test(first)) {
    // the counts come from the CONFIRM block ZBOND prints for exactly what is signed
    const m = /buyer msgs (\d+), seller msgs (\d+)/.exec(rest.join('\n'));
    const cnt = m ? ` (${m[1]} messages from the buyer, ${m[2]} from the seller)` : '';
    const tail = 'Together your two signatures prove this deal and its chat happened. It shows how many messages there were, never what was written. No money moves.';
    return /^CO-SIGN/.test(first)
      ? `Co-sign the seal of this deal’s chat${cnt}. The other person signed it first; your app checks it against your own copy of the chat. ${tail}`
      : `Seal this deal’s chat${cnt}: you sign it now and the other person co-signs. ${tail}`;
  }
  if (/^ARBITER RULING/.test(first)) {
    const out = pays.length ? `: ${paysText}${feeText}` : '';
    if (/COMPENSAT/.test(first)) return `Your decision: ${nm('buyer')} gets the money back plus compensation from the seller’s guarantee${out}. Final: this cannot be undone. (${nm('buyer')}’s app checks it and adds the second signature.)`;
    if (/RELEASE/.test(first)) return `Your decision: ${nm('seller')} gets ${pays.length === 1 ? pays[0].amt : 'the money'}${feeText}; ${nm('buyer')} gets nothing back. Final: this cannot be undone. (${nm('seller')}’s app checks it and adds the second signature.)`;
    if (/REFUND/.test(first)) return `Your decision: ${nm('buyer')} gets ${pays.length === 1 ? pays[0].amt : 'the money'} back${feeText}; ${nm('seller')} gets nothing. Final: this cannot be undone. (${nm('buyer')}’s app checks it and adds the second signature.)`;
    return first.replace(/^ARBITER RULING:\s*/, 'Your decision: ');
  }
  return plainTitle(first) + '.';
}

// The wait while the account opens: each step with a live timer, then how long it took.
const STEPS = {
  load: ['Loading the engine', 'ZBOND compiled to WebAssembly'],
  kdf: ['Deriving your key from the password', 'Argon2id, memory-hard: slow on purpose, so guessing is slow too'],
  decrypt: ['Decrypting your account', 'AES-256-GCM over your keys, chats and wallet'],
  keys: ['Making your keys', 'ML-KEM-1024 + X25519, ML-DSA-87 + Ed25519 and a Zcash wallet'],
  save: ['Encrypting and saving', 'AES-256-GCM, kept in this browser only'],
  start: ['Starting ZBOND', 'your own node: chats, the safe, the forum chain'],
};
let progT0 = 0, progTimer = 0;
const progRows = new Map();
function progStart(create) {
  progRows.clear(); $('prog-steps').replaceChildren();
  $('prog-title').textContent = create ? 'Creating your account' : 'Opening your account';
  progT0 = performance.now(); clearInterval(progTimer);
  progTimer = setInterval(() => {
    $('prog-total').textContent = ((performance.now() - progT0) / 1000).toFixed(1) + ' s';
    for (const r of progRows.values()) if (!r.done) r.t.textContent = ((performance.now() - r.t0) / 1000).toFixed(1) + ' s';
  }, 100);
}
function progStop() { clearInterval(progTimer); }
function progress(m) {
  const d = STEPS[m.id]; if (!d) return;
  let r = progRows.get(m.id);
  if (!r) {
    const li = el('li', 'prog-step run'); const ic = el('span', 'prog-ic'); const tx = el('div', 'prog-tx');
    tx.append(el('b', null, d[0]), el('small', null, d[1])); const t = el('span', 'prog-t', '0.0 s');
    li.append(ic, tx, t); $('prog-steps').append(li);
    r = { li, t, t0: performance.now(), done: false }; progRows.set(m.id, r);
  }
  if (m.done) { r.done = true; r.li.classList.replace('run', 'ok'); r.t.textContent = m.ms < 1000 ? m.ms + ' ms' : (m.ms / 1000).toFixed(2) + ' s'; }
}

function el(tag, cls, text) { const e = document.createElement(tag); if (cls) e.className = cls; if (text != null) e.textContent = text; return e; }

const shownCards = new Set();
function drawConfirms() {
  const box = $('confirms'); box.replaceChildren(...(pairAsk ? [pairAsk] : []));
  syncIdle();
  for (const [id, { zat, lines }] of open) {
    const d = el('div', 'confirm');
    if (shownCards.has(id)) d.classList.add('stay'); else shownCards.add(id);   // slide in once, not at every redraw
    const first = lines[0] || '';
    d.append(el('h2', null, plainTitle(first)));
    d.append(el('p', 'what', summary(first, lines.slice(1))));
    if (zat > WEB_WALLET_SOFT_CAP_ZAT) {
      d.classList.add('big');
      d.append(el('p', 'warn', `${zat / 1e8} ZEC is above the web soft cap of ${WEB_WALLET_SOFT_CAP_ZAT / 1e8} ZEC. `
        + 'For large amounts use the native ZBOND: in the browser a script on this site could approve in your place.'));
    }
    const y = el('button', 'big', 'Approve'); y.type = 'button';
    const n = el('button', 'ghost', 'Decline'); n.type = 'button';
    y.onclick = () => { d.classList.add('leaving'); run(`y ${id}`); }; n.onclick = () => { d.classList.add('leaving'); run(`n ${id}`); };
    const row = el('div', 'row'); row.append(y, n); d.append(row);
    const det = el('details', 'det'); det.append(el('summary', null, 'Details'), el('pre', null, lines.join('\n'))); d.append(det);
    box.append(d);
  }
}

async function run(line) {
  const parts = line.trim().split(/\s+/);
  const purpose = parts[0] === 'y' && parts.length === 2 ? 'y:' + parts[1] : parts[0] === 'pair' ? 'pair' : parts[0] === 'ask' && parts.length === 2 ? 'ask' : null;
  try {
    if (purpose) await pk.withPasskey(send, hasPasskey, purpose, { t: 'console', line });
    else await send({ t: 'console', line });
    // sent: ZBOND answers "#id: done/declined/…" and addLine drops the card then. On an error (passkey prompt
    // cancelled, worker error) the card stays, since ZBOND is still waiting for a decision on #id.
    const m = /^[yn] (\d+)$/.exec(line.trim()); if (m) { open.delete(m[1]); drawConfirms(); }
  } catch (e) { addLine('error: ' + e.message + ' (the request is still waiting: press Approve or Decline again)'); }
}

function showSetup(st) {
  $('setup').hidden = false; $('console').hidden = true;
  need(true, true);
  const create = st.vault === 'none';
  $('setup-title').textContent = create ? 'Create your account' : 'Welcome back';
  $('setup-lead').textContent = create ? 'Choose a password. It protects your account on this device.' : 'Enter your password to unlock your account.';
  $('pw2-row').hidden = !create; $('seed-row').hidden = !create; $('pk-row').hidden = !create;
  // A laptop without a fingerprint reader still exposes WebAuthn: offering a passkey there ends in a timeout and a
  // raw W3C error. Ask the platform first and hide the choice when there is no authenticator.
  if (!pk.supported()) { $('pk').checked = false; $('pk').disabled = true; $('pk-row').hidden = true; }
  else if (create) pk.platformAvailable().then((ok) => { if (!ok) { $('pk').checked = false; $('pk-row').hidden = true; } });
  $('go').textContent = create ? 'Create account' : 'Unlock';
  $('pw').focus();
  $('pw').onkeydown = $('pw2').onkeydown = (e) => { if (e.key === 'Enter') $('go').click(); };
  $('pw').autocomplete = create ? 'new-password' : 'current-password';
  const cfg = st.cfg || {};
  $('gate').value = cfg.gate || (location.protocol.startsWith('http') && !location.hostname.endsWith('.ipfs.localhost') ? location.origin : '');
  $('net').value = cfg.network || 'regtest';
  $('check').value = cfg.check || '';
  // A fresh browser: preselect the network the gateway's lightwalletd serves (/gate.json). Only a default — the
  // daemon itself checks the chain against lightwalletd.
  let hint = {};
  if ($('gate').value) {
    fetch($('gate').value.replace(/\/$/, '') + '/gate.json').then((r) => r.json()).then((h) => {
      hint = h;
      if (!cfg.network && ['regtest', 'test', 'main'].includes(h.network)) $('net').value = h.network;
    }).catch(() => {});
  }
  $('go').onclick = async () => {
    $('err').textContent = '';
    const gate = $('gate').value.trim().replace(/\/$/, '');
    if (gate && !/^https?:\/\//.test(gate)) { $('err').textContent = 'gateway: http(s)://…'; return; }
    const check = $('check').value.trim().replace(/\/$/, '');
    if (check && (!/^https?:\/\//.test(check) || check === gate)) { $('err').textContent = 'second gateway: another http(s)://… address'; return; }
    if (!$('pw').value) { $('err').textContent = 'Type a password.'; return; }
    // D-100: real money only when the person sees it
    if (create && $('net').value === 'main' && !(await ask('This account will use real ZEC on the Zcash mainnet. The software has had no outside audit; a deal holds at most 0.1 ZEC.'))) return;
    if (create && $('pw').value.length < 10) { $('err').textContent = 'Use at least 10 characters.'; return; }
    if (create && $('pw').value !== $('pw2').value) { $('err').textContent = 'The two passwords are different.'; return; }
    // a gateway without a forum node: start ZBOND without --node (Network pages say so, instead of «Connecting»)
    const cfg2 = { gate, network: $('net').value, ...(check ? { check } : {}), ...(hint.node === false ? { node: false } : {}) };
    $('busy').hidden = false; $('go').disabled = true; progStart(create);
    try {
      if (create) {
        let passkey = null;
        if ($('pk').checked) {
          try { passkey = await pk.create(); }
          catch (_) {
            $('pk').checked = false;
            throw new Error('This device did not confirm a fingerprint, face or PIN. The account was not created. Untick the passkey box and press Create account to use your password only.');
          }
        }
        await send({ t: 'create', password: $('pw').value, cfg: cfg2, seed: $('seed').value.replace(/[\s-]+/g, ''), ...(passkey ? { passkey } : { nopasskey: true }) });
      } else await send({ t: 'unlock', password: $('pw').value, cfg: cfg2 });
      const st2 = await send({ t: 'state' }); hasPasskey = !!st2.passkey;
      const pw = $('pw').value;
      $('pw').value = ''; $('pw2').value = ''; $('seed').value = '';
      showConsole(create, create ? pw : '');   // a new account shows its recovery key at once, without asking again
    } catch (e) { $('err').textContent = e.message === 'wrong password' ? 'Wrong password.' : e.message; }   // not every error is the password
    finally { progStop(); setTimeout(() => { $('busy').hidden = true; }, 900); $('go').disabled = false; }
  };
}


// 'Nothing to approve…' never sits under an unsaved recovery key, and the state line always says what is true.
function waitingNow() { return open.size > 0 || !!pairAsk; }
function syncIdle() {
  const waiting = waitingNow();
  $('idle').hidden = locked || waiting || !$('backupcard').hidden;
  $('waiting').hidden = locked || !waiting;
  $('lockwait').hidden = !waiting;
  $('lockwait').textContent = waiting ? 'A request is waiting. Unlock to see it.' : '';
  $('stateword').textContent = locked ? 'Locked' : waiting ? 'Waiting for your approval' : 'Nothing needs your approval';
  need(waiting || locked || !$('backupcard').hidden);
}

// An in-page question instead of the browser's confirm(): resolves true on Continue, false on Cancel.
function ask(text) {
  return new Promise((res) => {
    $('asktext').textContent = text; $('ask').hidden = false; $('go').disabled = true;
    $('ask').scrollIntoView({ block: 'nearest' }); $('askyes').focus();
    const done = (v) => { $('ask').hidden = true; $('go').disabled = false; res(v); };
    $('askyes').onclick = () => done(true); $('askno').onclick = () => done(false);
  });
}

function shownSeed(r) {
  seedHex = r.hex; $('seedhex').textContent = r.hex.match(/.{1,4}/g).join(' '); $('seedask').hidden = true;
  $('seedsaved').checked = false; $('hide').disabled = true;
  $('backupcard').hidden = false; syncIdle();
}

// Close hides this window; Lock hides the console itself and asks for the password (or passkey) next time.
function closeConsole() {
  if (EMBED) { window.parent.postMessage({ t: 'zbond-trusted', close: true }, location.origin); return; }
  window.close();
  setTimeout(() => { if (!window.closed) location.replace('./'); }, 80);
}

let lockHadSeed = false, lockSaved = false;   // a shown recovery key comes back after unlock, never lost by locking
function lockConsole() {
  lockHadSeed = !!seedHex && !!$('seedhex').textContent;
  lockSaved = $('seedsaved').checked;
  seedHex = ''; $('seedhex').textContent = '';   // the key leaves the page with the console view
  locked = true;
  $('work').hidden = true; $('account').hidden = true; $('lockview').hidden = false; $('lockbtn').hidden = true;
  $('locklead').textContent = hasPasskey
    ? 'Use your fingerprint, face or PIN to open this window again.'
    : 'Enter your password to open this window again.';
  $('lockpw-row').hidden = hasPasskey;
  $('lockgo').textContent = hasPasskey ? 'Unlock with passkey' : 'Unlock';
  $('lockpw').value = ''; $('lockerr').textContent = '';
  syncIdle();
  if (!hasPasskey) $('lockpw').focus();
}

async function unlockConsole(e) {
  if (e) e.preventDefault();
  $('lockerr').textContent = ''; $('lockgo').disabled = true;
  try {
    let r;
    if (hasPasskey) r = await pk.withPasskey(send, true, 'seed', { t: 'seed' });
    else {
      const pw = $('lockpw').value;
      if (!pw) { $('lockerr').textContent = 'Type your password.'; return; }
      r = await send({ t: 'seed', password: pw });   // the engine checks it; the key stays unshown until asked for
    }
    $('lockpw').value = ''; locked = false;
    $('work').hidden = false; $('account').hidden = false; $('lockview').hidden = true; $('lockbtn').hidden = false;
    if (lockHadSeed && r && r.hex) {
      seedHex = r.hex; $('seedhex').textContent = r.hex.match(/.{1,4}/g).join(' ');
      $('seedsaved').checked = lockSaved; $('hide').disabled = !lockSaved;
    }
    lockHadSeed = false;
    syncIdle();
    if (!$('backupcard').hidden && !$('seedask').hidden) $('seedpw').focus();
  } catch (x) {
    $('lockerr').textContent = x.message === 'wrong password' ? 'Wrong password.' : x.message;
  } finally { $('lockgo').disabled = false; }
}

function showConsole(fresh, pw) {
  $('setup').hidden = true; $('console').hidden = false;
  locked = false; $('work').hidden = false; $('account').hidden = false; $('lockview').hidden = true; $('lockbtn').hidden = false;
  $('lockform').onsubmit = unlockConsole;
  $('lockbtn').onclick = lockConsole;
  $('closebtn').onclick = closeConsole;
  $('backapp').onclick = (e) => { if (EMBED) { e.preventDefault(); closeConsole(); } };
  $('cmdform').onsubmit = (e) => { e.preventDefault(); const l = $('cmd').value; $('cmd').value = ''; if (l.trim()) run(l); };
  // the password for the recovery key is asked in this window's own form, never in a browser dialog
  $('seedask').onsubmit = async (e) => {
    e.preventDefault(); $('seederr').textContent = '';
    try { const r = await send({ t: 'seed', password: $('seedpw').value }); $('seedpw').value = ''; shownSeed(r); }
    catch (x) { $('seederr').textContent = x.message === 'wrong password' ? 'Wrong password.' : x.message; }
  };
  $('backup').onclick = async () => {
    try {
      if (hasPasskey) return shownSeed(await pk.withPasskey(send, true, 'seed', { t: 'seed' }));
      $('seedhex').textContent = ''; $('seedask').hidden = false; $('backupcard').hidden = false;
      $('seedsaved').checked = false; $('hide').disabled = false;   // nothing is shown yet: the card can be closed
      syncIdle(); $('seedpw').focus();
    } catch (e) { addLine('error: ' + e.message); }
  };
  // The key stays until the person says it is saved: the hide button is disabled until the checkbox is ticked, and
  // there is no timer that can hide it while it is being written down.
  $('seedsaved').onchange = () => { $('hide').disabled = !$('seedsaved').checked; };
  $('hide').onclick = () => {
    if (seedHex && !$('seedsaved').checked) return;
    $('seedhex').textContent = ''; seedHex = ''; $('seedask').hidden = true; $('backupcard').hidden = true; syncIdle();
  };
  $('seedcopy').onclick = async () => { try { await navigator.clipboard.writeText(seedHex); $('seedcopy').textContent = 'Copied'; } catch (e) { addLine('error: ' + e.message); } };
  $('seeddl').onclick = () => {
    const a = document.createElement('a');
    a.href = URL.createObjectURL(new Blob(['ZBOND recovery key (keep it secret):\n' + seedHex + '\n'], { type: 'text/plain' }));
    a.download = 'zbond-recovery-key.txt'; a.click(); setTimeout(() => URL.revokeObjectURL(a.href), 5000);
  };
  drawConfirms();
  // How often to ask: every step, or only payments, rulings and disclosures (set here, never by the app page)
  const showAsk = (out) => { const m = /ask: (all|money)/.exec(out || ''); if (m) { $('ask-' + m[1]).checked = true; $('askstate').textContent = m[1] === 'money' ? 'Chats, the safe’s setup and seals now go through by themselves; you still approve every payment.' : 'You approve every step.'; } };
  send({ t: 'console', line: 'ask' }).then((r) => showAsk(r.out), () => {});
  for (const m of ['all', 'money']) $('ask-' + m).onchange = async () => {
    try {
      const r = hasPasskey ? await pk.withPasskey(send, true, 'ask', { t: 'console', line: 'ask ' + m }) : await send({ t: 'console', line: 'ask ' + m });
      showAsk(r.out);
    } catch (e) { addLine('error: ' + e.message); send({ t: 'console', line: 'ask' }).then((r) => showAsk(r.out), () => {}); }
  };
  if (fresh && pw && !hasPasskey) send({ t: 'seed', password: pw }).then(shownSeed, (e) => addLine('error: ' + e.message));
  else if (fresh) $('backup').click();
}

// "I already have an account" in the app, or "Use another account" here: the recovery-key form; an account already
// on this device goes first, after a warning (its recovery key is the only way back to it)
// Zcash network of this account: testnet (play money) or mainnet (real ZEC). Same keys and nick; sign in again after.
let curNet = 'test';
function showNet(net) {
  curNet = net === 'main' ? 'main' : 'test';
  $('netname').textContent = curNet === 'main' ? 'mainnet (real ZEC)' : 'testnet';
  $('netlead').textContent = curNet === 'main'
    ? 'Your wallet and payments use real ZEC on the Zcash mainnet. Your testnet wallet is kept and comes back when you switch.'
    : 'Testnet coins are free and worth nothing. On mainnet the same account (same name) gets its own wallet with real ZEC.';
  $('netswitch').textContent = curNet === 'main' ? 'Switch to testnet' : 'Switch to mainnet (real ZEC)';
}
async function switchNet() {
  const to = curNet === 'main' ? 'test' : 'main';
  if (to === 'main') {
    const yes = await new Promise((res) => {
      $('netask').hidden = false; $('netswitch').disabled = true; $('netyes').focus();
      const done = (v) => { $('netask').hidden = true; $('netswitch').disabled = false; res(v); };
      $('netyes').onclick = () => done(true); $('netno').onclick = () => done(false);
    });
    if (!yes) return;
  }
  const m = { t: 'set-net', net: to, ...(to === 'main' ? { confirm: 'real-zec' } : {}) };
  try {
    if (hasPasskey) await pk.withPasskey(send, true, 'net', m); else await send(m);
  } catch (e) { addLine('error: ' + e.message); return; }
  addLine('Network changed: sign in again with your password.');
}

async function forget() {
  try {
    if (hasPasskey && !$('console').hidden) await pk.withPasskey(send, true, 'forget', { t: 'forget', confirm: 'forget-this-account' });
    else await send({ t: 'forget', confirm: 'forget-this-account' });
  } catch (e) { addLine('error: ' + e.message); $('err').textContent = e.message; return; }
  setTimeout(() => location.replace(location.pathname + location.search + '#restore'), 700);
}
function askForget() { $('forgetcard').hidden = false; $('forgetcard').scrollIntoView({ block: 'center' }); need(true); }
function restoreForm() {
  $('advset').open = true; $('seed-row').hidden = false; $('haskey-row').hidden = true; $('seed').focus();
  $('seed-row').scrollIntoView({ block: 'center' });
  $('setup-title').textContent = 'Sign in with your recovery key';
  $('setup-lead').textContent = 'Paste the 64-character recovery key of your account, then choose a password for this device.';
}
let ready = null, wantRestore = false;   // "I already have an account" may arrive before the setup form is drawn
window.addEventListener('message', (e) => {
  if (e.origin === location.origin && e.source === window.parent && e.data && e.data.t === 'zbond-net') {
    if (!$('console').hidden) { $('netcard').open = true; $('netcard').scrollIntoView({ block: 'center' }); need(true); }
    return;
  }
  if (e.origin !== location.origin || e.source !== window.parent || !e.data || e.data.t !== 'zbond-restore') return;
  if (!ready) { wantRestore = true; return; }
  if (ready.vault === 'none') restoreForm(); else askForget();
});
(async () => {
  const st = await send({ t: 'hello', role: 'trusted' });
  hasPasskey = !!st.passkey;
  showNet(st.cfg && st.cfg.network);
  $('netswitch').onclick = switchNet;
  if (st.vault === 'open') { showConsole(false); } else showSetup(st);
  $('other').onclick = $('other2').onclick = () => (st.vault === 'none' ? restoreForm() : askForget());
  $('forgetyes').onclick = forget; $('forgetno').onclick = () => { $('forgetcard').hidden = true; syncIdle(); };
  $('other-row').hidden = st.vault === 'none';
  $('haskey').onclick = restoreForm;
  $('haskey-row').hidden = st.vault !== 'none';
  ready = st;
  if ((location.hash === '#restore' || wantRestore) && st.vault === 'none') restoreForm();
  else if (wantRestore) askForget();
  wantRestore = false;
})();
