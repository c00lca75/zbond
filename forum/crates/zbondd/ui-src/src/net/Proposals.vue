<script setup>
import { computed } from 'vue';
import { reveal, shortN, zec } from '../util.js';
import { CAT_LABEL, statusChip } from './model.js';
import { rowGo } from './rows.js';
import PageHead from './PageHead.vue';
import NetCard from './NetCard.vue';
import NetTable from './NetTable.vue';
import MemberLink from './MemberLink.vue';
import MiniPhase from './MiniPhase.vue';
import Chip from './Chip.vue';
import Empty from './Empty.vue';
const p = defineProps({ s: { type: Object, required: true }, m: { type: Object, required: true }, params: { type: Object, required: true } });
const f = computed(() => (['open', 'passed', 'rejected', 'executed'].indexOf(p.params.f) >= 0 ? p.params.f : 'all'));
const list = computed(() => p.m.props.filter((q) => f.value === 'all' || q.cat === f.value));
const cols = [{ label: 'Proposal' }, { label: 'Author', cls: 'hide-sm' }, { label: 'Amount', cls: 'num' }, { label: 'Ballots', cls: 'num hide-xs' }, { label: 'Phase', cls: 'hide-sm' }, { label: 'Status' }];
</script>
<template>
  <div>
    <PageHead title="Proposals" sub="BudgetSpend proposals: bond, vote, threshold tally, validator confirms, FROST treasury payout." />
    <div class="toolbar">
      <nav class="seg" aria-label="Filter proposals">
        <a v-for="k in ['all', 'open', 'passed', 'rejected', 'executed']" :key="k" :href="'#/proposals' + (k === 'all' ? '' : '?f=' + k)" :aria-current="k === f ? 'page' : undefined">{{ k === 'all' ? 'All' : CAT_LABEL[k] }}<span class="seg-n mono">{{ String(m.cats[k]) }}</span></a>
      </nav>
    </div>
    <NetCard>
      <NetTable v-if="list.length" :cols="cols" caption="Proposals">
        <tr v-for="q in list" :key="q.p.id" class="row-link" @click="rowGo($event, '#/proposal/' + q.p.id)">
          <td><div><a :href="'#/proposal/' + q.p.id" class="title-cell">{{ reveal(q.p.title) || '(untitled proposal)' }}</a><span class="mono dim">{{ shortN(q.p.id, 10, 4) }}</span></div></td>
          <td class="hide-sm"><MemberLink :id="q.p.author" /></td>
          <td class="num"><span class="mono">{{ zec(q.p.amount) }}</span></td>
          <td class="num hide-xs"><span class="mono">{{ q.p.commits }} / {{ q.p.eligible }}</span></td>
          <td class="hide-sm"><MiniPhase :ph="q.ph" /></td>
          <td><Chip :c="statusChip(q)" /></td>
        </tr>
      </NetTable>
      <Empty v-else icon="doc" :title="f === 'all' ? 'No proposals yet' : 'No ' + CAT_LABEL[f].toLowerCase() + ' proposals'" :text="f === 'all' ? 'Proposals appear here once they are included in a block.' : 'Try another filter.'" />
    </NetCard>
  </div>
</template>
