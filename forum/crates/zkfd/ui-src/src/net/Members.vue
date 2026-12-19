<script setup>
import { computed } from 'vue';
import { reveal, shortN, plural } from '../util.js';
import { rowGo } from './rows.js';
import { memberUi } from './memberUi.js';
import PageHead from './PageHead.vue';
import NetCard from './NetCard.vue';
import NetTable from './NetTable.vue';
import HashCell from './HashCell.vue';
import Identicon from '../components/Identicon.vue';
import RoleBadges from './RoleBadges.vue';
import Empty from './Empty.vue';
const p = defineProps({ s: { type: Object, required: true }, m: { type: Object, required: true } });

function matchMember(r, q) {
  if (!q) return true;
  q = q.toLowerCase();
  if (r.nick !== null && r.nick.toLowerCase().indexOf(q) === 0) return true;
  return /^[0-9a-f]+$/.test(q) && r.id.indexOf(q) === 0;
}
const rows = computed(() => {
  const list = p.m.people.filter((r) => matchMember(r, memberUi.filter.trim()));
  const { key, dir } = memberUi.sort;
  const val = (r) => {
    if (key === 'nick') return r.nick === null ? '￿' + r.id : r.nick.toLowerCase();
    if (key === 'authored') return r.authored.length;
    if (key === 'ballots') return r.ballots.length;
    return r.registered === null ? Infinity : r.registered;
  };
  return list.sort((a, b) => { const x = val(a), y = val(b); return (x < y ? -1 : x > y ? 1 : (a.id < b.id ? -1 : 1)) * dir; });
});
const count = computed(() => (rows.value.length === p.m.people.length ? plural(rows.value.length, 'member') : rows.value.length + ' of ' + p.m.people.length));
function onSort(k) { memberUi.sort = memberUi.sort.key === k ? { key: k, dir: -memberUi.sort.dir } : { key: k, dir: k === 'nick' || k === 'registered' ? 1 : -1 }; }
const cols = [{ label: 'Member', sort: 'nick' }, { label: 'ID', cls: 'hide-sm' }, { label: 'Registered', sort: 'registered', cls: 'num' },
  { label: 'Proposals', sort: 'authored', cls: 'num' }, { label: 'Open ballots', sort: 'ballots', cls: 'num hide-xs' }, { label: 'Role', cls: 'hide-sm' }];
</script>
<template>
  <div>
    <PageHead title="Members" sub="Identities are hybrid Ed25519 + ML-DSA-87 keys. One nick = one vote.">
      <template #extra><div><span class="muted">{{ count }}</span></div></template>
    </PageHead>
    <div class="toolbar"><input v-model="memberUi.filter" class="field" type="search" placeholder="Filter by nick or ID prefix" aria-label="Filter members by nick or ID prefix" autocomplete="off" spellcheck="false"></div>
    <div>
      <NetCard>
        <NetTable v-if="rows.length" :cols="cols" caption="Members" :sort="memberUi.sort" @sort="onSort">
          <tr v-for="r in rows" :key="r.id" class="row-link" @click="rowGo($event, '#/member/' + r.id)">
            <td><div class="cell"><Identicon :id="r.id" /><a :href="'#/member/' + r.id" :class="r.nick !== null ? 'link' : 'link mono'">{{ r.nick !== null ? reveal(r.nick) : shortN(r.id, 8, 4) }}</a></div></td>
            <td class="hide-sm"><HashCell :hex="r.id" label="member ID" :a="10" :b="4" dim /></td>
            <td class="num"><span class="mono">{{ r.registered === null ? '—' : r.registered === 0 ? 'genesis' : '@' + r.registered }}</span></td>
            <td class="num"><span class="mono">{{ r.authored.length }}</span></td>
            <td class="num hide-xs"><span class="mono">{{ r.ballots.length }}</span></td>
            <td class="hide-sm"><div class="cell"><RoleBadges :r="r" fallback /></div></td>
          </tr>
        </NetTable>
        <Empty v-else icon="search" title="No members match" text="Search by nick prefix (case-insensitive) or a hex ID prefix." />
        <template #foot><strong>Open ballots</strong> counts proposals not yet tallied on which the member’s nick has a ballot. Participation is public on the chain until the tally; <strong>the choice is secret</strong> and is never shown. Ballots are deleted from the state at the tally.</template>
      </NetCard>
      <NetCard v-if="m.nodes.length" id="members-nodes" cls="mt" :title="'Validator nodes · ' + m.nodes.length">
        <p class="muted pad">Not people: the nodes that sign the forum chain's blocks and hold the sealed arbiter pieces. On this
          network all of them run on one server, under one operator (see SECURITY.md, §1).</p>
        <ul class="nodes pad">
          <li v-for="r in m.nodes" :key="r.id"><Identicon :id="r.id" /><a :href="'#/member/' + r.id" class="link mono">seat {{ r.seat }} · {{ shortN(r.id, 8, 4) }}</a></li>
        </ul>
      </NetCard>
    </div>
  </div>
</template>
<style scoped>
.mt { margin-top: 16px; }
.pad { padding: 0 16px; }
.nodes { list-style: none; margin: 10px 0 16px; display: grid; gap: 8px; }
.nodes li { display: flex; align-items: center; gap: 10px; }
</style>
