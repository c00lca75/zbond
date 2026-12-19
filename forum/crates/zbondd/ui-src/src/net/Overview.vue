<script setup>
import { computed } from 'vue';
import { int, zec, plural, shortN } from '../util.js';
import PageHead from './PageHead.vue';
import NetCard from './NetCard.vue';
import Kpi from './Kpi.vue';
import HashCell from './HashCell.vue';
import ProposalRow from './ProposalRow.vue';
import BlocksTable from './BlocksTable.vue';
import Empty from './Empty.vue';
import VerifyCmd from './VerifyCmd.vue';
const p = defineProps({ s: { type: Object, required: true }, m: { type: Object, required: true } });
const t = computed(() => p.s.treasury || {});
const active = computed(() => p.m.props.filter((q) => q.cat === 'open' || q.cat === 'passed'));
const list = computed(() => (active.value.length ? active.value.slice(0, 6) : p.m.props.slice(0, 4)));
const blocks = computed(() => (p.s.recent_blocks || []).slice(0, 8));
const anchors = computed(() => p.s.anchors || []);
</script>
<template>
  <div>
    <PageHead title="Overview">
      <template #sub><span>{{ String(s.network) }}</span><span class="sep-dot">·</span><HashCell :hex="s.chain_id" label="chain ID" :a="8" :b="4" dim /><span class="sep-dot">·</span><span class="muted">{{ s.role }}</span></template>
    </PageHead>
    <div class="kpis">
      <Kpi label="Height" :value="int(s.height)" :sub="'hash ' + shortN(s.block_hash, 8, 0)" :href="'#/block/' + s.height" />
      <Kpi label="Zcash tip" :value="int(s.zc_tip)" :sub="'mock chain at ' + int(s.mock_zc_tip)" />
      <Kpi label="Treasury" :value="zec(t.balance, false)" unit="ZEC" :sub="plural(t.outputs || 0, 'output') + ' in view'" href="#/treasury" />
      <Kpi label="Members" :value="int(m.people.length)" :sub="plural(m.named, 'nick') + ' registered'" href="#/members" />
      <Kpi label="Open proposals" :value="int(m.openProps.length)" :sub="int(m.cats.all) + ' total'" href="#/proposals?f=open" />
      <Kpi label="Payouts executed" :value="int(m.executed.length)" :sub="zec(m.paid) + ' paid'" href="#/treasury" />
    </div>
    <div class="grid grid-2">
      <div class="stack">
        <NetCard :title="active.length ? 'Active proposals' : 'Recent proposals'">
          <template #aside><a href="#/proposals">View all →</a></template>
          <div v-if="list.length" class="list"><ProposalRow v-for="q in list" :key="q.p.id" :q="q" /></div>
          <Empty v-else icon="doc" title="No proposals yet" text="Anyone with a nick can propose a BudgetSpend. It appears here as soon as it is in a block." />
        </NetCard>
        <NetCard title="Verify it yourself">
          <div class="card-body">
            <p class="prose">Do not trust this page. <strong>zbond-verify</strong> recomputes every result from genesis and the public block log, and checks treasury payouts against your own Zcash scan.</p>
            <div class="section"><VerifyCmd /></div>
            <ul class="steps">
              <li>Certificates, hybrid Ed25519 + ML-DSA-87 signatures, state transition and roots</li>
              <li>Zcash header fields against the treasury scan; payouts against exec_ref</li>
              <li>{{ anchors.length ? plural(anchors.length, 'Zcash anchor') + ', last at height ' + anchors[anchors.length - 1].height : 'Zcash anchors every 30 blocks' }}</li>
            </ul>
          </div>
        </NetCard>
        <NetCard title="Privacy">
          <div class="card-body">
            <p class="prose"><strong>Choices are never shown. </strong>Encrypted ballots are exponential ElGamal ciphertexts with 0-or-1 proofs; the tally committee decrypts only the homomorphic sum with DLEQ-proved shares.</p>
            <p class="prose">That a nick cast a ballot is public on the chain until the tally; this explorer shows only that, never the choice.</p>
          </div>
        </NetCard>
      </div>
      <div class="stack">
        <NetCard title="Latest blocks">
          <template #aside><a href="#/blocks">View all →</a></template>
          <BlocksTable v-if="blocks.length" :rows="blocks" compact />
          <Empty v-else icon="cube" title="No blocks yet" />
        </NetCard>
      </div>
    </div>
  </div>
</template>
