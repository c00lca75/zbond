<script setup>
defineProps({ title: { type: String, required: true }, sub: { type: String, default: '' } });
</script>
<template>
  <div class="page-head">
    <div>
      <nav v-if="$slots.crumbs" class="crumbs" aria-label="Breadcrumb"><slot name="crumbs" /></nav>
      <h1 class="page-title">{{ title }}</h1>
      <div v-if="sub || $slots.sub" class="page-sub"><slot name="sub">{{ sub }}</slot></div>
    </div>
    <slot name="extra" />
  </div>
</template>
