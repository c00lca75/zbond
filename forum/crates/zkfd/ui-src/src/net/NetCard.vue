<!-- Card of the Network pages. -->
<script setup>
let seq = 0;
defineProps({ title: { type: String, default: '' }, cls: { type: String, default: '' }, aside: { type: String, default: '' }, foot: { type: String, default: '' } });
const hid = 'h-' + (++seq).toString(36);
</script>
<template>
  <section :class="cls ? 'card ' + cls : 'card'" :aria-labelledby="title ? hid : undefined">
    <div v-if="title" class="card-head"><h2 :id="hid" class="card-title">{{ title }}</h2><div v-if="aside || $slots.aside" class="card-aside"><slot name="aside">{{ aside }}</slot></div></div>
    <slot />
    <div v-if="foot || $slots.foot" class="card-foot"><slot name="foot">{{ foot }}</slot></div>
  </section>
</template>
