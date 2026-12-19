// Smoke of the web version against the PUBLIC Zcash testnet (D-88 deployment, docs/architecture/55-web-only-client.md §7):
// zbondd in Chromium creates an account, a Zcash wallet, and reads its balance through the gateway's gRPC-web → testnet
// lightwalletd. No money moves. Run by web/tests/testnet-smoke.sh.
//   node testnet-smoke.js <gate URL>
const { chromium } = require('playwright');
const GATE = process.argv[2];
const T0 = Date.now();
const say = (...a) => console.log(`[${((Date.now() - T0) / 1000).toFixed(1).padStart(6)}s]`, ...a);
function must(c, m) { if (!c) throw new Error('CHECK FAILED: ' + m); }
const HARNESS = require('fs').readFileSync(__dirname + '/mixed-escrow.js', 'utf8').match(/const HARNESS = `([\s\S]*?)`;/)[1];

(async () => {
  const b = await chromium.launch();
  const page = await (await b.newContext({ ignoreHTTPSErrors: !!process.env.INSECURE_TLS })).newPage();
  page.on('pageerror', (e) => say('PAGE ERROR', e.message));
  const cdp = await page.context().newCDPSession(page);   // a virtual platform authenticator (passkey, user verification)
  await cdp.send('WebAuthn.enable');
  await cdp.send('WebAuthn.addVirtualAuthenticator', { options: { protocol: 'ctap2', transport: 'internal',
    hasResidentKey: true, hasUserVerification: true, isUserVerified: true, automaticPresenceSimulation: true } });
  await page.route(GATE + '/harness.html', (r) => r.fulfill({ contentType: 'text/html', body: HARNESS }));
  await page.goto(GATE + '/harness.html');
  const hint = await page.evaluate(async () => (await fetch('./gate.json')).json());
  must(hint.network === 'test', 'gateway network hint: ' + JSON.stringify(hint));
  // a create that fails (bad seed) leaves no account behind: the next create works (engine.js create())
  const bad = await page.evaluate(async (cfg) => {
    await T.send({ t: 'hello', role: 'trusted' });
    const pk = await import('./passkey.js');
    return T.send({ t: 'create', password: 'web buyer password', cfg, passkey: await pk.create(), seed: 'not a seed' });
  }, { gate: GATE, network: hint.network });
  must(bad.t === 'error', 'create with a bad seed must fail: ' + JSON.stringify(bad));
  say('create with a bad seed refused:', bad.error);
  await page.evaluate((cfg) => zk.init(cfg), { gate: GATE, network: hint.network });
  say('zbondd in Chromium started on', hint.network);
  const call = (m, p, x) => page.evaluate(([m, p, x]) => zk.call(m, p, x === null ? undefined : x), [m, p, x === undefined ? null : x]);
  const r = await call('POST', '/api/wallet/new', {});
  must(r.status === 200 && typeof r.body.pending === 'number', 'wallet/new: ' + JSON.stringify(r));
  const out = await page.evaluate((i) => zk.confirm(i), r.body.pending);
  must(/: done/.test(out), 'confirm: ' + out);
  const w = await call('GET', '/api/wallet');
  must(w.status === 200, 'wallet: ' + JSON.stringify(w));
  say('wallet', JSON.stringify(w.body).slice(0, 400));
  must(/^utest1/.test(w.body.address || w.body.ua || ''), 'testnet unified address expected');
  const s = await call('POST', '/api/sync', {});
  say('sync', s.status, JSON.stringify(s.body).slice(0, 200));
  must(s.status === 200, 'sync');
  console.log('TESTNET WEB SMOKE OK');
  await b.close();
})().catch((e) => { console.error(e.message); process.exit(1); });
