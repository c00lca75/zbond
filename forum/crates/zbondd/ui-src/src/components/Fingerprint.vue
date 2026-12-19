<!-- The four fingerprint words (FE-1 §5), each pair kept on one line (А-18.6). -->
<script setup>
import { computed } from 'vue';
const p = defineProps({ fp: { type: String, default: '' }, cls: { type: String, default: 'fpw-line' } });
const words = computed(() => (p.fp || '').split(' ').filter(Boolean));
</script>
<template><div :class="cls"><span v-for="(w, i) in words" :key="i" class="fpw">{{ w }}</span></div></template>
