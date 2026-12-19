<!-- QR code as an SVG path (no inline styles, no raw HTML: CSP-safe). Light background so phone wallets can scan it. -->
<script setup>
import { computed } from 'vue';
import { qrcode } from '../vendor/qrcode.js';

const props = defineProps({ text: { type: String, required: true }, label: { type: String, default: 'QR code' } });
const qr = computed(() => {
  try {
    const q = qrcode(0, 'M');
    q.addData(props.text, 'Byte');
    q.make();
    const n = q.getModuleCount();
    let d = '';
    for (let r = 0; r < n; r++) for (let c = 0; c < n; c++) if (q.isDark(r, c)) d += `M${c + 4} ${r + 4}h1v1h-1z`;
    return { size: n + 8, d };
  } catch (e) { return null; }
});
</script>
<template>
  <svg v-if="qr" class="qr" :viewBox="'0 0 ' + qr.size + ' ' + qr.size" role="img" :aria-label="label" shape-rendering="crispEdges">
    <rect :width="qr.size" :height="qr.size" fill="#fff" />
    <path :d="qr.d" fill="#000" />
  </svg>
</template>
