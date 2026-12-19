<!-- Transient notices. -->
<script setup>
import { st } from '../store.js';
import Icon from './Icon.vue';
</script>
<template>
  <div id="notice" :class="{ notice: true, bad: st.notice && st.notice.bad }" role="status" aria-live="polite" :hidden="!st.notice">
    <template v-if="st.notice"><Icon :name="st.notice.bad ? 'warn' : 'check'" /><span>{{ st.notice.msg }}</span></template>
  </div>
</template>
