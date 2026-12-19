<script setup>
defineProps({ lines: { type: Number, default: 4 } });
const W = ['sk-w90', 'sk-w70', 'sk-w50', 'sk-w30'];
</script>
<template><div class="card-body" aria-hidden="true"><span v-for="i in lines" :key="i" :class="'sk sk-line ' + W[(i - 1) % 4]"></span></div></template>
