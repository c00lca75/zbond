<!-- Arbiters of the sealed escrow (STF §15.11–15.12, D-25/D-31/D-86/D-87): the catalog a party reads before naming an
     arbiter together with the counterparty, and the check of one deal by its setup hash. Read-only, from the node
     through ZBOND's proxy (unverified, like every Network page); every value is shown as text. -->
<script setup>
import { computed, ref, watch, onMounted } from 'vue';
import { fetchJSON } from './store.js';
import { shortN, zec, int, plural, HEX64 } from '../util.js';
import PageHead from './PageHead.vue';
import NetCard from './NetCard.vue';
import Kpi from './Kpi.vue';
import Chip from './Chip.vue';
import Empty from './Empty.vue';
import Skeleton from './Skeleton.vue';
import CopyBtn from './CopyBtn.vue';
import Icon from '../components/Icon.vue';
import Identicon from '../components/Identicon.vue';
import Elections from './Elections.vue';

const p = defineProps({ s: { type: Object, required: true }, m: { type: Object, default: null }, params: { type: Object, default: () => ({}) } });
const setup = computed(() => (HEX64.test(p.params.setup || '') ? p.params.setup : null));
const c = ref(null);
const err = ref('');
const q = ref(p.params.setup || '');
const qErr = ref('');

function load() {
  const path = '/escrow/arbiters' + (setup.value ? '?setup=' + setup.value : '');
  return fetchJSON(path).then((j) => { c.value = j; err.value = ''; }, (e) => { err.value = String(e.message || e); });
}
onMounted(load);
watch(() => [p.s.height, setup.value], load);

const arbs = computed(() => (c.value && c.value.arbiters) || []);
const deal = computed(() => (c.value && c.value.deal) || null);
const ready = computed(() => arbs.value.filter((a) => a.state === 'active' && a.fee_bp !== null).length);
const staked = computed(() => arbs.value.filter((a) => ['active', 'expiring', 'pending'].includes(a.state)).reduce((t, a) => t + (a.stake_zat || 0), 0));
const bp = (v) => (typeof v === 'number' ? (v / 100).toFixed(2).replace(/\.00$/, '') + ' %' : '—');
const STATE = {
  active: ['chip chip-solid', 'Active'],
  expiring: ['chip chip-open', 'Stake expiring'],
  pending: ['chip chip-open', 'Stake pending'],
  slashed: ['chip chip-muted', 'Slashed'],
  'no stake': ['chip chip-muted', 'No stake'],
};
const stateChip = (a) => STATE[a.state] || ['chip', a.state];
// Margin bar: blocks left before the arbiter can take the stake back alone (CLTV), against min_lock.
const scale = computed(() => Math.max(4 * ((c.value && c.value.min_lock) || 20), ...arbs.value.map((a) => (a.margin > 0 ? a.margin : 0))));
const marginW = (a) => (a.margin > 0 ? Math.min(100, (a.margin / scale.value) * 100) : 0);
const tickL = computed(() => Math.min(100, (((c.value && c.value.min_lock) || 0) / scale.value) * 100));
const need = (a) => {
  if (!c.value || c.value.rho_bp === null) return null;
  const amount = deal.value && deal.value.amount_zat ? deal.value.amount_zat : 0;
  return Math.max(c.value.s_min_zat || 0, Math.ceil(((a.open_zat + amount) * c.value.rho_bp) / 10000));
};
const named = computed(() => deal.value && deal.value.named);
const isNamed = (a) => named.value && named.value.name === a.name;

function check() {
  const v = q.value.trim().toLowerCase();
  if (v && !HEX64.test(v)) { qErr.value = 'A setup hash is 64 hex characters.'; return; }
  qErr.value = '';
  location.hash = v ? '#/arbiters?setup=' + v : '#/arbiters';
}
const PHASE = { sealing: 'Sealing', opened: 'Open', disputed: 'Dispute open', assigned: 'Arbiter assigned', released: 'Pieces released', done: 'Done' };
</script>
<template>
  <div>
    <PageHead title="Arbiters" sub="Who can judge a sealed escrow deal. Choose one together with your counterparty, or leave it to the chain's lottery." />

    <template v-if="err && !c">
      <NetCard><Empty icon="info" title="This node has no arbiter catalog" :text="err" /></NetCard>
    </template>
    <template v-else-if="!c">
      <div class="kpis k4"><div v-for="i in 4" :key="i" class="kpi"><span class="sk sk-line sk-w50"></span><span class="sk sk-big"></span></div></div>
      <NetCard title=" "><Skeleton :lines="5" /></NetCard>
    </template>
    <template v-else>
      <div class="kpis k4">
        <Kpi label="Ready" :value="ready + ' / ' + arbs.length" sub="registered, fee set, live stake" />
        <Kpi label="Staked on Zcash" :value="zec(staked, false)" unit="ZEC" sub="P2SH: arbiter ∧ committee, CLTV" />
        <Kpi label="Minimum stake" :value="zec(c.s_min_zat, false)" unit="ZEC" :sub="'and ' + bp(c.rho_bp) + ' of open cases'" />
        <Kpi label="Zcash tip" :value="int(c.zc_tip)" :sub="'a stake needs ≥ ' + c.min_lock + ' blocks left'" />
      </div>

      <section class="card choose" aria-labelledby="choose-h">
        <div class="card-head"><h2 id="choose-h" class="card-title"><Icon name="scale" />How the arbiter is chosen</h2><span class="card-aside">STF §15.11–15.12</span></div>
        <div class="choose-grid">
          <div class="way">
            <div class="way-ico"><Icon name="dice" /></div>
            <div class="way-body">
              <div class="way-title">Chain lottery <span class="way-tag">default</span></div>
              <p>Drawn at the block after the dispute from that block's hash, among arbiters whose fee fits your cap and whose stake covers the case. Nobody knows it in advance, nobody can pick it.</p>
            </div>
          </div>
          <div class="way-or" aria-hidden="true"><span>or</span></div>
          <div class="way">
            <div class="way-ico"><Icon name="handshake" /></div>
            <div class="way-body">
              <div class="way-title">Chosen by both of you</div>
              <p>Both seals name the same arbiter; it consents on chain at its fee, which is then fixed for this deal. No consent, or a stake that cannot back the case at the dispute: the lottery takes over.</p>
            </div>
          </div>
        </div>
        <ul class="choose-facts">
          <li><Icon name="eye-off" /><span><strong>Sealed until a dispute.</strong> Whoever is chosen, the arbiter's key piece stays sealed to the validators and reaches it only after it is assigned.</span></li>
          <li><Icon name="coin" /><span><strong>Same stake, same penalty.</strong> A chosen arbiter passes the same stake, margin and capacity checks; two different rulings on one deal burn its stake.</span></li>
          <li><Icon name="warn" /><span><strong>Choose someone you both trust.</strong> One biased ruling is not provable and not slashable. If you do not know an arbiter, the lottery is the safer choice.</span></li>
        </ul>
      </section>

      <Elections :s="s" />

      <NetCard title="Check a deal" aside="by its setup hash">
        <div class="card-body">
          <form class="deal-q" @submit.prevent="check">
            <input v-model="q" class="mono" autocomplete="off" spellcheck="false" placeholder="setup hash · 64 hex characters" aria-label="Setup hash">
            <button type="submit" class="btn btn-sm">Check</button>
          </form>
          <p v-if="qErr" class="q-err" role="alert">{{ qErr }}</p>
          <p v-else-if="setup && !deal" class="q-err">No escrow with this setup hash on this chain.</p>
          <div v-if="deal" class="deal-sum">
            <div class="ds-cell"><span class="ds-l">Price</span><span class="ds-v">{{ zec(deal.amount_zat) }}</span></div>
            <div class="ds-cell"><span class="ds-l">Fee cap</span><span class="ds-v">{{ bp(deal.arb_fee_cap_bp) }}</span></div>
            <div class="ds-cell"><span class="ds-l">Phase</span><span class="ds-v">{{ PHASE[deal.phase] || deal.phase }}</span></div>
            <div class="ds-cell wide">
              <span class="ds-l">Arbiter</span>
              <span v-if="deal.assigned" class="ds-v">{{ deal.assigned.nick ? '@' + deal.assigned.nick : deal.assigned.name }}
                <span :class="deal.assigned.by === 'parties' ? 'chip chip-solid' : 'chip'">{{ deal.assigned.by === 'parties' ? 'chosen by the parties' : 'drawn by lottery' }}</span>
                <span class="muted">at {{ bp(deal.fee_bp) }} · block {{ int(deal.assigned.height) }}</span></span>
              <span v-else-if="named" class="ds-v">{{ named.nick ? '@' + named.nick : named.name }}
                <span :class="named.consent ? 'chip chip-solid' : 'chip chip-open'">{{ named.consent ? 'consented at ' + bp(named.consent.fee_bp) : 'awaiting consent' }}</span>
                <span class="muted">{{ named.consent ? 'block ' + int(named.consent.height) : 'do not deposit before it consents' }}</span></span>
              <span v-else class="ds-v">Chain lottery <span class="chip chip-plain">none named</span></span>
            </div>
          </div>
        </div>
      </NetCard>

      <div class="section">
        <div class="arb-head"><h2 class="sec-title">Registry</h2><span class="muted">{{ plural(arbs.length, 'arbiter') }} in genesis{{ deal ? ' · checked against this deal' : '' }}</span></div>
        <div v-if="arbs.length" class="arb-grid">
          <article v-for="a in arbs" :key="a.id" class="arb" :class="{ off: ['slashed', 'no stake'].includes(a.state), named: isNamed(a), yes: a.can_take === true, no: a.can_take === false }">
            <header class="arb-top">
              <Identicon :id="a.id" />
              <div class="arb-who">
                <span class="arb-name" :title="a.name">{{ a.nick ? '@' + a.nick : a.name }}</span>
                <span class="arb-id mono">{{ shortN(a.id, 10, 6) }} <CopyBtn :value="a.id" label="Copy arbiter ID" /></span>
              </div>
              <Chip :c="stateChip(a)" />
            </header>
            <div class="arb-fee"><span class="arb-fee-v">{{ bp(a.fee_bp) }}</span><span class="arb-fee-l">{{ a.fee_bp === null ? 'not registered' : 'of the deal price' }}</span></div>
            <dl class="arb-kv">
              <dt>Stake</dt><dd class="mono">{{ a.stake_zat === null ? '—' : zec(a.stake_zat) }}<span v-if="a.acks !== null" class="muted"> · {{ a.acks }} seat checks</span></dd>
              <dt>Cases</dt><dd>{{ a.open_cases }} open · {{ a.cases }} total<span v-if="a.open_zat" class="muted"> · {{ zec(a.open_zat) }} at stake</span></dd>
              <dt v-if="need(a) !== null && a.stake_zat !== null">Capacity</dt>
              <dd v-if="need(a) !== null && a.stake_zat !== null">needs {{ zec(need(a)) }}<span class="muted">{{ deal ? ' with this deal' : ' for a new case' }}</span></dd>
              <dt v-if="a.slashed_at !== null">Slashed</dt><dd v-if="a.slashed_at !== null">at block {{ int(a.slashed_at) }}</dd>
            </dl>
            <div v-if="a.refund_after !== null" class="arb-margin">
              <div class="m-row"><span>Stake locked until Zcash #{{ int(a.refund_after) }}</span><span class="mono">{{ a.margin > 0 ? int(a.margin) + ' left' : 'unlocked' }}</span></div>
              <svg class="m-bar" viewBox="0 0 100 10" preserveAspectRatio="none" role="img" :aria-label="(a.margin > 0 ? a.margin : 0) + ' blocks left, minimum ' + c.min_lock">
                <rect class="m-track" x="0" y="2" width="100" height="6" rx="3" />
                <rect :class="a.margin < c.min_lock ? 'm-fill low' : 'm-fill'" x="0" y="2" :width="String(marginW(a))" height="6" rx="3" />
                <line class="m-tick" :x1="String(tickL)" :x2="String(tickL)" y1="0" y2="10" />
              </svg>
            </div>
            <footer v-if="deal || isNamed(a)" class="arb-foot">
              <span v-if="isNamed(a)" class="arb-tag"><Icon name="handshake" />named by both parties{{ named.consent ? ' · consented' : ' · no consent yet' }}</span>
              <span v-if="a.can_take === true" class="arb-ok"><Icon name="check" />can take this deal</span>
              <span v-else-if="a.can_take === false" class="arb-no"><Icon name="x" />cannot take this deal</span>
            </footer>
          </article>
        </div>
        <NetCard v-else><Empty icon="user" title="No arbiters in genesis" text="This chain has no sealed-escrow arbiter registry." /></NetCard>
      </div>

      <div class="section"><div class="note" role="note"><Icon name="info" /><span><strong>To choose an arbiter</strong> both parties post their seals with the same <code>--arbiter</code>; the arbiter answers <code>zbond escrow arb-accept</code>. A deposit waits for that consent (<code>check-opened</code> refuses before it). The node can lie about this page: <code>zbond escrow arbiters --setup …</code> repeats it from your own replay.</span></div></div>
    </template>
  </div>
</template>
