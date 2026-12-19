<!-- Arbiter elections (А-85; STF §15.16–15.17): bind my completed deals to my reputation key, stand, and cast a
     zero-knowledge ballot. Status from ZBOND's OWN replay of the forum chain (GET /api/elect); every step is a privileged
     request confirmed in the trusted window. Every value is shown as text. -->
<script setup>
import { computed, ref, watch, onMounted } from 'vue';
import { api } from '../api.js';
import { request, sent as isSent } from '../store.js';
import { shortN, int, plural } from '../util.js';
import NetCard from './NetCard.vue';
import Icon from '../components/Icon.vue';
import Identicon from '../components/Identicon.vue';

const p = defineProps({ s: { type: Object, required: true } });
const e = ref(null);
const err = ref('');
function load() {
  return api('GET', '/api/elect').then((j) => { e.value = j; err.value = ''; }, (x) => { err.value = String(x.message || x); });
}
onMounted(load);
watch(() => p.s.height, load);

const me = computed(() => (e.value && e.value.me) || null);
const polls = computed(() => ((e.value && e.value.polls) || []).slice().sort((a, b) => (b.open - a.open) || (b.opened - a.opened)));
const canStand = computed(() => me.value && !me.value.arbiter && !me.value.standing && !isSent('/api/elect/stand') && (e.value.cold || me.value.deal_rep >= e.value.deals_needed));
const left = (q) => Math.max(0, q.ends - e.value.height);
const pts = (w) => (w / 10).toFixed(1).replace(/\.0$/, '');
async function act(path, body) { await request(path, body); setTimeout(load, 800); }
// А-110: an appeal vote: the case as the appellant published it, checked against both parties' signatures by ZBOND
const cases = ref({});
async function readCase(q) {
  try { cases.value = { ...cases.value, [q.case]: await api('GET', '/api/escrow/appeal-case?setup=' + q.case) }; }
  catch (x) { cases.value = { ...cases.value, [q.case]: { error: String(x && x.message || x) } }; }
}
const kindText = (q) => (q.kind === 'stand' ? 'stands as arbiter' : q.kind === 'appeal' ? 'appeal: overturn this arbiter\'s ruling?' : 'recall vote');
</script>
<template>
  <NetCard title="Elections" aside="who may become an arbiter · STF §15.16–15.17" data-test="elections">
    <div class="card-body elect">
      <p v-if="err" class="q-err" role="alert">{{ err }}</p>
      <p v-else-if="!e" class="muted">Reading your own copy of the forum chain…</p>
      <p v-else-if="!e.available" class="muted">{{ e.why }}</p>
      <template v-else>
        <p v-if="e.cold" class="elect-cold" data-test="elect-cold">Cold start: nobody can vote yet{{ (e.arbiters || []).some((a) => !a.recalled) ? '' : ' and no arbiter is serving' }}, so anyone may become an arbiter right now, without a vote. Parties then see a warning when an arbiter's stake does not cover their deal.</p>
        <p class="elect-lead">New arbiters are elected by people who completed deals. Ballots are secret{{ e.zk ? ' and zero-knowledge: a proof shows you may vote and how much your vote weighs by the formula, without your ID or which deals' : '' }}. A candidate wins with {{ int(e.quorum) }} points of yes and at least ⅔ of the votes.</p>

        <div class="elect-me" data-test="elect-me">
          <div class="em-cell"><span class="ds-l">My deal reputation</span><span class="ds-v">{{ plural(me.deal_rep, 'counterparty', 'counterparties') }}</span></div>
          <div class="em-cell"><span class="ds-l">Deals bound to my key</span><span class="ds-v" data-test="elect-bound">{{ me.bound }}<span v-if="me.unbound" class="muted"> · {{ me.unbound }} not yet</span></span></div>
          <div class="em-cell"><span class="ds-l">Status</span><span class="ds-v" data-test="elect-status">{{ me.arbiter ? 'arbiter' : me.standing ? 'standing for election' : 'member' }}</span></div>
          <div class="em-act">
            <button v-if="me.unbound" type="button" class="btn btn-sm" data-test="elect-bind" @click="act('/api/elect/bind', {})"><Icon name="key" />Bind my deals</button>
            <button v-if="canStand" type="button" class="btn btn-sm btn-primary" data-test="elect-stand" @click="act('/api/elect/stand', {})"><Icon name="scale" />{{ e.cold ? 'Become an arbiter' : 'Stand as arbiter' }}</button>
          </div>
        </div>
        <p v-if="me.unbound" class="muted" data-test="elect-hint">Bind your completed deals now: a vote counts only the deals bound before it opened.</p>
        <p v-if="e.queued.binding || e.queued.votes" class="muted">Posting in the background: {{ e.queued.binding ? 'deal binds' : '' }}{{ e.queued.binding && e.queued.votes ? ', ' : '' }}{{ e.queued.votes ? plural(e.queued.votes, 'ballot') : '' }}.</p>
        <p v-if="e.note && !/ballot is on chain/.test(e.note)" class="muted" data-test="elect-note">{{ e.note }}</p>

        <ul v-if="polls.length" class="elect-polls">
          <li v-for="q in polls" :key="q.target + q.opened" class="ep" :data-test="'poll-' + q.target.slice(0, 12)">
            <Identicon :id="q.target" />
            <div class="ep-who">
              <span class="arb-name">{{ q.nick ? '@' + q.nick : shortN(q.target, 10, 6) }}<span v-if="q.mine" class="chip chip-plain">you</span></span>
              <span class="muted">{{ kindText(q) }} · {{ plural(q.ballots, 'ballot') }} · {{ q.open ? int(left(q)) + ' blocks left' : 'closed' }}</span>
            </div>
            <div v-if="q.result" class="ep-res">yes {{ pts(q.result.yes) }} · no {{ pts(q.result.no) }}</div>
            <div v-else-if="q.voted" class="ep-res" data-test="voted"><Icon name="check" />You voted · secret</div>
            <div v-else-if="q.sending" class="ep-res muted">Sending your secret ballot…</div>
            <div v-else-if="q.open && !q.mine" class="ep-vote">
              <button type="button" class="btn btn-sm" data-test="vote-yes" @click="act('/api/elect/vote', { target: q.target, choice: 'yes' })">Yes</button>
              <button type="button" class="btn btn-sm" data-test="vote-no" @click="act('/api/elect/vote', { target: q.target, choice: 'no' })">No</button>
              <button type="button" class="btn btn-sm" @click="act('/api/elect/vote', { target: q.target, choice: 'abstain' })">Abstain</button>
            </div>
            <div v-else class="ep-res muted">{{ q.open ? 'votes are being cast' : 'waiting for the tally' }}</div>
            <div v-if="q.kind === 'appeal' && q.case" class="ep-case" :data-test="'case-' + q.case.slice(0, 12)">
              <button v-if="!cases[q.case]" type="button" class="btn btn-sm" data-test="read-case" @click="readCase(q)">Read the case</button>
              <p v-else-if="cases[q.case].error" class="muted">{{ cases[q.case].error }}</p>
              <div v-else class="case-box">
                <p class="muted">Deal of {{ cases[q.case].amount_zec }} ZEC · buyer {{ cases[q.case].buyer_nick ? '@' + cases[q.case].buyer_nick : shortN(cases[q.case].buyer, 8, 4) }} · seller {{ cases[q.case].seller_nick ? '@' + cases[q.case].seller_nick : shortN(cases[q.case].seller, 8, 4) }} · ruling: {{ cases[q.case].ruling }} · published by the {{ cases[q.case].published_by }}; every message checked against both signatures. Yes = overturn: the arbiter loses its stake and its role, the appellant is paid back.</p>
                <ol class="case-msgs"><li v-for="m in cases[q.case].messages" :key="m.from + m.i"><strong>{{ m.from }}:</strong> {{ m.text }}</li></ol>
              </div>
            </div>
          </li>
        </ul>
        <p v-else class="muted">No election is open.</p>

        <details v-if="(e.arbiters || []).length" class="elect-arbs">
          <summary>Serving arbiters ({{ e.arbiters.filter((a) => !a.recalled).length }}) · call a removal vote</summary>
          <ul class="elect-polls">
            <li v-for="a in e.arbiters" :key="a.id" class="ep" :data-test="'arb-' + a.id.slice(0, 12)">
              <Identicon :id="a.id" />
              <div class="ep-who">
                <span class="arb-name">{{ a.nick ? '@' + a.nick : shortN(a.id, 10, 6) }}</span>
                <span class="muted">{{ a.recalled ? 'removed at block ' + int(a.recalled) : a.cold ? 'joined at cold start, no vote' : a.elected ? 'elected' : 'genesis arbiter' }}{{ a.poll ? ' · a vote about it is open' : '' }}</span>
              </div>
              <button v-if="!a.recalled && !a.poll && !isSent('/api/elect/recall', a.id) && me.deal_rep >= e.deals_needed" type="button" class="btn btn-sm" data-test="recall" @click="act('/api/elect/recall', { target: a.id })">Call a removal vote</button>
            </li>
          </ul>
          <p class="muted">Whoever calls the vote is public; the ballots are secret like any other.</p>
        </details>
      </template>
    </div>
  </NetCard>
</template>
<style scoped>
.elect { display: grid; gap: 12px; }
.elect-lead { margin: 0; }
.elect-cold { margin: 0; padding: 8px 12px; border-left: 3px solid var(--warn, #e0a040); }
.elect-me { margin-top: 4px; padding-top: 12px; border-top: 1px solid var(--line, #2a2f3a); display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)) auto; gap: 12px; align-items: end; }
.em-cell { display: grid; gap: 2px; }
.em-act { display: flex; gap: 8px; }
.elect-polls { list-style: none; margin: 0; padding: 0; display: grid; gap: 8px; }
.ep { display: grid; grid-template-columns: auto 1fr auto; gap: 12px; align-items: center; padding: 8px 0; border-top: 1px solid var(--line, #2a2f3a); }
.ep-who { display: grid; gap: 2px; min-width: 0; }
.ep-vote { display: flex; gap: 6px; }
.elect-arbs summary { cursor: pointer; color: var(--ink-2, #aab); }
.ep-res { display: inline-flex; gap: 6px; align-items: center; }
@media (max-width: 640px) { .elect-me { grid-template-columns: 1fr; } .ep { grid-template-columns: auto 1fr; } .ep-vote, .ep-res { grid-column: 1 / -1; } }
.ep-case { flex-basis: 100%; margin-top: 8px; }
.case-box { border: 1px solid var(--line, #333); border-radius: 8px; padding: 8px 12px; }
.case-msgs { margin: 6px 0 0; padding-left: 18px; max-height: 260px; overflow: auto; }
</style>
