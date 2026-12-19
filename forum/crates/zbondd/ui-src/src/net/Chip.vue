<script setup>
defineProps({ c: { type: Array, required: true } });
</script>
<template><span :class="c[0]">{{ c[1] }}</span></template>
