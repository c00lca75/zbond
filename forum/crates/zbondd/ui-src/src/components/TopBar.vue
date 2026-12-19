<!-- Global search (network + deal directory + my deals) and the node status pill. -->
<script setup>
import { computed, onMounted, onUnmounted } from 'vue';
import { S, net, nodeAddr, refreshIfStale } from '../net/store.js';
import SearchBox from './SearchBox.vue';

// the pill is on every screen: keep /status fresh here too, not only while a Network page polls (was stuck on "Connecting")
let timer = null;
onMounted(() => { refreshIfStale(); timer = setInterval(refreshIfStale, 10000); });
onUnmounted(() => clearInterval(timer));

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
    <div v-if="nodeAddr" id="live" :class="{ 'status-pill': true, ok, off: !ok, beat: ok && net.beat > 0 }" aria-live="polite" :title="title">
      <span :key="net.beat" class="live-dot" aria-hidden="true"></span>
      <span id="live-text" class="live-text">{{ text }}</span>
    </div>
  </header>
</template>
