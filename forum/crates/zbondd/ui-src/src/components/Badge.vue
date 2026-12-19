<script setup>
import Icon from './Icon.vue';
defineProps({ text: { type: String, default: '' }, cls: { type: String, default: '' }, icon: { type: String, default: '' } });
</script>
<template><span :class="cls ? 'badge ' + cls : 'badge'"><Icon v-if="icon" :name="icon" />{{ text }}</span></template>
