<!-- Card of the deal pages (status, terms, history, details, profile). -->
<script setup>
import Icon from './Icon.vue';
defineProps({ title: { type: String, required: true }, icon: { type: String, required: true } });
</script>
<template>
  <section class="card">
    <div class="card-head"><Icon :name="icon" /><h3>{{ title }}</h3><slot name="aside" /></div>
    <div v-if="$slots.default" class="card-body"><slot /></div>
    <slot name="after" />
    <div v-if="$slots.foot" class="card-foot"><slot name="foot" /></div>
  </section>
</template>
