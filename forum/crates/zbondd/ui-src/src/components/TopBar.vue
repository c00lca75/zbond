<!-- Global search (network + deal directory + my deals) and the node status pill. -->
<script setup>
import { computed, onMounted, onUnmounted } from 'vue';
import { S, net, nodeAddr, refreshIfStale } from '../net/store.js';
import { st } from '../store.js';
import SearchBox from './SearchBox.vue';

// the pill is on every screen: keep /status fresh here too, not only while a Network page polls (was stuck on "Connecting")
let timer = null;
onMounted(() => { refreshIfStale(); timer = setInterval(refreshIfStale, 10000); });
onUnmounted(() => clearInterval(timer));

// D-100: the Zcash network of this account, from ZBOND itself (not from the wallet, which may still be loading)
const escNet = computed(() => (st.info && st.info.escrow && st.info.escrow.network) || '');
const showNet = computed(() => ['main', 'test', 'regtest'].includes(escNet.value));
const mainnet = computed(() => escNet.value === 'main');
const netLabel = computed(() => (mainnet.value ? 'Mainnet · real ZEC' : escNet.value === 'regtest' ? 'Regtest' : 'Testnet'));
const netShort = computed(() => (mainnet.value ? 'Mainnet' : escNet.value === 'regtest' ? 'Regtest' : 'Testnet'));

const ok = computed(() => !!(nodeAddr.value && S.value && !net.err));
const text = computed(() => (!nodeAddr.value ? 'No node' : ok.value ? 'Online' : net.err ? 'Node offline' : 'Connecting'));
const title = computed(() => {
  const node = nodeAddr.value;
  if (!node) return 'ZBOND was started without --node';
  if (!ok.value) return net.err ? 'Node ' + node + ': ' + net.err : 'Node ' + node;
  return 'Node ' + node + ': data unverified · height ' + S.value.height + ' · updated ' + net.updated;
});
</script>

<template>
  <header class="topbar">
    <SearchBox />
    <div v-if="showNet" id="net-chip" :class="['net-chip', mainnet ? 'main' : 'test']"
         :title="mainnet ? 'Zcash mainnet: real ZEC' : 'Zcash testnet: coins are free and worth nothing'">
      <span class="nc-long">{{ netLabel }}</span>
      <span class="nc-short">{{ netShort }}</span>
    </div>
    <div v-if="nodeAddr" id="live" :class="{ 'status-pill': true, ok, off: !ok, beat: ok && net.beat > 0 }" aria-live="polite" :aria-label="'Node status: ' + text" :title="title">
      <span :key="net.beat" class="live-dot" aria-hidden="true"></span>
      <span id="live-text" class="live-text">{{ text }}</span>
    </div>
  </header>
</template>
