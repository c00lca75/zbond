<!-- Arbitrate a deal (DC-1 §12.1): the arbiter agrees, in the ZBOND window, to act as seat 3 for this deal and these two
     parties. ZBOND then accepts the buyer's escrow invitation only if it names exactly them. Nothing is added before
     the approval. -->
<script setup>
import { ref, watch, nextTick } from 'vue';
import { api, WEB } from '../api.js';
import { st, announced, loadPending } from '../store.js';
import { HEX64 } from '../util.js';
import Icon from '../components/Icon.vue';
import Alert from '../components/Alert.vue';

const sendLabel = WEB ? 'Request in the secure window' : 'Request in ZBOND';
const dlg = ref(null);
const first = ref(null);
const deal = ref('');
const buyer = ref('');
const seller = ref('');
const title = ref('');
const error = ref('');
const busy = ref(false);

watch(() => st.dialog.arbitrate, (req) => {
  if (!req) return;
  error.value = '';
  if (!dlg.value.open) dlg.value.showModal();
  nextTick(() => first.value.focus());
});

function close() { dlg.value.close(); }
function onClose() { st.dialog.arbitrate = null; }

async function submit() {
  const [d, b, s] = [deal, buyer, seller].map((x) => x.value.trim().toLowerCase());
  if (![d, b, s].every((x) => HEX64.test(x))) { error.value = 'Deal, buyer and seller IDs must be 64 hex characters each.'; return; }
  busy.value = true;
  try {
    const r = await api('POST', '/api/escrow/arbitrate', { deal: d, buyer: b, seller: s, title: title.value });
    announced(r.pending);
    close();
    deal.value = ''; buyer.value = ''; seller.value = ''; title.value = '';
    await loadPending();
  } catch (e) {
    error.value = e.message;
  } finally {
    busy.value = false;
  }
}
</script>
<template>
  <dialog id="arb-dialog" ref="dlg" class="dialog" aria-labelledby="arb-title-h" @close="onClose">
    <div class="dialog-head">
      <h2 id="arb-title-h">Arbitrate a deal</h2>
      <button type="button" class="icon-btn" aria-label="Close" @click="close"><Icon name="x" /></button>
    </div>
    <p class="sub">You hold the third key of the deal’s safe: money moves when two of the three keys agree. You do not see the buyer and seller’s chat; each of them can write to you separately. You confirm in the secure window.</p>
    <div class="field"><label for="arb-deal">Deal ID <span class="opt">64 hex</span></label>
      <input id="arb-deal" ref="first" v-model="deal" class="mono" autocomplete="off" spellcheck="false" placeholder="64 hex characters"></div>
    <div class="field"><label for="arb-buyer">Buyer ID <span class="opt">64 hex</span></label>
      <input id="arb-buyer" v-model="buyer" class="mono" autocomplete="off" spellcheck="false" placeholder="64 hex characters"></div>
    <div class="field"><label for="arb-seller">Seller ID <span class="opt">64 hex</span></label>
      <input id="arb-seller" v-model="seller" class="mono" autocomplete="off" spellcheck="false" placeholder="64 hex characters"></div>
    <div class="field"><label for="arb-title">Title <span class="opt">for your list</span></label>
      <input id="arb-title" v-model="title" autocomplete="off" maxlength="200"></div>
    <Alert :msg="error" />
    <div class="dialog-foot">
      <button type="button" class="btn" @click="close">Cancel</button>
      <button id="arb-add" type="button" class="btn btn-primary" :disabled="busy" @click="submit"><Icon name="shield" /><span>{{ sendLabel }}</span></button>
    </div>
  </dialog>
</template>
