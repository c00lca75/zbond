<script setup>
import { PHASES } from './model.js';
defineProps({ ph: { type: Object, required: true } });
</script>
<template><span class="mini-phase" role="img" :aria-label="'Phase ' + (ph.idx + 1) + ' of 6: ' + PHASES[ph.idx]"><i v-for="i in 6" :key="i" :class="i - 1 < ph.idx ? 'on' : i - 1 === ph.idx ? 'cur' : undefined"></i></span></template>
