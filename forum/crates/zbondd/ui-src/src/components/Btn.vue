<!-- Button with an optional sprite icon and label (same markup as the previous UI). -->
<script setup>
import Icon from './Icon.vue';
defineProps({ cls: { type: String, default: 'btn' }, label: { type: String, default: '' }, icon: { type: String, default: '' }, title: { type: String, default: undefined }, disabled: Boolean });
</script>
<template><button type="button" :class="cls" :title="title" :aria-label="label || undefined" :disabled="disabled"><Icon v-if="icon" :name="icon" /><span v-if="label" class="btn-label">{{ label }}</span></button></template>
