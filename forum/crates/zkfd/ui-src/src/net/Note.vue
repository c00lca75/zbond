<script setup>
import NetIcon from './NetIcon.vue';
defineProps({ icon: { type: String, required: true } });
</script>
<template><div class="note"><NetIcon :name="icon" /><div><slot /></div></div></template>
