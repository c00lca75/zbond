// Unit tests of the UI's plain-words logic (ui-src/src/util.js): which sentence each person reads at each step.
// Run: node --test crates/zbondd/ui-src/tests/   (no browser, no zbondd; part of forum/check.sh)
import test from 'node:test';
import assert from 'node:assert/strict';
import { knownNicks, escNext, escLabel, outcomeText, outcomeDone, hiddenLink, chatTitle, caseTitle, peerLabel, plainAction, plainDetail, isSealed, sealSteps, nodeBase } from '../src/util.js';

const esc = (o) => ({ phase: 'FUNDED', seat: 1, can: {}, disputes: [], ...o });

test('the node URL in a command has exactly one scheme', () => {
  assert.equal(nodeBase('https://zbond.cc/node/'), 'https://zbond.cc/node');
  assert.equal(nodeBase('http://127.0.0.1:7650'), 'http://127.0.0.1:7650');
  // the old engine prefixed a web node URL that already had a scheme
  assert.equal(nodeBase('http://https://zbond.cc/node'), 'https://zbond.cc/node');
  assert.equal(nodeBase('http://https://https://zbond.cc/node'), 'https://zbond.cc/node');
  assert.equal(nodeBase(''), '');
  assert.equal(nodeBase(null), '');
});

test('done texts are written for the reader', () => {
  assert.match(escNext(esc({ phase: 'REFUNDED', seat: 1 })), /your money came back/);
  assert.match(escNext(esc({ phase: 'REFUNDED', seat: 2 })), /went back to the buyer/);
  assert.match(escNext(esc({ phase: 'RELEASED', seat: 2 })), /came to you/);
  assert.match(escNext(esc({ phase: 'RELEASED', seat: 1 })), /went to the seller/);
});

test('a payout that is not mined yet is not "Done"', () => {
  const x = esc({ phase: 'SIGNING', result: { outcome: 'release', chain: { mined: false } } });
  assert.match(escNext(x), /waiting for the network/);
  assert.match(escNext({ ...x, result: { outcome: 'release', chain: { mined: true } } }), /^Done: paid to the seller/);
});

test('the safe is confirmed by the apps themselves (А-58.1): nobody is asked to confirm it', () => {
  for (const seat of [1, 2, 3]) assert.match(escNext(esc({ phase: 'SETUP', seat, dkg: { joined: ['buyer', 'seller', 'arbiter'] }, can: { confirm_setup: true } })), /^Building the safe together/);
});

test('waiting for the arbiter names them and offers a way out', () => {
  const t = escNext(esc({ phase: 'SETUP', dkg: { joined: ['buyer'] }, invite: { arbiter_nick: 'judge' } }));
  assert.match(t, /@judge/);
  assert.match(t, /start again with someone else/);
});

test('the dispute banner knows who opened it', () => {
  const d = [{ by: 'buyer' }, { by: 'seller' }];
  assert.match(escNext(esc({ seat: 1, disputes: d })), /^You opened a dispute/);
  assert.match(escNext(esc({ seat: 2, disputes: d })), /^You answered the dispute/);
  assert.match(escNext(esc({ seat: 2, disputes: [{ by: 'buyer' }] })), /The buyer opened a dispute/);
});

test('co-sign texts say what happened, in the reader\'s words', () => {
  const rq = (seat, from, outcome) => escNext(esc({ seat, can: { cosign: true }, request: { from, outcome } }));
  assert.match(rq(2, 'buyer', 'release'), /The buyer confirmed they got the item/);
  assert.match(rq(1, 'seller', 'refund'), /The seller agreed to give your money back/);
  assert.match(rq(1, 'arbiter', 'refund'), /The arbiter decided for you/);
  assert.match(rq(2, 'arbiter', 'release'), /The arbiter decided for you/);
});

test('after "I\'ve sent the item" both sides read it', () => {
  assert.match(escNext(esc({ seat: 2 }), true), /You told the buyer/);
  assert.match(escNext(esc({ seat: 2 }), false), /Send the item now/);
  assert.match(escNext(esc({ seat: 1 }), true), /The seller says the item is on its way/);
  assert.match(escNext(esc({ seat: 1, can: { dispute: true } }), true, true, true), /Write what went wrong in the Safe payment card/);
  assert.match(escNext(esc({ phase: 'SIGNING', request: { outcome: 'refund' } })), /being sent: refund the buyer\./);
  assert.match(escNext(esc({ seat: 3, can: { rule: true } })), /Safe payment card\. The buttons to pick who gets the money are at the bottom/);
});

test('escrow messages in plain words; plumbing is hidden', () => {
  assert.equal(escLabel({ safe_text: '[escrow: Dispute]' }), 'opened a dispute');
  assert.equal(escLabel({ safe_text: '[escrow: ReleaseConfirm]' }), 'payout sent');
  assert.equal(escLabel({ safe_text: '[escrow: DkgRound1]' }), null);
  assert.match(escLabel({ safe_text: 'hello' }), /invalid/);
});

test('outcomes', () => {
  assert.equal(outcomeText('refund'), 'refund the buyer');
  assert.equal(outcomeDone('release'), 'paid to the seller');
  assert.match(outcomeText('compensate:100000000'), /refund the buyer \+ 1(\.00)? ZEC/);
});

test('link chats: the parties never see theirs, the arbiter sees the side', () => {
  const party = { link: { arbiter: false, side: 'buyer' } };
  const arb = { link: { arbiter: true, side: 'seller', title: 'Arbiter: @alice ↔ @bob' } };
  assert.equal(hiddenLink(party), true);
  assert.equal(hiddenLink(arb), false);
  assert.equal(peerLabel(arb), 'Seller');
  assert.equal(peerLabel({}), 'They');
  assert.equal(chatTitle(arb), 'With the seller · @alice ↔ @bob');
});

test('secure-window actions have plain names', () => {
  assert.equal(plainAction('ACCEPT A DEAL INVITATION from x'), 'Open a private chat');
  assert.equal(plainAction('SHOW OUR CHAT TO THE ARBITER'), 'Show your chat to the arbiter');
});

test('arbiter suggestions come from your own deals, without this seller and you', () => {
  const deals = [{ deal: 'a', peer_nick: 'bob' }, { deal: 'b', peer_nick: 'carol' }, { deal: 'c', peer_nick: 'carol' }, { deal: 'd', peer_nick: 'me' }, { deal: 'e' }, { deal: 'f', peer_nick: 'bob' }];
  assert.deepEqual(knownNicks(deals, { deal: 'a', peer_nick: 'bob' }, 'me'), ['carol']);
  assert.deepEqual(knownNicks([], null, null), []);
  // nobody you had a dispute with or got a refund from, even if another deal with them went fine
  const more = [{ deal: 'g', peer_nick: 'dave', escrow_done: 'refund' }, { deal: 'h', peer_nick: 'dave', escrow_done: 'release' },
    { deal: 'i', peer_nick: 'erin', dispute: { open: true } }, { deal: 'j', peer_nick: 'fay', escrow_done: 'release' }];
  assert.deepEqual(knownNicks(more, null, 'me'), ['fay']);
});

test('approval results read as plain words, raw text never leaks hex ids', () => {
  const id = 'ab'.repeat(32);
  assert.match(plainDetail('deal ' + id + ' started: chat opened, terms sent (a-b c-d e-f g-h)'), /^Deal started: .*\(terms words: a-b c-d e-f g-h\)\.$/);
  assert.equal(plainDetail('anchor proposed', 'TRANSCRIPT ANCHOR'), 'Seal sent. It counts once the other person co-signs it.');
  assert.equal(plainDetail('{"k":1}', 'CO-SIGN TRANSCRIPT ANCHOR'), 'Chat sealed by both of you.');
  assert.equal(plainDetail('release requested, FROST round 1 sent to the seller'), 'Asked to pay the seller. Waiting for the seller’s app to add the second signature.');
  assert.equal(plainDetail('co-signed refund: shares sent to the arbiter'), 'You co-signed: refund the buyer. The money is on its way.');
  assert.equal(plainDetail('disclosed 3+4 messages (900 bytes)'), 'Your chat (7 records: messages, terms and deal steps) is now visible to the arbiter.');
  assert.equal(plainDetail('something new ' + id), 'something new abababab…');
});

// ---------------------------------------------------------------------------- sealed arbiter seat (А-60.1 / А-60.3)
const fz = (o) => ({ validators: 3, t_seal: 1, acks: 0, acks_needed: 2, my_seal_on_chain: false, peer_seal_on_chain: false,
  seal_approved: false, deposit_allowed: false, dispute_open: false, my_dispute_approved: false, arbiter: null,
  releases: 0, releases_needed: 1, seat3_share: false, ...o });
const sx = (o, f) => esc({ phase: 'FUNDING', sealed: true, agreed: true, funded: false, forum: fz(f), ...o });

test('sealed or not: the escrow says so; before any safe, a zbondd with a forum node makes a sealed one', () => {
  assert.equal(isSealed(esc({ sealed: true })), true);
  assert.equal(isSealed(esc({ invite: { arbiter: '0'.repeat(64) } })), true);
  assert.equal(isSealed(esc({ invite: { arbiter: 'ab'.repeat(32), arbiter_nick: 'judge' } }), { node: '127.0.0.1:1' }), false);
  assert.equal(isSealed(esc({ phase: 'NONE' }), { node: '127.0.0.1:1' }), true);
  assert.equal(isSealed(esc({ phase: 'NONE' }), { node: null }), false);
  assert.equal(isSealed(null, null), false);
});

test('sealed setup: nobody is asked to pick an arbiter, and nobody is waited for', () => {
  assert.match(escNext(esc({ phase: 'NONE', can: { create: true } }), false, true, false, { node: 'x' }), /No arbiter is chosen now/);
  assert.match(escNext(esc({ phase: 'NONE', can: { create: true } }), false, true, false, {}), /^Choose an arbiter/);
  const j = escNext(esc({ phase: 'SETUP', seat: 2, sealed: true, can: { join: true }, invite: { arbiter: '0'.repeat(64) } }));
  assert.match(j, /drawn? (one )?by lot|draws one by lot/);
  assert.doesNotMatch(j, /@/);
  const t = escNext(esc({ phase: 'SETUP', sealed: true, dkg: { joined: ['buyer'] }, invite: { arbiter: '0'.repeat(64) } }));
  assert.match(t, /^Building the safe together with the seller/);
});

test('sealed seat: seal, then the validator checks, then the payment', () => {
  assert.match(escNext(sx({ can: { seal: true } })), /^Seal the arbiter seat/);
  assert.match(escNext(sx({}, { seal_approved: true })), /approved. It goes on the forum chain once the seller seals too/);
  assert.match(sealSteps(sx({}, { seal_approved: true }))[0].text, /goes to the validators with the seller’s/);
  assert.match(escNext(sx({}, { seal_approved: true, peer_seal_on_chain: true })), /on its way to the forum chain/);
  assert.match(escNext(sx({}, { seal_approved: true, my_seal_on_chain: true })), /Waiting for the seller to seal/);
  const c = escNext(sx({}, { seal_approved: true, my_seal_on_chain: true, peer_seal_on_chain: true, acks: 1 }));
  assert.match(c, /1 of 3/);
  assert.match(c, /Adding money unlocks after 2 checks/);
  assert.match(escNext(sx({ seat: 2 }, { seal_approved: true, my_seal_on_chain: true, peer_seal_on_chain: true })), /The buyer can pay after 2 checks/);
  const open = sx({ can: { deposit: true }, setup: { amount: '1.00' } }, { my_seal_on_chain: true, peer_seal_on_chain: true, acks: 2, deposit_allowed: true });
  assert.match(escNext(open), /^Pay 1.00 ZEC into the safe/);
  assert.match(escNext(sx({}, { error: 'node down' })), /Do not pay/);
});

test('sealed seat: the steps list in plain words', () => {
  const s = sealSteps(sx({}, { seal_approved: true, my_seal_on_chain: true, peer_seal_on_chain: true, acks: 1 }));
  assert.deepEqual(s.map((x) => x.state), ['done', 'done', 'now', 'todo']);
  assert.equal(s[2].text, 'Validator checks: 1 of 3');
  assert.equal(s[3].text, 'Adding money unlocks after 2 checks');
  assert.deepEqual(sealSteps(sx({ phase: 'FUNDED', funded: true }, { acks: 3, deposit_allowed: true })).map((x) => x.text), ['Arbiter’s key locked with the validators (3 of 3 checked it)']);
  assert.deepEqual(sealSteps(esc({ sealed: false })), []);
  assert.deepEqual(sealSteps(sx({}, { error: 'x' })), []);
  const d = sealSteps(sx({ phase: 'FUNDED' }, { acks: 3, deposit_allowed: true, dispute_open: true, beacon_z: 140 }));
  assert.deepEqual(d.map((x) => x.text), ['Arbiter’s key locked with the validators (3 of 3 checked it)', 'Dispute recorded on the forum chain', 'Drawing an arbiter (waits for Zcash block 140)']);
  const a = sealSteps(sx({ phase: 'FUNDED' }, { acks: 3, dispute_open: true, arbiter: 'ab'.repeat(32), releases: 0 }), '@arbiter3');
  assert.match(a[2].text, /^Arbiter drawn by lot: @arbiter3 · abababab…abab$/);
  assert.equal(a[3].text, 'The arbiter is unlocking its key: 0 of 1 validator pieces (nothing for you to do)');
  const j = sealSteps(sx({ seat: 3, phase: 'FUNDED' }, { releases: 1, seat3_share: true }));
  assert.deepEqual(j.map((x) => x.text), ['You were drawn by lot as the arbiter', 'You have the arbiter’s key: you can decide']);
});

test('sealed dispute: recorded, drawing, then the usual steps', () => {
  const f = { acks: 3, deposit_allowed: true };
  assert.match(escNext(sx({ phase: 'FUNDED', funded: true, disputes: [{ by: 'buyer' }] }, { ...f, my_dispute_approved: true })), /on its way to the forum chain/);
  const b = escNext(sx({ phase: 'FUNDED', funded: true, disputes: [{ by: 'buyer' }] }, { ...f, my_dispute_approved: true, dispute_open: true, dispute_by: 'buyer', beacon_z: 99 }));
  assert.match(b, /^You opened a dispute: it is recorded on the forum chain/);
  assert.match(b, /Zcash block 99/);
  const s = escNext(sx({ seat: 2, phase: 'FUNDED', funded: true, disputes: [{ by: 'buyer' }] }, { ...f, dispute_open: true, dispute_by: 'buyer' }));
  assert.match(s, /^The buyer opened a dispute. An arbiter is being drawn by lot/);
  assert.match(s, /Write your side/);
  // drawn: the chat goes to the arbiter as without a sealed seat
  assert.match(escNext(sx({ phase: 'FUNDED', funded: true, disputes: [{ by: 'buyer' }], can: { disclose: true } }, { ...f, dispute_open: true, arbiter: 'ab'.repeat(32) })), /^The forum network drew an arbiter by lot. .*Show your chat to the arbiter/);
  // the drawn arbiter: collecting the key, then deciding
  assert.match(escNext(sx({ seat: 3, phase: 'FUNDED', disputes: [{ by: 'buyer' }] }, { releases: 0 })), /drawn by lot as the arbiter.*0 of 1/);
  assert.match(escNext(sx({ seat: 3, phase: 'FUNDED', disputes: [{ by: 'buyer' }], can: { rule: true } }, { seat3_share: true })), /^A dispute is open. Read both sides/);
});

test('sealed window names and results in plain words', () => {
  assert.equal(plainAction("SEAL THE ARBITER'S KEY PIECE ON THE FORUM CHAIN (you = buyer, dealer 1)"), 'Seal the arbiter seat');
  assert.equal(plainAction('OPEN A DISPUTE (sealed arbiter seat; you = buyer)'), 'Open a dispute');
  assert.equal(plainAction('SEND YOUR SIDE OF THE DISPUTE (sealed arbiter seat; you = seller)'), 'Send your side');
  assert.equal(plainAction('ARBITER RULING: REFUND → sign the ruling (Ed25519 + ML-DSA-87 with your forum ID, the chain\'s assigned arbiter) and co-sign the payout to the buyer'), 'Your decision as the drawn arbiter');
  assert.equal(plainAction('ARBITER RULING: REFUND → sign the ruling (Ed25519) and co-sign the payout to the buyer'), 'Your decision in the dispute');
  assert.match(plainDetail('seal glad-tree-kite-moon approved; forum chain: my EscrowSeal posted'), /validators check it next/);
  assert.match(plainDetail('dispute approved; forum chain: my DisputeOpen posted'), /drawn by lot next/);
});

test('a case drawn by lot reads as a dispute to decide; its chat before the case arrives stays hidden', () => {
  const d = { link: { arbiter: true, side: 'buyer', title: 'sealed case glad-tree-kite-moon' } };
  assert.equal(caseTitle(d), 'Dispute to decide · glad-tree-kite-moon');
  assert.equal(chatTitle({ link: { ...d.link, title: 'sealed case glad-tree kite-moon' } }), 'With the buyer · Dispute to decide · glad-tree');
  assert.equal(hiddenLink({ title: 'escrow link: sealed case' }), true);
  assert.equal(hiddenLink({ title: 'Used ThinkPad' }), false);
});

test('after the ruling the hint never says "nothing to do"', () => {
  const r = (seat) => escNext(sx({ seat, phase: 'FUNDED', disputes: [{ by: 'buyer' }], ruling: 'refund' }, { acks: 3, dispute_open: true, arbiter: 'ab'.repeat(32) }));
  assert.match(r(1), /^The arbiter decided for you\./);
  assert.match(r(2), /^The arbiter decided: .*buyer’s app adds its signature\.$/);
});

import { zecForUsd, usdForZec, parseRate } from '../src/util.js';

test('USD → ZEC helper: exact, rounded to a zatoshi, never floats', () => {
  assert.equal(zecForUsd('100', '50'), '2');
  assert.equal(zecForUsd('25', '665.68'), '0.03755558');
  assert.equal(zecForUsd('0.10', '3'), '0.03333333');
  assert.equal(zecForUsd(' 12.5 ', '25'), '0.5');
  assert.equal(usdForZec('0.03755558', '665.68'), '25.00');
  assert.equal(usdForZec('2', '50'), '100.00');
});

test('USD → ZEC helper refuses what does not parse or makes no sense', () => {
  for (const [u, r] of [['', '50'], ['abc', '50'], ['1.234', '50'], ['-5', '50'], ['0', '50'], ['10', '0'], ['10', ''], ['1e3', '50'], ['10', '-1']]) assert.equal(zecForUsd(u, r), null, u + ' @ ' + r);
});

test('the fetched rate is checked before use', () => {
  assert.equal(parseRate({ usd: 665.68, at: 1797735880, source: 'CoinGecko' }), '665.68');
  for (const j of [null, {}, { error: 'no fresh ZEC rate' }, { usd: '665' }, { usd: 0 }, { usd: Infinity }, { usd: 1e9 }]) assert.equal(parseRate(j), null);
});
