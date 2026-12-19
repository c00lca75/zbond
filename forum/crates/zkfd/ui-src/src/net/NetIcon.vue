<!-- Inline SVG icon of the Network pages from constant path data (attributes only; no markup parsing). -->
<script setup>
const ICONS = {
  copy: 'M9 9h10v11H9zM5 15V4h10',
  check: 'M5 12.5 10 17l9-10',
  lock: 'M6 11h12v9H6zM8.5 11V8a3.5 3.5 0 0 1 7 0v3',
  info: 'M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18zM12 11v5M12 7.5v.5',
  doc: 'M6 3h9l4 4v14H6zM14 3v5h5M9 12h7M9 16h7',
  user: 'M12 12a4 4 0 1 0 0-8 4 4 0 0 0 0 8zM4.5 20.5c.8-4 3.7-6.5 7.5-6.5s6.7 2.5 7.5 6.5',
  cube: 'm12 3 8 4.5v9L12 21l-8-4.5v-9zM4 7.5l8 4.5 8-4.5M12 12v9',
  vault: 'M3 9.5 12 4l9 5.5M5 10v8M9.5 10v8M14.5 10v8M19 10v8M3 20.5h18',
  chat: 'M4 5h16v11H9l-5 4zM8 9h8M8 12h5',
  search: 'M10.5 18a7.5 7.5 0 1 1 0-15 7.5 7.5 0 0 1 0 15zM16 16l5 5',
  shield: 'M12 3 5 6v5c0 4.5 3 8.3 7 10 4-1.7 7-5.5 7-10V6z',
  left: 'M15 5l-7 7 7 7',
  right: 'M9 5l7 7-7 7',
};
defineProps({ name: { type: String, required: true } });
</script>
<template><svg viewBox="0 0 24 24" aria-hidden="true" focusable="false" class="ico"><path :d="ICONS[name] || ICONS.info" /></svg></template>
