<script setup>
import Icon from './Icon.vue';
defineProps({ msg: { type: String, default: '' } });
</script>
<template><p class="alert" role="alert" :hidden="!msg"><template v-if="msg"><Icon name="warn" /><span>{{ msg }}</span></template></p></template>
