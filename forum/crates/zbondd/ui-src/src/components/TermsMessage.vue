<!-- Typed terms / acceptance messages in the chat (parsed by ZBOND; raw bytes never reach the page).
     A price offer reads as a message of its sender (same side, same width), with its state and, for the one who has
     to answer, the button right in it; a replaced offer shrinks to one line. -->
<script setup>
import { computed } from 'vue';
import { fmtTime, fmtDate } from '../util.js';
import { st, curDeal, request } from '../store.js';
import Icon from './Icon.vue';
import SafeText from './SafeText.vue';
const p = defineProps({ m: { type: Object, required: true }, peer: { type: String, default: 'They' } });
const t = computed(() => p.m.typed || { type: 'invalid' });
const who = computed(() => (p.m.mine ? 'You' : p.peer));
// the deal's own state: who accepted the current terms (both offers and acceptances are signed chat messages)
const terms = computed(() => {
  const d = curDeal.value;
  return st.dstate && d && st.dstate.deal === d.deal ? st.dstate.terms : null;
});
const both = computed(() => !!(terms.value && terms.value.accepted && terms.value.accepted.buyer && terms.value.accepted.seller));
const mineDone = computed(() => !!(terms.value && terms.value.me_accepted));
const canAccept = computed(() => t.value.current && terms.value && terms.value.current && !mineDone.value);
function accept() {
  request('/api/accept', { deal: curDeal.value.deal, terms_hash: terms.value.current.hash });
}
</script>
<template>
  <li v-if="t.type === 'accept'" :class="{ sysmsg: true, void: !t.counts }" :title="t.counts ? 'Counts for the current terms' : 'References older terms: no longer counts'">
    <Icon :name="t.counts ? 'check' : 'history'" /><span :title="t.fp">{{ who }} accepted the price</span><span class="t">{{ fmtTime(m.time) }}</span>
  </li>
  <li v-else-if="t.type !== 'terms'" class="sysmsg flag">
    <Icon name="warn" /><span>{{ who }} sent an invalid terms message{{ t.orphan ? ' (revision without a predecessor)' : '' }} — not counted</span>
  </li>
  <li v-else-if="!t.current" class="sysmsg void" title="A newer offer replaced this one">
    <Icon name="history" /><span>{{ who === 'You' ? 'Your' : who + '’s' }} earlier offer · {{ t.amount }} ZEC · replaced</span><span class="t">{{ fmtTime(m.time) }}</span>
  </li>
  <li v-else :class="'tcard ' + (m.mine ? 'mine' : 'peer')">
    <div class="tcard-cap"><Icon name="coin" /><span>{{ m.mine ? 'Your price offer' : 'Price offer' }}</span></div>
    <div class="amt tnum">{{ t.amount }}<span>ZEC</span></div>
    <SafeText v-if="t.description" cls="desc" :text="t.description" :hidden="t.hidden" />
    <div class="tcard-sub"><Icon name="calendar" /><span>deliver by {{ fmtDate(t.deadline) }}</span></div>
    <button v-if="canAccept" id="accept-price" type="button" class="btn btn-sm btn-primary tcard-go" @click="accept">Accept {{ t.amount }} ZEC</button>
    <div class="tcard-foot">
      <span v-if="both" class="ok"><Icon name="check" />Both agreed</span>
      <span v-else-if="mineDone">Waiting for {{ m.mine ? peer : 'them' }} to accept</span>
      <span v-else-if="!canAccept">Not agreed yet</span>
      <span class="grow"></span><span class="tcard-time">{{ fmtTime(m.time) }}</span>
    </div>
  </li>
</template>
