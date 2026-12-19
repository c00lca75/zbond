<!-- Deterministic 5x5 mirrored identicon from an ID (monochrome); SVG attributes only, no markup parsing. -->
<script setup>
import { computed } from 'vue';
const p = defineProps({ id: { type: String, default: '' }, size: { type: String, default: 'sm' } });
const rects = computed(() => {
  const out = [];
  const h = typeof p.id === 'string' ? p.id : '';
  for (let y = 0; y < 5; y++) {
    for (let x = 0; x < 3; x++) {
      const nib = parseInt(h.charAt(y * 3 + x) || '0', 16);
      if (nib % 2 === 0) continue;
      out.push([x + 1, y + 1]);
      if (4 - x !== x) out.push([4 - x + 1, y + 1]);
    }
  }
  return out;
});
</script>
<template>
  <svg viewBox="0 0 7 7" aria-hidden="true" :class="'ident ' + (size === 'lg' ? 'ident-lg' : 'ident-sm')" shape-rendering="crispEdges"><rect v-for="(r, i) in rects" :key="i" :x="String(r[0])" :y="String(r[1])" width="1" height="1" /></svg>
</template>
