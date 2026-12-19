<script setup>
import { computed } from 'vue';
import { reveal, shortN, zec, int, plural } from '../util.js';
import { payoutChip } from './model.js';
import { rowGo } from './rows.js';
import PageHead from './PageHead.vue';
import NetCard from './NetCard.vue';
import NetTable from './NetTable.vue';
import HashCell from './HashCell.vue';
import Kpi from './Kpi.vue';
import Chip from './Chip.vue';
import Empty from './Empty.vue';
import Note from './Note.vue';
const p = defineProps({ s: { type: Object, required: true }, m: { type: Object, required: true } });
const t = computed(() => p.s.treasury || {});
const inflows = computed(() => t.value.inflows || []);
const pend = computed(() => (p.s.pending || []).slice().sort((a, b) => b.not_before - a.not_before));
const KIND = { 'proposal bond': 'Proposal bond', 'ballot fee': 'Ballot fee', 'payout change': 'Payout change', deposit: 'Deposit', unclaimed: 'Unclaimed' };
const inCols = [{ label: 'Block' }, { label: 'Kind' }, { label: 'Value', cls: 'num' }, { label: 'Zcash txid', cls: 'hide-sm' }, { label: 'Zcash height', cls: 'num hide-xs' }, { label: 'State', cls: 'hide-xs' }];
const outCols = [{ label: 'Proposal' }, { label: 'Amount', cls: 'num' }, { label: 'Recipient', cls: 'hide-sm' }, { label: 'Confirms', cls: 'num hide-xs' }, { label: 'Zcash txid' }, { label: 'Status' }];
const title = (x) => { const q = p.m.byPid[x.proposal]; return q ? reveal(q.p.title) || '(untitled)' : shortN(x.proposal); };
const inAside = computed(() => ((t.value.inflow_count || 0) > inflows.value.length ? 'latest ' + inflows.value.length + ' of ' + t.value.inflow_count : plural(inflows.value.length, 'output')));
</script>
<template>
  <div>
    <PageHead title="Treasury" sub="Zcash treasury observed through its viewing key; spends need a FROST threshold of validator seats." />
    <div class="kpis k4">
      <Kpi label="Balance" :value="zec(t.balance, false)" unit="ZEC" :sub="plural(t.outputs || 0, 'output') + ' in the treasury view'" />
      <Kpi label="Member credit" :value="zec(t.liabilities, false)" unit="ZEC" sub="liabilities to fee payers" />
      <Kpi label="Reserved" :value="zec(t.reserved, false)" unit="ZEC" sub="approved, not yet paid" />
      <Kpi label="Spent this quarter" :value="zec(t.spent_q, false)" unit="ZEC" :sub="'quarter ' + int(t.quarter)" />
    </div>
    <NetCard title="Payouts" :aside="plural(pend.length, 'payout')">
      <NetTable v-if="pend.length" :cols="outCols" caption="Payouts">
        <tr v-for="x in pend" :key="x.proposal" class="row-link" @click="rowGo($event, '#/proposal/' + x.proposal)">
          <td><a :href="'#/proposal/' + x.proposal" class="title-cell">{{ title(x) }}</a></td>
          <td class="num"><span class="mono">{{ zec(x.amount) }}</span></td>
          <td class="hide-sm"><span class="mono muted">{{ reveal(shortN(x.to, 18, 6)) }}</span></td>
          <td class="num hide-xs"><span class="mono">{{ x.confirms.length }} / {{ s.confirm_need || 0 }}</span></td>
          <td><HashCell v-if="x.exec_ref" :hex="x.exec_ref.slice(0, 64)" label="Zcash txid" :a="8" :b="4" /><span v-else class="dim">—</span></td>
          <td><Chip :c="payoutChip(x)" /></td>
        </tr>
      </NetTable>
      <Empty v-else icon="vault" title="No payouts yet" text="A payout is created when a BudgetSpend proposal passes." />
    </NetCard>
    <NetCard title="Inflows" :aside="inAside">
      <NetTable v-if="inflows.length" :cols="inCols" caption="Treasury inflows">
        <tr v-for="(z, i) in inflows" :key="i">
          <td><a :href="'#/block/' + z.block" class="link mono">#{{ z.block }}</a></td>
          <td><span v-if="z.change_of" class="cell"><span class="badge">{{ KIND[z.kind] || z.kind }}</span><a :href="'#/proposal/' + z.change_of" class="id-link mono">{{ shortN(z.change_of, 6, 0) }}</a></span><span v-else class="badge">{{ KIND[z.kind] || z.kind }}</span></td>
          <td class="num"><span class="mono">{{ zec(z.value) }}</span></td>
          <td class="hide-sm"><HashCell :hex="z.txid" label="Zcash txid" :a="10" :b="4" dim /></td>
          <td class="num hide-xs"><span class="mono muted">{{ int(z.zc_height) }}</span></td>
          <td class="hide-xs"><span class="muted">{{ z.spent ? 'spent' : z.used ? 'applied' : 'unspent' }}</span></td>
        </tr>
      </NetTable>
      <Empty v-else icon="vault" title="No inflows yet" text="Bonds, ballot fees and deposits appear once the treasury scan reports them in a block header." />
    </NetCard>
    <div class="section"><Note icon="info"><strong>How matching works. </strong>The node scans the treasury with its viewing key and reports outputs in block headers (zc_in). A fee or bond is matched when a message names the output and its memo hash equals FeePay(chain, author, type, context, nonce). Payout change is matched by its Change memo. zbond-verify repeats this against your own scan.</Note></div>
  </div>
</template>
