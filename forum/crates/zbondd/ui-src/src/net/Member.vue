<script setup>
import { computed, ref } from 'vue';
import { api } from '../api.js';
import { reveal, shortN, zec, int, plural, pct } from '../util.js';
import { bondState, statusChip } from './model.js';
import { rowGo } from './rows.js';
import PageHead from './PageHead.vue';
import NetCard from './NetCard.vue';
import NetTable from './NetTable.vue';
import NetIcon from './NetIcon.vue';
import HashCell from './HashCell.vue';
import CopyBtn from './CopyBtn.vue';
import Chip from './Chip.vue';
import Empty from './Empty.vue';
import RoleBadges from './RoleBadges.vue';
import MessageCard from './MessageCard.vue';
import Identicon from '../components/Identicon.vue';
const p = defineProps({ s: { type: Object, required: true }, m: { type: Object, required: true }, params: { type: Object, required: true } });
const r = computed(() => p.m.byId[p.params.id] || null);
const name = computed(() => (r.value.nick !== null ? reveal(r.value.nick) : 'Unnamed identity'));
const authored = computed(() => r.value.authored);
const openN = computed(() => p.m.openProps.length);
const cast = computed(() => r.value.ballots.filter((pid) => p.m.byPid[pid] && p.m.byPid[pid].p.result === 0).length);
const bonds = computed(() => authored.value.reduce((a, q) => a + q.p.bond, 0));
const passedN = computed(() => authored.value.filter((q) => q.p.result === 1).length);
const fpGroups = computed(() => { const g = []; const h = r.value.edPk || ''; for (let i = 0; i < 32 && i < h.length; i += 4) g.push(h.slice(i, i + 4)); return g; });
const stats = computed(() => {
  const a = authored.value, rr = r.value;
  return [
    { label: 'Proposals passed', value: passedN.value + ' / ' + a.length, sub: a.length ? pct(rr.passed, a.length) + '% of authored' : 'none authored', ratio: a.length ? pct(rr.passed, a.length) : 0 },
    { label: 'Participation', value: openN.value ? cast.value + ' / ' + openN.value : '—', sub: openN.value ? pct(cast.value, openN.value) + '% of open proposals' : 'no open proposals', ratio: openN.value ? pct(cast.value, openN.value) : undefined },
    { label: 'Member since', value: rr.registered === null ? '—' : rr.registered === 0 ? 'Genesis' : 'Block ' + int(rr.registered), sub: rr.nameSince !== null && rr.nameSince !== undefined ? 'nick since block ' + int(rr.nameSince) : 'no nick' },
    { label: 'Bonds posted', value: zec(bonds.value), sub: plural(a.length, 'proposal') },
  ];
});
const has = (v) => v !== null && v !== undefined;

// Deal-directory lookup for the same nick (a different key: never assumed to be the same person).
const dir = ref({ state: 'idle' });
function lookup() {
  const rr = r.value;
  if (rr.nick === null) { dir.value = { state: 'nonick' }; return; }
  const nick = rr.nick.toLowerCase();
  dir.value = { state: 'loading', nick, results: [], invalid: 0 };
  api('GET', '/api/search?q=' + encodeURIComponent(nick)).then((j) => {
    if (dir.value.nick !== nick) return;
    dir.value = { state: 'done', nick, results: (j.results || []).filter((x) => x.nick === nick), invalid: (j.invalid || []).filter((x) => x.nick === nick).length };
  }, (e) => { dir.value = { state: 'error', nick, error: String(e.message || e) }; });
}
</script>
<template>
  <div v-if="!r">
    <PageHead title="Member not found"><template #crumbs><a href="#/members">Members</a></template></PageHead>
    <NetCard><Empty icon="user" title="No identity with this ID" :text="shortN(params.id, 16, 8)" /></NetCard>
  </div>
  <div v-else>
    <nav class="crumbs" aria-label="Breadcrumb"><a href="#/members">Members</a><span class="sep-dot">/</span><span>{{ name }}</span></nav>
    <div class="profile-head">
      <Identicon :id="r.id" size="lg" />
      <div class="profile-meta">
        <h1 class="page-title">{{ r.nick !== null ? '@' + name : name }}</h1>
        <div class="page-sub"><HashCell :hex="r.id" label="identity ID" :a="12" :b="6" dim /><RoleBadges :r="r" /></div>
      </div>
      <button type="button" class="btn btn-primary msg-btn" @click="lookup"><NetIcon name="chat" /><span>Message / start deal</span></button>
    </div>
    <div class="grid grid-side">
      <div class="stack">
        <NetCard title="Public track record">
          <div class="big-stats">
            <div v-for="b in stats" :key="b.label" class="big-stat">
              <div class="kpi-label">{{ b.label }}</div><div class="kpi-value">{{ b.value }}</div><div v-if="b.sub" class="kpi-sub">{{ b.sub }}</div>
              <div v-if="b.ratio !== undefined" class="ratio"><div :class="'fill w' + b.ratio"></div></div>
            </div>
          </div>
          <template #foot><strong>Computed from the public log; anyone can recompute with zbond-verify. </strong>This is not a consensus REP score. Participation counts only proposals not yet tallied, because ballots leave the state at the tally.</template>
        </NetCard>
        <NetCard title="Proposals authored" :aside="plural(authored.length, 'proposal')">
          <NetTable v-if="authored.length" :cols="[{ label: 'Proposal' }, { label: 'Amount', cls: 'num' }, { label: 'Bond', cls: 'num hide-xs' }, { label: 'Outcome' }]" caption="Proposals authored">
            <tr v-for="q in authored" :key="q.p.id" class="row-link" @click="rowGo($event, '#/proposal/' + q.p.id)">
              <td><a :href="'#/proposal/' + q.p.id" class="title-cell">{{ reveal(q.p.title) || '(untitled proposal)' }}</a></td>
              <td class="num"><span class="mono">{{ zec(q.p.amount) }}</span></td>
              <td class="num hide-xs"><span class="mono muted">{{ zec(q.p.bond, false) }} · {{ bondState(q.p) }}</span></td>
              <td><Chip :c="statusChip(q)" /></td>
            </tr>
          </NetTable>
          <Empty v-else icon="doc" title="No proposals authored" />
        </NetCard>
        <NetCard title="Participation">
          <ul v-if="m.openProps.length" class="list">
            <li v-for="q in m.openProps" :key="q.p.id" class="list-row">
              <div class="list-main"><a :href="'#/proposal/' + q.p.id" class="list-title">{{ reveal(q.p.title) || '(untitled proposal)' }}</a><span class="list-sub">until @{{ q.p.reveal_end }}</span></div>
              <span :class="r.ballots.indexOf(q.p.id) >= 0 ? 'chip' : 'chip chip-muted'">{{ r.ballots.indexOf(q.p.id) >= 0 ? 'Ballot cast' : 'No ballot' }}</span>
            </li>
          </ul>
          <Empty v-else icon="lock" title="No open proposals" text="Participation is public only while a proposal is open." />
          <template #foot><strong>Participation is public; the choice is secret. </strong>Only whether this nick has a ballot on an open proposal is shown, as published in /status.</template>
        </NetCard>
      </div>
      <div class="stack">
        <MessageCard :r="r" :dir="dir" @lookup="lookup" />
        <NetCard title="Identity">
          <div class="card-body flush">
            <dl class="kv">
              <dt>Identity ID</dt><dd><HashCell :hex="r.id" label="identity ID" :a="10" :b="8" /></dd>
              <dt>Ed25519 key</dt><dd><span class="copyable"><span class="fingerprint" :title="r.edPk"><span v-for="(g, i) in fpGroups" :key="i">{{ g }}</span></span><CopyBtn :value="r.edPk" label="Ed25519 public key" /></span></dd>
              <dt>ML-DSA-87 key</dt><dd><span class="muted">2,592 bytes, bound into the ID</span></dd>
              <dt>Nick</dt><dd><span v-if="r.nick !== null">@{{ reveal(r.nick) }}</span><span v-else class="dim">none</span></dd>
              <dt>Name key</dt><dd><HashCell v-if="r.nameKey" :hex="r.nameKey" label="name key" :a="8" :b="4" dim /><span v-else class="dim">—</span></dd>
              <dt>Registered</dt><dd><template v-if="r.registered === null">—</template><span v-else-if="r.registered === 0">Genesis</span><a v-else :href="'#/block/' + r.registered" class="link mono">#{{ r.registered }}</a></dd>
              <dt>Nick since</dt><dd><a v-if="has(r.nameSince)" :href="'#/block/' + r.nameSince" class="link mono">#{{ r.nameSince }}</a><span v-else class="dim">—</span></dd>
              <dt>Fee credit</dt><dd><span class="mono">{{ zec(r.balance) }}</span></dd>
            </dl>
          </div>
        </NetCard>
      </div>
    </div>
  </div>
</template>
