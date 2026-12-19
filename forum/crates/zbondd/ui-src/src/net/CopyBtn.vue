<script setup>
import { ref } from 'vue';
import { notice } from '../store.js';
import NetIcon from './NetIcon.vue';
const p = defineProps({ value: { type: String, required: true }, label: { type: String, required: true } });
const done = ref(false);
function onClick() {
  if (!navigator.clipboard || !navigator.clipboard.writeText) { notice('Clipboard is not available here'); return; }
  navigator.clipboard.writeText(String(p.value)).then(() => {
    done.value = true;
    notice('Copied ' + p.label);
    setTimeout(() => { done.value = false; }, 1200);
  }, () => notice('Copy failed'));
}
</script>
<template><button type="button" :class="{ copy: true, done }" :aria-label="'Copy ' + label" :title="'Copy ' + label" @click.prevent.stop="onClick"><NetIcon :name="done ? 'check' : 'copy'" /></button></template>
