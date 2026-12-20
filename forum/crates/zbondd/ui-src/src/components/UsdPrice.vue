<!-- USD → ZEC helper under a ZEC price field (Home "Buy something", Propose terms). Typing a USD price fills the ZEC
     amount (v-model); the deal itself is always in ZEC and nothing in USD is signed or sent to the other person.
     "Get rate" asks only for a cached rate: on the web the gateway that served this page (zbond-webgate `/rate.json`),
     on the desktop zbondd itself (`/api/rate`). Both poll the price service on a fixed timer, never on this press, so
     the browser never contacts a price service and nobody learns when a deal is priced. -->
<script setup>
import { ref, computed, watch } from 'vue';
import { WEB, api } from '../api.js';
import { zecForUsd, usdForZec, parseRate, ZEC_RATE_URL } from '../util.js';
import Icon from './Icon.vue';

const zecAmount = defineModel({ type: String, default: '' });
const props = defineProps({ idp: { type: String, required: true } });
const usd = ref('');
const rate = ref('');
const note = ref('');
const busy = ref(false);
const approx = computed(() => (rate.value && zecAmount.value ? usdForZec(zecAmount.value.trim().replace(',', '.'), rate.value) : null));
watch([usd, rate], () => {
  if (!usd.value.trim()) return;
  const z = zecForUsd(usd.value.replace(',', '.'), rate.value.replace(',', '.'));
  if (z) zecAmount.value = z;
});
function clear() { usd.value = ''; }
defineExpose({ clear });

async function getRate() {
  note.value = '';
  busy.value = true;
  const ac = new AbortController();
  const timer = setTimeout(() => ac.abort(), 8000);
  try {
    let j = null;
    if (WEB) {
      const r = await fetch(ZEC_RATE_URL, { signal: ac.signal, cache: 'no-store' });
      j = r.ok ? await r.json() : null;
    } else {
      j = await api('GET', '/api/rate');
    }
    const v = parseRate(j);
    if (!v) throw new Error('no rate');
    rate.value = v;
    const at = typeof j.at === 'number' ? new Date(j.at * 1000).toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' }) : '';
    note.value = (WEB ? 'Rate from this server’s cache' : 'Rate from ZBOND’s cache') + (typeof j.source === 'string' ? ' (' + j.source.slice(0, 40) + (at ? ', ' + at : '') + ')' : '') + '. Your browser contacted no price service. Check it before you offer.';
  } catch (e) {
    note.value = (WEB ? 'This server' : 'ZBOND') + ' has no fresh rate. Type the USD price of 1 ZEC yourself.';
  } finally {
    clearTimeout(timer);
    busy.value = false;
  }
}
</script>
<template>
  <div class="usd-price">
    <div class="usd-row">
      <label :for="props.idp + '-usd'">In USD<div class="input-affix"><input :id="props.idp + '-usd'" v-model="usd" class="num" inputmode="decimal" autocomplete="off" placeholder="optional"><span class="affix">USD</span></div></label>
      <label :for="props.idp + '-rate'">1 ZEC =<div class="input-affix"><input :id="props.idp + '-rate'" v-model="rate" class="num" inputmode="decimal" autocomplete="off" placeholder="rate"><span class="affix">USD</span></div></label>
      <button :id="props.idp + '-getrate'" type="button" class="btn btn-sm" :disabled="busy" @click="getRate"><Icon name="coin" /><span>{{ busy ? 'Getting…' : 'Get rate' }}</span></button>
    </div>
    <p v-if="note" :id="props.idp + '-rate-note'" class="card-note">{{ note }}</p>
    <p v-if="approx" :id="props.idp + '-approx'" class="card-note">{{ zecAmount }} ZEC ≈ ${{ approx }} at this rate. The deal is in ZEC; the USD figure is not part of it.</p>
  </div>
</template>
<style scoped>
.usd-price { display: grid; gap: var(--s1); }
.usd-row { display: flex; flex-wrap: wrap; gap: var(--s2); align-items: flex-end; }
.usd-row > label { flex: 1 1 120px; display: grid; gap: var(--s1); color: var(--fg-2); font-size: 13px; }
.usd-row > .btn { flex: 0 0 auto; }
</style>
