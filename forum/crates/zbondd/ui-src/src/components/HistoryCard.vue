<!-- Verifiable deal history card in the chat: rendered from ZBOND's verification (DC-1 §10.2), never from sent text. -->
<script setup>
import { computed } from 'vue';
import { short, personName, fmtTime, fmtDate } from '../util.js';
import Icon from './Icon.vue';
const p = defineProps({ m: { type: Object, required: true }, c: { type: Object, default: null }, d: { type: Object, required: true } });
const good = computed(() => p.c && !p.c.error && p.c.items.every((i) => i.ok));
const who = computed(() => (p.m.mine ? 'You presented' : (p.d.peer_nick ? '@' + p.d.peer_nick : 'Counterparty') + ' presented'));
const verdict = computed(() => {
  const c = p.c;
  return 'Verified: ' + c.deals + ' deal' + (c.deals === 1 ? '' : 's') + ' with ' + c.counterparties + ' distinct counterpart' + (c.counterparties === 1 ? 'y' : 'ies') + ' since ' + fmtDate(c.since);
});
</script>
<template>
  <li :class="{ rep: true, bad: !good, mine: m.mine }">
    <div class="rep-head"><Icon name="badge" /><div><h4>Verifiable deal history</h4><div class="sub">{{ who }} · {{ fmtTime(m.time) }}</div></div></div>
    <div class="rep-verdict">
      <template v-if="!c"><span class="seal no"><Icon name="hourglass" /></span><div><div class="v">Verifying…</div></div></template>
      <template v-else-if="c.error"><span class="seal no"><Icon name="x" /></span><div><div class="v">{{ c.have < c.n ? 'Incomplete: ' + c.have + ' of ' + c.n + ' parts received' : 'Not verified' }}</div><div class="sub">{{ c.error }}</div></div></template>
      <template v-else><span :class="{ seal: true, no: !(c.deals > 0) }"><Icon :name="c.deals > 0 ? 'check' : 'x'" /></span><div><div class="v">{{ verdict }}</div><div class="sub">Every deal counted here is signed by both sides; your app checked the signatures.</div></div></template>
    </div>
    <ul v-if="c && c.items.length" class="rep-items">
      <li v-for="(it, i) in c.items" :key="i" :class="{ 'rep-item': true, fail: !it.ok }">
        <Icon :name="it.ok ? 'check' : 'x'" />
        <span class="what" :title="'deal ' + it.deal + '\ncounterparty ' + it.counterparty"><span>Deal {{ short(it.deal) }} with {{ personName(it.counterparty_nick, it.counterparty) }}</span><span v-if="!it.ok" class="why">{{ it.reason }} ({{ it.code }})</span></span>
        <span class="k">anchor #{{ it.k }} · {{ it.n0 + it.n1 }} msgs</span>
      </li>
    </ul>
    <div class="rep-foot">Proof made from deals both sides signed. It is not the forum’s reputation score. It shows which deals and with whom, never what was written. The start date is what this person says.</div>
  </li>
</template>
