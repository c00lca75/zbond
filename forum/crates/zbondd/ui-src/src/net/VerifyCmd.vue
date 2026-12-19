<script setup>
import { computed } from 'vue';
import { nodeUrl } from './store.js';
import CopyBtn from './CopyBtn.vue';
const cmd = computed(() => 'zbond-verify --node ' + (nodeUrl.value || '<node URL>') + ' --html result.html');
</script>
<template><div class="cmd"><code>{{ cmd }}</code><CopyBtn :value="cmd" label="command" /></div></template>
