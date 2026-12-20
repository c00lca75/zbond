// Demo video of ZBOND on the LIVE site (https://zbond.cc, Zcash testnet): two real Chromium windows side by side on a
// virtual screen, the buyer on the left and the seller on the right, everything done by clicking and typing in the
// real pages. The screen is recorded by ffmpeg (web/tests/demo-live.sh); this script writes the timeline of actions
// and captions (timeline.json) that web/tests/demo-edit.py cuts the final video from.
//
//   DISPLAY=:77 node demo-live.js <site> <out dir>
// env: BUYER=aigerim SELLER=timur ITEM="Vintage film camera" PRICE=0.01
//      FUND_CMD="<program> <wallet>": pays the buyer's address (`zbond-testnet wallet send`), the site has no faucet
//      ARBITER=<nick>: name a third person (a third window, off the recorded area) instead of the sealed seat

const fs = require('fs');
const path = require('path');
const { execFileSync } = require('child_process');
const { chromium } = require('playwright');

const [SITE, OUT] = process.argv.slice(2);
const BUYER = process.env.BUYER || 'aigerim';
const SELLER = process.env.SELLER || 'timur';
const ITEM = process.env.ITEM || 'Vintage film camera';
const PRICE = process.env.PRICE || '0.01';
const ARBITER = process.env.ARBITER || '';
const W = 1280, H = 1440;
const T0 = Date.now();
const TL = [];
const say = (...a) => console.log(`[${((Date.now() - T0) / 1000).toFixed(1).padStart(6)}s]`, ...a);
const mark = (o) => TL.push({ t: Date.now(), ...o });
const act = (who, what) => { mark({ act: who, what }); };
const cap = (text) => { mark({ cap: text }); say('CAPTION', text); };
const wait = (what) => { mark({ wait: what }); say('waiting:', what); };
const done = () => mark({ waitEnd: true });
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
function must(c, m) { if (!c) throw new Error('CHECK FAILED: ' + m); }
fs.mkdirSync(OUT, { recursive: true });
const save = () => fs.writeFileSync(path.join(OUT, 'timeline.json'), JSON.stringify({ t0: T0, tl: TL }, null, 1));

const CURSOR = `(() => {
  const put = () => {
    if (document.getElementById('zbond-cursor') || !document.documentElement) return;
    const ns = 'http://www.w3.org/2000/svg';
    const svg = document.createElementNS(ns, 'svg'); svg.id = 'zbond-cursor';
    svg.setAttribute('width', '26'); svg.setAttribute('height', '32'); svg.setAttribute('viewBox', '0 0 22 28');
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

/** Like a person: the cursor glides to what it clicks, then a short pause. */
function human(who, page, mouse) {
  mouse = mouse || page.mouse;
  const click = page.click.bind(page);
  page.click = async (sel, o) => {
    const box = await page.locator(sel).first().boundingBox().catch(() => null);
    if (box) { await mouse.move(box.x + box.width / 2, box.y + box.height / 2, { steps: 22 }); await page.waitForTimeout(300); }
    act(who, 'click ' + sel);
    const r = await click(sel, o);
    await page.waitForTimeout(700);
    return r;
  };
  if (page.on) page.on('console', (m) => { if (/error/i.test(m.type())) say(who, 'console', m.text().slice(0, 200)); });
  if (page.on) page.on('pageerror', (e) => say(who, 'PAGE ERROR', e.message));
  return page;
}
// On a computer the safe's full card is a sheet over the chat: open it to touch the safe, close it to touch the chat.
const PANEL = /#esc-|\.esc-/, CHAT = /#next-|#accept-price|#messages|#esc-ruling|^#text$|^#send$/;
function safeSheet(page) {
  const click = page.click.bind(page);
  const want = (sel) => (typeof sel !== 'string' ? null : CHAT.test(sel) ? 'chat' : PANEL.test(sel) ? 'safe' : null);
  const flip = async (sel) => {
    const w = want(sel);
    if (!w) return;
    const open = await page.locator('#safe-sheet').isVisible().catch(() => false);
    if (w === 'safe' && !open && await page.locator('#deal-safe-open').isVisible().catch(() => false)) await click('#deal-safe-open').catch(() => {});
    if (w === 'chat' && open) await click('#safe-sheet-close').catch(() => {});
  };
  const alias = (sel) => (sel === '#next-act' ? '#dp-act:visible, #next-act:visible' : sel);
  const wfs = page.waitForSelector.bind(page);
  page.waitForSelector = async (sel, o = {}) => {
    sel = alias(sel);
    if (!want(sel) || o.state === 'detached' || o.state === 'hidden') return wfs(sel, o);
    const end = Date.now() + (o.timeout || 30000);
    for (;;) {
      await flip(sel);
      try { return await wfs(sel, { ...o, timeout: 1500 }); } catch (e) { if (Date.now() > end) throw e; }
    }
  };
  for (const m of ['click', 'type', 'fill', 'textContent']) {
    const f = page[m].bind(page);
    page[m] = async (sel, ...a) => { sel = alias(sel); if (want(sel)) await page.waitForSelector(sel, { timeout: 120000 }); return f(sel, ...a); };
  }
}
async function type(page, sel, text) { await page.click(sel); await page.type(sel, text, { delay: 85 }); }

class Person {
  constructor(who, x, y) { this.who = who; this.x = x; this.y = y; }
  async launch() {
    this.browser = await chromium.launch({ headless: false, args: [`--window-position=${this.x},${this.y}`, `--window-size=${W},${H}`,
      '--no-first-run', '--no-default-browser-check', '--disable-infobars', '--hide-crash-restore-bubble'], ignoreDefaultArgs: ['--enable-automation'] });
    this.ctx = await this.browser.newContext({ viewport: null });
    await this.ctx.addInitScript(CURSOR);
    this.app = human(this.who, await this.ctx.newPage());
    const cdp = await this.ctx.newCDPSession(this.app);   // a platform passkey (Touch ID / Windows Hello): a virtual one here
    await cdp.send('WebAuthn.enable');
    await cdp.send('WebAuthn.addVirtualAuthenticator', { options: { protocol: 'ctap2', transport: 'internal', hasResidentKey: true,
      hasUserVerification: true, isUserVerified: true, automaticPresenceSimulation: true } });
    await this.app.goto(SITE + '/');
    await this.app.waitForSelector('#open-trusted', { timeout: 60000 });
    safeSheet(this.app);
  }
  async signup(pw) {
    await this.app.click('#open-trusted');
    const fh = await this.app.waitForSelector('#trusted-frame', { timeout: 30000 });
    this.tw = await fh.contentFrame();
    human(this.who, this.tw, this.app.mouse);
    await this.tw.waitForSelector('#setup:not([hidden])', { timeout: 30000 });
    await type(this.tw, '#pw', pw);
    await type(this.tw, '#pw2', pw);
    await this.tw.click('#go');
    await this.tw.waitForSelector('#backupcard:not([hidden])', { timeout: 90000 });
    await sleep(1800);   // the recovery key on screen (a demo account, never used again)
    if (await this.tw.locator('#seedsaved').count()) await this.tw.click('#seedsaved');   // "Hide the key" waits for this tick
    await this.tw.click('#hide');
    if (await this.tw.locator('#askyes').isVisible().catch(() => false)) await this.tw.click('#askyes');
    await this.app.waitForSelector('#home-nick', { timeout: 90000 });
  }
  async approve(expect) {
    await this.tw.waitForSelector('.confirm button.big', { timeout: 180000 });
    if (expect) { const t = await this.tw.textContent('.confirm'); must(expect.test(t), this.who + ': the secure window says ' + t.slice(0, 300)); }
    await sleep(2600);   // time to read what is being approved
    const ids = [...((await this.tw.textContent('#log')) || '').matchAll(/CONFIRM #(\d+) ──/g)].map((m) => m[1]);
    const id = ids[ids.length - 1];
    await this.tw.click('.confirm button.big');
    await this.tw.waitForSelector('.confirm', { state: 'detached', timeout: 180000 });
    if (id) {
      const re = new RegExp('#' + id + ': (done|FAILED|declined|expired)[^\\n]*');
      let m = null;
      for (let i = 0; i < 600 && !m; i++) { m = re.exec((await this.tw.textContent('#log')) || ''); if (!m) await sleep(500); }
      must(m && m[1] === 'done', this.who + ': the secure window answered ' + (m ? m[0] : 'nothing'));
    }
    await sleep(600);
  }
  async name(nick) {
    await type(this.app, '#home-nick', nick);
    await this.app.click('#home-save-name');
    await this.approve();
    await this.app.waitForSelector(`#home-h:has-text("${nick}")`, { timeout: 60000 });
  }
  async openDeal() {
    await this.app.click('.nav-item[data-view="home"]');
    await this.app.waitForSelector('.home-deal', { timeout: 120000 });
    await this.app.click('.home-deal');
    await this.app.waitForSelector('#deal-page .head-title', { timeout: 60000 });
  }
}

(async () => {
  const A = new Person(BUYER, 0, 0), B = new Person(SELLER, W, 0);
  const J = ARBITER ? new Person(ARBITER, 2 * W, 0) : null;   // off the recorded 2560×1440 area
  await A.launch(); await B.launch(); if (J) await J.launch();
  mark({ start: true });
  cap('ZBOND · a private safe for deals between strangers, on Zcash');
  await sleep(4500);

  cap(`Two people on zbond.cc: ${BUYER} buys (left), ${SELLER} sells (right)`);
  await sleep(2500);
  cap('Each opens a secure window: keys, wallet and approvals live only there');
  await A.signup(BUYER + ' demo pass 1');
  await A.name(BUYER);
  await B.signup(SELLER + ' demo pass 12');
  await B.name(SELLER);
  if (J) { await J.signup(ARBITER + ' demo pass 123'); await J.name(ARBITER); }
  await sleep(1200);

  cap('A shielded Zcash wallet is created for each of them');
  await A.app.waitForSelector('#home-add', { timeout: 120000 });
  await A.app.click('#home-add');
  const ua = (await A.app.locator('code.mono').filter({ hasText: /^utest1/ }).first().textContent()).trim();
  must(/^utest1[0-9a-z]{40,}$/.test(ua), 'buyer address: ' + ua);
  await sleep(2500);
  if (process.env.FUND_CMD) {
    const [prog, wallet] = process.env.FUND_CMD.split(' ');
    const out = execFileSync(prog, ['wallet', 'send', '--wallet', wallet, '--to', ua, '--zat', process.env.FUND_ZAT || '2500000'], { encoding: 'utf8' });
    say('funded:', (/txid=([0-9a-f]{64})/.exec(out) || [])[1]);
  }
  cap('Testnet ZEC arrives in the buyer\u2019s wallet');
  wait('the funding transaction is mined (Zcash testnet)');
  await A.app.waitForFunction(() => { const t = document.querySelector('#home-bal'); return t && parseFloat(t.textContent) > 0; }, null, { timeout: 1200000, polling: 2000 });
  done();
  await sleep(2500);

  cap(`${BUYER} finds @${SELLER} and asks to buy: item, price and delivery date`);
  await A.app.goto(SITE + '/#/search');
  await A.app.waitForSelector('#q', { timeout: 30000 });
  await type(A.app, '#q', '@' + SELLER);
  const res = A.app.locator('article.res').filter({ has: A.app.locator('.res-name strong', { hasText: new RegExp('^@' + SELLER + '$') }) });
  await res.locator('.res-actions .btn-primary').last().waitFor({ timeout: 120000 });
  await sleep(800);
  await res.locator('.res-actions .btn-primary').last().click();
  await A.app.waitForSelector('#start-seller', { timeout: 30000 });
  await type(A.app, '#start-what', ITEM);
  await type(A.app, '#start-price', PRICE);
  await A.app.fill('#start-days', '14');
  await sleep(1500);
  await A.app.click('#start-go');
  await A.approve();
  await A.app.waitForSelector('.home-deal', { timeout: 60000 });

  cap(`${SELLER} gets a private request and accepts the price`);
  await B.app.waitForSelector('.home-invite', { timeout: 180000 });
  await sleep(1500);
  await B.app.locator('.home-invite').first().locator('.btn-primary').click();
  await B.app.waitForSelector('.home-deal', { timeout: 60000 });
  await B.app.click('.home-deal');
  await B.app.waitForSelector('#accept-price', { timeout: 120000 });
  await sleep(1200);
  await B.app.click('#accept-price');
  await B.app.waitForSelector('#accept-price', { state: 'detached', timeout: 30000 });
  cap('They talk in an end-to-end encrypted chat');
  await type(B.app, '#text', 'Hi! It is in perfect shape. I ship it tomorrow.');
  await B.app.click('#send');

  await A.openDeal();
  await A.app.waitForFunction(() => /perfect shape/.test(document.body.textContent), null, { timeout: 120000 });
  await type(A.app, '#text', 'Great, I will pay into the safe now.');
  await A.app.click('#send');
  await sleep(1500);

  if (!ARBITER) {
    cap('The safe: FROST 2-of-3 keys. The arbiter\u2019s seat is sealed: nobody is chosen unless they argue');
    await A.app.waitForSelector('#esc-create', { timeout: 120000 });
    await sleep(2500);
    await A.app.click('#esc-create');
    await A.approve(/Pay [\d.]+ ZEC safely/);
  } else {
    cap(`The safe: FROST 2-of-3 keys, with @${ARBITER} as the arbiter they agreed on`);
    await type(A.app, '#esc-arbiter', ARBITER);
    await A.app.click('#esc-create');
    await A.approve();
    await J.app.waitForSelector('.home-invite', { timeout: 180000 });
    await J.app.click('.home-invite .btn-primary');
    await J.app.waitForSelector('.home-case', { timeout: 180000 });
    await J.app.click('.home-case .btn-primary');
    await J.approve();
  }

  cap(`${SELLER} joins: each person makes their own key share, nobody ever holds the whole key`);
  await B.app.waitForSelector('#esc-join', { timeout: 180000 });
  await sleep(1500);
  await B.app.click('#next-act');
  await B.approve();

  if (!ARBITER) {
    cap('Both seal the arbiter\u2019s key share to the forum chain\u2019s validators');
    for (const P of [A, B]) {
      await P.app.waitForSelector('#esc-seal-seat', { timeout: 600000 });
      await P.app.click('#esc-seal-seat');
      await P.approve(/Seal the arbiter seat/);
    }
    wait('the validators check the sealed shares');
    await A.app.waitForSelector('#esc-seal-box [data-step="unlock"].done', { timeout: 900000 });
    done();
  }

  cap(`${BUYER}\u2019s payment goes into the safe: a shielded Zcash transaction`);
  wait('the payment into the safe is mined (Zcash testnet)');
  await A.app.waitForSelector('#esc-release', { timeout: 1500000 });
  done();
  await sleep(2000);
  cap(`${SELLER} sees the money locked in the safe, and ships`);
  await B.app.waitForSelector('#esc-sent', { timeout: 600000 });
  await sleep(1500);
  await B.app.click('#esc-sent');
  await sleep(1500);

  cap(`The camera arrived: ${BUYER} releases the money. Two of three keys sign`);
  await A.app.click('#next-act');
  await A.approve();
  wait('the payout to the seller is mined (Zcash testnet)');
  await B.app.waitForSelector('#esc-done', { timeout: 1500000 });
  done();
  cap(`Done: ${SELLER} got paid. No middleman ever held the money`);
  await A.app.waitForSelector('#esc-done', { timeout: 600000 });
  await sleep(2500);
  // the payout receipt: anyone can check the payout on the chain
  for (let i = 0; i < 300 && !(await A.app.locator('#esc-receipts').count()); i++) await sleep(2000);
  if (await A.app.locator('#esc-receipts').count()) {
    cap('A receipt anyone can check against the Zcash chain');
    await A.app.click('#esc-receipts summary');
    await A.app.locator('#esc-receipts').scrollIntoViewIfNeeded();
    await sleep(4000);
    const cmds = await A.app.locator('#esc-receipts .esc-cmd').allTextContents();
    for (const c of cmds) { const tx = /--txid\s+([0-9a-f]{64})/.exec(c); if (tx) { say('payout txid: ' + tx[1]); mark({ payout: tx[1] }); } }
  }
  cap('ZBOND · zbond.cc · open source · Zcash testnet');
  await sleep(5000);
  mark({ end: true });
  save();
  say('DEMO OK');
  for (const P of [A, B, J].filter(Boolean)) await P.browser.close();
  process.exit(0);
})().catch((e) => { say('FAIL', e.message); save(); process.exit(1); });
