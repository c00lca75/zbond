<!-- Icon from the static sprite in index.html. `name` is always a constant of the code, never data. -->
<script setup>
defineProps({ name: { type: String, required: true }, cls: { type: String, default: '' } });
</script>
<template><svg :class="cls ? 'ico ' + cls : 'ico'" aria-hidden="true"><use :href="'#i-' + name" /></svg></template>
