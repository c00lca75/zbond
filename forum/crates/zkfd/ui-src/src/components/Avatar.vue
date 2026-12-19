<!-- Initials avatar: text only. -->
<script setup>
import { initials } from '../util.js';
defineProps({ text: { type: String, default: '' }, cls: { type: String, default: '' } });
</script>
<template><span :class="cls ? 'avatar ' + cls : 'avatar'">{{ initials(text) }}</span></template>
