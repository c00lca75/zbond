<!-- Propose terms (DC-1 §9): amount is a ZEC string parsed by ZBOND without floats; approved in the ZBOND window. -->
<script setup>
import { ref, computed, watch, nextTick } from 'vue';
import { WEB } from '../api.js';
import { st, request } from '../store.js';
import UsdPrice from '../components/UsdPrice.vue';
import Icon from '../components/Icon.vue';
import Alert from '../components/Alert.vue';

const sendLabel = WEB ? 'Request in the secure window' : 'Request in ZBOND';
const dlg = ref(null);
const amountIn = ref(null);
const amount = ref('');
const deadline = ref('');
const desc = ref('');
const error = ref('');
const next = ref(1);
const usdBox = ref(null);
const heading = computed(() => (next.value > 1 ? 'Propose terms · revision ' + next.value : 'Propose terms'));
// D-100: on the mainnet the price plus the seller's guarantee stays at or below the cap (`/api/info`), so the form
// refuses a price that can only fail at the safe's setup
const escNet = computed(() => (st.info && st.info.escrow && st.info.escrow.network) || '');
const mainnet = computed(() => escNet.value === 'main');
const capZat = computed(() => (st.info && st.info.escrow && st.info.escrow.deal_cap_zat) || 0);
const capZec = computed(() => (capZat.value ? capZat.value / 1e8 : 0));
function zatOf(txt) {
  const m = /^(\d{1,8})(?:\.(\d{1,8}))?$/.exec(String(txt).trim());
  if (!m) return null;
  return Number(m[1]) * 1e8 + Number((m[2] || '').padEnd(8, '0'));
}

watch(() => st.dialog.terms, (req) => {
  if (!req) return;
  error.value = '';
  next.value = st.dstate && st.dstate.terms ? st.dstate.terms.max_rev + 1 : 1;
  const p = req.prefill;
  if (p) {
    amount.value = p.amount;
    deadline.value = new Date(p.deadline * 1000).toISOString().slice(0, 10);
    desc.value = p.description;
  } else if (!deadline.value) {
    deadline.value = new Date(Date.now() + 14 * 86400000).toISOString().slice(0, 10);
  }
  if (!dlg.value.open) dlg.value.showModal();
  nextTick(() => amountIn.value.focus());
});

function close() { dlg.value.close(); }
function onClose() { st.dialog.terms = null; }

async function submit() {
  const a = amount.value.trim();
  const dl = /^(\d{4})-(\d{2})-(\d{2})$/.exec(deadline.value);
  if (!/^\d{0,8}(\.\d{1,8})?$/.test(a) || !a || !/[1-9]/.test(a)) { error.value = 'Amount: a positive ZEC number with at most 8 decimals, e.g. 12.5'; return; }
  if (!dl) { error.value = 'Pick a deadline date.'; return; }
  const z = zatOf(a);
  if (mainnet.value && capZat.value && z > capZat.value) {
    error.value = 'On the Zcash mainnet a deal holds at most ' + capZec.value + ' ZEC together with the seller’s guarantee. Lower the price.';
    return;
  }
  const ts = Math.floor(Date.UTC(+dl[1], +dl[2] - 1, +dl[3], 23, 59, 59) / 1000);
  const r = await request('/api/terms', { deal: st.current, amount: a, deadline: ts, description: desc.value });
  if (r) { close(); amount.value = ''; desc.value = ''; if (usdBox.value) usdBox.value.clear(); }
}
</script>
<template>
  <dialog id="t-dialog" ref="dlg" class="dialog" aria-labelledby="t-title-h" @close="onClose">
    <div class="dialog-head">
      <h2 id="t-title-h">{{ heading }}</h2>
      <button id="t-close" type="button" class="icon-btn" aria-label="Close" @click="close"><Icon name="x" /></button>
    </div>
    <p class="sub">Terms travel as a signed, encrypted message in this deal's session. Proposing also records your acceptance. A new revision resets both acceptances.</p>
    <div class="field-row">
      <div class="field">
        <label for="t-amount">Amount <span class="opt">ZEC</span></label>
        <div class="input-affix"><input id="t-amount" ref="amountIn" v-model="amount" class="num" inputmode="decimal" autocomplete="off" placeholder="0.00"><span class="affix">ZEC</span></div>
        <UsdPrice ref="usdBox" v-model="amount" idp="t" />
        <p v-if="mainnet && capZat" id="t-cap" class="card-note">Mainnet: the price plus the seller’s guarantee stays at or below {{ capZec }} ZEC.</p>
      </div>
      <div class="field">
        <label for="t-deadline">Deadline <span class="opt">UTC</span></label>
        <input id="t-deadline" v-model="deadline" type="date">
      </div>
    </div>
    <div class="field">
      <label for="t-desc">Description <span class="opt">up to 1000 bytes</span></label>
      <textarea id="t-desc" v-model="desc" rows="4" maxlength="1000" placeholder="What is delivered, how, and when."></textarea>
    </div>
    <Alert id="t-error" :msg="error" />
    <div class="dialog-foot">
      <button id="t-cancel" type="button" class="btn" @click="close">Cancel</button>
      <button id="t-send" type="button" class="btn btn-primary" @click="submit"><Icon name="shield" /><span>{{ sendLabel }}</span></button>
    </div>
  </dialog>
</template>
