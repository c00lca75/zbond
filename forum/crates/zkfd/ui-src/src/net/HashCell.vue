<!-- Shortened hash with a copy button; optional link (always a #/… route of this page). -->
<script setup>
import { computed } from 'vue';
import { shortN } from '../util.js';
import CopyBtn from './CopyBtn.vue';
const p = defineProps({ hex: { type: String, default: null }, label: { type: String, required: true }, a: { type: Number, default: 8 }, b: { type: Number, default: 6 }, href: { type: String, default: '' }, dim: Boolean });
const text = computed(() => shortN(p.hex, p.a, p.b));
</script>
<template><span class="copyable"><a v-if="href" class="mono id-link" :href="href" :title="hex">{{ text }}</a><span v-else :class="dim ? 'mono muted' : 'mono'" :title="hex">{{ text }}</span><CopyBtn v-if="typeof hex === 'string'" :value="hex" :label="label" /></span></template>
