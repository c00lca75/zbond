<script setup>
import { computed } from 'vue';
import { reveal, shortN, zec, plural, pct } from '../util.js';
import { PHASES, statusChip, bondState } from './model.js';
import PageHead from './PageHead.vue';
import NetCard from './NetCard.vue';
import NetIcon from './NetIcon.vue';
import HashCell from './HashCell.vue';
import CopyBtn from './CopyBtn.vue';
import MemberLink from './MemberLink.vue';
import Chip from './Chip.vue';
import Empty from './Empty.vue';
import Note from './Note.vue';
const pr = defineProps({ s: { type: Object, required: true }, m: { type: Object, required: true }, params: { type: Object, required: true } });
const q = computed(() => pr.m.byPid[pr.params.id] || null);
const p = computed(() => q.value.p);
const enc = computed(() => p.value.method === 3);

const steps = computed(() => {
  const x = q.value, s = pr.s, pp = x.p;
  const at = ['@' + pp.start, '@' + pp.vote_start, '@' + pp.end + '–' + pp.reveal_end, pp.result ? '@' + pp.reveal_end : '',
    x.pend && x.pend.confirms.length ? x.pend.confirms.length + '/' + (s.confirm_need || 0) + ' seats' : '', x.pend && x.pend.status === 2 ? 'paid' : ''];
  return PHASES.map((name, i) => ({ name, at: at[i] || ' ', cls: i < x.ph.idx ? 'done' : i === x.ph.idx ? 'current' : x.ph.stop ? 'skipped' : 'todo', cur: i === x.ph.idx }));
});

const verdict = computed(() => {
  const r = p.value.result;
  return r === 1 ? 'Passed' : r === 2 ? 'Rejected' : r === 3 ? 'No quorum' : 'Tally failed';
});
const bars = computed(() => {
  const pp = p.value;
  const total = Math.max(pp.commits, 1);
  return [['Yes', pp.yes, ''], ['No', pp.no, 'f-mid'], ['Abstain', pp.abstain, 'f-low']].map((r) => ({ label: r[0], n: r[1], w: pct(r[1], total), cls: r[2] }));
});
const sealedText = computed(() => {
  const pp = p.value;
  return enc.value
    ? plural(pp.commits, 'encrypted ballot') + ' counted. Only the homomorphic sum is decrypted by the committee' + (pp.shares.length ? ' (' + plural(pp.shares.length, 'share') + ' published).' : '.')
    : plural(pp.commits, 'commitment') + ' counted. Choices stay hidden until the reveal phase.';
});

// treasury payout
const pend = computed(() => q.value.pend);
const need = computed(() => pr.s.confirm_need || 0);
const nSeats = computed(() => (pr.s.validators || []).length);
const noPayout = computed(() => (p.value.result === 0 ? 'A payout is created only if the proposal passes.' : p.value.result === 1 ? 'Waiting for the tally hook.' : 'No payout: the proposal did not pass.'));
const payChip = computed(() => {
  const x = pend.value;
  return x.status === 2 ? ['chip chip-solid', 'Executed'] : x.status === 3 ? ['chip chip-muted', 'Not approved'] : x.status === 1 ? ['chip', 'Approved · awaiting payout']
    : x.confirms.length >= need.value ? ['chip chip-open', 'Confirmed · delay to @' + x.not_before] : ['chip chip-open', 'Awaiting confirms'];
});
const changeOut = computed(() => '#' + parseInt(pend.value.exec_ref.slice(66, 68) + pend.value.exec_ref.slice(64, 66), 16));
</script>
<template>
  <div v-if="!q">
    <PageHead title="Proposal not found"><template #crumbs><a href="#/proposals">Proposals</a></template></PageHead>
    <NetCard><Empty icon="search" title="No proposal with this ID" :text="shortN(params.id, 16, 8)" /></NetCard>
  </div>
  <div v-else>
    <PageHead :title="reveal(p.title) || '(untitled proposal)'">
      <template #crumbs><a href="#/proposals">Proposals</a><span class="sep-dot">/</span><span class="mono">{{ shortN(p.id, 8, 0) }}</span></template>
      <template #sub><Chip :c="statusChip(q)" /><span class="sep-dot">·</span><span>by</span><MemberLink :id="p.author" /><span class="sep-dot">·</span><span class="mono muted">{{ shortN(p.id, 10, 4) }}</span></template>
    </PageHead>
    <div class="grid grid-side">
      <div class="stack">
        <NetCard title="Request">
          <div class="card-body">
            <div class="request"><span class="badge">Spending proposal</span><span class="amount mono">{{ zec(p.amount) }}</span><span class="arrow">→</span><span class="copyable"><span class="mono">{{ reveal(p.to) }}</span><CopyBtn :value="p.to" label="recipient" /></span></div>
            <p v-if="p.body" class="body-text section">{{ reveal(p.body) }}</p>
          </div>
        </NetCard>
        <NetCard title="Phase" :aside="'height ' + s.height">
          <div class="card-body">
            <ol class="timeline" aria-label="Phases">
              <li v-for="x in steps" :key="x.name" :class="'tl-step ' + x.cls" :aria-current="x.cur ? 'step' : undefined"><span class="tl-dot" aria-hidden="true"></span><div class="tl-name">{{ x.name }}</div><div class="tl-at mono">{{ x.at }}</div></li>
            </ol>
          </div>
        </NetCard>
        <NetCard title="Tally" :aside="enc ? 'secret ballots' : 'open ballots'">
          <div class="card-body">
            <div v-if="p.result === 0" class="sealed">
              <div class="sealed-icon"><NetIcon name="lock" /></div>
              <div><div class="sealed-title">{{ q.ph.idx === 0 ? 'Voting has not opened yet' : 'Sealed until the tally' }}</div><div class="sealed-text">{{ sealedText }}</div></div>
            </div>
            <template v-else>
              <div class="verdict"><span class="verdict-label">{{ verdict }}</span><span class="verdict-score mono">{{ p.yes }} yes · {{ p.no }} no · {{ p.abstain }} abstain</span></div>
              <div v-if="p.result === 1 || p.result === 2" class="bars">
                <div v-for="r in bars" :key="r.label" class="bar-row">
                  <span class="bar-label">{{ r.label }}</span>
                  <div class="track" role="img" :aria-label="r.label + ': ' + r.n + ' of ' + p.commits"><div :class="'fill w' + r.w + (r.cls ? ' ' + r.cls : '')"></div></div>
                  <span class="bar-num mono">{{ r.n }} · {{ r.w }}%</span>
                </div>
              </div>
            </template>
            <div class="quorum-line"><span>{{ (enc ? 'Encrypted ballots ' : 'Commitments ') + p.commits + ' of ' + p.eligible + ' eligible' }}</span><span>Quorum {{ p.quorum }}{{ p.commits >= p.quorum ? ' · met' : ' · not met' }}</span></div>
          </div>
        </NetCard>
        <NetCard v-if="!pend" title="Treasury payout"><div class="card-body"><p class="muted">{{ noPayout }}</p></div></NetCard>
        <NetCard v-else title="Treasury payout" :aside="'FROST ' + need + '-of-' + nSeats" :foot="'Validators confirm the decision on chain; the payout is signed by ' + need + ' of ' + nSeats + ' treasury seats after each signer replays the chain itself.'">
          <div>
            <div class="card-body"><div class="seats"><span v-for="(v, i) in s.validators || []" :key="i" :class="pend.confirms.indexOf(i) >= 0 ? 'seat on' : 'seat'" :title="(pend.confirms.indexOf(i) >= 0 ? 'confirmed by ' : 'not confirmed by ') + v">Seat #{{ i }}</span></div></div>
            <div class="card-body flush">
              <dl class="kv">
                <dt>Status</dt><dd><Chip :c="payChip" /></dd>
                <dt>Amount</dt><dd><span class="mono">{{ zec(pend.amount) }}</span></dd>
                <dt>Recipient</dt><dd><span class="mono">{{ reveal(pend.to) }}</span></dd>
                <dt>Validator confirms</dt><dd><span class="mono">{{ pend.confirms.length }} / {{ need }}</span></dd>
                <dt>Not before height</dt><dd><span class="mono">@{{ pend.not_before }}</span></dd>
                <template v-if="pend.exec_ref">
                  <dt>Zcash txid</dt><dd><HashCell :hex="pend.exec_ref.slice(0, 64)" label="Zcash txid" :a="10" :b="8" /></dd>
                  <dt>Change output</dt><dd><span class="mono">{{ changeOut }}</span></dd>
                </template>
              </dl>
            </div>
          </div>
        </NetCard>
      </div>
      <div class="stack">
        <NetCard title="Details">
          <div class="card-body flush">
            <dl class="kv">
              <dt>Proposal ID</dt><dd><HashCell :hex="p.id" label="proposal ID" :a="8" :b="6" /></dd>
              <dt>Author</dt><dd><MemberLink :id="p.author" ident /></dd>
              <dt>Method</dt><dd><span>{{ enc ? 'Encrypted ballots' : 'Commit-reveal' }}</span></dd>
              <dt>Proposed at</dt><dd><a :href="'#/block/' + p.start" class="link mono">#{{ p.start }}</a></dd>
              <dt>Eligibility snapshot</dt><dd><span class="mono">@{{ p.snapshot }}</span></dd>
              <dt>Eligible nicks</dt><dd><span class="mono">{{ p.eligible }}</span></dd>
              <dt>Quorum</dt><dd><span class="mono">{{ p.quorum }}</span></dd>
              <dt>Ballots counted</dt><dd><span class="mono">{{ p.commits }}</span></dd>
              <dt>Voting window</dt><dd><span class="mono">[{{ p.vote_start }}, {{ p.end }})</span></dd>
              <dt>{{ enc ? 'Shares until' : 'Reveal until' }}</dt><dd><span class="mono">@{{ p.reveal_end }}</span></dd>
              <dt>Bond</dt><dd><span class="mono">{{ zec(p.bond) }} · {{ bondState(p) }}</span></dd>
              <template v-if="p.watch"><dt>Watch</dt><dd><span class="mono">{{ reveal(p.watch) }}</span></dd></template>
            </dl>
          </div>
        </NetCard>
        <Note icon="lock"><strong>Ballot secrecy. </strong>Individual ballots and choices are never shown; only the tallied totals after the committee decrypts the sum.</Note>
      </div>
    </div>
  </div>
</template>
