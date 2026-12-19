<!-- Status steps only from ZBOND's §9.3 DC-1 data, plus the escrow row after "anchored": the real phase in a `zcash` build, an honest "not connected" otherwise. -->
<script setup>
import { computed } from 'vue';
import Icon from './Icon.vue';
import { st, escrowOn } from '../store.js';
const p = defineProps({ steps: { type: Array, required: true } });
const STATE = { done: 'done', current: 'next', todo: 'not yet', alert: 'attention', escrow: 'not connected' };
const WORDS = {
  SETUP: 'setting up the shared key', FUNDING: 'waiting for the payment', FUNDED: 'money locked: 2 of 3 must sign a payout',
  SIGNING: 'payout being signed', RELEASED: 'paid to the seller', REFUNDED: 'returned to the buyer',
  COMPENSATED: 'buyer compensated from the collateral', FAILED: 'cannot be used: see the Escrow card',
};
// SETUP says whom it waits for: the seller joining, or both apps exchanging the key (each needs to be open)
function setupWords(e) {
  if (!e.agreed) return e.seat === 1 ? 'waiting for the seller to press “Join the safe”' : 'press “Join the safe” to go on';
  return 'both apps are making the safe’s key: keep both open (about a minute)';
}
const FINAL = ['RELEASED', 'REFUNDED', 'COMPENSATED'];
const rows = computed(() => {
  const steps = p.steps.slice();
  // the escrow comes before the (optional) transcript anchor
  const at = steps.findIndex((s) => s.key === 'anchored');
  const ph = st.esc && st.esc.phase;
  const row = !escrowOn.value
    ? { key: 'escrow', label: 'Escrow: not connected in this build', state: 'escrow',
      detail: 'No funds are locked by this demo. Nothing here represents an escrow.' }
    : { key: 'escrow', label: 'Escrow' + (ph && ph !== 'NONE' ? '' : ': not created yet'),
      state: FINAL.includes(ph) ? 'done' : ph === 'FAILED' ? 'alert' : ph && ph !== 'NONE' ? 'current' : 'todo',
      detail: (ph === 'SETUP' ? setupWords(st.esc) : ph && WORDS[ph]) || 'optional · details in the Escrow card' };
  steps.splice(at < 0 ? steps.length : at, 0, row);
  return steps.map((s, i) => ({ ...s, n: String(i + 1) }));
});
</script>
<template>
  <ol class="stepper">
    <li v-for="s in rows" :key="s.key" :class="'step ' + s.state" :aria-label="s.label + ' — ' + (STATE[s.state] || s.state)">
      <span class="step-dot"><Icon v-if="s.state === 'done'" name="check" /><Icon v-else-if="s.state === 'alert'" name="warn" /><Icon v-else-if="s.state === 'escrow'" name="escrow" /><template v-else>{{ s.n }}</template></span>
      <span class="step-label">{{ s.label }}</span>
      <span class="step-detail">{{ s.detail }}</span>
    </li>
  </ol>
</template>
