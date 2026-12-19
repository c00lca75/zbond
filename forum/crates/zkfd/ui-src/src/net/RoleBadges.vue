<script setup>
defineProps({ r: { type: Object, required: true }, fallback: Boolean });
const has = (v) => v !== null && v !== undefined;
</script>
<template>
  <span v-if="has(r.seat)" class="badge">Validator #{{ r.seat }}</span><span v-if="has(r.committee)" class="badge">Committee {{ r.committee }}</span><span v-if="r.banned" class="badge badge-inv">Banned</span><span v-if="fallback && !has(r.seat) && !has(r.committee) && !r.banned" class="dim">Member</span>
</template>
