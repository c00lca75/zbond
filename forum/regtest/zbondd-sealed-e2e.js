// D-84 phase A (docs/architecture/55-web-only-client.md §6c), live: a deal escrow with a SEALED arbiter seat between
// two native zbondd daemons (buyer, seller) on the local Zcash regtest and the forum devnet (genesis --escrow-sealed).
// No arbiter takes part: zbondd runs the two-dealer DKG over the escrow channel, reads the seat keys from its own replay
// of the forum chain, posts IdRegister + EscrowSeal after the trusted-window approval; the validators ack with the
// `zbond` CLI; the buyer's deposit is refused until its own replay shows EscrowOpened with t_seal + 1 ok-acks; then
// deposit -> release by seats 1 + 2 (the seller co-signs by itself) -> RELEASED, the seller paid.
// Deal B (phase B, А-60.3): the same setup, then the buyer's dispute (window) posts DisputeOpen; the validators
// (`zbond escrow auto`) vote the lottery beacon; the chain assigns one of the registered arbiters, all of them native
// zbondd judges (genesis needs ≥ 3 arbiters, §15.1); the validators release seat 3 to it; the parties hand it the case
// over link chats; it reconstructs seat 3, rules refund (hybrid ruling v2) and the buyer co-signs by itself ->
// REFUNDED. Refusals: no judge takes the case before ArbiterAssigned, a judge the chain did not draw never does; a
// ruling of a non-assigned key (arbiter0 of the demo) does not count, neither before the lottery nor after.
// Run by regtest/zbondd-sealed-e2e.sh (it starts the node and the daemons).
//
// node zbondd-sealed-e2e.js keys <out.json>            (the judges' public keys, before genesis)
// node zbondd-sealed-e2e.js run <buyer port> <seller port> <buyer log> <seller log>
// JUDGES="port:log,port:log,…": the judge zbondd daemons.
// Env: REGTEST_DIR, ZBOND_BIN (the `zbond` CLI), ZBOND_DEMO (its --demo dir), ZBOND_NODE (node URL), LWD_URL (validators'
// lightwalletd), WORK (work dir: zbondd homes), DEAL_ZEC (default 1).

const http = require('http');
const fs = require('fs');
const crypto = require('crypto');
const { execFileSync } = require('child_process');

const MODE = process.argv[2];
const [BPORT, SPORT, BLOG, SLOG] = process.argv.slice(3);
const JUDGES = (process.env.JUDGES || '').split(',').filter(Boolean).map((x, i) => x.split(':')).map(([p, l], i) => [`judge${i}`, p, l]);
const REGTEST = process.env.REGTEST_DIR;
const ZBOND = process.env.ZBOND_BIN, DEMO = process.env.ZBOND_DEMO, NODE = process.env.ZBOND_NODE;
// NET=test: the public Zcash testnet (real ~75 s blocks, no mining): the buyer is funded from FUNDER_WALLET with
// ZBOND_TESTNET_BIN, "mining" waits for new blocks, and the forum chain's Zcash view follows the testnet tip.
const TESTNET = process.env.NET === 'test';
const NETW = TESTNET ? 'test' : 'regtest';
const DEAL_ZEC = process.env.DEAL_ZEC || (TESTNET ? '0.01' : '1');
const DEAL_ZAT = Math.round(Number(DEAL_ZEC) * 1e8);
const FUND_ZAT = DEAL_ZAT + (TESTNET ? 200000 : 50000000);
const TRIES = TESTNET ? 900 : 120;
const WAIT = TESTNET ? 600 : 40;   // wallet polling loops, 1.5 s each
const T0 = Date.now();
const say = (...a) => console.log(`[${((Date.now() - T0) / 1000).toFixed(1).padStart(6)}s]`, ...a);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
function must(c, m) { if (!c) throw new Error('CHECK FAILED: ' + m); }

class Native {
  constructor(name, port, log) { this.name = name; this.port = port; this.log = log; this.token = null; this.fifo = fs.openSync(log + '.in', 'w'); }
  text() { return fs.readFileSync(this.log, 'utf8'); }
  /** Pairs with the banner's code, or (fresh) with a new code from the console's `pair`. */
  async pair(fresh) {
    let from = 0;
    if (fresh) { from = this.text().length; fs.writeSync(this.fifo, 'pair\n'); }
    for (let i = 0; i < 200 && !/#pair=([0-9a-f]{32})/.test(this.text().slice(from)); i++) await sleep(100);
    const code = /#pair=([0-9a-f]{32})/.exec(this.text().slice(from))[1];
    const r = await this.call('POST', '/api/pair', { code });
    must(r.status === 200 && r.body.token, `${this.name} pair: ${r.status} ${JSON.stringify(r.body)}`);
    this.token = r.body.token;
  }
  call(method, path, body) {
    const host = `127.0.0.1:${this.port}`;
    const headers = { Host: host, 'Sec-Fetch-Site': 'same-origin' };
    const data = body === undefined ? null : JSON.stringify(body);
    if (method === 'POST') { headers.Origin = 'http://' + host; headers['Content-Type'] = 'application/json'; }
    headers['Content-Length'] = data ? Buffer.byteLength(data) : 0;
    if (this.token) headers.Authorization = 'Bearer ' + this.token;
    return new Promise((ok, no) => {
      const r = http.request({ host: '127.0.0.1', port: this.port, method, path, headers }, (res) => {
        const ch = []; res.on('data', (c) => ch.push(c));
        res.on('end', () => { let j = null; try { j = JSON.parse(Buffer.concat(ch)); } catch (_) { /* */ } ok({ status: res.statusCode, body: j }); });
      });
      r.on('error', no); r.setTimeout(600000); if (data) r.write(data); r.end();
    });
  }
  /** The trusted window: `y <id>` into this daemon's console; returns its answer line. */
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

async function ok(p, method, path, body) {
  const r = await p.call(method, path, body);
  must(r.status === 200, `${p.name} ${method} ${path}: ${r.status} ${JSON.stringify(r.body)}`);
  return r.body;
}
async function approve(p, path, body) {
  const before = p.text().length;
  const r = await ok(p, 'POST', path, body);
  must(typeof r.pending === 'number', `${p.name} ${path}: no pending id: ${JSON.stringify(r)}`);
  const out = await p.confirm(r.pending);
  must(/: done/.test(out), `${p.name} ${path} #${r.pending}: ${out}`);
  say(`${p.name.padEnd(7)} ${path.padEnd(22)} approved #${r.pending} in the trusted window`);
  return p.text().slice(before);   // the window text shown for it, and the answer
}
async function refused(p, path, body, pat, label) {
  const r = await p.call('POST', path, body);
  must(r.status >= 400 && pat.test((r.body && r.body.error) || ''), `${label}: want refusal ${pat}, got ${r.status} ${JSON.stringify(r.body)}`);
  must(!(await ok(p, 'GET', '/api/pending')).some((x) => x.state === 'waiting'), `${label}: no window must open`);
  say(`refused as expected (${label}): ${r.body.error.slice(0, 150)}`);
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
  throw new Error(`timeout waiting for ${what}: ${JSON.stringify(es.map((e) => ({ phase: e.phase, forum: e.forum, errors: e.errors })))}`);
}
const zbond = (...a) => execFileSync(ZBOND, ['--demo', DEMO, '--node', NODE, ...a]).toString();
function nodeCall(method, path, body) {
  const u = new URL(NODE + path); const data = body === undefined ? null : JSON.stringify(body);
  return new Promise((ok, no) => {
    const r = http.request({ host: u.hostname, port: u.port, method, path: u.pathname,
      headers: { Host: u.host, 'Content-Type': 'application/json', 'Content-Length': data ? Buffer.byteLength(data) : 0 } }, (res) => {
      const ch = []; res.on('data', (c) => ch.push(c)); res.on('end', () => { try { ok(JSON.parse(Buffer.concat(ch))); } catch (e) { no(e); } });
    });
    r.on('error', no); if (data) r.write(data); r.end();
  });
}
const TESTNET_BIN = process.env.ZBOND_TESTNET_BIN;
function testnetTip() {
  const out = execFileSync(TESTNET_BIN, ['--network', 'test', '--lightwalletd', process.env.LWD_URL, 'info']).toString();
  return Number(/^tip\s+(\d+)/m.exec(out)[1]);
}
const regtestTip = () => TESTNET ? testnetTip()
  : Number(execFileSync('bash', ['-c', `. "${REGTEST}/env.sh"; rpc_result getblockcount`]).toString().trim());
/** The forum chain's Zcash view (mock) mirrors the regtest tip: the lottery beacon height z is a regtest height. */
let zcLock = Promise.resolve();   // one sync at a time: two at once would both add the same blocks
function zcSync() {
  const run = zcLock.then(async () => {
    const want = regtestTip(); const cur = (await nodeCall('GET', '/status')).mock_zc_tip;
    if (want > cur) await nodeCall('POST', '/zc/mine', { n: want - cur });
  });
  zcLock = run.catch(() => {});
  return run;
}
async function mine(n) {
  if (!TESTNET) { execFileSync(REGTEST + '/mine.sh', [String(n)], { stdio: 'ignore' }); await zcSync(); return; }
  const from = testnetTip();
  for (let i = 0; i < 120 && testnetTip() < from + n; i++) await sleep(15000);   // real blocks, ~75 s each
  await zcSync();
}
/** One pass of the three demo validators from their own replays (ack, beacon vote, release to the assigned arbiter). */
async function validators() {
  let out = '';
  for (let v = 0; v < 3; v++) {
    try { out += zbond('escrow', 'auto', '--validator', 'validator' + v, '--lightwalletd', process.env.LWD_URL, '--network', NETW); } catch (e) { out += String(e.stdout || e) + '\n'; }
  }
  for (const l of out.split('\n').filter((x) => x.trim())) say('  validators: ' + l.slice(0, 160));
  if (/NOT_YET/.test(out)) await mine(1);   // the beacon's Zcash block z is not mined yet
}
const zero = (h) => !h || /^0*$/.test(h);


async function dealSetup(B, S, ids, title) {
  const deal = crypto.randomBytes(32).toString('hex');
  await approve(B, '/api/deal', { deal, role: 'buyer', peer: ids.s, title });
  await approve(S, '/api/deal', { deal, role: 'seller', peer: ids.b, title });
  await approve(B, '/api/open', { deal });
  await sync(S);
  await approve(B, '/api/terms', { deal, amount: DEAL_ZEC, deadline: 1900000000, description: title });
  await sync(S);
  const th = (await ok(S, 'GET', '/api/state?deal=' + deal)).terms.current.hash;
  must(/terms accepted/.test((await ok(S, 'POST', '/api/accept', { deal, terms_hash: th })).done), 'seller accept');
  await sync(B);
  // sealed escrow: no arbiter is named or invited; buyer creates, seller joins, the two-dealer DKG runs by itself
  const created = await approve(B, '/api/escrow/create', { deal });
  must(/no arbiter can sign before a dispute/.test(created), 'create window states the sealed seat: ' + created.slice(0, 400));
  await rounds([B, S], 2);
  await until([S], deal, 'seller can join', (e) => e.can && e.can.join);
  const joined = await approve(S, '/api/escrow/join', { deal });
  must(/sealed/i.test(joined), 'join window names the sealed seat');
  const es = await until([B, S], deal, 'sealed DKG + setup agreed', (e) => e.dkg && e.dkg.share && e.setup && e.agreed, 180);
  must(es.every((e) => e.sealed === true && e.forum), 'escrow status: sealed: true + forum progress');
  must(es.every((e) => zero(e.ids.arbiter)), 'no arbiter id in a sealed escrow: ' + es.map((e) => e.ids.arbiter));
  must(es[0].setup.hash === es[1].setup.hash, 'one setup hash for both parties');
  say(`sealed DKG done (attempts ${es.map((e) => e.forum.dkg_attempt + 1)}): setup v2 ${es[0].setup.hash.slice(0, 16)}…, phase ${es[0].phase}`);
  return { deal, SH: es[0].setup.hash, es };
}
async function seal(B, S, deal) {
  for (const P of [B, S]) {
    const w = await approve(P, '/api/escrow/seal', { deal });
    must(/the arbiter's key piece is sealed to \d+ validators; no arbiter can sign before a dispute/.test(w), `${P.name}: seal window fact line`);
  }
}
async function fundBuyer(B, atLeast) {
  let bal = 0;
  for (let i = 0; i < WAIT && !(bal >= atLeast); i++) { await sleep(1500); bal = (await ok(B, 'GET', '/api/wallet')).balance_zat; }
  must(bal >= atLeast, 'buyer wallet funded: ' + bal);
  return bal;
}

async function keysMode() {
  const keys = [];
  for (const [n, port, log] of JUDGES) {
    const J = new Native(n, port, log);
    await J.pair();
    const p = await ok(J, 'GET', '/api/profile');
    must(p.keys && p.keys.ed_pk && p.keys.ek, n + ' /api/profile keys: ' + JSON.stringify(p).slice(0, 200));
    keys.push(p.keys);
    console.log(n + ' id ' + (await ok(J, 'GET', '/api/info')).id);
  }
  fs.writeFileSync(BPORT, JSON.stringify(keys));
}

async function run() {
  const B = new Native('buyer', BPORT, BLOG), S = new Native('seller', SPORT, SLOG);
  const Js = JUDGES.map(([n, p, l]) => new Native(n, p, l));
  await B.pair(); await S.pair();
  for (const x of Js) { await x.pair(true); x.id = (await ok(x, 'GET', '/api/info')).id; }
  const ids = { b: (await ok(B, 'GET', '/api/info')).id, s: (await ok(S, 'GET', '/api/info')).id };
  say(`buyer  = native zbondd :${BPORT}, id ${ids.b.slice(0, 16)}…`);
  say(`seller = native zbondd :${SPORT}, id ${ids.s.slice(0, 16)}…`);
  for (const x of Js) say(`${x.name} = native zbondd :${x.port}, id ${x.id.slice(0, 16)}… (an arbiter registered in the forum genesis)`);

  await approve(B, '/api/wallet/new', {});
  await approve(S, '/api/wallet/new', {});
  const wb = await ok(B, 'GET', '/api/wallet'), ws0 = await ok(S, 'GET', '/api/wallet');
  if (TESTNET) {
    const out = execFileSync(TESTNET_BIN, ['--network', 'test', '--lightwalletd', process.env.LWD_URL, 'wallet', 'send',
      '--wallet', process.env.FUNDER_WALLET, '--to', wb.ua, '--zat', String(2 * FUND_ZAT)]).toString();
    say('buyer funded from FUNDER_WALLET: ' + out.trim().split('\n').pop());
  } else execFileSync(REGTEST + '/pay.sh', [wb.ua, String(2 * FUND_ZAT), '-'], { stdio: 'ignore' });
  await mine(2);

  // ===================================================================== deal A: seals, acks, deposit gate, release
  say('== deal A: sealed seat, release by buyer + seller');
  let { deal, SH, es } = await dealSetup(B, S, ids, 'laptop (sealed seat)');
  must(!es[0].can.deposit, 'deposit not offered before the seals');
  await refused(B, '/api/escrow/deposit', { deal }, /REFUSED.*not on chain|REFUSED/, 'deposit before any seal');
  await seal(B, S, deal);
  es = await until([B, S], deal, 'both seals on the forum chain', (e) => e.forum.my_seal_on_chain && e.forum.peer_seal_on_chain);
  say(`both EscrowSeal in own replay at height ${es[0].forum.height}; t_seal ${es[0].forum.t_seal}, acks needed ${es[0].forum.acks_needed} of ${es[0].forum.validators}`);
  must(es[0].forum.acks === 0 && !es[0].forum.deposit_allowed, 'no acks yet');
  const need = es[0].forum.acks_needed, tseal = es[0].forum.t_seal;
  must(need === tseal + 1, `acks_needed = t_seal + 1 (${need}, ${tseal})`);
  for (let v = 0; v < tseal; v++) say('validator' + v + ': ' + zbond('escrow', 'ack', '--validator', 'validator' + v, '--setup', SH).split('\n')[0]);
  es = await until([B, S], deal, `${tseal} acks`, (e) => e.forum.acks === tseal);
  must(es.every((e) => !e.forum.deposit_allowed && !e.can.deposit), 'deposit not allowed at t_seal acks');
  await refused(B, '/api/escrow/deposit', { deal }, /REFUSED.*t_seal \+ 1/, 'deposit at t_seal acks (А-31.2 margin)');
  for (let v = tseal; v < need; v++) say('validator' + v + ': ' + zbond('escrow', 'ack', '--validator', 'validator' + v, '--setup', SH).split('\n')[0]);
  es = await until([B, S], deal, 'deposit gate open', (e) => e.forum.opened && e.forum.acks >= need && e.forum.deposit_allowed);
  must(es[0].can.deposit, 'buyer can deposit now');
  say(`own replay: EscrowOpened, acks ${JSON.stringify(es[0].forum.acks_seats)}: deposit allowed`);
  await fundBuyer(B, FUND_ZAT);
  await approve(B, '/api/escrow/deposit', { deal });
  await mine(2);
  await until([B, S], deal, 'FUNDED', (e) => e.phase === 'FUNDED');
  say('escrow FUNDED');
  await approve(B, '/api/escrow/outcome', { deal, outcome: 'release' });
  await rounds([B, S], 2);
  await mine(2);
  let done = await until([B, S], deal, 'RELEASED', (e) => e.phase === 'RELEASED');
  const paid = done[0].result.chain.value_zat;
  must(paid > 0 && paid <= DEAL_ZAT, 'release value ' + paid);
  let ws = 0;
  for (let i = 0; i < WAIT && !(ws >= ws0.balance_zat + paid); i++) { await sleep(1500); ws = (await ok(S, 'GET', '/api/wallet')).balance_zat; }
  must(ws >= (ws0.balance_zat || 0) + paid, `seller wallet got the release: ${ws}`);
  say(`deal A RELEASED: ${paid} zat to the seller (wallet ${ws} zat), txid ${TESTNET ? done[0].result.txid : String(done[0].result.txid).slice(0, 16) + '…'}`);
  for (const x of Js) must(!(await esc(x, deal).catch(() => null)), x.name + ' knows nothing of deal A');

  // ===================================================================== deal B: dispute, lottery, judge, refund
  say('== deal B: sealed seat, dispute -> lottery -> the judge rules refund');
  ({ deal, SH, es } = await dealSetup(B, S, ids, 'phone (sealed seat, disputed)'));
  await seal(B, S, deal);
  for (let i = 0; i < 40; i++) {
    await validators(); await rounds([B, S], 1);
    es = await Promise.all([B, S].map((p) => esc(p, deal)));
    if (es.every((e) => e.forum.deposit_allowed)) break;
  }
  must(es.every((e) => e.forum.deposit_allowed), 'deal B deposit gate: ' + JSON.stringify(es.map((e) => e.forum)));
  say(`deal B: validators acked by themselves (acks ${JSON.stringify(es[0].forum.acks_seats)}), deposit allowed`);
  const bal0 = await fundBuyer(B, DEAL_ZAT + 100000);
  await approve(B, '/api/escrow/deposit', { deal });
  await mine(2);
  await until([B, S], deal, 'FUNDED', (e) => e.phase === 'FUNDED');
  const balFunded = (await ok(B, 'GET', '/api/wallet')).balance_zat;
  say(`deal B FUNDED (buyer wallet ${bal0} -> ${balFunded} zat)`);

  // refusals before any dispute: the judge takes no case; a ruling counts for nobody
  const setupJson = JSON.parse(fs.readFileSync(`${process.env.WORK}/buyer/escrow/${deal}.setup.json`, 'utf8'));
  for (const x of Js) {
    const r = await x.call('POST', '/api/escrow/sealed-case', { setup: setupJson });
    must(r.status >= 400 && /no ArbiterAssigned/.test(r.body.error), x.name + ' takes a case before ArbiterAssigned: ' + JSON.stringify(r.body));
  }
  say('refused as expected (every judge, before the dispute): no ArbiterAssigned');
  const rdir = `${process.env.WORK}/forged-ruling`; fs.mkdirSync(rdir, { recursive: true });
  fs.writeFileSync(`${rdir}/escrow.setup.json`, JSON.stringify(setupJson));
  zbond('escrow', 'rule', '--arbiter', 'arbiter0', '--setup-dir', rdir, '--outcome', 'refund', '--out', `${rdir}/ruling.json`);
  const forged = JSON.parse(fs.readFileSync(`${rdir}/ruling.json`, 'utf8'));
  {
    const r = await B.call('POST', '/api/escrow/verify-ruling', { deal, ruling: forged });
    must(r.status >= 400 && /no ArbiterAssigned/.test(r.body.error), 'ruling before ArbiterAssigned: ' + JSON.stringify(r.body));
    say('refused as expected (a seat-3 ruling before ArbiterAssigned): ' + r.body.error.slice(0, 120));
  }

  // the buyer's dispute: the window, then DisputeOpen on the forum chain
  await zcSync();
  const dw = await approve(B, '/api/escrow/dispute', { deal, reason: 'the phone never arrived' });
  must(/OPEN A DISPUTE/.test(dw) && /DisputeOpen/.test(dw), 'dispute window: ' + dw.slice(0, 300));
  es = await until([B, S], deal, 'DisputeOpen in own replay', (e) => e.forum.dispute_open);
  say(`DisputeOpen by the ${es[0].forum.dispute_by} at height ${es[0].forum.dispute_height}; lottery beacon = Zcash block ${es[0].forum.beacon_z}`);
  // the seats must see the dispute before block z exists, or they abstain (STALE, А-38.1): on the testnet blocks
  // come when they come, so the validators look right away instead of after the refusal checks below
  if (TESTNET) await validators();
  {
    const r = await Js[0].call('POST', '/api/escrow/sealed-case', { setup: setupJson });
    must(r.status >= 400 && /no ArbiterAssigned/.test(r.body.error), 'judge before the lottery: ' + JSON.stringify(r.body));
    say('refused as expected (a judge after the dispute, before the lottery): ' + r.body.error.slice(0, 100));
  }
  for (let i = 0; i < 60; i++) {
    await validators(); await rounds([B, S, ...Js], 1);
    es = await Promise.all([B, S].map((p) => esc(p, deal)));
    if (es.every((e) => e.forum.arbiter)) break;
  }
  const J = Js.find((x) => x.id === es[0].forum.arbiter);
  must(J && es.every((e) => e.forum.arbiter === J.id), 'ArbiterAssigned = one of the judges, same in both replays: ' + es.map((e) => e.forum.arbiter));
  say(`ArbiterAssigned: ${J.name}, at height ${es[0].forum.assigned_height} (beacon votes ${es[0].forum.beacon_votes})`);
  for (const x of Js.filter((y) => y !== J)) {
    const r = await x.call('POST', '/api/escrow/sealed-case', { setup: setupJson });
    must(r.status >= 400 && /assigned another arbiter/.test(r.body.error), x.name + ' (not drawn) takes the case: ' + JSON.stringify(r.body));
    say(`refused as expected (${x.name}, not drawn): ` + r.body.error.slice(0, 100));
  }
  {
    const r = await B.call('POST', '/api/escrow/verify-ruling', { deal, ruling: forged });
    must(r.status >= 400 && /not by the arbiter assigned/.test(r.body.error), 'ruling of a non-assigned key: ' + JSON.stringify(r.body));
    say('refused as expected (a ruling of a key the chain did not assign): ' + r.body.error.slice(0, 120));
  }
  // validators release seat 3 to the judge; the parties give it the case; it reconstructs seat 3
  let ej = null;
  for (let i = 0; i < 60; i++) {
    await validators(); await rounds([B, S, ...Js], 1);
    const r = await J.call('GET', '/api/escrow?deal=' + deal);
    ej = r.status === 200 ? r.body : null;
    if (ej && ej.forum && ej.forum.seat3_share && ej.disputes.length > 0 && ej.phase === 'FUNDED') break;
    await sleep(500);
  }
  must(ej && ej.seat === 3 && ej.forum.seat3_share, 'judge reconstructed seat 3: ' + JSON.stringify(ej && { forum: ej.forum, events: ej.events }));
  must(ej.can && ej.can.rule, 'judge can rule: ' + JSON.stringify(ej.can));
  say(`judge: case taken over the link chats, ${ej.forum.releases} validator releases -> seat 3 reconstructed; dispute: "${ej.disputes[0].reason}"`);
  const t = Date.now();
  const rw = await approve(J, '/api/escrow/outcome', { deal, outcome: 'refund' });
  must(/ML-DSA-87/.test(rw), 'ruling window names the hybrid ruling');
  await rounds([B, S, ...Js], 2);
  await mine(2);
  done = await until([B, S, J], deal, 'REFUNDED', (e) => e.phase === 'REFUNDED');
  const back = done[0].result.chain.value_zat;
  must(back > 0 && back <= DEAL_ZAT, 'refund value ' + back);
  let bb = 0;
  for (let i = 0; i < WAIT && !(bb >= balFunded + back); i++) { await sleep(1500); bb = (await ok(B, 'GET', '/api/wallet')).balance_zat; }
  must(bb >= balFunded + back, `buyer wallet got the refund: ${bb}`);
  say(`deal B REFUNDED by judge + buyer: ${back} zat back to the buyer (wallet ${balFunded} -> ${bb} zat), txid ${TESTNET ? done[0].result.txid : String(done[0].result.txid).slice(0, 16) + '…'} (${Date.now() - t} ms)`);
  console.log('ZBONDD SEALED E2E OK: two native zbondd + the drawn judge; deal A released, deal B refunded by ruling (' + deal + ')');
}

// On the testnet the forum chain's Zcash view follows the real tip all the time, so that z = zc_tip + beacon_k at the
// dispute is counted from the current tip (as a node daemon would), not from the last time the driver waited for blocks.
let zcTimer = null;
if (TESTNET && MODE !== 'keys') zcTimer = setInterval(() => { zcSync().catch(() => {}); }, 10000);
(MODE === 'keys' ? keysMode() : run()).then(() => { if (zcTimer) clearInterval(zcTimer); })
  .catch((e) => { console.error('FAIL', e.stack || e); process.exit(1); });
