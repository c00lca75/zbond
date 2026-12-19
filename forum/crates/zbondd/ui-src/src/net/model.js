// Network model derived from the node's /status (via ZBOND's proxy). Untrusted data: shown as text only.
// Ballot secrecy: a member's choice is never derived or shown (А-19).

export const PHASES = ['Proposed', 'Voting', 'Tally', 'Decided', 'Confirmed', 'Executed'];
export const CAT_LABEL = { open: 'Open', passed: 'Passed', rejected: 'Rejected', executed: 'Executed' };

function categoryOf(p, pend) {
  if (p.result === 0) return 'open';
  if (p.result === 1) return pend && pend.status === 2 ? 'executed' : 'passed';
  return 'rejected';
}

function phaseOf(p, pend, h, need) {
  if (p.result === 0) {
    if (h + 1 < p.vote_start) return { idx: 0, stop: false };
    if (h + 1 < p.end) return { idx: 1, stop: false };
    return { idx: 2, stop: false };
  }
  if (p.result !== 1) return { idx: 3, stop: true };
  if (!pend) return { idx: 3, stop: false };
  if (pend.status === 2) return { idx: 5, stop: false };
  if (pend.status === 3) return { idx: 3, stop: true };
  if (pend.status === 1 || pend.confirms.length >= need) return { idx: 4, stop: false };
  return { idx: 3, stop: false };
}

/** Bond outcome per the STF tally hook: burned on no quorum or spam (yes < 10 % of yes+no). */
export function bondState(p) {
  if (p.result === 0) return 'held';
  if (p.result === 3) return 'burned';
  if (p.result === 4) return 'returned';
  const yn = p.yes + p.no;
  return yn > 0 && 10 * p.yes < yn ? 'burned' : 'returned';
}

export function model(s) {
  const m = { byId: {}, byKey: {}, pend: {}, props: [], members: [], people: [], nodes: [], cats: { all: 0, open: 0, passed: 0, rejected: 0, executed: 0 } };
  (s.pending || []).forEach((x) => { m.pend[x.proposal] = x; });
  (s.members || []).forEach((x) => {
    const r = { id: x.id, nick: x.nick, nameKey: x.name_key, nameSince: x.name_since, registered: x.registered, edPk: x.ed_pk,
      seat: x.validator_seat, committee: x.committee_index, banned: x.banned, balance: x.balance,
      authored: [], passed: 0, ballots: [] };
    m.byId[x.id] = r;
    if (x.name_key) m.byKey[x.name_key] = r;
    m.members.push(r);
    // a validator seat is a signing node of the forum chain, not a person: listed apart (Members, counts)
    (r.seat === null || r.seat === undefined ? m.people : m.nodes).push(r);
  });
  (s.proposals || []).forEach((p) => {
    const pend = m.pend[p.id];
    const c = categoryOf(p, pend);
    const q = { p, pend, cat: c, ph: phaseOf(p, pend, s.height, s.confirm_need || 0) };
    m.props.push(q);
    m.cats.all++; m.cats[c]++;
    const a = m.byId[p.author];
    if (a) { a.authored.push(q); if (p.result === 1) a.passed++; }
  });
  m.props.sort((a, b) => b.p.start - a.p.start || (a.p.id < b.p.id ? -1 : 1));
  m.byPid = {};
  m.props.forEach((q) => { m.byPid[q.p.id] = q; });
  // Public participation: ballot keys in /status (proposal ‖ name_key). Never the ballot content.
  (s.ballots || []).forEach((b) => {
    const who = m.byKey[b.name_key];
    if (who && who.ballots.indexOf(b.proposal) < 0) who.ballots.push(b.proposal);
  });
  m.openProps = m.props.filter((q) => q.p.result === 0);
  m.executed = m.props.filter((q) => q.cat === 'executed');
  m.paid = m.executed.reduce((a, q) => a + q.pend.amount, 0);
  m.named = m.members.filter((x) => x.nick !== null).length;
  return m;
}

export function statusChip(q) {
  const p = q.p;
  if (q.cat === 'open') return ['chip chip-open', q.ph.idx === 0 ? 'Proposed' : q.ph.idx === 1 ? 'Voting' : 'Tallying'];
  if (q.cat === 'executed') return ['chip chip-solid', 'Executed'];
  if (q.cat === 'passed') {
    const st = q.pend ? q.pend.status : 0;
    return ['chip', st === 3 ? 'Passed · not approved' : st === 1 ? 'Passed · approved' : 'Passed'];
  }
  return ['chip chip-muted', p.result === 3 ? 'No quorum' : p.result === 4 ? 'Tally failed' : 'Rejected'];
}

export function payoutChip(x) {
  return x.status === 2 ? ['chip chip-solid', 'Executed'] : x.status === 3 ? ['chip chip-muted', 'Not approved']
    : x.status === 1 ? ['chip', 'Approved'] : ['chip chip-open', 'Awaiting confirms'];
}
