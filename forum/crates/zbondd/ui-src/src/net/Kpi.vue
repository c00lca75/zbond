<script setup>
defineProps({ label: { type: String, required: true }, value: { type: String, required: true }, unit: { type: String, default: '' }, sub: { type: String, default: '' }, href: { type: String, default: '' } });
</script>
<template>
  <component :is="href ? 'a' : 'div'" class="kpi" :href="href || undefined"><span class="kpi-label">{{ label }}</span><span class="kpi-value">{{ value }}<span v-if="unit" class="kpi-unit">{{ unit }}</span></span><span class="kpi-sub">{{ sub || ' ' }}</span></component>
</template>
