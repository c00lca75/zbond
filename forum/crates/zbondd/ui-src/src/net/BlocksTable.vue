<script setup>
import { computed } from 'vue';
import { int } from '../util.js';
import { rowGo } from './rows.js';
import NetTable from './NetTable.vue';
import HashCell from './HashCell.vue';
const p = defineProps({ rows: { type: Array, required: true }, compact: Boolean });
const cols = computed(() => {
  const c = [{ label: 'Height' }, { label: 'Block hash' }, { label: 'Msgs', cls: 'num' }];
  if (!p.compact) c.push({ label: 'State root', cls: 'hide-sm' });
  c.push({ label: 'Zcash tip', cls: 'num hide-xs' });
  return c;
});
</script>
<template>
  <NetTable :cols="cols" caption="Blocks">
    <tr v-for="b in rows" :key="b.height" class="row-link" @click="rowGo($event, '#/block/' + b.height)">
      <td><a :href="'#/block/' + b.height" class="link mono">#{{ b.height }}</a></td>
      <td><HashCell :hex="b.block_hash" label="block hash" :a="10" :b="compact ? 0 : 6" dim /></td>
      <td class="num"><span :class="b.msgs ? 'mono' : 'mono dim'">{{ b.msgs }}</span></td>
      <td v-if="!compact" class="hide-sm"><HashCell :hex="b.state_root" label="state root" :a="10" :b="6" dim /></td>
      <td class="num hide-xs"><span class="mono muted">{{ int(b.zc_tip) }}</span></td>
    </tr>
  </NetTable>
</template>
