<!-- One block: loaded once; reloaded while it is at the tip (its "Next" link appears with the next block). -->
<script setup>
import { ref, computed, watch } from 'vue';
import { int, shortN, plural } from '../util.js';
import { fetchJSON } from './store.js';
import PageHead from './PageHead.vue';
import NetCard from './NetCard.vue';
import NetTable from './NetTable.vue';
import NetIcon from './NetIcon.vue';
import HashCell from './HashCell.vue';
import MemberLink from './MemberLink.vue';
import Empty from './Empty.vue';
import Skeleton from './Skeleton.vue';
const p = defineProps({ s: { type: Object, required: true }, params: { type: Object, required: true } });
const h = /^\d+$/.test(p.params.h || '') ? parseInt(p.params.h, 10) : NaN;
const b = ref(null);
const err = ref(null);
let loaded = false, loading = false, seenTip = -1;
function load() {
  if (loading || isNaN(h)) return;
  loading = true;
  fetchJSON('/block?h=' + h).then((x) => { loaded = true; loading = false; err.value = null; b.value = x; }, (e) => { loading = false; err.value = String(e.message || e); });
}
watch(() => p.s.height, (tip) => {
  if (isNaN(h) || seenTip === tip) return;
  seenTip = tip;
  if (!loaded || h >= tip - 1) load();
}, { immediate: true });
const prevH = computed(() => (b.value.height > 1 ? b.value.height - 1 : null));
const nextH = computed(() => (b.value.height < b.value.tip ? b.value.height + 1 : null));
const kinds = computed(() => {
  const k = {};
  (b.value.messages || []).forEach((x) => { k[x.type_name] = (k[x.type_name] || 0) + 1; });
  return Object.keys(k).sort().map((n) => n + (k[n] > 1 ? ' ×' + k[n] : ''));
});
const msgs = computed(() => b.value.messages || []);
const withheld = computed(() => msgs.value.some((x) => x.author_withheld));
const cols = [{ label: '#', cls: 'num' }, { label: 'Type' }, { label: 'Message ID', cls: 'hide-sm' }, { label: 'Author' }, { label: 'Proposal', cls: 'hide-xs' }, { label: 'Bytes', cls: 'num hide-sm' }];
</script>
<template>
  <div v-if="isNaN(h)">
    <PageHead title="Block not found"><template #crumbs><a href="#/blocks">Blocks</a></template></PageHead>
    <NetCard><Empty icon="cube" title="Invalid block height" /></NetCard>
  </div>
  <div v-else-if="err && !b">
    <PageHead :title="'Block #' + h"><template #crumbs><a href="#/blocks">Blocks</a></template></PageHead>
    <NetCard><Empty icon="cube" title="Block not found" :text="err" /></NetCard>
  </div>
  <div v-else-if="!b"><div><PageHead :title="'Block #' + h" /><NetCard><Skeleton :lines="8" /></NetCard></div></div>
  <div v-else>
    <PageHead :title="'Block #' + int(b.height)">
      <template #crumbs><a href="#/blocks">Blocks</a><span class="sep-dot">/</span><span class="mono">#{{ b.height }}</span></template>
      <template #sub><HashCell :hex="b.block_hash" label="block hash" :a="12" :b="6" dim /></template>
      <template #extra>
        <div class="pager-btns">
          <a :href="prevH ? '#/block/' + prevH : '#/blocks'" class="btn" :aria-disabled="prevH ? undefined : 'true'" :tabindex="prevH ? undefined : '-1'"><NetIcon name="left" />Previous</a>
          <a :href="nextH ? '#/block/' + nextH : '#/blocks'" class="btn" :aria-disabled="nextH ? undefined : 'true'" :tabindex="nextH ? undefined : '-1'">Next<NetIcon name="right" /></a>
        </div>
      </template>
    </PageHead>
    <div class="grid grid-side">
      <div class="stack">
        <NetCard title="Messages" :aside="plural(msgs.length, 'message')" :foot="withheld ? 'Ballot messages are listed without their author here: participation is public on the chain only until the tally, and the choice is always secret.' : ''">
          <NetTable v-if="msgs.length" :cols="cols" caption="Messages">
            <tr v-for="x in msgs" :key="x.index">
              <td class="num"><span class="mono dim">{{ x.index }}</span></td>
              <td><span class="cell"><span>{{ x.type_name }}</span><span v-if="x.type_hex" class="mono dim">{{ x.type_hex }}</span></span></td>
              <td class="hide-sm"><HashCell v-if="x.msg_id" :hex="x.msg_id" label="message ID" :a="8" :b="4" dim /><span v-else class="dim">—</span></td>
              <td><MemberLink v-if="x.author" :id="x.author" /><span v-else class="dim">{{ x.author_withheld ? 'Not shown · ballot' : '—' }}</span></td>
              <td class="hide-xs"><a v-if="x.proposal" :href="'#/proposal/' + x.proposal" class="id-link mono">{{ shortN(x.proposal, 8, 0) }}</a><span v-else class="dim">—</span></td>
              <td class="num hide-sm"><span class="mono dim">{{ int(x.bytes) }}</span></td>
            </tr>
          </NetTable>
          <Empty v-else icon="cube" title="Empty block" text="No messages were included at this height." />
        </NetCard>
      </div>
      <div class="stack">
        <NetCard title="Summary">
          <div class="card-body flush">
            <dl class="kv">
              <dt>Height</dt><dd><span class="mono">{{ int(b.height) }}</span></dd>
              <dt>Block hash</dt><dd><HashCell :hex="b.block_hash" label="block hash" :a="12" :b="8" /></dd>
              <dt>Parent</dt><dd><HashCell v-if="prevH" :hex="b.prev" label="parent hash" :a="12" :b="8" :href="'#/block/' + prevH" /><HashCell v-else :hex="b.prev" label="parent (chain ID)" :a="12" :b="8" /></dd>
              <dt>State root</dt><dd><HashCell :hex="b.state_root" label="state root" :a="12" :b="8" /></dd>
              <dt>Messages root</dt><dd><HashCell :hex="b.msgs_root" label="messages root" :a="12" :b="8" dim /></dd>
              <dt>Zcash tip</dt><dd><span class="mono">{{ int(b.zc_tip) }}</span></dd>
              <dt>Zcash in / spent</dt><dd><span class="mono">{{ b.zc_in }} / {{ b.zc_spent }}</span></dd>
              <dt>Certificate</dt><dd><span class="cell"><span v-for="x in b.cert_seats || []" :key="x" class="badge">Seat #{{ x }}</span></span></dd>
              <dt>Message types</dt><dd><span v-if="kinds.length" class="cell"><span v-for="k in kinds" :key="k" class="badge">{{ k }}</span></span><span v-else class="dim">none</span></dd>
            </dl>
          </div>
        </NetCard>
      </div>
    </div>
  </div>
</template>
