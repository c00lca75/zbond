// Parity e2e of the web version (D-88, docs/architecture/55-web-only-client.md §6): one deal with a FROST 2-of-3
// escrow on a live regtest, where the BUYER is zbondd in Chromium (web/dist, zbondd_web.wasm in a SharedWorker) and the
// SELLER and the ARBITER are native zbondd daemons. All three use the same relay (the gateway's directory) and the same
// /api/* calls with the same trusted-window approvals; the buyer's deposit and payout proofs (Halo 2) are built in
// the browser. Run by web/tests/mixed-escrow.sh (it starts the gateway and the native daemons).
//
// node mixed-escrow.js <gate URL> <seller port> <arbiter port> <seller stderr log> <arbiter stderr log>
// The native daemons read their trusted-window lines from FIFOs <log>.in (written here).

const http = require('http');
const fs = require('fs');
const { execFileSync } = require('child_process');
const { chromium } = require('playwright');

const [GATE, SPORT, APORT, SLOG, ALOG] = process.argv.slice(2);
const REGTEST = process.env.REGTEST_DIR;
// NET=test: the public Zcash testnet (real ~75 s blocks, no mining). The buyer is funded from FUNDER_WALLET
// (a zbond-testnet member wallet holding testnet ZEC); the deal is DEAL_ZEC (default 0.01).
const NET = process.env.NET || 'regtest';
const TESTNET = NET === 'test';
const DEAL_ZEC = process.env.DEAL_ZEC || (TESTNET ? '0.01' : '1');
const DEAL_ZAT = Math.round(Number(DEAL_ZEC) * 1e8);
const FUND_ZAT = TESTNET ? DEAL_ZAT + 200000 : 150000000;
// COLLATERAL_ZEC (D-85): the seller deposits this collateral first; then the buyer opens a dispute and the arbiter
// rules compensate:<DAMAGE_ZEC> (the buyer co-signs in the browser) instead of the release.
const COLL_ZAT = Math.round(Number(process.env.COLLATERAL_ZEC || '0') * 1e8);
const DAMAGE_ZAT = Math.round(Number(process.env.DAMAGE_ZEC || '0.2') * 1e8);
const TRIES = TESTNET ? 900 : 40;   // the polling loops: ~1 s each on regtest; up to ~15 min per phase on testnet
const T0 = Date.now();
const say = (...a) => console.log(`[${((Date.now() - T0) / 1000).toFixed(1).padStart(6)}s]`, ...a);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
function must(c, m) { if (!c) throw new Error('CHECK FAILED: ' + m); }

// ------------------------------------------------------------------------------------------- native zbondd

class Native {
  constructor(name, port, log) { this.name = name; this.port = port; this.log = log; this.token = null; this.fifo = fs.openSync(log + '.in', 'w'); }
  text() { return fs.readFileSync(this.log, 'utf8'); }
  async pair() {
    for (let i = 0; i < 200 && !/#pair=([0-9a-f]{32})/.test(this.text()); i++) await sleep(100);
    const code = /#pair=([0-9a-f]{32})/.exec(this.text())[1];
    const r = await this.call('POST', '/api/pair', { code });
    must(r.status === 200 && r.body.token, `${this.name} pair: ${r.status} ${JSON.stringify(r.body)}`);
    this.token = r.body.token;
  }
  call(method, path, body) {
    const host = `127.0.0.1:${this.port}`;
    const headers = { Host: host, 'Sec-Fetch-Site': 'same-origin' };
    const data = body === undefined ? null : JSON.stringify(body);
    if (method === 'POST') { headers.Origin = 'http://' + host; headers['Content-Type'] = 'application/json'; }
    headers['Content-Length'] = data ? Buffer.byteLength(data) : 0;   // zbondd refuses chunked bodies (FE-1 §2 p. 5)
    if (this.token) headers.Authorization = 'Bearer ' + this.token;
    return new Promise((ok, no) => {
      const r = http.request({ host: '127.0.0.1', port: this.port, method, path, headers }, (res) => {
        const ch = []; res.on('data', (c) => ch.push(c));
        res.on('end', () => { let j = null; try { j = JSON.parse(Buffer.concat(ch)); } catch (_) { /* */ } ok({ status: res.statusCode, body: j }); });
      });
      r.on('error', no); r.setTimeout(600000); if (data) r.write(data); r.end();
    });
  }
  /** The trusted window: type `y <id>` into this daemon's console, wait for its answer line. */
  async confirm(id) {
    const before = this.text().length;
    fs.writeSync(this.fifo, `y ${id}\n`);
    for (let i = 0; i < 6000; i++) {
      const m = new RegExp(`#${id}: (done|FAILED|declined|expired)[^\\n]*`).exec(this.text().slice(before));
      if (m) return m[0];
      await sleep(100);
    }
    throw new Error(`${this.name}: no answer to y ${id}`);
  }
}

// ------------------------------------------------------------------------------------------- web zbondd (buyer)

// A same-origin test page that speaks the engine's port protocol (as api-web.js and trusted.js do), with no UI.
// Approvals are signed with the account's passkey (a CDP virtual authenticator with user verification), as in trusted.js.
const HARNESS = `<!DOCTYPE html><meta charset="utf-8"><script type="module">
import * as pk from './passkey.js';
const mk = (role) => { const w = new SharedWorker('./engine.js', { type: 'module', name: 'zbondd' }); const p = w.port; p.start();
  const wait = new Map(); let seq = 0; let code = null; let codeW = null;
  p.onmessage = (e) => { const m = e.data || {};
    if (m.t === 'pair') { code = m.code; if (codeW) codeW(code); }
    if (m.re && wait.has(m.re)) { const f = wait.get(m.re); wait.delete(m.re); f(m); } };
  const send = (m) => new Promise((ok) => { const re = ++seq; wait.set(re, ok); p.postMessage({ ...m, re }); });
  return { send, code: () => code ? Promise.resolve(code) : new Promise((ok) => { codeW = ok; }) }; };
const T = mk('trusted'); const A = mk('app'); window.T = T; window.A = A;
window.zk = { token: null,
  async init(cfg) { await T.send({ t: 'hello', role: 'trusted' }); await A.send({ t: 'hello', role: 'app' });
    const passkey = await pk.create();
    const r = await T.send({ t: 'create', password: 'web buyer password', cfg, passkey }); if (r.t === 'error') throw new Error(r.error);
    const code = await A.code(); const p = await zk.call('POST', '/api/pair', { code }); zk.token = p.body.token; },
  async call(method, path, body) { const [pth, q = ''] = path.split('?');
    const r = await A.send({ t: 'http', id: 1, req: { method, path: pth, query: q, auth: zk.token, body: body === undefined ? '' : JSON.stringify(body) } });
    if (r.t === 'error') return { status: 503, body: { error: r.error } };
    let j = null; try { j = JSON.parse(r.resp.body); } catch (_) {} return { status: r.resp.status, body: j }; },
  async confirm(id) {
    const c = await T.send({ t: 'challenge', for: 'y:' + id }); if (c.t === 'error') return c.error;
    const r = await T.send({ t: 'console', line: 'y ' + id, assertion: await pk.sign(c) }); return r.out || r.error; },
  // А-62 (10): a later app tab is let in only by a passkey-signed \`pair\` in the trusted window
  async pairTab() {
    const c = await T.send({ t: 'challenge', for: 'pair' }); if (c.t === 'error') return c.error;
    const r = await T.send({ t: 'console', line: 'pair', assertion: await pk.sign(c) }); return r.out || r.error; },
  async lateTab() { const X = mk('app'); await X.send({ t: 'hello', role: 'app' });
    const early = await Promise.race([X.code(), new Promise((ok) => setTimeout(() => ok(null), 1500))]);
    if (early) return 'CODE WITHOUT PASSKEY';
    const bare = await T.send({ t: 'console', line: 'pair' });
    const out = await zk.pairTab(); const code = await Promise.race([X.code(), new Promise((ok) => setTimeout(() => ok(null), 3000))]);
    return code ? 'ok: ' + (bare.error || bare.out) + ' | ' + out : 'no code after the passkey: ' + out; },
  // negative checks: the Worker must refuse these
  async bare(id) { const r = await T.send({ t: 'console', line: 'y ' + id }); return r.out || r.error; },
  async unknown() { const c = await T.send({ t: 'challenge', for: 'y:987654' }); return c.t === 'error' ? c.error : 'CHALLENGE FOR AN UNSHOWN CONFIRMATION'; },
  async seedBare() { const r = await T.send({ t: 'seed' }); return r.hex ? 'SEED LEAKED' : r.error; },
  async replay(id) {
    const c = await T.send({ t: 'challenge', for: 'y:' + id }); const a = await pk.sign(c);
    const c2 = await T.send({ t: 'challenge', for: 'y:' + id });   // a newer challenge: the first assertion is stale
    const r = await T.send({ t: 'console', line: 'y ' + id, assertion: a }); void c2; return r.out || r.error; },
};
</script>`;

class Web {
  constructor(page) { this.name = 'buyer(web)'; this.page = page; }
  call(method, path, body) { return this.page.evaluate(([m, p, b]) => zk.call(m, p, b === null ? undefined : b), [method, path, body === undefined ? null : body]); }
  confirm(id) { return this.page.evaluate((i) => zk.confirm(i), id); }
}

// ------------------------------------------------------------------------------------------- the same steps for both

async function ok(p, method, path, body) {
  const r = await p.call(method, path, body);
  must(r.status === 200, `${p.name} ${method} ${path}: ${r.status} ${JSON.stringify(r.body)}`);
  return r.body;
}
async function approve(p, path, body) {
  const t = Date.now();
  const r = await ok(p, 'POST', path, body);
  must(typeof r.pending === 'number', `${p.name} ${path}: no pending id: ${JSON.stringify(r)}`);
  const out = await p.confirm(r.pending);
  must(/: done/.test(out), `${p.name} ${path} #${r.pending}: ${out}`);
  say(`${p.name.padEnd(12)} ${path.padEnd(26)} approved #${r.pending} ${p instanceof Web ? 'with the passkey' : 'in the trusted window'} (${Date.now() - t} ms)`);
  return out;
}
const sync = (p) => ok(p, 'POST', '/api/sync', {});
async function rounds(ps, n) { for (let i = 0; i < n; i++) for (const p of ps) await sync(p); }
const esc = (p, deal) => ok(p, 'GET', '/api/escrow?deal=' + deal);
async function until(ps, deal, what, f, tries = TRIES) {
  for (let i = 0; i < tries; i++) {
    await rounds(ps, 1);
    const es = await Promise.all(ps.map((p) => esc(p, deal)));
    if (es.every(f)) return es;
    await sleep(1000);
  }
  const es = await Promise.all(ps.map((p) => esc(p, deal)));
  throw new Error(`timeout waiting for ${what}: ${JSON.stringify(es.map((e) => ({ phase: e.phase, errors: e.errors })))}`);
}
/** A platform authenticator with user verification (Chrome DevTools Protocol), so WebAuthn works headless. */
async function virtualPasskey(page) {
  const cdp = await page.context().newCDPSession(page);
  await cdp.send('WebAuthn.enable');
  await cdp.send('WebAuthn.addVirtualAuthenticator', { options: {
    protocol: 'ctap2', transport: 'internal', hasResidentKey: true, hasUserVerification: true,
    isUserVerified: true, automaticPresenceSimulation: true } });
}
function mine(n) { if (!TESTNET) execFileSync(REGTEST + '/mine.sh', [String(n)], { stdio: 'ignore' }); }

(async () => {
  const browser = await chromium.launch();
  const ctx = await browser.newContext();
  await ctx.route(GATE + '/harness.html', (r) => r.fulfill({ status: 200, contentType: 'text/html', body: HARNESS }));
  const page = await ctx.newPage();
  page.on('pageerror', (e) => say('PAGE ERROR', e.message));
  await virtualPasskey(page);
  await page.goto(GATE + '/harness.html');
  await page.waitForFunction(() => window.zk, null, { timeout: 30000 });
  const tInit = Date.now();
  await page.evaluate((g) => zk.init({ gate: g[0], network: g[1], node: false }), [GATE, NET]);
  const B = new Web(page);
  const S = new Native('seller', SPORT, SLOG), A = new Native('arbiter', APORT, ALOG);
  await S.pair(); await A.pair();
  const ids = { b: (await ok(B, 'GET', '/api/info')).id, s: (await ok(S, 'GET', '/api/info')).id, a: (await ok(A, 'GET', '/api/info')).id };
  say(`buyer   = zbondd in Chromium (WASM), unlocked in ${Date.now() - tInit} ms, id ${ids.b.slice(0, 16)}…`);
  say(`seller  = native zbondd :${SPORT}, id ${ids.s.slice(0, 16)}…`);
  say(`arbiter = native zbondd :${APORT}, id ${ids.a.slice(0, 16)}…`);
  const info = await ok(B, 'GET', '/api/info');
  must(info.escrow && info.escrow.available, 'web escrow available: ' + JSON.stringify(info.escrow));

  // А-36.16: a port that calls itself «trusted» gets nothing without the passkey
  {
    const r = await ok(B, 'POST', '/api/wallet/new', {});
    const bare = await page.evaluate((i) => zk.bare(i), r.pending);
    must(/passkey/.test(bare), 'approval without a passkey must be refused: ' + bare);
    const stale = await page.evaluate((i) => zk.replay(i), r.pending);
    must(/passkey/.test(stale), 'a stale assertion must be refused: ' + stale);
    const seed = await page.evaluate(() => zk.seedBare());
    must(/passkey/.test(seed), 'seed without a passkey must be refused: ' + seed);
    const unk = await page.evaluate(() => zk.unknown());
    must(/no such confirmation shown/.test(unk), 'a challenge for a confirmation zbondd never showed must be refused: ' + unk);
    say('refused without the passkey: approval, stale assertion, seed backup; no challenge for an unshown confirmation (А-62.16)');
    const late = await page.evaluate(() => zk.lateTab());
    must(/^ok: .*passkey/.test(late), 'a later app tab must wait for a passkey-signed pair: ' + late);
    say('a later app tab got no pairing code until the passkey approved it (А-62)');
    const out = await B.confirm(r.pending);
    must(/: done/.test(out), 'approval with the passkey: ' + out);
    say(`${B.name.padEnd(12)} ${'/api/wallet/new'.padEnd(26)} approved #${r.pending} with the passkey`);
  }
  // wallets (window actions), buyer funded (regtest: the miner's wallet; testnet: FUNDER_WALLET)
  await approve(S, '/api/wallet/new', {});
  if (COLL_ZAT) {   // the seller pays the collateral from its own zbondd wallet
    const ws = await ok(S, 'GET', '/api/wallet');
    if (TESTNET) execFileSync(process.env.ZBOND_TESTNET_BIN, ['--network', 'test', 'wallet', 'send', '--wallet', process.env.FUNDER_WALLET,
      '--to', ws.ua, '--zat', String(COLL_ZAT + 100000)]);
    else execFileSync(REGTEST + '/pay.sh', [ws.ua, String(COLL_ZAT + 100000), '-'], { stdio: 'ignore' });
  }
  // deal + terms over the deal chat
  const deal = execFileSync('python3', ['-c', 'import os;print(os.urandom(32).hex())']).toString().trim();
  await approve(B, '/api/deal', { deal, role: 'buyer', peer: ids.s, title: 'laptop (web ↔ native)' });
  await approve(S, '/api/deal', { deal, role: 'seller', peer: ids.b, title: 'laptop (web ↔ native)' });
  await approve(B, '/api/open', { deal });
  await sync(S);
  await approve(B, '/api/terms', { deal, amount: DEAL_ZEC, deadline: 1900000000, description: 'laptop, web buyer' });
  await sync(S);
  const th = (await ok(S, 'GET', '/api/state?deal=' + deal)).terms.current.hash;
  must(/terms accepted/.test((await ok(S, 'POST', '/api/accept', { deal, terms_hash: th })).done), 'seller accept: no window, done at once');
  await sync(B);

  // escrow: arbiter takes it, buyer creates, seller and arbiter join, DKG, setup confirmed by all three
  await approve(A, '/api/escrow/arbitrate', { deal, buyer: ids.b, seller: ids.s, title: 'laptop' });
  await approve(B, '/api/escrow/create', { deal, arbiter: ids.a, collateral_zat: COLL_ZAT });
  await rounds([B, S, A], 2);
  await until([S], deal, 'seller can join', (e) => e.can && e.can.join);
  await approve(S, '/api/escrow/join', { deal });
  await until([B, S, A], deal, 'arbiter can join', (e) => e.role !== 'arbiter' || (e.can && e.can.join));
  await approve(A, '/api/escrow/join', { deal });
  const es = await until([B, S, A], deal, 'DKG shares', (e) => e.dkg && e.dkg.share && e.setup);
  must(es.every((e) => e.setup.hash === es[0].setup.hash), 'one setup hash for web and native');
  say(`DKG done: the same setup ${es[0].setup.hash.slice(0, 16)}… derived by the browser and both daemons`);
  // А-58.1: no manual confirmation; the acks go out by themselves
  await until([B, S, A], deal, 'FUNDING', (e) => e.agreed && e.phase === 'FUNDING');

  // with an empty wallet the buyer is told so before any window opens (no approval to waste, nothing sent)
  {
    const r = await B.call('POST', '/api/escrow/deposit', { deal });
    must(r.status >= 400 && /not enough money/.test(r.body.error || ''), 'deposit from an empty wallet: ' + JSON.stringify(r.body));
    must(!(await ok(B, 'GET', '/api/pending')).some((p) => p.state === 'waiting'), 'no window opened for it');
    say('deposit from an empty wallet refused before the window: ' + r.body.error.slice(0, 60) + '…');
  }
  const wb = await ok(B, 'GET', '/api/wallet');
  must(wb.exists && wb.ua.startsWith(TESTNET ? 'utest1' : 'uregtest'), 'web wallet UA');
  if (TESTNET) {
    const out = execFileSync(process.env.ZBOND_TESTNET_BIN, ['--network', 'test', 'wallet', 'send', '--wallet', process.env.FUNDER_WALLET,
      '--to', wb.ua, '--zat', String(FUND_ZAT)]).toString();
    say('funding tx: ' + ((/txid\s*[:=]?\s*([0-9a-f]{64})/.exec(out) || [])[1] || out.trim().split('\n').pop()));
  } else execFileSync(REGTEST + '/pay.sh', [wb.ua, String(FUND_ZAT), '-'], { stdio: 'ignore' });
  mine(2);
  let bal = 0;
  for (let i = 0; i < (TESTNET ? 600 : 30) && !(bal >= FUND_ZAT); i++) { await sleep(1500); bal = (await ok(B, 'GET', '/api/wallet')).balance_zat; }
  must(bal >= FUND_ZAT, 'web wallet balance after funding: ' + bal);
  say(`buyer wallet (in the browser) funded: ${bal / 1e8} ZEC`);

  if (COLL_ZAT) {
    // D-85: every party's setup binds the collateral; the buyer is refused until the seller's collateral is confirmed
    must(es.every((e) => e.setup.collateral_zat === COLL_ZAT), 'collateral bound in every setup');
    const r = await B.call('POST', '/api/escrow/deposit', { deal });
    must(r.status === 409 && /collateral is not in the escrow yet/.test(r.body.error), 'buyer deposit before the collateral: ' + JSON.stringify(r.body));
    say('buyer deposit refused before the collateral: ' + r.body.error.slice(0, 60) + '…');
    let ws = 0;
    for (let i = 0; i < (TESTNET ? 600 : 30) && !(ws >= COLL_ZAT); i++) { await sleep(1500); ws = (await ok(S, 'GET', '/api/wallet')).balance_zat; }
    must(ws >= COLL_ZAT, 'seller wallet balance: ' + ws);
    await approve(S, '/api/escrow/deposit', { deal });
    mine(2);
    await until([B, S, A], deal, 'collateral in', (e) => e.chain && e.chain.collateral_zat >= COLL_ZAT && e.phase === 'FUNDING');
    say(`seller collateral ${COLL_ZAT} zat confirmed in the escrow (seen by all three lightwalletd views); not FUNDED yet`);
  }
  // deposit from the browser wallet (proof built in WASM)
  await approve(B, '/api/escrow/deposit', { deal });
  mine(2);
  await until([B, S, A], deal, 'FUNDED', (e) => e.phase === 'FUNDED');
  say('escrow FUNDED from the browser wallet' + (TESTNET ? ': ' + JSON.stringify((await esc(B, deal)).notes || (await esc(B, deal)).deposit || '') : ''));

  if (COLL_ZAT) {
    // dispute → the arbiter rules compensate:<damage>; the buyer (browser) co-signs its own compensation
    await ok(B, 'POST', '/api/escrow/dispute', { deal, reason: 'arrived broken' });
    await until([A], deal, 'arbiter can rule', (e) => e.can && e.can.rule);
    const bad = await A.call('POST', '/api/escrow/outcome', { deal, outcome: 'compensate:' + (COLL_ZAT + 1) });
    must(bad.status === 409 && /outside \(0, collateral/.test(bad.body.error), 'damage above the collateral: ' + JSON.stringify(bad.body));
    const t = Date.now();
    await approve(A, '/api/escrow/outcome', { deal, outcome: 'compensate:' + DAMAGE_ZAT });
    // А-58.3: the buyer (browser) co-signs its compensation by itself after its own checks
    await rounds([B, S, A], 2);
    mine(2);
    const done = await until([B, S, A], deal, 'COMPENSATED', (e) => e.phase === 'COMPENSATED');
    const v = done[0].result.chain;
    say(`COMPENSATED on ${NET}: ${v.value_zat} zat paid out (buyer ← payment + ${DAMAGE_ZAT}, seller ← the rest of its collateral), txid ${done[0].result.txid} (${Date.now() - t} ms)`);
  } else {
  // release: the buyer's payout PCZT is built and proven in the browser; the seller co-signs natively
  const t = Date.now();
  await approve(B, '/api/escrow/outcome', { deal, outcome: 'release' });
  // А-58.3: the seller co-signs by itself after its own checks
  await rounds([B, S, A], 2);
  mine(2);
  const done = await until([B, S, A], deal, 'RELEASED', (e) => e.phase === 'RELEASED');
  say(`RELEASED on ${NET}: ${done[0].result.chain.value_zat} zat to the seller, txid ${TESTNET ? done[0].result.txid : String(done[0].result.txid || '').slice(0, 16) + '…'} (release took ${Date.now() - t} ms)`);
  }

  // the same UI, from the same engine: screenshot of the deal in the real app page
  const app = await ctx.newPage();
  await app.setViewportSize({ width: 1400, height: 900 });
  await app.goto(GATE + '/#/deals/' + deal);
  await app.waitForTimeout(1500);
  must(/paired the app tab/.test(await page.evaluate(() => zk.pairTab())), 'the app page is let in with the passkey');
  await app.waitForSelector('#unpaired', { state: 'detached', timeout: 30000 });
  await app.waitForTimeout(3000);
  if (process.env.SHOT) await app.screenshot({ path: process.env.SHOT });
  if (process.env.SHOT) await app.locator('#escrow').screenshot({ path: process.env.SHOT.replace(/\.png$/, '-escrow.png') });
  // the native seller's and arbiter's own UI (fresh pairing link from their console), for review
  if (process.env.SHOT) {
    for (const [P, hash] of [[S, '#/deals/' + deal], [A, null]]) {
      const before = P.text().length;
      fs.writeSync(P.fifo, 'pair\n');
      let link = null;
      for (let i = 0; i < 100 && !link; i++) { link = (/http:\/\/127\.0\.0\.1:\d+\/#pair=[0-9a-f]{32}/.exec(P.text().slice(before)) || [])[0]; if (!link) await sleep(100); }
      must(link, P.name + ': no pairing link');
      const pg = await ctx.newPage();
      await pg.setViewportSize({ width: 1400, height: 900 });
      await pg.goto(link);
      await pg.waitForSelector('#unpaired', { state: 'detached', timeout: 30000 }).catch(() => {});
      await pg.evaluate(() => { location.hash = '#/deals'; });
      await pg.waitForSelector('#deals .deal', { timeout: 30000 });
      if (hash) await pg.evaluate((h) => { location.hash = h; }, hash);
      else await pg.click('#deals .deal');
      await pg.waitForTimeout(4000);
      const f = process.env.SHOT.replace(/\.png$/, '-' + P.name + '.png');
      await pg.screenshot({ path: f });
      if (await pg.locator('#escrow').count()) await pg.locator('#escrow').screenshot({ path: f.replace(/\.png$/, '-escrow.png') });
      await pg.close();
    }
  }
  console.log('MIXED ESCROW E2E OK: web buyer + native seller/arbiter' + (COLL_ZAT ? ', collateral + compensation' : '') + ', deal ' + deal);
  await browser.close();
})().catch((e) => { console.error('FAIL', e.stack || e); process.exit(1); });
