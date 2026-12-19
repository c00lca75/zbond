<!-- Network (read-only, from the local node through ZBOND; unverified). Every page carries the provenance note. -->
<script setup>
import { computed, watch, onMounted, onBeforeUnmount, ref } from 'vue';
import { st, go, navView } from '../store.js';
import { S, M, net, nodeAddr, nodeUrl, setActive } from '../net/store.js';
import Icon from '../components/Icon.vue';
import PageHead from '../net/PageHead.vue';
import NetCard from '../net/NetCard.vue';
import Empty from '../net/Empty.vue';
import Skeleton from '../net/Skeleton.vue';
import Overview from '../net/Overview.vue';
import Proposals from '../net/Proposals.vue';
import Proposal from '../net/Proposal.vue';
import Members from '../net/Members.vue';
import Member from '../net/Member.vue';
import Treasury from '../net/Treasury.vue';
import Arbiters from '../net/Arbiters.vue';
import Blocks from '../net/Blocks.vue';
import Block from '../net/Block.vue';

const VIEWS = { overview: Overview, proposals: Proposals, proposal: Proposal, members: Members, member: Member, treasury: Treasury, arbiters: Arbiters, blocks: Blocks, block: Block };
const TITLES = { overview: 'Overview', proposals: 'Proposals', proposal: 'Proposal', members: 'Members', member: 'Member', treasury: 'Treasury', arbiters: 'Arbiters', blocks: 'Blocks', block: 'Block' };
const TABS = [['overview', 'Overview'], ['proposals', 'Proposals'], ['members', 'Members'], ['treasury', 'Treasury'], ['arbiters', 'Arbiters'], ['blocks', 'Blocks']];
const comp = computed(() => VIEWS[st.route.name]);
const props = computed(() => {
  const n = st.route.name;
  const p = { s: S.value };
  if (!['blocks', 'block'].includes(n)) p.m = M.value;
  if (['proposals', 'proposal', 'member', 'arbiters', 'blocks', 'block'].includes(n)) p.params = st.route.params;
  return p;
});
const section = ref(null);
watch(() => st.route.name, () => { if (section.value) section.value.scrollTop = 0; });
watch(() => st.route.key, () => { document.title = TITLES[st.route.name] + ' · ZBOND'; setActive(true); }, { immediate: true });
onMounted(() => setActive(true));
onBeforeUnmount(() => setActive(false));
</script>
<template>
  <section id="view-net" ref="section" class="view view-page net" aria-label="Network">
    <nav class="net-tabs" aria-label="Network sections">
      <button v-for="t in TABS" :key="t[0]" type="button" class="net-tab" :data-view="t[0]" :aria-current="navView === t[0] ? 'page' : undefined" @click="go(t[0])">{{ t[1] }}</button>
    </nav>
    <div class="net-page">
      <div class="net-prov" role="note">
        <Icon name="info" />
        <span>Data from node <span id="net-prov-node" class="mono">{{ nodeAddr || 'none' }}</span>, <strong>unverified</strong>; verify with <code>zbond-verify</code>.
          The node can lie: ZBOND only forwards read-only requests and shows its answers as text.</span>
      </div>
      <div id="net-view">
        <template v-if="!nodeUrl">
          <PageHead title="Network" sub="Governance devnet, read through a local node." />
          <NetCard><div class="card-body">
            <Empty icon="cube" title="No node configured" text="ZBOND was started without --node, so there is nothing to show here. Chats work without a node." />
            <div class="cmd"><code>zbondd --home ~/.zbond --relay ~/.zbond-relay --node http://127.0.0.1:7650</code></div>
          </div></NetCard>
        </template>
        <component :is="comp" v-else-if="S" :key="st.route.key" v-bind="props" />
        <template v-else-if="net.err">
          <PageHead :title="TITLES[st.route.name] || 'Network'" />
          <NetCard><Empty icon="info" title="The node does not answer" :text="net.err + '. Retrying.'" /></NetCard>
        </template>
        <template v-else>
          <div class="page-head"><div><span class="sk sk-big sk-w30"></span><span class="sk sk-line sk-w50"></span></div></div>
          <div class="kpis"><div v-for="i in 6" :key="i" class="kpi"><span class="sk sk-line sk-w50"></span><span class="sk sk-big"></span></div></div>
          <div class="grid grid-2"><NetCard title=" "><Skeleton :lines="6" /></NetCard><NetCard title=" "><Skeleton :lines="6" /></NetCard></div>
          <p class="sr-only" role="status">Loading</p>
        </template>
      </div>
    </div>
  </section>
</template>
