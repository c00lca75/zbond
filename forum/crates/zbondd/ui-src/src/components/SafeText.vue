<!-- Text from ZBOND's safe rendering (FE-1 §6). When `hidden`, the ⟦U+XXXX⟧ marks of hidden characters are shown as
     highlighted chips; the text itself is always rendered as text ({{ }} → textContent), never as HTML. -->
<script setup>
import { computed } from 'vue';
import { chipSegments } from '../util.js';
const p = defineProps({ text: { type: String, default: '' }, hidden: Boolean, tag: { type: String, default: 'pre' }, cls: { type: String, default: '' } });
const segs = computed(() => (p.hidden ? chipSegments(p.text) : null));
const chipTitle = (t) => 'Hidden character ' + t.slice(1, -1) + ' (invisible or text-direction control)';
</script>
<template>
  <component :is="tag" :class="cls || undefined"><template v-if="segs"><template v-for="(s, i) in segs" :key="i"><span v-if="s.chip" class="hidden-mark" :title="chipTitle(s.text)">{{ s.text }}</span><template v-else>{{ s.text }}</template></template></template><template v-else>{{ text }}</template></component>
</template>
