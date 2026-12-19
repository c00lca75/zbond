<!-- Table with optional sortable headers; rows come from the default slot. -->
<script setup>
defineProps({ cols: { type: Array, required: true }, caption: { type: String, default: '' }, sort: { type: Object, default: null } });
defineEmits(['sort']);
</script>
<template>
  <div class="table-wrap">
    <table>
      <caption v-if="caption" class="sr-only">{{ caption }}</caption>
      <thead><tr>
        <th v-for="c in cols" :key="c.label" :class="c.cls || undefined" scope="col" :aria-sort="c.sort && sort && sort.key === c.sort ? (sort.dir > 0 ? 'ascending' : 'descending') : undefined">
          <button v-if="c.sort" type="button" class="sort-btn" @click="$emit('sort', c.sort)">{{ c.label }}<span class="sort-ind" aria-hidden="true">{{ sort && sort.key === c.sort ? (sort.dir > 0 ? '▲' : '▼') : '↕' }}</span></button>
          <template v-else>{{ c.label }}</template>
        </th>
      </tr></thead>
      <tbody><slot /></tbody>
    </table>
  </div>
</template>
