<!-- Block list: the first page follows the tip; older pages are immutable. -->
<script setup>
import { ref, watch } from 'vue';
import { int } from '../util.js';
import { fetchJSON } from './store.js';
import PageHead from './PageHead.vue';
import NetCard from './NetCard.vue';
import NetIcon from './NetIcon.vue';
import BlocksTable from './BlocksTable.vue';
import Empty from './Empty.vue';
import Skeleton from './Skeleton.vue';
const PAGE = 25;
const p = defineProps({ s: { type: Object, required: true }, params: { type: Object, required: true } });
const before = /^\d+$/.test(p.params.before || '') ? parseInt(p.params.before, 10) : null;
const data = ref(null);   // { rows, top, bottom, height, newer, older } | { error }
let lastTip = -1;
let seq = 0;
function load() {
  const my = ++seq;
  fetchJSON('/block-list?limit=' + PAGE + (before !== null ? '&before=' + before : '')).then((j) => {
    if (my !== seq) return;
    const rows = j.blocks || [];
    const top = rows.length ? rows[0].height : 0;
    const bottom = rows.length ? rows[rows.length - 1].height : 0;
    const newer = before === null || top >= j.height ? null : '#/blocks' + (top + PAGE + 1 > j.height ? '' : '?before=' + (top + PAGE + 1));
    const older = bottom > 1 ? '#/blocks?before=' + bottom : null;
    data.value = { rows, top, bottom, height: j.height, newer, older };
  }, (e) => { if (my === seq) data.value = { error: String(e.message || e) }; });
}
watch(() => p.s.height, (h) => { if (lastTip < 0 || (before === null && h !== lastTip)) { lastTip = h; load(); } }, { immediate: true });
</script>
<template>
  <div>
    <PageHead title="Blocks" sub="Certified devnet blocks. Each is signed by at least ⌈2n/3⌉ validators with hybrid Ed25519 + ML-DSA-87 signatures." />
    <div>
      <NetCard v-if="!data"><Skeleton :lines="8" /></NetCard>
      <NetCard v-else-if="data.error"><Empty icon="info" title="Could not load blocks" :text="data.error" /></NetCard>
      <NetCard v-else>
        <div>
          <BlocksTable v-if="data.rows.length" :rows="data.rows" />
          <Empty v-else icon="cube" title="No blocks yet" />
          <div class="pager">
            <span>{{ data.rows.length ? 'Blocks ' + int(data.bottom) + '–' + int(data.top) + ' of ' + int(data.height) : 'No blocks' }}</span>
            <div class="pager-btns">
              <a :href="data.newer || '#/blocks'" class="btn" :aria-disabled="data.newer ? undefined : 'true'" :tabindex="data.newer ? undefined : '-1'"><NetIcon name="left" />Newer</a>
              <a :href="data.older || '#/blocks'" class="btn" :aria-disabled="data.older ? undefined : 'true'" :tabindex="data.older ? undefined : '-1'">Older<NetIcon name="right" /></a>
            </div>
          </div>
        </div>
      </NetCard>
    </div>
  </div>
</template>
