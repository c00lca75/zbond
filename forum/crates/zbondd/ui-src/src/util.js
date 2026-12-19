// Pure helpers (formatting, names, hidden-character reveal). No DOM access, no HTML.

export const HEX64 = /^[0-9a-f]{64}$/;

/** The node base URL for `zbond-verify --node`: one scheme, no trailing slash. ZBOND sends a complete URL;
 *  an older engine prefixed a web node URL that already had a scheme (`http://https://…`), so a repeated
 *  scheme is collapsed to the last one. The UI never builds an origin of its own. */
export function nodeBase(addr) {
  let a = String(addr || '').trim();
  let m;
  while ((m = /^https?:\/\/(https?:\/\/.+)$/i.exec(a))) a = m[1];
  return a.replace(/\/+$/, '');
}

export function short(h) { return h ? h.slice(0, 8) + '…' + h.slice(-4) : ''; }

/** Network-style shortening: first `a` and last `b` characters. */
export function shortN(hex, a, b) {
  if (typeof hex !== 'string') return '—';
  a = a || 8; b = b === undefined ? 6 : b;
  return hex.length <= a + b + 1 ? hex : hex.slice(0, a) + '…' + (b ? hex.slice(-b) : '');
}

export function initials(t) {
  const w = (t || '').replace(/⟦U\+[0-9A-F]+⟧/g, '').replace(/[^\p{L}\p{N}\s_]/gu, ' ').trim().split(/[\s_]+/).filter(Boolean);
  const s = w.length >= 2 ? w[0][0] + w[1][0] : (w[0] || '#').slice(0, 2);
  return s.toUpperCase();
}

export function personName(nick, id) { return nick ? '@' + nick : short(id); }

export function fmtTime(t) { return new Date(t * 1000).toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' }); }
export function fmtDate(t) { return new Date(t * 1000).toLocaleDateString([], { year: 'numeric', month: 'short', day: 'numeric', timeZone: 'UTC' }); }
export function fmtWhen(t) {
  const d = new Date(t * 1000);
  if (d.toDateString() === new Date().toDateString()) return fmtTime(t);
  return d.toLocaleDateString([], { month: 'short', day: 'numeric' });
}
export function fmtDay(t) {
  const d = new Date(t * 1000);
  const now = new Date();
  const y = new Date(now); y.setDate(now.getDate() - 1);
  if (d.toDateString() === now.toDateString()) return 'Today';
  if (d.toDateString() === y.toDateString()) return 'Yesterday';
  return d.toLocaleDateString([], { weekday: 'long', month: 'long', day: 'numeric' });
}

/** Splits ZBOND's safe rendering into text and ⟦U+XXXX⟧ chip segments (odd indexes are chips). */
export function chipSegments(text) {
  return String(text).split(/(⟦U\+[0-9A-F]{4,6}⟧)/).map((p, i) => ({ chip: i % 2 === 1, text: p })).filter((x) => x.text);
}

// Attacker-controlled node strings (titles, nicks, recipients, bodies): bidi / zero-width / soft hyphen characters
// are shown as ⟦U+XXXX⟧ (as in ZBOND, А-19.4). ZBOND's proxy already does this; the page repeats it.
const HIDDEN = /[­؜​-‏‪-‮⁠-⁤⁦-⁩﻿]/g;
export function reveal(v) {
  if (typeof v !== 'string') return v;
  return v.replace(HIDDEN, (c) => '⟦U+' + c.charCodeAt(0).toString(16).toUpperCase().padStart(4, '0') + '⟧');
}

const ZAT = 100000000;
export function zec(zat, unit) {
  if (typeof zat !== 'number') return '—';
  const whole = Math.floor(zat / ZAT);
  let frac = String(zat % ZAT);
  while (frac.length < 8) frac = '0' + frac;
  frac = frac.replace(/0+$/, '');
  if (frac.length < 2) frac = (frac + '00').slice(0, 2);
  return whole.toLocaleString('en-US') + '.' + frac + (unit === false ? '' : ' ZEC');
}
export function int(n) { return typeof n === 'number' ? n.toLocaleString('en-US') : '—'; }
export function plural(n, one, many) { return n + ' ' + (n === 1 ? one : (many || one + 's')); }
export function pct(a, b) { return b > 0 ? Math.round((a / b) * 100) : 0; }

// Escrow protocol messages (kind 6) in plain words. The FROST/DKG plumbing (key packages, signing rounds, PCZT pieces)
// returns null: the chat hides it, the escrow card's log keeps it. EscrowSetupAck too: the apps send it by themselves (А-58).
const ESC_LABELS = {
  EscrowInvite: 'set up the safe', EscrowJoin: 'joined the safe',
  FundingNotice: 'paid into the safe', OutcomeRequest: 'asked for the payout', ReleaseConfirm: 'payout sent',
  Dispute: 'opened a dispute', Ruling: 'arbiter’s ruling',
};
export function escLabel(m) {
  const k = (/^\[escrow: (\w+)\]$/.exec((m && m.safe_text) || '') || [])[1];
  if (!k) return '⚠ invalid escrow message';
  return ESC_LABELS[k] || null;
}
/** An escrow outcome (`release`, `refund`, `compensate:D` in zat) in plain words. */
export function outcomeText(o) {
  if (o === 'release') return 'pay the seller';
  if (o === 'refund') return 'refund the buyer';
  const d = /^compensate:(\d+)$/.exec(o || '');
  if (d) return 'refund the buyer + ' + zec(Number(d[1])) + ' from the collateral';
  return o || '—';
}
/** Past tense of {@link outcomeText}, for a closed escrow. */
export function outcomeDone(o) {
  if (o === 'release') return 'paid to the seller';
  if (o === 'refund') return 'refunded to the buyer';
  const d = /^compensate:(\d+)$/.exec(o || '');
  if (d) return 'buyer refunded + ' + zec(Number(d[1])) + ' compensation';
  return o || '—';
}
/** My role in a chat: an arbiter's link chat says "arbiter", not the link session's technical side. */
export function roleOf(d) { return d && d.link && d.link.arbiter ? 'arbiter' : d ? d.role : ''; }
/** Who the other side is, for chat lines: the buyer / seller in an arbiter's case chat, else "Counterparty". */
export function peerLabel(d) {
  const x = d && d.link && d.link.arbiter ? d.link.side : '';
  return x ? x[0].toUpperCase() + x.slice(1) : 'They';
}
/** An arbiter's case title in plain words: a case drawn by lot (sealed seat) carries no item title, only its words. */
function linkTitle(t) {
  const m = /^sealed case (.+)$/.exec(t);
  return m ? 'Dispute to decide · ' + m[1].split(' ')[0] : t.replace(/^Arbiter: /, '');
}
/** A chat's title: an arbiter's case chat names the deal and the side. */
export function chatTitle(d) {
  if (d && d.link && d.link.arbiter) return 'With the ' + d.link.side + ' · ' + linkTitle(d.link.title || 'Deal');
  return (d && d.title) || (d && (d.peer_nick || d.peer) ? 'Deal with ' + personName(d.peer_nick, d.peer) : 'New deal');
}
/** The list title: an arbiter's two chats of one case share it (and its avatar), so they read as one case. */
export function caseTitle(d) {
  if (d && d.link && d.link.arbiter) return linkTitle(d.link.title || 'Case');
  return chatTitle(d);
}
/** Service chats between a party and the arbiter: hidden from the parties' deal list (the escrow card covers them). */
export function hiddenLink(d) { return !!(d && ((d.link && !d.link.arbiter) || (!d.link && d.title === 'escrow link: sealed case'))); }
/** One short status line for a deal, in plain words; `attn` = it is my move. */
export function dealStatus(d) {
  if (d.link) return { text: d.link.arbiter ? 'You’re the arbiter' : '', attn: false };
  if (d.escrow_done) return { text: 'Done · ' + outcomeDone(d.escrow_done), attn: false };
  if (d.dispute) return { text: 'Dispute', attn: true };
  const t = d.terms || {};
  if (t.conflict) return { text: 'Price unclear — open', attn: true };
  if (t.current && !t.me_accepted) return { text: 'Check the price and accept', attn: true };
  if (t.current && !t.both) return { text: 'Waiting for the other side', attn: false };
  if (t.both) return { text: d.role === 'buyer' ? 'Next: pay into the safe' : 'In progress', attn: d.role === 'buyer' };
  if (!d.session) return { text: d.role === 'buyer' ? 'Connecting…' : 'Waiting for the buyer', attn: false };
  return { text: d.role === 'buyer' ? 'Propose a price' : 'Waiting for the price', attn: d.role === 'buyer' };
}
/** The first line of a ZBOND confirmation (`/api/pending` `what`) in plain words. Same table as the secure window. */
const ACTIONS = [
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
export function plainAction(what) {
  for (const [re, t] of ACTIONS) if (re.test(what || '')) return t;
  return what || '';
}

/** A short id for a long hex string (a deal or transaction id). */
const shortHex = (t) => String(t).replace(/\b([0-9a-f]{8})[0-9a-f]{56}\b/g, '$1…');
const DETAILS = [
  [/^deal [0-9a-f]+ started: chat opened, terms sent \((.+)\)$/, (m) => 'Deal started: the chat is open and your terms are sent (terms words: ' + m[1] + ').'],
  [/^deal added$/, () => 'Deal added.'],
  [/^invitation accepted$/, () => 'Invitation accepted: the chat is open.'],
  [/^session opened/, () => 'Secure chat opened.'],
  [/^anchor proposed$/, () => 'Seal sent. It counts once the other person co-signs it.'],
  [/^disclosed (\d+)\+(\d+) messages/, (m) => 'Your chat (' + (Number(m[1]) + Number(m[2])) + ' records: messages, terms and deal steps) is now visible to the arbiter.'],
  [/^terms proposed and accepted by me: (.+)$/, (m) => 'Terms sent; you accepted them (' + m[1] + ').'],
  [/^terms accepted: (.+)$/, (m) => 'Terms accepted (' + m[1] + ').'],
  [/^profile @(\S+) published/, (m) => 'Profile @' + m[1] + ' published.'],
  [/^deal history presented \((\d+) anchors\)$/, (m) => 'Deal history shown (' + m[1] + ' sealed ' + (m[1] === '1' ? 'deal' : 'deals') + ').'],
  [/^wallet created: (\S+)/, (m) => 'Wallet created: ' + m[1].slice(0, 16) + '…'],
  [/^escrow invite created \((.+)\); link chat/, (m) => 'Safe created (' + m[1] + '). The arbiter got a chat with you.'],
  [/^arbiter case added/, () => 'You are the arbiter for this deal.'],
  [/^joined escrow (.+) as the (\w+)$/, (m) => 'Joined the safe (' + m[1] + ') as the ' + m[2] + '.'],
  [/^seal (\S+) approved/, () => 'Your seal is sent to the forum chain. The validators check it next.'],
  [/^dispute approved/, () => 'Your dispute is sent to the forum chain. An arbiter is drawn by lot next.'],
  [/^setup (.+) approved$/, (m) => 'Safe approved (' + m[1] + ').'],
  [/^(deposit|collateral) broadcast: (\S+)/, (m) => (m[1] === 'deposit' ? 'Money sent to the safe' : 'Collateral sent to the safe') + ' (transaction ' + m[2].slice(0, 8) + '…).'],
  [/^(\S+) requested, FROST round 1 sent to the (\w+)$/, (m) => 'Asked to ' + outcomeText(m[1]) + '. Waiting for the ' + m[2] + '’s app to add the second signature.'],
  [/^co-signed (\S+): shares sent to the (\w+)$/, (m) => 'You co-signed: ' + outcomeText(m[1]) + '. The money is on its way.'],
];
/** The result line of an approved request, in plain words (the engine's own text stays in the tooltip). */
export function plainDetail(detail, what) {
  const d = String(detail || '');
  if (/TRANSCRIPT ANCHOR/.test(what || '') && d.startsWith('{')) return 'Chat sealed by both of you.';
  for (const [re, f] of DETAILS) { const m = re.exec(d); if (m) return f(m); }
  return shortHex(d);
}

/** A safe whose arbiter seat is sealed to the forum validators (А-60.1): no arbiter is named; one is drawn by lot
 *  after a dispute. True for the escrow status (`sealed`, or an invite naming nobody) or, before any safe exists,
 *  for a ZBOND that runs with a forum node (`/api/info` `node`). */
export function isSealed(x, info) {
  if (x && x.sealed) return true;
  if (x && x.invite && typeof x.invite.arbiter === 'string' && /^0+$/.test(x.invite.arbiter)) return true;
  // a mainnet wallet while the forum chain watches the testnet: no sealed seat, the deal names its arbiter
  if (info && info.sealed_ok === false) return false;
  return !!(!(x && x.invite) && info && info.node);
}
/** The sealed seat's progress, as a list of plain lines ({ id, text, state: done | now | todo }), from the escrow
 *  status (`forum{…}` is ZBOND's own replay of the forum chain). `arbName`: the drawn arbiter's name, if known. */
export function sealSteps(x, arbName) {
  const f = x && x.sealed && x.forum;
  if (!f || f.error || f.validators == null) return [];
  const st = (done, now) => (done ? 'done' : now ? 'now' : 'todo');
  const other = x.seat === 1 ? 'seller' : 'buyer';
  const checks = Math.min(f.acks || 0, f.validators);
  const disputed = f.dispute_open || f.my_dispute_approved || f.arbiter;
  const out = [];
  if (x.seat === 3) {
    out.push({ id: 'drawn', text: 'You were drawn by lot as the arbiter', state: 'done' });
    const n = Math.min(f.releases || 0, f.releases_needed);
    out.push({ id: 'key', text: f.seat3_share ? 'You have the arbiter’s key: you can decide' : 'Getting the arbiter’s key from the validators: ' + n + ' of ' + f.releases_needed, state: st(f.seat3_share, true) });
    return out;
  }
  const sealedLine = { id: 'sealed', text: 'Arbiter’s key locked with the validators (' + checks + ' of ' + f.validators + ' checked it)', state: 'done' };
  if (!disputed && f.deposit_allowed && x.funded) return [sealedLine];   // paid in: one quiet line is enough
  if (!disputed) {
    // the chain takes a seal once both IDs are registered: an approved seal may wait for the other side's approval
    const mine = f.my_seal_on_chain ? 'Your half of the arbiter’s key is locked with the validators' : !f.seal_approved ? 'Your half of the arbiter’s key: not locked yet'
      : f.peer_seal_on_chain ? 'Your half of the arbiter’s key: on its way to the validators' : 'Your half of the arbiter’s key: approved, goes to the validators with the ' + other + '’s';
    out.push({ id: 'my-seal', text: mine, state: st(f.my_seal_on_chain, f.seal_approved) });
    out.push({ id: 'peer-seal', text: f.peer_seal_on_chain ? 'The ' + other + '’s half is locked with the validators' : 'The ' + other + '’s half: waiting', state: st(f.peer_seal_on_chain, false) });
    out.push({ id: 'checks', text: 'Validator checks: ' + checks + ' of ' + f.validators, state: st(f.deposit_allowed, f.my_seal_on_chain && f.peer_seal_on_chain) });
    out.push({ id: 'unlock', text: f.deposit_allowed ? 'Adding money is unlocked' : 'Adding money unlocks after ' + f.acks_needed + ' checks', state: st(f.deposit_allowed, false) });
    return out;
  }
  out.push(sealedLine);
  out.push({ id: 'dispute', text: f.dispute_open ? 'Dispute recorded on the forum chain' : 'Dispute: on its way to the forum chain', state: st(f.dispute_open, true) });
  if (!f.arbiter) out.push({ id: 'draw', text: 'Drawing an arbiter' + (f.beacon_z ? ' (waits for Zcash block ' + f.beacon_z + ')' : ''), state: st(false, f.dispute_open) });
  if (f.arbiter) {
    out.push({ id: 'arbiter', text: 'Arbiter drawn by lot: ' + (arbName ? arbName + ' · ' : '') + short(f.arbiter), state: 'done' });
    const n = Math.min(f.releases || 0, f.releases_needed);
    out.push({ id: 'key', text: n >= f.releases_needed ? 'The arbiter has the sealed key: it can decide' : 'The arbiter is unlocking its key: ' + n + ' of ' + f.releases_needed + ' validator pieces (nothing for you to do)', state: st(n >= f.releases_needed, true) });
  }
  return out;
}

/** One plain sentence: what this person should do now (or what they are waiting for). `info`: `/api/info` (only
 *  used before a safe exists, to tell whether it will have a sealed arbiter seat). */
export function escNext(x, sent, agreedPrice, writingDispute, info) {
  if (!x) return '';
  const c = (x && x.can) || {};
  const seller = x.seat === 2, arb = x.seat === 3;
  const sealed = isSealed(x, info);
  const f = (x.sealed && x.forum) || null;
  const coll = x.setup && x.setup.collateral_zat ? x.setup.collateral : null;
  if (x.phase === 'FAILED') return 'This safe cannot be used: see the problem below. Do not pay into it.';
  const fin = x.result && x.result.outcome;
  if (fin && !['RELEASED', 'REFUNDED', 'COMPENSATED'].includes(x.phase))
    return x.result.chain && x.result.chain.mined === false ? 'The payout was sent; waiting for the network to confirm it (a few minutes).' : 'Done: ' + outcomeDone(fin) + '.';
  if (x.phase === 'RELEASED') return x.seat === 2 ? 'Done: the money came to you.' : 'Done: the money went to the seller.';
  if (x.phase === 'REFUNDED') return x.seat === 1 ? 'Done: your money came back to you.' : 'Done: the money went back to the buyer.';
  if (x.phase === 'COMPENSATED') return 'Done: the buyer got the payment back plus compensation; the rest of the collateral went to the seller.';
  if (c.wallet) return 'Setting up your wallet on this device…';
  if (c.create) return sealed ? 'Set up the safe. No arbiter is chosen now: one is drawn by lot only if there is a dispute.' : 'Choose an arbiter you both trust, then set up the safe.';
  if (x.phase === 'NONE' && agreedPrice && x.seat === 2) return 'You agreed on the price. Nothing to do now: the buyer sets up the safe next, and you will see a Join button here.';
  if (x.phase === 'NONE') return x.seat === 1 ? 'First you both agree on the price. Then you set up the safe here.' : 'First agree on the price. Then the buyer sets up the safe and you join it.';
  if (c.join && arb) return 'Join the safe. Money can leave it only when 2 of the 3 of you agree. Check the amount and that you are named as the arbiter.';
  if (c.join && sealed) {
    const amt = x.setup && x.setup.amount;
    return 'The buyer set up a safe' + (amt ? ' for ' + amt + ' ZEC' : '') + (x.invite && x.invite.collateral_zat ? ' and asks you for a guarantee' : '') + '. No arbiter is chosen: if one of you opens a dispute, the forum network draws one by lot. Join the safe.';
  }
  if (c.join) {
    const amt = x.setup && x.setup.amount, nick = x.invite && x.invite.arbiter_nick;
    return 'The buyer set up a safe' + (amt ? ' for ' + amt + ' ZEC' : '') + (nick ? ' with @' + nick + ' as the arbiter' : '') + (x.invite && x.invite.collateral_zat ? ', and asks you for a guarantee' : '') + '. The arbiter steps in only if you two disagree. Don’t know them? Ask in the chat first. Then join the safe.';
  }
  if (x.phase === 'SETUP' && sealed) return 'Building the safe together with the ' + (seller ? 'buyer' : 'seller') + '. This takes a moment.';
  if (x.phase === 'SETUP' && x.dkg && !x.dkg.joined.includes('arbiter') && !arb) return 'We asked ' + (x.invite && x.invite.arbiter_nick ? '@' + x.invite.arbiter_nick : 'the arbiter') + ' to be the arbiter; this can take a while. Nothing can be paid into the safe before they accept. If they don’t answer, you can start again with someone else.';
  if (x.phase === 'SETUP') return 'Building the safe together with the other two. This takes a moment.';
  if (f && f.error && !arb) return 'Can’t read the forum chain right now. Do not pay into this safe until it shows the validator checks.';
  if (f && !arb && !f.deposit_allowed && !x.funded && !(x.disputes && x.disputes.length)) {
    if (c.seal) return 'Seal the arbiter seat: the arbiter’s key piece is locked away with the forum validators. Nobody can use it unless there is a dispute.';
    if (!f.my_seal_on_chain) return f.peer_seal_on_chain ? 'Your seal is on its way to the forum chain. This takes a moment.' : 'Your seal is approved. It goes on the forum chain once the ' + (seller ? 'buyer' : 'seller') + ' seals too.';
    if (!f.peer_seal_on_chain) return 'Waiting for the ' + (seller ? 'buyer' : 'seller') + ' to seal the arbiter seat.';
    return 'The forum validators are checking the seals: ' + Math.min(f.acks || 0, f.validators) + ' of ' + f.validators + '. ' + (seller ? 'The buyer can pay' : 'Adding money unlocks') + ' after ' + f.acks_needed + ' checks.';
  }
  if (c.deposit_collateral) return 'Deposit your collateral of ' + coll + ' ZEC. The buyer pays after it is in.';
  if (c.wait_collateral) return 'Waiting for the seller to deposit the collateral. Then you can pay.';
  if (c.deposit) return 'Pay ' + x.setup.amount + ' ZEC into the safe. Nobody can take it out alone.';
  if (x.phase === 'FUNDING') {
    // what this app itself knows about the buyer's payment: sent (txid), approved to go out by itself, or nothing yet
    if (x.seat === 1 && x.paid_tx) return 'Your payment was sent (txid ' + String(x.paid_tx).slice(0, 12) + '…). It shows in the safe once the Zcash network confirms it, usually a few minutes.';
    if (x.seat === 1 && x.prepay && x.prepay_err) return 'Your payment of ' + x.prepay + ' ZEC could not go out: ' + x.prepay_err + '. Nothing is in the safe yet.';
    if (x.seat === 1 && x.prepay) return 'You approved paying ' + x.prepay + ' ZEC: it goes out by itself as soon as the safe is ready. Keep this page open until then. Nothing is in the safe yet.';
    return x.seat === 1 ? 'Nothing is in the safe yet: 0 ZEC. Pay into it to go on.' : 'Waiting for the buyer to pay. Nothing is in the safe yet: 0 ZEC.';
  }
  if (c.cosign && x.request.from === 'arbiter' && (x.seat === 1 && x.request.outcome === 'refund' || x.seat === 2 && x.request.outcome === 'release'))
    return 'The arbiter decided for you. Your app is checking the payout and signing it; the money comes to you in a few minutes.';
  if (c.cosign && x.seat === 2 && x.request.from === 'buyer' && x.request.outcome === 'release') return 'The buyer confirmed they got the item. Your app is checking the payout and signing it; the money comes to you in a few minutes.';
  if (c.cosign && x.seat === 1 && x.request.from === 'seller' && x.request.outcome === 'refund') return 'The seller agreed to give your money back. Your app is checking it and signing; the money comes back in a few minutes.';
  if (c.cosign) return 'The ' + x.request.from + ' asks you to sign: ' + outcomeText(x.request.outcome) + '. Review it and co-sign.';
  if (x.request && x.request.mine && !['RELEASED', 'REFUNDED', 'COMPENSATED'].includes(x.phase))
    return (arb ? 'Your decision is sent: ' : 'Sent: ') + outcomeText(x.request.outcome) + '. The ' + x.request.to + '’s app checks it and adds the second signature by itself; then the money moves.';
  if (x.phase === 'SIGNING') return 'The payout is being sent' + (x.request && x.request.outcome ? ': ' + outcomeText(x.request.outcome) + '.' : '.');
  if (writingDispute && x.seat !== 3) return 'Write what went wrong in the Safe payment card and press “Send dispute”. The money stays in the safe until the arbiter decides.';
  if (f && !arb && !f.arbiter && (f.dispute_open || f.my_dispute_approved)) {
    const mineD = x.disputes && x.disputes.some((d) => d.by === (seller ? 'seller' : 'buyer'));
    if (!f.dispute_open) return 'Your dispute is on its way to the forum chain. Then an arbiter is drawn by lot.';
    const by = f.dispute_by === (seller ? 'seller' : 'buyer') ? 'You opened a dispute: it is recorded on the forum chain. ' : 'The ' + f.dispute_by + ' opened a dispute. ';
    return by + 'An arbiter is being drawn by lot' + (f.beacon_z ? ' (this waits for Zcash block ' + f.beacon_z + ')' : '') + '. The money stays in the safe. ' + (mineD ? 'Nothing to do until then.' : 'Write your side below meanwhile.');
  }
  if (c.disclose && !x.shared) return (f && f.arbiter ? 'The forum network drew an arbiter by lot. ' : '') + 'A dispute is open: the money stays in the safe until the arbiter decides. Show your chat to the arbiter' + (x.disputes && x.disputes.some((d) => d.by === (seller ? 'seller' : 'buyer')) ? '.' : ', and write your side in the Safe payment card.');
  const mine = x.disputes && x.disputes.some((d) => d.by === (seller ? 'seller' : 'buyer'));
  const openedByMe = x.disputes && x.disputes.length && x.disputes[0].by === (seller ? 'seller' : 'buyer');
  // the ruling can show before the co-sign request does: never say "nothing to do" once the arbiter has decided
  if (!arb && x.ruling && !['RELEASED', 'REFUNDED', 'COMPENSATED'].includes(x.phase)) {
    const forMe = x.seat === 1 && x.ruling === 'refund' || x.seat === 2 && x.ruling === 'release';
    return forMe ? 'The arbiter decided for you. Your app is checking the payout and signing it; the money comes to you in a few minutes.'
      : 'The arbiter decided: ' + outcomeText(x.ruling) + '. The money moves when the ' + (seller ? 'buyer' : 'seller') + '’s app adds its signature.';
  }
  if (!arb && x.disputes && x.disputes.length) return mine
    ? (openedByMe ? 'You opened a dispute.' : 'You answered the dispute.') + ' The arbiter reads both sides and decides who gets the money. Nothing to do until then.'
    : 'The ' + (seller ? 'buyer' : 'seller') + ' opened a dispute. Add your side below; the arbiter reads both and decides.';
  if (arb && f && !f.seat3_share && !c.rule) return 'You were drawn by lot as the arbiter of this deal. Your app is collecting the sealed key from the forum validators (' + Math.min(f.releases || 0, f.releases_needed) + ' of ' + f.releases_needed + '). Meanwhile read both sides below.';
  if (arb) return c.rule ? 'A dispute is open. Read both sides and their chat in the Safe payment card. The buttons to pick who gets the money are at the bottom.' : 'You’re all set. If the buyer or the seller opens a dispute, it shows up here. Nothing to do until then.';
  if (seller) return sent ? 'You told the buyer the item is on its way. When they confirm they got it, the money comes to you.' : 'The money is in the safe. Send the item now. When the buyer confirms they got it, the money comes to you.';
  if (sent) return 'The seller says the item is on its way. When you get it, press “I got it — pay the seller”. Something wrong? Open a dispute.';
  return 'Your money is in the safe. Now the seller sends the item. When you get it, press “I got it — pay the seller”. Something wrong? Open a dispute.';
}

/** Arbiter suggestions: names from your own deal list (never looked up or sent), without this deal's other side and you. */
export function knownNicks(deals, cur, mine) {
  const out = [];
  // never suggest someone you had a dispute with or got a refund from: they are no neutral judge for you
  const clash = new Set((deals || []).filter((d) => d.peer_nick && (d.dispute || (d.escrow_done && d.escrow_done !== 'release'))).map((d) => d.peer_nick));
  for (const d of deals || []) {
    const n = d.peer_nick;
    if (!n || n === mine || clash.has(n) || (cur && (d.deal === cur.deal || n === cur.peer_nick)) || out.includes(n)) continue;
    out.push(n);
  }
  return out.slice(0, 6);
}

// USD → ZEC price helper of the terms dialog. Only a typing aid: the signed terms hold the ZEC amount, never USD.
// Integer arithmetic (micro-dollars, zatoshi) so the result is exactly what the amount field then shows.
// The rate comes from the gateway that served this page (zbond-webgate `/rate.json`, its own cache): the browser
// never talks to a price service, and the request is the same for everyone and carries no deal data.
export const ZEC_RATE_URL = './rate.json';
const USD_RE = /^(\d{1,9})(?:\.(\d{1,2}))?$/;
const RATE_RE = /^(\d{1,7})(?:\.(\d{1,6}))?$/;
function micro(m, digits) { return BigInt(m[1]) * 1000000n + BigInt((m[2] || '').padEnd(digits, '0').slice(0, digits).padEnd(6, '0')); }
// rate: USD per 1 ZEC, a string the person typed or the fetched one; returns the ZEC string or null
export function zecForUsd(usdTxt, rateTxt) {
  const u = USD_RE.exec(String(usdTxt).trim());
  const r = RATE_RE.exec(String(rateTxt).trim());
  if (!u || !r) return null;
  const usd = micro(u, 2);
  const rate = micro(r, 6);
  if (usd === 0n || rate === 0n) return null;
  const zat = (usd * 100000000n + rate / 2n) / rate;            // rounded to the nearest zatoshi
  if (zat === 0n || zat > 2100000000000000n) return null;          // below 1 zatoshi, or above the 21 M ZEC supply
  const whole = zat / 100000000n;
  const frac = (zat % 100000000n).toString().padStart(8, '0').replace(/0+$/, '');
  return whole.toString() + (frac ? '.' + frac : '');
}
// USD value of a ZEC string at a rate, for the "≈ $…" line; null when either does not parse
export function usdForZec(zecTxt, rateTxt) {
  const z = /^(\d{1,8})(?:\.(\d{1,8}))?$/.exec(String(zecTxt).trim());
  const r = RATE_RE.exec(String(rateTxt).trim());
  if (!z || !r) return null;
  const zat = BigInt(z[1]) * 100000000n + BigInt((z[2] || '').padEnd(8, '0'));
  const cents = (zat * micro(r, 6) / 10000n + 50000000n) / 100000000n;
  return (cents / 100n).toString() + '.' + (cents % 100n).toString().padStart(2, '0');
}
// the rate out of the gateway's `/rate.json` answer, as a string for the rate field; null for anything else
export function parseRate(j) {
  const v = j && j.usd;
  if (typeof v !== 'number' || !Number.isFinite(v) || v < 0.01 || v > 9999999) return null;
  return String(Math.round(v * 1e6) / 1e6);
}
