<!-- Right column of a deal: status, terms, verifiable history, details. -->
<script setup>
import { computed } from 'vue';
import { st, curDeal, openPresentDialog } from '../store.js';
import Card from './Card.vue';
import Icon from './Icon.vue';
import Btn from './Btn.vue';
import StatusStepper from './StatusStepper.vue';
import TermsPanel from './TermsPanel.vue';
import EscrowPanel from './EscrowPanel.vue';

const ds = computed(() => (curDeal.value && st.dstate && st.dstate.deal === curDeal.value.deal ? st.dstate : null));
const hist = computed(() => st.prof && st.prof.history);
const sent = computed(() => (ds.value.cards || []).filter((c) => c.from === 'me').length);
const canPresent = computed(() => !!(ds.value.session && hist.value && hist.value.deals));
</script>
<template>
  <aside id="inspector" class="inspector" aria-label="Terms and status">
    <template v-if="curDeal">
      <template v-if="!ds"><div v-for="i in 3" :key="i" class="skeleton sk-card"></div></template>
      <template v-else>
        <Card v-if="curDeal.link" :title="'Chat with the ' + curDeal.link.side" icon="link">
          <p class="card-note">Only you and the {{ curDeal.link.side }} see this chat. <template v-if="st.esc && st.esc.disputes && st.esc.disputes.length"> There is a dispute: what the buyer and the seller wrote to each other is in the Safe payment card below.</template><template v-else> The buyer and the seller have their own chat, which you can’t see unless there is a dispute.</template></p>
        </Card>
        <EscrowPanel />
        <TermsPanel v-if="!curDeal.link" :d="curDeal" :st="ds" />
        <details class="insp-more"><summary>More about this deal</summary>
        <Card v-if="!curDeal.link" title="Status" icon="checks"><StatusStepper :steps="ds.steps" /></Card>
        <Card v-if="!curDeal.link" title="Verifiable deal history" icon="badge">
          <p class="card-note">Show this person your past deals signed by both sides. Their app checks the signatures.</p>
          <div v-if="hist" class="honest"><Icon name="history" /><span class="tnum">{{ hist.deals }} anchored deals · {{ hist.counterparties }} counterparties{{ sent ? ' · presented here ' + sent + '×' : '' }}</span></div>
          <template #foot><Btn cls="btn btn-sm" label="Present to counterparty" icon="shield" :disabled="!canPresent" :title="!hist || !hist.deals ? 'No co-signed anchors yet' : undefined" @click="openPresentDialog()" /></template>
        </Card>
        <Card title="Details" icon="info">
          <dl class="kv">
            <dt>Deal ID</dt><dd class="mono"><span :title="curDeal.deal">{{ curDeal.deal }}</span></dd>
            <dt>Counterparty</dt><dd class="mono"><span :title="curDeal.peer">{{ curDeal.peer }}</span></dd>
            <dt>Chat records</dt><dd :title="'messages, terms and deal steps'">{{ curDeal.n0 || 0 }} buyer · {{ curDeal.n1 || 0 }} seller</dd>
            <template v-if="ds.anchor"><dt>Anchor</dt><dd>#{{ ds.anchor.k }} covers {{ ds.anchor.n0 }} + {{ ds.anchor.n1 }}</dd></template>
          </dl>
        </Card>
        </details>
      </template>
    </template>
  </aside>
</template>
