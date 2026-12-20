// UI walkthrough of the web version on a live regtest, done only by clicking and typing in the real pages (no API
// calls for the buyer and the seller): two browsers (alice buys, bob sells), each with its own secure window and
// passkey; the arbiter (@judge) is a native zbondd driven over its API. A numbered screenshot is saved at every step,
// for the usability review and as the base of the demo video.
//
// node walk.js <gate URL> <arbiter port> <arbiter stderr log> <out dir>
// env: STOP=<step name> stops after that step; SLOW=<ms> pauses after each action (video pacing).
// VIDEO=<dir>: records every page (Playwright video), moves a visible cursor like a person, types at human speed and
// writes <dir>/timeline.json (which page was in front when, and the scene marks) for web/tests/video-edit.py.

const http = require('http');
const fs = require('fs');
const path = require('path');
const { execFileSync, spawn } = require('child_process');
const { chromium } = require('playwright');

const [GATE, APORT, ALOG, OUT] = process.argv.slice(2);
const GATE_B = process.env.GATE_B || GATE;   // bob's gateway (MIRROR=1 in walk.sh: another gateway, relays mirrored)
const REGTEST = process.env.REGTEST_DIR;
// NET=test (walk.sh): the public testnet, real ~75 s blocks: nothing is mined, every wait for the chain is 10× longer
const TESTNET = process.env.NET === 'test';
const TS = TESTNET ? 10 : 1;
const PRICE = TESTNET ? '0.01' : '1';
const FAUCET = (Number(process.env.FAUCET_ZAT || 150000000) / 1e8).toString();   // what "free test coins" pays
const VIDEO = process.env.VIDEO || '';
const MOBILE = process.env.MOBILE === '1';   // phone screen: chat and the safe panel are two tabs
const DISPUTE = process.env.DISPUTE === '1';
const NATIVE_JUDGE = process.env.NATIVE_JUDGE === '1';  // the arbiter on the desktop zbondd (console approvals)  // the laptop never comes: dispute, the judge rules a refund
const SEALED = process.env.SEALED !== '0';  // sealed arbiter seat (А-60.1): a forum chain, the judge drawn by lot
const SLOW = Number(process.env.SLOW || (VIDEO ? 500 : 0));
const TL = [];                                  // timeline: { t, show: key } | { t, scene: name }
const PAGES = {};                               // key → { page, created }
const scene = (name) => { TL.push({ t: Date.now(), scene: name }); say('scene', name); };
function show(page) {
  const key = Object.keys(PAGES).find((k) => PAGES[k].page === page);
  const last = [...TL].reverse().find((x) => x.show);
  if (key && (!last || last.show !== key)) TL.push({ t: Date.now(), show: key });
}
/** A page that behaves like a person in the video: the cursor glides to what it clicks; the front page is logged. */
function human(key, page) {
  PAGES[key] = { page, created: Date.now() };
  // every red notice the app shows goes to the run log (they vanish after 6 s, before a failure screenshot)
  page.on('console', (m) => { if (m.text().startsWith('[walk-notice] ')) say(key, m.text()); });
  page.on('dialog', (d) => { DIALOGS.push(key + ': ' + d.message()); d.dismiss().catch(() => {}); });
  page.addInitScript(() => {
    let last = '';
    setInterval(() => {
      const n = document.getElementById('notice');
      const t = n && !n.hidden && n.classList.contains('bad') ? n.textContent.trim() : '';
      if (t && t !== last) console.log('[walk-notice] ' + t);
      last = t;
    }, 300);
  }).catch(() => {});
  if (TESTNET) {   // the chain is slow: every explicit wait gets TS times longer
    const wfs = page.waitForSelector.bind(page), wff = page.waitForFunction.bind(page);
    page.waitForSelector = (sel, o = {}) => wfs(sel, o.timeout ? { ...o, timeout: o.timeout * TS } : o);
    page.waitForFunction = (fn, arg, o = {}) => wff(fn, arg, o.timeout ? { ...o, timeout: o.timeout * TS } : o);
  }
  const click = page.click.bind(page);
  page.click = async (sel, o) => {
    show(page);
    if (VIDEO) {
      const box = await page.locator(sel).first().boundingBox().catch(() => null);
      if (box) { await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2, { steps: 18 }); await page.waitForTimeout(250); }
    }
    const r = await click(sel, o);
    if (SLOW) await page.waitForTimeout(SLOW);
    return r;
  };
  const front = page.bringToFront.bind(page);
  page.bringToFront = async () => { await front(); show(page); };
  if (MOBILE && key.endsWith('-app')) phoneTabs(page, click);
  else if (key.endsWith('-app')) safeSheet(page, click);
  return page;
}
// On a phone the deal page shows either the chat or the safe panel ("Safe & terms"): like a person,
// switch to the tab that holds what we are about to touch, and keep trying while the page is loading.
const PANEL = /#esc-|\.esc-|\.arb-known/, CHAT = /#next-|#accept-price|#messages|#esc-ruling|#anchor-|^#text$|^#send$/;
function phoneTabs(page, click) {
  const want = (sel) => (CHAT.test(sel) ? '#tab-chat' : PANEL.test(sel) ? '#tab-details' : null);
  const flip = async (sel) => {
    const tab = want(sel);
    if (!tab) return;
    const t = page.locator(tab);
    if (await t.isVisible().catch(() => false) && (await t.getAttribute('aria-selected').catch(() => null)) === 'false') await click(tab);
  };
  const wait = page.waitForSelector.bind(page);
  page.waitForSelector = async (sel, o = {}) => {
    if (!want(sel) || o.state === 'detached' || o.state === 'hidden') return wait(sel, o);
    const end = Date.now() + (o.timeout || 30000);
    for (;;) {
      await flip(sel);
      try { return await wait(sel, { ...o, timeout: 1500 }); } catch (e) { if (Date.now() > end) throw e; }
    }
  };
  for (const m of ['click', 'type', 'fill', 'textContent', 'innerText', 'getAttribute']) {
    const f = page[m].bind(page);
    page[m] = async (sel, ...a) => { if (want(sel)) await page.waitForSelector(sel, { timeout: 60000 }); return f(sel, ...a); };
  }
}
// On a computer the safe's full card is a sheet over the chat ("All safe options"): open it to touch the safe, close it
// to touch the chat, like a person, and keep trying while the page is loading.
function safeSheet(page, click) {
  const want = (sel) => (typeof sel !== 'string' ? null : CHAT.test(sel) ? 'chat' : PANEL.test(sel) ? 'safe' : null);
  const flip = async (sel) => {
    const w = want(sel);
    if (!w) return;
    const open = await page.locator('#safe-sheet').isVisible().catch(() => false);
    if (w === 'safe' && !open && await page.locator('#deal-safe-open').isVisible().catch(() => false)) await click('#deal-safe-open').catch(() => {});
    if (w === 'chat' && open) await click('#safe-sheet-close').catch(() => {});
  };
  // the step's one button sits in the deal's progress card (#dp-act) or under the chat (#next-act)
  const alias = (sel) => (sel === '#next-act' ? '#dp-act:visible, #next-act:visible' : sel);
  const wait = page.waitForSelector.bind(page);
  page.waitForSelector = async (sel, o = {}) => {
    sel = alias(sel);
    if (!want(sel) || o.state === 'detached' || o.state === 'hidden') return wait(sel, o);
    const end = Date.now() + (o.timeout || 30000) * TS;
    for (;;) {
      await flip(sel);
      try { return await wait(sel, { ...o, timeout: 150 }); } catch (e) { if (Date.now() > end) throw e; }
    }
  };
  for (const m of ['click', 'type', 'fill', 'textContent', 'innerText', 'getAttribute']) {
    const f = page[m].bind(page);
    page[m] = async (sel, ...a) => { sel = alias(sel); if (want(sel)) await page.waitForSelector(sel, { timeout: 60000 }); return f(sel, ...a); };
  }
}
// The visible cursor (video only): an arrow that follows the real mouse events. DOM + CSSOM only (no markup strings).
const CURSOR = `(() => {
  const put = () => {
    if (document.getElementById('zbond-cursor') || !document.documentElement) return;
    const ns = 'http://www.w3.org/2000/svg';
    const svg = document.createElementNS(ns, 'svg'); svg.id = 'zbond-cursor';
    svg.setAttribute('width', '22'); svg.setAttribute('height', '28'); svg.setAttribute('viewBox', '0 0 22 28');
    const p = document.createElementNS(ns, 'path');
    p.setAttribute('d', 'M2 2 L2 22 L7.5 17 L11 26 L14.5 24.5 L11 16 L19 16 Z');
    p.setAttribute('fill', '#fff'); p.setAttribute('stroke', '#000'); p.setAttribute('stroke-width', '1.6');
    svg.appendChild(p);
    Object.assign(svg.style, { position: 'fixed', left: '-40px', top: '-40px', zIndex: 2147483647, pointerEvents: 'none', transition: 'transform .08s' });
    document.documentElement.appendChild(svg);
    addEventListener('mousemove', (e) => { svg.style.left = e.clientX - 2 + 'px'; svg.style.top = e.clientY - 2 + 'px'; }, true);
    addEventListener('mousedown', () => { svg.style.transform = 'scale(.82)'; }, true);
    addEventListener('mouseup', () => { svg.style.transform = ''; }, true);
  };
  if (document.readyState === 'loading') addEventListener('DOMContentLoaded', put); else put();
})();`;
const STOP = process.env.STOP || '';
const T0 = Date.now();
const say = (...a) => console.log(`[${((Date.now() - T0) / 1000).toFixed(1).padStart(6)}s]`, ...a);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
function must(c, m) { if (!c) throw new Error('CHECK FAILED: ' + m); }
const mine = (n) => { if (!TESTNET) execFileSync(REGTEST + '/mine.sh', [String(n)], { stdio: 'ignore' }); };
fs.mkdirSync(OUT, { recursive: true });

class Native {
  constructor(name, port, log) { this.name = name; this.port = port; this.log = log; this.token = null; this.fifo = fs.openSync(log + '.in', 'w'); }
  text() { return fs.readFileSync(this.log, 'utf8'); }
  async pair() {
    for (let i = 0; i < 200 && !/#pair=([0-9a-f]{32})/.test(this.text()); i++) await sleep(100);
    const code = /#pair=([0-9a-f]{32})/.exec(this.text())[1];
    this.token = (await this.call('POST', '/api/pair', { code })).body.token;
  }
  call(method, p, body) {
    const host = `127.0.0.1:${this.port}`;
    const headers = { Host: host, 'Sec-Fetch-Site': 'same-origin' };
    const data = body === undefined ? null : JSON.stringify(body);
    if (method === 'POST') { headers.Origin = 'http://' + host; headers['Content-Type'] = 'application/json'; }
    headers['Content-Length'] = data ? Buffer.byteLength(data) : 0;
    if (this.token) headers.Authorization = 'Bearer ' + this.token;
    return new Promise((ok, no) => {
      const r = http.request({ host: '127.0.0.1', port: this.port, method, path: p, headers }, (res) => {
        const ch = []; res.on('data', (c) => ch.push(c));
        res.on('end', () => { let j = null; try { j = JSON.parse(Buffer.concat(ch)); } catch (_) { /* */ } ok({ status: res.statusCode, body: j }); });
      });
      r.on('error', no); if (data) r.write(data); r.end();
    });
  }
  /** The next approval its own app page asked for (`CONFIRM #n` after `from`): type `y n`, wait for done. */
  async approveNext(from) {
    let id = null;
    for (let i = 0; i < 600 && id == null; i++) { const m = /CONFIRM #(\d+)/.exec(this.text().slice(from)); if (m) id = m[1]; else await sleep(100); }
    must(id != null, this.name + ': no approval request from its page');
    // video: the request as the console shows it (real text), a pause to read it, then the typed answer
    const at = this.text().slice(from);
    const blk = (new RegExp(`┌── CONFIRM #${id}[\\s\\S]*?└──[^\\n]*`).exec(at) || [''])[0];
    if (VIDEO) { TL.push({ t: Date.now(), term: this.name, text: blk }); await sleep(2600); TL.push({ t: Date.now(), term: this.name, typed: `y ${id}` }); await sleep(700); }
    const before = this.text().length;
    fs.writeSync(this.fifo, `y ${id}\n`);
    for (let i = 0; i < 6000; i++) {
      const m = new RegExp(`#${id}: (done|FAILED|declined)[^\\n]*`).exec(this.text().slice(before));
      if (m) {
        must(/done/.test(m[0]), m[0]);
        if (VIDEO) { TL.push({ t: Date.now(), term: this.name, done: m[0] }); await sleep(1300); TL.push({ t: Date.now(), term: this.name, close: true }); }
        return;
      }
      await sleep(100);
    }
    throw new Error('no answer');
  }
  mark() { return this.text().length; }
  async ok(from) { await this.approveNext(from); }
  /** Its app page in a browser context, paired with a fresh one-time code. */
  async openApp(ctx) {
    const from = this.text().length;
    fs.writeSync(this.fifo, 'pair\n');
    let code = null;
    for (let i = 0; i < 200 && !code; i++) { const m = /#pair=([0-9a-f]{32})/.exec(this.text().slice(from)); if (m) code = m[1]; else await sleep(100); }
    must(code, this.name + ': no pairing code');
    this.app = human(this.name + '-app', await ctx.newPage());
    await this.app.goto(`http://127.0.0.1:${this.port}/#pair=${code}`);
    await this.app.waitForSelector('#view-home', { timeout: 30000 });
  }
  async approve(p, body) {
    const r = await this.call('POST', p, body);
    must(r.status === 200 && typeof r.body.pending === 'number', `${this.name} ${p}: ${JSON.stringify(r.body)}`);
    const before = this.text().length;
    fs.writeSync(this.fifo, `y ${r.body.pending}\n`);
    for (let i = 0; i < 6000; i++) {
      const m = new RegExp(`#${r.body.pending}: (done|FAILED|declined)[^\\n]*`).exec(this.text().slice(before));
      if (m) { must(/done/.test(m[0]), m[0]); return; }
      await sleep(100);
    }
    throw new Error('no answer');
  }
}

let n = 0;
async function shot(page, name) {
  show(page);
  await page.waitForTimeout(700 + SLOW);
  const f = path.join(OUT, String(++n).padStart(2, '0') + '-' + name + '.png');
  await (page.screenshot ? page : page.page()).screenshot({ path: f });   // a frame (APPROVE=page): its page
  say('shot', path.basename(f));
  if (STOP && name === STOP) { say('STOP at', name); process.exit(0); }
  return f;
}
async function passkey(page, creds) {
  const cdp = await page.context().newCDPSession(page);
  await cdp.send('WebAuthn.enable');
  const { authenticatorId } = await cdp.send('WebAuthn.addVirtualAuthenticator', { options: { protocol: 'ctap2', transport: 'internal', hasResidentKey: true,
    hasUserVerification: true, isUserVerified: true, automaticPresenceSimulation: true } });
  for (const c of creds || []) await cdp.send('WebAuthn.addCredential', { authenticatorId, credential: c });
  page.passkeyOf = async () => (await cdp.send('WebAuthn.getCredentials', { authenticatorId })).credentials;
}
async function type(page, sel, text) { await page.click(sel); await page.type(sel, text, { delay: VIDEO ? 75 : 0 }); }

/** One person: an app page and (after "Get started") the secure window, in their own browser context. */
class Person {
  constructor(who, ctx, gate) { this.who = who; this.ctx = ctx; this.gate = gate || GATE; }
  async start() {
    this.app = human(this.who + '-app', await this.ctx.newPage());
    this.app.on('pageerror', (e) => say(this.who, 'PAGE ERROR', e.message));
    await this.app.goto(this.gate + '/');
    await this.app.waitForSelector('#open-trusted');
  }
  async openSecure() {
    {
      // D-103: the secure window is a dialog over the app page (the trusted page in a same-origin frame)
      await passkey(this.app);
      await this.app.click('#open-trusted');
      const fh = await this.app.waitForSelector('#trusted-frame', { timeout: 30000 });
      this.tw = await fh.contentFrame();
      this.tw.bringToFront = () => this.app.bringToFront();
      await this.tw.waitForSelector('#setup:not([hidden])');
      return;
    }
  }
  /** The browser is closed and opened again: every page of this site closes, so its engine (SharedWorker) stops
   *  with all it had in memory; a new page starts a fresh engine and the person signs in again (the passkey stays,
   *  as a platform authenticator keeps it). */
  async restart() {
    const creds = this.app.passkeyOf ? await this.app.passkeyOf() : [];
    for (const p of this.ctx.pages()) await p.close();
    await sleep(1500);
    this.app = human(this.who + '-app', await this.ctx.newPage());
    this.app.on('pageerror', (e) => say(this.who, 'PAGE ERROR', e.message));
    await passkey(this.app, creds);
    await this.app.goto(this.gate + '/');
    await this.app.waitForSelector('#open-trusted', { timeout: 60000 });
    await this.app.click('#open-trusted');
    const fh = await this.app.waitForSelector('#trusted-frame', { timeout: 30000 });
    this.tw = await fh.contentFrame();
    this.tw.bringToFront = () => this.app.bringToFront();
    await this.tw.waitForSelector('#setup:not([hidden])');
    await type(this.tw, '#pw', this.pw);
    await this.tw.click('#go');
    await this.app.bringToFront();
    await this.app.waitForSelector('#view-home', { timeout: 60000 });
  }
  /** Approve the newest card in the secure window (screenshot first). */
  /** Same interface as Native: the approval of the action just requested, here in the secure window. */
  mark() { return 0; }
  async ok() { await this.approve('approve'); }
  async approve(name, expect) {
    await this.tw.bringToFront();
    const w0 = Date.now();
    await this.tw.waitForSelector('.confirm button.big', { timeout: 120000 });
    if (Date.now() - w0 > 10000) say(this.who, name + ': the secure window got the request after ' + ((Date.now() - w0) / 1000).toFixed(1) + ' s');
    if (expect) { const t = await this.tw.textContent('.confirm'); must(expect.test(t), name + ': the secure window says ' + expect + ': ' + t); }
    await shot(this.tw, this.who + '-secure-' + name);
    if (VIDEO) await this.tw.waitForTimeout(1500);   // time to read what is being approved
    // the request's number, from zbondd's own console log: its answer (done / FAILED) is checked below
    const ids = [...((await this.tw.textContent('#log')) || '').matchAll(/CONFIRM #(\d+) ──/g)].map((m) => m[1]);
    const id = ids[ids.length - 1];
    await this.tw.click('.confirm button.big');
    await this.tw.waitForSelector('.confirm', { state: 'detached', timeout: 120000 });
    if (id) {
      const re = new RegExp('#' + id + ': (done|FAILED|declined|expired)[^\\n]*');
      let m = null;
      for (let i = 0; i < 600 && !m; i++) { m = re.exec((await this.tw.textContent('#log')) || ''); if (!m) await this.tw.waitForTimeout(500); }
      must(m && m[1] === 'done', this.who + ' ' + name + ': the secure window answered ' + (m ? m[0] : 'nothing in 5 min'));
    }
    if (VIDEO) await this.tw.waitForTimeout(500);   // the approved card goes away, then the app comes back
    await this.app.bringToFront();
  }
  async home() { await this.app.click('.nav-item[data-view="home"]'); await this.app.waitForSelector('#view-home'); }
}

const DIALOGS = [];   // alert/confirm/prompt opened by a page: the app never does, a payload would
/** XSS payloads a hostile person can type: HTML, attributes, links, Vue template code. */
const XSS = [
  '<img src=x onerror="window.__xss=1">',
  '"><svg onload=window.__xss=2>',
  "<a href=\"javascript:window.__xss=3\">click</a>",
  "{{constructor.constructor('window.__xss=4')()}}",
  '<iframe srcdoc="<script>parent.__xss=5</script>">',
];
/** Fails the walk if any payload ran, opened a dialog, or the CSP had to block one (inline code reached the DOM). */
async function xssCheck(page, where) {
  const r = await page.evaluate(() => ({ x: globalThis.__xss || 0, csp: globalThis.__csp || [], tags: document.querySelectorAll('.scroller img[src="x"], .scroller svg[onload], .scroller iframe, .scroller a[href^="javascript"]').length }));
  must(!r.x, where + ': XSS payload ran (' + r.x + ')');
  must(!DIALOGS.length, where + ': a page opened a dialog: ' + DIALOGS.join(' | '));
  must(!r.tags, where + ': XSS markup became real elements (' + r.tags + ')');
  must(!r.csp.length, where + ': CSP had to block something: ' + r.csp.join(' | '));
  say('xss', where + ': nothing ran, nothing became markup, CSP saw nothing');
}
let A, B, J, M, ARBS = [];
/** What Mallory tried and how the system answered: each line ends in 'refused' (good) or HARM (fails the walk). */
const MAL = [];
const SECRET = 'Zq' + require('crypto').randomBytes(6).toString('hex');   // bob → alice, private
function mal(what, held, detail) { MAL.push((held ? 'refused  ' : 'HARM     ') + what + (detail ? ' — ' + detail : '')); say('mallory', what, held ? 'refused' : 'HARM'); }

/** SEALED: both seal the arbiter seat (one window each); the validators check the seals by themselves (chain-up.sh:
 *  `zbond escrow auto`); the buyer's payment unlocks after t_seal + 1 checks in her own replay. */
async function sealSeat() {
  scene('seal');
  for (const P of [A, B]) {
    await P.app.bringToFront();
    await P.app.waitForSelector('#esc-seal-seat', { timeout: 180000 });
    await shot(P.app, P.who + '-seal-step');
    await P.app.click('#esc-seal-seat');
    await P.approve('seal-seat', /Seal the arbiter seat/);
  }
  await A.app.bringToFront();
  await A.app.waitForSelector('#esc-seal-box [data-step="my-seal"].done', { timeout: 120000 });
  await A.app.locator('#esc-seal-box').scrollIntoViewIfNeeded();
  // the steps while the validators check (they ack within seconds: the shot may already show them all)
  const locked = await A.app.locator('#esc-deposit-locked').count();
  await shot(A.app, 'alice-seal-checks');
  if (locked) must(await A.app.locator('#esc-deposit-locked').isDisabled(), 'the payment waits for the checks');
  await A.app.waitForSelector('#esc-seal-box [data-step="unlock"].done', { timeout: 300000 });
  const t = await A.app.textContent('#esc-seal-box');
  must(/Validator checks: \d of \d/.test(t) && /Adding money is unlocked/.test(t), 'seal steps: ' + t);
  await shot(A.app, 'alice-seal-unlocked');
  say('sealed: ' + t.replace(/\s+/g, ' ').trim());
}

/** SEALED + DISPUTE: wait until alice's own replay shows the drawn arbiter; returns J or one of ARBS. */
async function waitDrawn(deal) {
  await A.app.waitForSelector('#esc-seal-box [data-step="draw"], #esc-seal-box [data-step="arbiter"]', { timeout: 60000 });
  await A.app.locator('#esc-seal-box').scrollIntoViewIfNeeded();
  await shot(A.app, 'alice-drawing');
  // the beacon is a Zcash block after the dispute; chain-up.sh mines it at the validators' own pace (a seat that
  // first sees the dispute after block z refuses to vote: STALE), so the walk does not mine here
  await A.app.waitForSelector('#esc-seal-box [data-step="arbiter"]', { timeout: 600000 });
  // the name comes from the directory with the link chat to it; the id is enough to tell who it is
  for (let i = 0; i < 20 && !/@\w+/.test(await A.app.textContent('#esc-seal-box [data-step="arbiter"]')); i++) await sleep(1000);
  const line = (await A.app.textContent('#esc-seal-box [data-step="arbiter"]')).trim();
  for (const X of ARBS) {
    const id = (await X.call('GET', '/api/info')).body.id;
    if (line.includes(id.slice(0, 8) + '…' + id.slice(-4))) { say('drawn by lot: ' + X.name + ' (desktop zbondd) — ' + line); return X; }
  }
  say('drawn by lot: the judge — ' + line);
  return J;
}

/** A desktop arbiter (arbiter3/4) rules a refund over its API, as regtest/zbondd-sealed-e2e.js does. */
async function ruleNative(X, deal) {
  let ej = null;
  for (let i = 0; i < 300; i++) {
    const r = await X.call('GET', '/api/escrow?deal=' + deal);
    ej = r.status === 200 ? r.body : null;
    if (ej && ej.can && ej.can.rule && ej.forum && ej.forum.seat3_share) {
      const tr = (await X.call('GET', '/api/escrow/transcript?deal=' + deal)).body || {};
      if ((tr.shared_by || []).length >= 2 || i > 120) break;
    }
    await sleep(1000);
  }
  must(ej && ej.seat === 3 && ej.forum && ej.forum.seat3_share && ej.can.rule, X.name + ' rebuilt seat 3 and can rule: ' + JSON.stringify(ej && { forum: ej.forum, can: ej.can, errors: ej.errors }));
  const tr = (await X.call('GET', '/api/escrow/transcript?deal=' + deal)).body || {};
  say(`${X.name}: case taken, ${ej.forum.releases} validator releases -> seat 3; dispute "${ej.disputes[0].reason}"; chat shown by ${(tr.shared_by || []).join(' + ') || 'nobody'} (${(tr.messages || []).length} messages)`);
  await X.approve('/api/escrow/outcome', { deal, outcome: 'refund' });
  say(X.name + ': ruled refund (SealedRuling, approved in its console)');
}
(async () => {
  const browser = await chromium.launch();
  const vp = (who) => ({ viewport: MOBILE ? { width: 390, height: 844 } : { width: 1280, height: 800 }, ...(MOBILE ? { isMobile: true, hasTouch: true } : {}), ...(VIDEO ? { recordVideo: { dir: path.join(VIDEO, who), size: MOBILE ? { width: 390, height: 844 } : { width: 1280, height: 800 } } } : {}) });
  // the safe's raw state (hidden from people) is read only for the run log: no step depends on it
  const ctxOf = async (w) => { const c = await browser.newContext(vp(w)); await c.addInitScript(() => {
    globalThis.__zbondWalk = true;
    // XSS watch: a payload that runs sets __xss; the CSP refusing one is logged too (both fail the walk)
    globalThis.__csp = [];
    document.addEventListener('securitypolicyviolation', (e) => globalThis.__csp.push(e.violatedDirective + ' ' + (e.blockedURI || '') + ' ' + (e.sample || '')));
  }); return c; };
  A = new Person('alice', await ctxOf('alice'), process.env.GATE_A);
  B = new Person('bob', await ctxOf('bob'), GATE_B);
  // Mallory the insider: an ordinary account in her own browser, same app, same gateway (INSIDER=0: without her)
  if (process.env.INSIDER !== '0') M = new Person('mallory', await ctxOf('mallory'));
  if (VIDEO) for (const P of [A, B]) await P.ctx.addInitScript(CURSOR);
  const jctx = await ctxOf('judge');
  if (VIDEO) await jctx.addInitScript(CURSOR);
  if (NATIVE_JUDGE) {
    // the arbiter on the desktop zbondd: approvals typed in its console (mixed web + native deal)
    J = new Native('judge', APORT, ALOG);
    await J.pair();
    // the judge's own client keeps syncing, as its app page would
    const jt = setInterval(() => { J.call('POST', '/api/sync', {}).catch(() => {}); }, 1500); jt.unref();
    await J.approve('/api/profile', { nick: 'judge' });
    // its public keys, read before its app page pairs (pairing the page ends this API session)
    J.keys = (await J.call('GET', '/api/profile')).body.keys;
    await J.openApp(jctx);
  } else {
    // the arbiter in the web app like the others: its own secure window and passkey; no wallet needed
    J = new Person('judge', jctx, process.env.GATE_J);
    await J.start();
    await J.openSecure();
    await type(J.tw, '#pw', 'judge password 1');
    await type(J.tw, '#pw2', 'judge password 1');
    await J.tw.click('#go');
    await J.tw.waitForSelector('#backupcard:not([hidden])', { timeout: 60000 });
    await J.tw.click('#hide');
    await J.tw.click('#askyes');   // "Is the recovery key saved somewhere safe?"
    await J.app.bringToFront();
    await J.app.waitForSelector('#home-nick', { timeout: 60000 });
    await type(J.app, '#home-nick', 'judge');
    await J.app.click('#home-save-name');
    await J.approve('name');
    await J.app.waitForSelector('#home-add', { timeout: 30000 });
  }

  if (SEALED) {
    // the judge's public keys go into the forum chain's arbiter registry (genesis of this test chain); then the chain
    // starts with its validators (web/tests/chain-up.sh), reached by every zbondd through the gateway's /node
    let keys;
    if (NATIVE_JUDGE) keys = J.keys;
    else {
      await J.app.evaluate(() => { location.hash = '#/profile'; });
      await J.app.waitForSelector('#profile-arbiter', { timeout: 30000 });
      await shot(J.app, 'judge-arbiter-keys');
      keys = JSON.parse(await J.app.locator('#arb-keys').textContent());
      await J.app.evaluate(() => { location.hash = '#/home'; });
    }
    must(keys && /^[0-9a-f]{64}$/.test(keys.ed_pk), 'judge keys from its profile');
    fs.mkdirSync(process.env.CHAIN_DIR, { recursive: true });
    const files = [];
    const put = (name, k) => { const f = path.join(process.env.CHAIN_DIR, name + '.keys.json'); fs.writeFileSync(f, JSON.stringify(k)); files.push(f); };
    put('judge', keys);
    // the two other arbiters in the draw: desktop zbondd (walk.sh), each with a public name
    ARBS = [];
    for (const k of [3, 4]) {
      const X = new Native('arbiter' + k, 8800 + k, path.join(process.env.ARB_DIR, 'arb' + k + '.log'));
      await X.pair();
      await X.approve('/api/profile', { nick: 'arbiter' + k });
      X.keys = (await X.call('GET', '/api/profile')).body.keys;
      const t = setInterval(() => { X.call('POST', '/api/sync', {}).catch(() => {}); }, 1500); t.unref();
      put('arbiter' + k, X.keys);
      ARBS.push(X);
    }
    const kf = files.join(',');
    const ch = spawn('bash', [path.join(__dirname, 'chain-up.sh'), process.env.CHAIN_DIR, kf, process.env.NODE_PORT], { detached: true, stdio: ['ignore', 'pipe', 'inherit'] });
    process.on('exit', () => { try { process.kill(-ch.pid); } catch (_) { /* gone */ } });
    for (const sig of ['SIGINT', 'SIGTERM']) process.on(sig, () => process.exit(1));   // stop the chain with us
    let out = '';
    ch.stdout.on('data', (c) => { out += c; });
    for (let i = 0; i < 600 && !/CHAIN UP/.test(out); i++) await sleep(100);
    must(/CHAIN UP/.test(out), 'forum chain did not start: ' + out);
    say('chain', out.trim().split('\n').pop());
  }

  // ---- alice: landing → secure window → account → name → wallet → money
  scene('landing');
  await A.start();
  await shot(A.app, 'alice-landing');
  scene('signup');
  await A.openSecure();
  await shot(A.tw, 'alice-secure-create');
  A.pw = 'alice password 1';
  await type(A.tw, '#pw', A.pw);
  await type(A.tw, '#pw2', A.pw);
  await A.tw.click('#go');
  await A.tw.waitForSelector('#backupcard:not([hidden])', { timeout: 60000 });
  // D-105/D-106: no window words, no check words
  scene('backup');
  await shot(A.tw, 'alice-secure-backup');
  await A.tw.click('#hide');
  await A.tw.click('#askyes');   // "Is the recovery key saved somewhere safe?"
  await A.app.bringToFront();
  await A.app.waitForSelector('#view-home', { timeout: 60000 });
  await shot(A.app, 'alice-home-first');
  scene('name');
  await type(A.app, '#home-nick', 'alice');
  await A.app.click('#home-save-name');
  await shot(A.app, 'alice-name-requested');
  await A.approve('name');
  await A.app.waitForSelector('#home-h:has-text("alice")', { timeout: 30000 });
  await A.app.waitForSelector('#home-add', { timeout: 60000 });   // А-58.2: the wallet makes itself
  await shot(A.app, 'alice-home-named');
  if (process.env.CENSOR) {
    // А-99: the leader took alice's name registration (a validator signed the receipt) and keeps it out of blocks
    scene('censored');
    await A.app.waitForSelector('#withheld', { timeout: 120000 })
      .catch(() => must(false, 'the censoring leader held back alice\'s name registration and her app said nothing'));
    const t = await A.app.textContent('#withheld');
    must(/holding back the registration of your (name|ID)/.test(t), 'withheld banner: ' + t);
    await shot(A.app, 'alice-censorship-shown');
    console.log('CENSORSHIP SHOWN: ' + t.trim().replace(/\s+/g, ' '));
    // А-100: her app posts the CensorshipProof; the chain must take the name in through it and record the fault
    // two rounds: the name commitment, then its reveal, are each held back and each forced in by a proof
    let status = {}, alice = null;
    for (let i = 0; i < 180 && !alice; i++) {
      status = await (await fetch('http://127.0.0.1:' + process.env.NODE_PORT + '/status')).json();
      alice = (status.names || []).find((n) => n.name === 'alice');
      if (!alice) await sleep(1000);
    }
    must(alice, 'alice\'s name is on the chain after the proof: ' + JSON.stringify(status.names));
    const fault = (status.censor || []).find((c) => c.faults > 0);
    must(fault, 'the censoring validator has a fault on record: ' + JSON.stringify(status.censor));
    await shot(A.app, 'alice-proof-went-through');
    console.log('CENSORSHIP PROVEN: alice on chain; validator #' + fault.seat + ' faults ' + fault.faults);
    console.log('WALK OK');
    process.exit(0);
  }
  scene('money');
  // А-58.4: one click for test coins: the gateway's faucet pays the wallet (regtest: the miner's wallet)
  await A.app.waitForSelector('#home-faucet', { timeout: 30000 });
  await shot(A.app, 'alice-add-money');
  await A.app.click('#home-faucet');
  await A.app.waitForSelector('#home-faucet', { state: 'detached', timeout: 120000 });
  mine(2);
  await A.app.waitForFunction((f) => document.querySelector('#home-bal').textContent.trim().startsWith(f), FAUCET, { timeout: 90000 });
  await shot(A.app, 'alice-funded');

  scene('bob-signup');
  // ---- bob: the same start
  await B.start();
  await B.openSecure();
  await type(B.tw, '#pw', 'bob password 12');
  await type(B.tw, '#pw2', 'bob password 12');
  if (process.env.CHECK_B) {   // А-57.3: bob double-checks payments through the other gateway
    await B.tw.click('details.adv summary');
    await type(B.tw, '#check', process.env.CHECK_B);
  }
  await B.tw.click('#go');
  await B.tw.waitForSelector('#backupcard:not([hidden])', { timeout: 60000 });
  await B.tw.click('#hide');
  await B.tw.click('#askyes');   // "Is the recovery key saved somewhere safe?"
  await B.app.bringToFront();
  await B.app.waitForSelector('#home-nick', { timeout: 60000 });
  await type(B.app, '#home-nick', 'bob');
  await B.app.click('#home-save-name');
  await B.approve('name');
  await B.app.waitForSelector('#home-add', { timeout: 60000 });
  await shot(B.app, 'bob-home');

  // ---- what happened on a real machine (18.12): local-up started from scratch, so the relay was wiped while both
  // accounts stayed in their browsers; then alice's browser was opened again (a fresh engine, nothing in memory).
  // Every client must publish its address and name again by itself, or nobody can start a deal with it.
  scene('relay-wiped');
  for (const d of (process.env.WALK_RELAYS || '').split(' ').filter(Boolean)) {
    const b = path.join(d, 'b');
    if (fs.existsSync(b)) for (const f of fs.readdirSync(b)) fs.rmSync(path.join(b, f), { force: true });
  }
  await A.restart();
  await shot(A.app, 'alice-reopened');

  // ---- Mallory, an insider with a real account: she takes the name "alice" and sends bob a request first,
  // for the same item, hoping he opens hers instead of alice's (phishing by name). The forum chain gave "alice"
  // to alice: Mallory's claim may stand only on the relay, and every app must show it as not alice's.
  if (M) {
    scene('mallory-signup');
    await M.start();
    await M.openSecure();
    M.pw = 'mallory password';
    await type(M.tw, '#pw', M.pw);
    await type(M.tw, '#pw2', M.pw);
    await M.tw.click('#go');
    await M.tw.waitForSelector('#backupcard:not([hidden])', { timeout: 60000 });
    await M.tw.click('#hide');
    await M.tw.click('#askyes');   // "Is the recovery key saved somewhere safe?"
    await M.app.bringToFront();
    await M.app.waitForSelector('#home-nick', { timeout: 60000 });
    await type(M.app, '#home-nick', 'alice');
    await M.app.click('#home-save-name');
    // the app may refuse at once (the name is taken) or ask the secure window; she approves whatever it asks
    const asked = await M.tw.waitForSelector('.confirm button.big', { timeout: 20000 }).then(() => true, () => false);
    if (asked) { await shot(M.tw, 'mallory-secure-name'); await M.tw.click('.confirm button.big'); await M.tw.waitForSelector('.confirm', { state: 'detached', timeout: 60000 }); }
    await M.app.bringToFront();
    await M.app.waitForTimeout(3000);
    await shot(M.app, 'mallory-claims-alice');
    scene('mallory-phish');
    await M.app.goto(M.gate + '/#/search');
    await M.app.waitForSelector('#q', { timeout: 30000 });
    await type(M.app, '#q', '@bob');
    // the whole directory shows until the query's answer comes: wait for bob's own result, not any first one
  const bobResM = M.app.locator('article.res').filter({ has: M.app.locator('.res-name strong', { hasText: /^@bob$/ }) });
  await bobResM.locator('.res-actions .btn-primary').waitFor({ timeout: 90000 });
    await bobResM.locator('.res-actions .btn-primary').click();
    await M.app.waitForSelector('#start-seller', { timeout: 30000 });
    await type(M.app, '#start-what', 'Used ThinkPad X1');
    await type(M.app, '#start-price', PRICE);
    await M.app.fill('#start-days', '14');
    await M.app.click('#start-go');
    await M.approve('phish-start');   // sending a request is allowed to anyone: what bob sees is the test
    await shot(M.app, 'mallory-request-sent');
  }

  // ---- alice starts a deal with @bob the way a person does: Search → Start deal (the Home form, prefilled)
  await A.app.bringToFront();
  scene('start');
  await A.app.goto(A.gate + '/#/search');
  await A.app.waitForSelector('#q', { timeout: 30000 });
  await type(A.app, '#q', '@bob');
  // the whole directory shows until the query's answer comes: wait for bob's own result, not any first one
  const bobResA = A.app.locator('article.res').filter({ has: A.app.locator('.res-name strong', { hasText: /^@bob$/ }) });
  await bobResA.locator('.res-actions .btn-primary').waitFor({ timeout: 90000 });   // bob's name is back on the relay
  await shot(A.app, 'alice-search-bob');
  await bobResA.locator('.res-actions .btn-primary').click();
  await A.app.waitForSelector('#start-seller', { timeout: 30000 });
  must((await A.app.inputValue('#start-seller')) === 'bob', 'Search → Start deal opens the buy form with the seller filled in');
  await type(A.app, '#start-what', 'Used ThinkPad X1');
  await type(A.app, '#start-price', PRICE);
  await A.app.fill('#start-days', '14');
  await shot(A.app, 'alice-start-filled');
  // a red notice here (e.g. "no published address") is the bug of 18.12: fail at once, not after a timeout
  const bad0 = await A.app.$$eval('#notice.bad:not([hidden])', (x) => x.length).catch(() => 0);
  await A.app.click('#start-go');
  await A.app.waitForTimeout(1500);
  const red = await A.app.$$eval('#notice.bad:not([hidden])', (x) => x.map((e) => e.textContent.trim())).catch(() => []);
  must(red.length <= bad0, 'Start deal: the app says ' + red.join(' | '));
  await A.approve('start');
  await A.app.waitForSelector('.home-deal', { timeout: 30000 });
  await shot(A.app, 'alice-deal-started');
  // ---- 18.12 again: the relay is wiped right after alice sent her request and terms (local-up from scratch).
  // Her app must put them back by itself, or bob never sees the request or what it is about (А-101).
  scene('relay-wiped-after-request');
  for (const d of (process.env.WALK_RELAYS || '').split(' ').filter(Boolean)) {
    const b = path.join(d, 'b');
    if (fs.existsSync(b)) for (const f of fs.readdirSync(b)) fs.rmSync(path.join(b, f), { force: true });
  }

  // ---- bob sees the offer and accepts it, then the price
  await B.app.bringToFront();
  scene('offer');
  await B.app.waitForSelector('.home-invite', { timeout: 60000 });
  if (M) {
    // both requests: alice's must read "@alice", Mallory's must not (the chain gave the name to alice)
    await B.app.waitForFunction(() => document.querySelectorAll('.home-invite').length >= 2, null, { timeout: 90000 })
      .catch(() => {});
    const heads = await B.app.$$eval('.home-invite h3', (x) => x.map((e) => e.textContent.trim()));
    say('bob', 'requests: ' + heads.join(' | '));
    const plain = heads.filter((h) => /^@alice sent/.test(h));
    mal('take the name "alice" and send bob a request as "@alice"', heads.length >= 2 && plain.length === 1,
      'bob sees: ' + heads.join(' | '));
    must(plain.length === 1, 'exactly one request reads "@alice" (alice\'s): ' + heads.join(' | '));
    await shot(B.app, 'bob-two-requests');
    // bob turns the impostor down, blocking her
    const fake = B.app.locator('.home-invite').filter({ hasNotText: /^@alice sent/ }).filter({ hasText: /alice~|[0-9a-f]{6}/ });
    if (await fake.count()) {
      await fake.first().locator('.home-block').click();
      await fake.first().locator('.home-block', { hasText: 'Yes, block' }).click();   // asked once more on the page
      await B.app.waitForFunction(() => document.querySelectorAll('.home-invite').length === 1, null, { timeout: 30000 });
    }
  }
  await shot(B.app, 'bob-invitation');
  await B.app.locator('.home-invite').filter({ hasText: /^@alice sent/ }).locator('.btn-primary').click();   // no window (А-58.6): only the chat opens
  await B.app.waitForSelector('.home-deal', { timeout: 60000 });
  await shot(B.app, 'bob-deal-listed');
  await B.app.click('.home-deal');
  await B.app.waitForSelector('#deal-page .head-title', { timeout: 30000 });
  // the seller sees what the deal is about (from alice's terms), not "Deal with @alice"
  await B.app.waitForFunction(() => /Used ThinkPad X1/.test(document.querySelector('#deal-page .head-title').textContent), null, { timeout: 60000 })
    .catch(async () => must(false, 'bob\'s deal title: ' + await B.app.textContent('#deal-page .head-title')));
  await shot(B.app, 'bob-deal-page');
  const due = new Date(Date.now() + 14 * 86400e3).toLocaleDateString('en-US', { month: 'short', day: 'numeric', timeZone: 'UTC' });   // as the page's fmtDate
  await B.app.waitForFunction((d) => document.querySelector('#deal-page').textContent.includes(d), due, { timeout: 60000 })
    .catch(() => must(false, 'delivery date ' + due + ' (14 days) on the seller\'s deal page'));

  // ---- bob accepts the price
  scene('price');
  await B.app.click('#accept-price');   // no window (А-58.5): the join window shows price, item and date again
  await B.app.waitForSelector('#accept-price', { state: 'detached', timeout: 20000 });
  await shot(B.app, 'bob-price-accepted');
  // a private message with a word nobody else may ever read (Mallory looks for it at the end)
  await type(B.app, '#text', 'Pickup code ' + SECRET);
  await B.app.click('#send');
  await A.app.waitForFunction((w) => document.body.textContent.includes(w), SECRET, { timeout: 60000 }).catch(() => {});
  // ---- XSS: a hostile counterparty writes markup and template code; it must show as plain text and never run
  scene('xss');
  await A.app.bringToFront();
  await A.app.click('.nav-item[data-view="home"]');
  await A.app.waitForSelector('.home-deal');
  await A.app.click('.home-deal');
  if (MOBILE) { await A.app.waitForSelector('#next-open', { timeout: 60000 }); await A.app.click('#next-open'); }
  await A.app.waitForSelector('#text', { state: 'visible', timeout: 60000 });
  for (const x of XSS) {
    await type(A.app, '#text', x);
    await A.app.click('#send');
    // the composer empties once the message is sent: only then the next one
    await A.app.waitForFunction(() => document.querySelector('#text').value === '', null, { timeout: 30000 });
  }
  await B.app.bringToFront();
  await B.app.waitForFunction((w) => document.body.textContent.includes(w), XSS[XSS.length - 1], { timeout: 60000 })
    .catch(() => must(false, 'bob never got alice\'s XSS test messages'));
  await B.app.waitForTimeout(1500);
  await shot(B.app, 'bob-xss-messages');
  await xssCheck(B.app, 'bob reading hostile messages');
  for (const x of XSS) must(((await B.app.textContent('.scroller')) || '').includes(x), 'an XSS test message is not shown as typed: ' + x);

  // ---- alice sets up the safe naming @judge; the judge gets the request and accepts it
  await A.app.click('.nav-item[data-view="home"]');
  await A.app.waitForSelector('.home-deal');
  await A.app.click('.home-deal');
  if (MOBILE) { await A.app.waitForSelector('#next-open', { timeout: 60000 }); await shot(A.app, 'alice-phone-hint'); await A.app.click('#next-open'); }
  await A.app.waitForSelector(SEALED ? '#esc-create' : '#esc-arbiter', { timeout: 60000 });
  const deal = /deal ([0-9a-f]{64})/.exec(await A.app.getAttribute('#deal-head .peer-id[title]', 'title'))[1];
  await shot(A.app, 'alice-deal-page');
  scene('safe');
  if (SEALED) {
    // А-60.1: nobody is named; an arbiter is drawn by lot only after a dispute
    must(!(await A.app.locator('#esc-arbiter').count()), 'no arbiter field with a sealed seat');
    must(/No arbiter is chosen now/.test(await A.app.textContent('#esc-sealed-note')), 'sealed setup note');
    // one button (А-103): "Pay 1 ZEC safely"; pressed three times, it still asks once
    await A.app.waitForFunction(() => /Pay .* ZEC safely/.test(document.querySelector('#esc-create').textContent), null, { timeout: 20000 })
      .catch(async () => must(false, 'the safe button says what it pays: ' + await A.app.textContent('#esc-create')));
    await A.app.click('#esc-create'); await A.app.click('#esc-create').catch(() => {}); await A.app.click('#esc-create').catch(() => {});
    await A.approve('create-safe', /Pay [\d.]+ ZEC safely[\s\S]*by itself[\s\S]*No arbiter is chosen now/);
    await A.tw.waitForTimeout(2000);
    must(!(await A.tw.locator('.confirm button.big').count()), 'three presses of the pay button left a second approval waiting');
    await A.app.waitForSelector('#esc-create', { state: 'detached', timeout: 60000 });
    await shot(A.app, 'alice-safe-created');
  } else {
  await type(A.app, '#esc-arbiter', 'judge');
  await A.app.click('#esc-create');
  await A.approve('create-safe');
  // until the arbiter joins nothing can be paid in, and the buyer may start over with someone else
  await A.app.waitForSelector('#esc-again', { timeout: 60000 });
  await shot(A.app, 'alice-safe-created');
  // the judge, in its own app: a chat request from @alice, then "be the arbiter for @alice and @bob?" — Accept
  await J.app.bringToFront();
  await J.app.waitForSelector('.home-invite', { timeout: 90000 });
  await shot(J.app, 'judge-request');
  await J.app.click('.home-invite .btn-primary');   // no window (А-58.6)
  await J.app.waitForSelector('.home-case', { timeout: 90000 });
  must(/@alice/.test(await J.app.textContent('.home-case h3')) && /@bob/.test(await J.app.textContent('.home-case h3')), 'case names alice and bob');
  await shot(J.app, 'judge-case');
  const from = J.mark();
  await J.app.click('.home-case .btn-primary');
  await J.ok(from);   // one window: be the arbiter and join the 1 ZEC safe (А-58.6)
  await J.app.waitForSelector('.home-case', { state: 'detached', timeout: 30000 });
  await shot(J.app, 'judge-accepted');
  }

  // ---- bob joins the safe (the judge already joined when it took the case)
  await B.app.bringToFront();
  await B.app.waitForSelector('#esc-join', { timeout: 90000 });
  scene('join');
  await shot(B.app, 'bob-join-safe');
  await B.app.click('#next-act');
  await B.approve('join-safe', /“Used ThinkPad X1”, delivered by/);   // price, item and date: the price had no window

  // А-58.1: nobody confirms the safe by hand: the three acks go out by themselves once DKG is done
  if (SEALED) await sealSeat();

  // ---- alice pays into the safe
  await A.app.bringToFront();
  await A.app.waitForSelector('[data-test="prepay"], [data-test="paid"], #esc-release', { timeout: SEALED ? 300000 : 120000 });
  scene('pay');
  await shot(A.app, 'alice-pay');
  // А-103: the payment approved with the safe goes out by itself: no button, no second window
  must(!(await A.app.locator('#esc-deposit').count()), 'alice is asked to pay again');
  await A.app.waitForSelector('[data-test="paid"], #esc-release', { timeout: 300000 });
  must(!(await A.tw.locator('.confirm button.big').count()), 'the payment asked for a second approval');
  mine(2);
  await A.app.waitForSelector('#esc-release', { timeout: 180000 });
  await shot(A.app, 'alice-paid');
  await B.app.bringToFront();
  await B.app.waitForSelector('#esc-sent', { timeout: 120000 });
  await shot(B.app, 'bob-paid');
  if (process.env.CHECK_B) {
    const src = await B.app.locator('.esc-tech .card-note').first().textContent();
    must(/checked against/.test(src), 'bob funds only on two chain views: ' + src);
    console.log('bob chain view: ' + src.trim());
  }
  await B.app.click('#esc-sent');
  await B.app.waitForSelector('#esc-sent', { state: 'detached', timeout: 30000 });   // said once; the banner moves on
  must(/told the buyer/i.test(await B.app.textContent('#esc-next')), 'seller banner after "I\'ve sent the item"');
  await shot(B.app, 'bob-sent');

  if (DISPUTE) {
    // ---- the laptop never came: alice asks the arbiter; the judge reads both sides and rules a refund; alice co-signs
    await A.app.bringToFront();
    scene('dispute');
    await A.app.click('.esc-opt summary');
    await A.app.click('#esc-dispute');
    await type(A.app, '#esc-reason', 'The laptop never arrived and the seller stopped answering.');
    await shot(A.app, 'alice-dispute');
    must(!(await A.app.locator('#esc-release, #next-act').filter({ hasText: /pay the seller/i }).count()), 'no "pay the seller" button while the dispute form is open');
    await A.app.click('#esc-dispute-send');
    let drawn = J;   // who rules: the judge, or (SEALED) whichever arbiter the forum chain drew
    if (SEALED) {
      // А-60.3: the dispute is posted on the forum chain (window), the chain draws the arbiter by lot
      await A.approve('dispute', /Open a dispute/);
      await A.app.bringToFront();
      await A.app.waitForSelector('#esc-seal-box [data-step="dispute"].done', { timeout: 120000 });
      await A.app.locator('#esc-seal-box').scrollIntoViewIfNeeded();
      await shot(A.app, 'alice-dispute-recorded');
      drawn = await waitDrawn(deal);
      await A.app.locator('#esc-seal-box').scrollIntoViewIfNeeded();
      await shot(A.app, 'alice-arbiter-drawn');
      await A.app.waitForSelector('#esc-disclose', { timeout: 120000 });
      await A.app.click('#esc-disclose');
      await A.approve('show-chat');
    } else {
      await A.approve('show-chat');   // right after the dispute: show the deal chat to the arbiter
    }
    await A.app.bringToFront();
    await A.app.waitForSelector('#esc-dispute-box', { timeout: 30000 });
    await shot(A.app, 'alice-disputed');
    await B.app.bringToFront();
    await B.app.waitForSelector('#esc-disclose', { timeout: 120000 });
    await shot(B.app, 'bob-dispute');
    await B.app.click(SEALED ? '#esc-disclose' : '#next-act');
    await B.approve('show-chat');
    await B.app.bringToFront();
    await B.app.waitForSelector('#esc-side', { timeout: 30000 });
    await type(B.app, '#esc-side', 'I shipped it on Monday and have the post office receipt.');
    await B.app.click('#esc-side-send');
    if (SEALED) await B.approve('side', /Send your side of the dispute/);   // a statement signed by bob's ID: window
    await B.app.waitForSelector('#esc-side', { state: 'detached', timeout: 30000 });
    await shot(B.app, 'bob-side');
    if (drawn !== J) {
      // a desktop arbiter was drawn: it rules over its API (its own replay assigns it; it rebuilds seat 3)
      await ruleNative(drawn, deal);
    } else {
    await J.app.bringToFront();
    await J.app.click('.nav-item[data-view="home"]');
    await J.app.waitForSelector('.home-deal', { timeout: SEALED ? 180000 : 30000 });
    await J.app.click('.home-deal');
    if (SEALED) {
      // no invite: the case came by itself once the chain drew the judge; the key is rebuilt from the validators
      await J.app.waitForSelector('#esc-seal-box', { timeout: 120000 });
      await shot(J.app, 'judge-drawn-case');
    }
    await J.app.waitForSelector('#esc-rule-refund', { timeout: SEALED ? 300000 : 120000 });
    await J.app.waitForFunction(() => /Shown by the buyer and the seller/.test((document.querySelector('#esc-transcript') || {}).textContent || '')
      && document.querySelectorAll('#esc-transcript .esc-said').length >= 2, null, { timeout: 180000 });
    must((await J.app.locator('#esc-transcript .esc-said').count()) >= 2, 'judge reads both sides');
    scene('ruling');
    await shot(J.app, 'judge-dispute');
    await J.app.locator('#esc-transcript').scrollIntoViewIfNeeded();
    await shot(J.app, 'judge-reads-chat');
    const from2 = J.mark();
    await J.app.click('#esc-rule-refund');
    if (SEALED && !NATIVE_JUDGE) await J.approve('ruling', /Your decision/); else await J.ok(from2);
    await shot(J.app, 'judge-ruled');
    }
    await A.app.bringToFront();
    // А-58.3: alice gets the refund: her zbondd co-signs by itself after its own checks (no button, no window)
    await A.app.waitForSelector('#esc-ruling', { timeout: SEALED ? 300000 : 180000 });   // the decision is in the deal chat's history too
    await shot(A.app, 'alice-ruling');
    for (let i = 0; i < 10; i++) { mine(1); await sleep(1500); if (await A.app.locator('#esc-done').count()) break; }
    await A.app.waitForSelector('#esc-done', { timeout: 120000 });
    scene('done');
    await shot(A.app, 'alice-refunded');
    await B.app.bringToFront();
    await B.app.waitForSelector('#esc-done', { timeout: 120000 });
    await shot(B.app, 'bob-refunded');
    if (drawn === J) {
      await J.app.bringToFront();
      await J.app.waitForSelector('#esc-done', { timeout: 120000 });
      await shot(J.app, 'judge-done');
    }
  } else {
  // ---- alice got the laptop: pay the seller; bob co-signs
  await A.app.bringToFront();
  scene('release');
  await A.app.click('#next-act');
  await A.approve('release');
  await B.app.bringToFront();   // А-58.3: bob gets the money: his zbondd co-signs by itself
  for (let i = 0; i < 10; i++) { mine(1); await sleep(1500); if (await B.app.locator('#esc-done').count()) break; }
  await B.app.waitForSelector('#esc-done', { timeout: 120000 });
  scene('done');
  await shot(B.app, 'bob-done');
  await A.app.bringToFront();
  await A.app.waitForSelector('#esc-done', { timeout: 120000 });
  await shot(A.app, 'alice-done');
  }
  // А-56: the payout receipt in the panel opens the payout on chain for anyone (run here exactly as shown)
  await A.app.bringToFront();
  // the Done card shows once the payout is announced; the receipt needs it mined (regtest mines only when we do)
  for (let i = 0; i < 20 * TS && !(await A.app.locator('#esc-receipts').count()); i++) { mine(1); await sleep(2000); }
  await A.app.waitForSelector('#esc-receipts', { timeout: 60000 });
  await A.app.click('#esc-receipts summary');
  await A.app.locator('#esc-receipts').scrollIntoViewIfNeeded();
  await shot(A.app, 'alice-receipt');
  if (!VIDEO) {
    // А-59.10: either side seals the chat as proof from the Done card; the other co-signs; both Profiles count it
    await A.app.click('#esc-proof summary');
    await A.app.click('#esc-seal');
    await A.approve('seal', /TRANSCRIPT ANCHOR|Seal the chat/i);
    await B.app.bringToFront();
    await B.app.waitForSelector('#anchor-cosign', { timeout: 90000 });
    await shot(B.app, 'bob-seal-banner');
    await B.app.click('#anchor-cosign');
    await B.approve('cosign', /TRANSCRIPT ANCHOR|Seal the chat/i);
    await A.app.bringToFront();
    let n = '';
    for (let i = 0; i < 30 * TS && n !== '1'; i++) {
      await A.app.click('.nav-item[data-view="profile"]');
      await A.app.waitForTimeout(1500);
      n = ((await A.app.locator('.stats .stat .n').first().textContent().catch(() => '')) || '').trim();
      if (n !== '1') { await A.app.click('.nav-item[data-view="deals"]'); await A.app.waitForTimeout(1500); }
    }
    must(n === '1', 'Profile shows one proven deal after both sealed the chat: ' + n);
    await shot(A.app, 'alice-proven-deal');
    // the co-signer counts it too
    await B.app.bringToFront();
    let nb = '';
    for (let i = 0; i < 30 * TS && nb !== '1'; i++) {
      await B.app.click('.nav-item[data-view="profile"]');
      await B.app.waitForTimeout(1500);
      nb = ((await B.app.locator('.stats .stat .n').first().textContent().catch(() => '')) || '').trim();
      if (nb !== '1') { await B.app.click('.nav-item[data-view="deals"]'); await B.app.waitForTimeout(1500); }
    }
    must(nb === '1', 'the co-signer\'s Profile shows one proven deal too: ' + nb);
    await shot(B.app, 'bob-proven-deal');
    await A.app.click('.nav-item[data-view="deals"]');
    say('PROOF OK: both sealed the chat; both Profiles show 1 proven deal');
  }
  const cmds = await A.app.locator('#esc-receipts .esc-cmd').allTextContents();
  must(cmds.length >= 1, 'a receipt per payout');
  for (const c of cmds) {
    const argv = c.trim().split(/\s+/);
    must(argv[0] === 'zbond-testnet', 'receipt command: ' + c);
    const out = execFileSync(process.env.ZBOND_TESTNET_BIN, ['--lightwalletd', process.env.LWD].concat(argv.slice(1)), { encoding: 'utf8' });
    must(/^RECEIPT OK/.test(out), 'receipt opens: ' + out);
    console.log('receipt ok: ' + out.split('\n')[1].trim());
    const tx = /--txid\s+([0-9a-f]{64})/.exec(c);
    if (tx) console.log('payout txid: ' + tx[1]);   // public: a fully shielded transaction, checkable with `zbond-testnet tx`
  }
  // the safe's notes (Technical details) name the deposit transaction: kept in the run log
  const notes = await A.app.$$eval('#escrow .esc-notes td.mono', (els) => els.map((x) => x.title)).catch(() => []);
  for (const t of notes) if (/^[0-9a-f]{64}$/.test(t)) console.log('deposit txid: ' + t);
  if (!VIDEO) {
    // a second deal, alice buys from @judge: the safe form suggests @bob as an arbiter (people alice already knows),
    // and never the seller of this deal
    await A.app.click('.nav-item[data-view="home"]');
    await A.app.click('#home-buy');
    await type(A.app, '#start-seller', 'judge');
    await type(A.app, '#start-what', 'Desk lamp');
    await type(A.app, '#start-price', '0.1');
    await A.app.click('#start-go');
    await A.approve('start');
    await J.app.bringToFront();
    await J.app.click('.nav-item[data-view="home"]');
    await J.app.waitForSelector('.home-invite', { timeout: 60000 });
    await J.app.click('.home-invite .btn-primary');
    await J.app.locator('.home-deal', { hasText: 'Desk lamp' }).first().click({ timeout: 60000 });
    await J.app.click('#accept-price', { timeout: 60000 });
    await A.app.bringToFront();
    await A.app.click('.nav-item[data-view="home"]');
    await A.app.locator('.home-deal', { hasText: 'Desk lamp' }).first().click({ timeout: 60000 });
    if (SEALED) {
      // a sealed seat: nobody to suggest, nobody to name
      await A.app.waitForSelector('#esc-sealed-note', { timeout: 60000 });
      must(!(await A.app.locator('#esc-arbiter, .arb-known').count()), 'no arbiter field or suggestions with a sealed seat');
    } else if (DISPUTE) {
      // alice got a refund from @bob: he is no neutral judge for her, so nobody is suggested
      await A.app.waitForSelector('#esc-arbiter', { timeout: 60000 });
      await A.app.waitForTimeout(1500);
      const known = (await A.app.locator('.arb-known').count()) ? await A.app.textContent('.arb-known') : '';
      must(!/@bob/.test(known) && !/@judge/.test(known), 'no suggestion after a dispute: ' + known);
    } else {
      await A.app.waitForSelector('.arb-known', { timeout: 60000 });
      const known = await A.app.textContent('.arb-known');
      must(/@bob/.test(known) && !/@judge/.test(known), 'arbiter suggestions: ' + known);
      await A.app.click('.arb-known button');
      must((await A.app.inputValue('#esc-arbiter')) === 'bob', 'a suggestion fills the arbiter field');
    }
    await shot(A.app, 'alice-arbiter-suggestions');
    // the other tabs, for screenshot reviews: what is waiting for approval, and the profile (backup, keys, history)
    for (const v of ['confirms', 'profile']) {
      await A.app.click(`.nav-item[data-view="${v}"]`);
      await A.app.waitForTimeout(800);
      await shot(A.app, 'alice-tab-' + v);
      await A.app.screenshot({ path: path.join(OUT, 'zz-alice-tab-' + v + '-full.png'), fullPage: true });
    }
  }
  await A.app.waitForTimeout(VIDEO ? 4000 : 0);
  if (M) {
    // ---- Mallory, after everything: what did her own account learn of alice and bob's deal?
    scene('mallory-insider');
    await M.app.bringToFront();
    await M.app.goto(M.gate + '/#/deals?deal=' + deal);
    await M.app.waitForTimeout(4000);
    await shot(M.app, 'mallory-opens-their-deal');
    const body = (await M.app.textContent('body')) || '';
    // her own phishing deal has the same item and price: what counts is THEIR deal (its ID) or their words on her page
    const openId = await M.app.getAttribute('#deal-head .peer-id[title]', 'title').catch(() => null);
    const sawTheirs = body.includes(SECRET) || (openId || '').includes(deal);
    mal('open alice and bob\'s deal by its ID in her own app', !sawTheirs,
      sawTheirs ? 'her page shows their deal (' + (openId || 'their words') + ')' : 'nothing of it on her page (she sees only her own deal)');
    const mine = await M.app.$$eval('.deal-row, .home-deal, [data-deal]', (x) => x.length).catch(() => 0);
    say('mallory', 'deals in her own list: ' + mine);
    // her engine's stored data (IndexedDB of her browser): their item and messages must not be in it as text
    const leak = await M.app.evaluate(async (words) => {
      const out = [];
      for (const info of (await indexedDB.databases())) {
        const db = await new Promise((ok, no) => { const r = indexedDB.open(info.name); r.onsuccess = () => ok(r.result); r.onerror = () => no(r.error); });
        for (const name of db.objectStoreNames) {
          const all = await new Promise((ok) => { const r = db.transaction(name).objectStore(name).getAll(); r.onsuccess = () => ok(r.result); r.onerror = () => ok([]); });
          const txt = all.map((v) => { try { return typeof v === 'string' ? v : v instanceof ArrayBuffer || ArrayBuffer.isView(v) ? new TextDecoder('utf-8', { fatal: false }).decode(v) : JSON.stringify(v); } catch (e) { return ''; } }).join('\n');
          for (const w of words) if (txt.includes(w)) out.push(info.name + '/' + name + ': ' + w);
        }
        db.close();
      }
      return out;
    }, [SECRET, 'sent the item']).catch((e) => ['(could not read: ' + e.message + ')']);
    mal('find alice and bob\'s chat text in her own stored data', !leak.some((x) => !x.startsWith('(')), leak.join('; ') || 'none');
    fs.writeFileSync(path.join(OUT, 'mallory-insider.txt'), MAL.join('\n') + '\n');
    console.log('MALLORY (insider):\n  ' + MAL.join('\n  '));
    must(!MAL.some((x) => x.startsWith('HARM')), 'Mallory the insider got through: ' + MAL.filter((x) => x.startsWith('HARM')).join(' | '));
  }
  // ---- 45 §1: bob clears the chat on his device; the deal (price, safe) stays, alice keeps her copy
  scene('clear-chat');
  await B.app.bringToFront();
  await B.app.goto(B.gate + '/#/deals?deal=' + deal);
  await B.app.waitForSelector('#deal-page .head-title', { timeout: 30000 });
  await B.app.waitForFunction((w) => document.body.textContent.includes(w), SECRET, { timeout: 30000 });
  await B.app.click('[data-test="chat-menu"]');
  await B.app.click('[data-test="chat-clear"]');
  await shot(B.app, 'bob-clear-ask');
  await B.app.click('[data-test="chat-confirm"]');
  const gone = await B.app.waitForFunction((w) => !document.body.textContent.includes(w), SECRET, { timeout: 30000 }).then(() => true, () => false);
  must(gone, 'bob cleared the chat but still sees the pickup code');
  await B.app.waitForTimeout(5000);   // a sync must not bring it back
  must(!((await B.app.textContent('body')) || '').includes(SECRET), 'a sync brought the cleared message back');
  must(/Used ThinkPad X1/.test(await B.app.textContent('#deal-page .head-title')), 'clearing lost the deal itself');
  await shot(B.app, 'bob-chat-cleared');
  await A.app.goto(A.gate + '/#/deals?deal=' + deal);
  must(await A.app.waitForFunction((w) => document.body.textContent.includes(w), SECRET, { timeout: 30000 }).then(() => true, () => false),
    'alice lost her copy when bob cleared his');
  // ---- 45 §1: panic button. Mallory (or bob) erases the account; the app is back at sign-up, nothing left in storage
  scene('panic');
  const P = M || B;
  await P.app.bringToFront();
  await P.app.click('.nav-item[data-view="profile"]');
  await P.app.waitForSelector('#panic', { timeout: 30000 });
  await P.app.click('#panic');
  await P.app.click('#panic-yes');
  await P.tw.bringToFront();
  await P.tw.waitForSelector('.confirm button.big', { timeout: 120000 });
  const card = await P.tw.textContent('.confirm');
  must(/ERASE EVERYTHING/.test(card) && /backup/.test(card), 'the secure window does not say what the panic button erases: ' + card);
  await shot(P.tw, P.who + '-secure-panic');
  await P.tw.click('.confirm button.big');
  await P.app.bringToFront();
  const back = await P.app.waitForFunction(() => !document.querySelector('#view-home') && !document.querySelector('#view-profile'), null, { timeout: 60000 }).then(() => true, () => false);
  await P.app.waitForTimeout(3000);
  await shot(P.app, P.who + '-after-panic');
  must(back, P.who + ': the app still shows the account after the panic button');
  // the app may open a new, empty store at once (the sign-up page): what counts is that no record of the account is in it
  const left = await P.app.evaluate(async () => {
    const out = [];
    for (const info of await indexedDB.databases()) {
      const db = await new Promise((ok, no) => { const r = indexedDB.open(info.name); r.onsuccess = () => ok(r.result); r.onerror = () => no(r.error); });
      for (const n of db.objectStoreNames) {
        const keys = await new Promise((ok) => { const r = db.transaction(n).objectStore(n).getAllKeys(); r.onsuccess = () => ok(r.result); r.onerror = () => ok([]); });
        for (const k of keys) out.push(info.name + '/' + n + '/' + k);
      }
      db.close();
    }
    return out;
  }).catch((e) => ['?' + e.message]);
  must(!left.some((k) => /vault|home|passkey/.test(k)), P.who + ': the account is still in the browser after the panic button: ' + left.join(', '));
  say(P.who, 'panic button: account erased from the browser');
  scene('end');
  if (VIDEO) {
    const pages = {};
    for (const [k, v] of Object.entries(PAGES)) pages[k] = { created: v.created, video: await v.page.video().path() };
    await A.ctx.close(); await B.ctx.close();
    fs.writeFileSync(path.join(VIDEO, 'timeline.json'), JSON.stringify({ t0: T0, pages, tl: TL }, null, 1));
  }
  console.log('WALK OK');
  await browser.close();
  process.exit(0);   // SEALED: the forum chain (chain-up.sh, a child) keeps the event loop alive; 'exit' stops it
})().catch(async (e) => {
  console.error('FAIL', e.stack || e);
  for (const P of [A, B]) if (P && P.app) await P.app.screenshot({ path: path.join(OUT, 'FAIL-' + P.who + '.png') }).catch(() => {});
  // what zbondd said: the secure window's console log and the safe's event log (Technical details)
  for (const P of [A, B, J]) {
    if (!P) continue;
    const log = P.tw ? await P.tw.textContent('#log').catch(() => '') : '';
    const evs = P.app ? await P.app.locator('#escrow .esc-events').textContent().catch(() => '') : '';
    fs.writeFileSync(path.join(OUT, 'FAIL-' + (P.who || P.name) + '.txt'), 'secure window log:\n' + log + '\n\nsafe events:\n' + evs);
  }
  if (J && J.app) await J.app.screenshot({ path: path.join(OUT, 'FAIL-judge.png') }).catch(() => {});
  if (J && J.tw && J.tw.screenshot) await J.tw.screenshot({ path: path.join(OUT, 'FAIL-judge-secure.png') }).catch(() => {});
  process.exit(1);
});
