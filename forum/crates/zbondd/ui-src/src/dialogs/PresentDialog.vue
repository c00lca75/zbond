<!-- Present verifiable deal history (DC-1 §10): shows what will be revealed before the request; approved in ZBOND. -->
<script setup>
import { ref, watch } from 'vue';
import { WEB } from '../api.js';
import { st, curDeal, request, loadProfile } from '../store.js';
import { short, personName, fmtDate } from '../util.js';
import Icon from '../components/Icon.vue';
import Alert from '../components/Alert.vue';

const sendLabel = WEB ? 'Request in the secure window' : 'Request in ZBOND';
const dlg = ref(null);
const error = ref('');
const snap = ref(null);   // what is shown is fixed when the dialog opens

watch(() => st.dialog.present, async (req) => {
  if (!req) return;
  error.value = '';
  try { await loadProfile(); } catch (e) { error.value = e.message; }
  const h = st.prof && st.prof.history;
  const d = curDeal.value;
  snap.value = h ? { h: JSON.parse(JSON.stringify(h)), to: personName(d && d.peer_nick, d && d.peer) } : null;
  if (!dlg.value.open) dlg.value.showModal();
});
function close() { dlg.value.close(); }
function onClose() { st.dialog.present = null; }
async function submit() {
  const r = await request('/api/present', { deal: st.current });
  if (r) close();
}
</script>
<template>
  <dialog id="p-dialog" ref="dlg" class="dialog" aria-labelledby="p-title-h" @close="onClose">
    <div class="dialog-head">
      <h2 id="p-title-h">Present verifiable deal history</h2>
      <button id="p-close" type="button" class="icon-btn" aria-label="Close" @click="close"><Icon name="x" /></button>
    </div>
    <div class="callout">
      <Icon name="eye-off" />
      <div><strong>What your counterparty will see</strong>
        <p>The card reveals the <strong>deal IDs</strong> and <strong>counterparty IDs</strong> of your anchored deals, the anchor numbers and message counts. It never reveals message content.</p></div>
    </div>
    <div id="p-summary" class="p-summary">
      <template v-if="snap">
        <div class="row"><strong class="tnum">{{ snap.h.deals }} deals · {{ snap.h.counterparties }} distinct counterparties · since {{ snap.h.since ? fmtDate(snap.h.since) : '—' }}</strong>
          <span>to {{ snap.to }}</span></div>
        <div v-for="it in snap.h.items" :key="it.deal" class="row"><span class="mono">deal {{ short(it.deal) }}</span><span class="mono">counterparty {{ personName(it.counterparty_nick, it.counterparty) }}</span></div>
      </template>
    </div>
    <p class="sub">Proof made from deals both sides signed, not the forum’s reputation score. Their app checks both signatures on each deal.</p>
    <Alert id="p-error" :msg="error" />
    <div class="dialog-foot">
      <button id="p-cancel" type="button" class="btn" @click="close">Cancel</button>
      <button id="p-send" type="button" class="btn btn-primary" @click="submit"><Icon name="shield" /><span>{{ sendLabel }}</span></button>
    </div>
  </dialog>
</template>
