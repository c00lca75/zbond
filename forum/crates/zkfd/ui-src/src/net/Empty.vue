<script setup>
import NetIcon from './NetIcon.vue';
defineProps({ icon: { type: String, required: true }, title: { type: String, required: true }, text: { type: String, default: '' } });
</script>
<template><div class="empty"><div class="empty-icon"><NetIcon :name="icon" /></div><div class="empty-title">{{ title }}</div><div v-if="text" class="empty-text">{{ text }}</div></div></template>
