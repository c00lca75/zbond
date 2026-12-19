<script setup>
import { computed } from 'vue';
import { reveal, shortN, zec, plural } from '../util.js';
import { nickOf } from './store.js';
import { statusChip } from './model.js';
import Chip from './Chip.vue';
import MiniPhase from './MiniPhase.vue';
const p = defineProps({ q: { type: Object, required: true } });
const author = computed(() => (nickOf(p.q.p.author) !== null ? reveal(nickOf(p.q.p.author)) : shortN(p.q.p.author, 8, 4)));
</script>
<template>
  <a :href="'#/proposal/' + q.p.id" class="list-row">
    <div class="list-main">
      <span class="list-title">{{ reveal(q.p.title) || '(untitled proposal)' }}</span>
      <span class="list-sub"><span>by {{ author }}</span><span class="sep-dot">·</span><span class="mono">{{ zec(q.p.amount) }}</span><span class="sep-dot">·</span><span>{{ plural(q.p.commits, 'ballot') }}</span></span>
    </div>
    <div class="list-end"><Chip :c="statusChip(q)" /><MiniPhase :ph="q.ph" /></div>
  </a>
</template>
