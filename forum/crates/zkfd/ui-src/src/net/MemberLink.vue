<script setup>
import { computed } from 'vue';
import { nickOf } from './store.js';
import { reveal, shortN } from '../util.js';
import Identicon from '../components/Identicon.vue';
const p = defineProps({ id: { type: String, required: true }, ident: Boolean });
const nick = computed(() => nickOf(p.id));
</script>
<template><a :href="'#/member/' + id" :class="ident ? 'link member-link with-ident' : 'link member-link'"><Identicon v-if="ident" :id="id" /><span v-if="nick !== null">{{ reveal(nick) }}</span><span v-else class="mono">{{ shortN(id, 8, 4) }}</span></a></template>
