<!-- One box, three sources, each labelled: the network (members, proposals, blocks — from the node, unverified), the
     deal directory (chat keys, signatures verified by ZBOND) and my deals (local). A nick in two sources is shown twice,
     under each source: governance and chat identities are different keys and are never merged here. -->
<script setup>
import { ref, reactive, computed, nextTick } from 'vue';
import { api } from '../api.js';
import { st, go, select } from '../store.js';
import { searchGroups, lookupBlocks, refreshIfStale } from '../net/store.js';
import { short, personName } from '../util.js';
import Icon from './Icon.vue';
import Avatar from './Avatar.vue';
import Identicon from './Identicon.vue';
import NetIcon from '../net/NetIcon.vue';

const q = ref('');
const focused = ref(false);
const active = ref(-1);
const input = ref(null);
const box = ref(null);
const gs = reactive({ dir: null, dirQ: null, dirBusy: false, seq: 0 });
let timer = null;
let lastQ = '';

const groups = computed(() => {
  const raw = q.value.trim();
  const lq = raw.toLowerCase().replace(/^@/, '');
  const out = [...searchGroups(raw)];
  if (gs.dir && gs.dirQ === lq && !gs.dir.error) {
    const items = gs.dir.results.slice(0, 6).map((x) => ({
      run: () => { location.hash = '#/search?q=' + encodeURIComponent(x.nick); },
      glyph: { kind: 'avatar', text: x.nick }, title: '@' + x.nick + (x.conflict.length ? ' · nick conflict' : ''),
      sub: 'chat key ' + short(x.id) + ' · ' + x.fp, kind: x.me ? 'You' : 'Chat key',
    }));
    if (items.length) out.push(['Deal directory · chat keys, verified by ZBOND', items]);
  }
  const isHex = /^[0-9a-f]{6,64}$/.test(lq);
  const mine = st.deals.filter((d) => lq && ((d.title || '').toLowerCase().includes(lq) || (d.peer_nick && d.peer_nick.startsWith(lq))
    || (isHex && (d.deal.startsWith(lq) || d.peer.startsWith(lq))))).slice(0, 5).map((d) => ({
    run: () => { go('deals'); select(d.deal); },
    glyph: { kind: 'avatar', text: d.title }, title: d.title || 'New deal', sub: personName(d.peer_nick, d.peer) + ' · you are the ' + d.role, kind: 'Chat',
  }));
  if (mine.length) out.push(['My deals', mine]);
  return out;
});
const flat = computed(() => groups.value.flatMap((g) => g[1]));
const rows = computed(() => {
  const out = [];
  let idx = 0;
  for (const [label, items] of groups.value) {
    out.push({ group: label });
    for (const it of items) out.push({ it, idx: idx++ });
  }
  return out;
});
const open = computed(() => focused.value && !!q.value.trim());
const emptyText = computed(() => {
  const raw = q.value.trim();
  const lq = raw.toLowerCase().replace(/^@/, '');
  if (gs.dir && gs.dirQ === lq && gs.dir.error) return 'Search failed: ' + gs.dir.error;
  return gs.dirBusy || gs.dirQ !== lq ? 'Searching…' : 'No matches for “' + raw + '”. Try a nick, a hex ID prefix (6+), a proposal, a block height or hash.';
});

function keepActive() {
  const raw = q.value.trim();
  const n = flat.value.length;
  active.value = n ? (raw === lastQ && active.value >= 0 ? Math.min(active.value, n - 1) : 0) : -1;
  lastQ = raw;
}

function setActive(i) {
  active.value = i;
  nextTick(() => { const n = box.value && box.value.querySelector('#gq-opt-' + i); if (n) n.scrollIntoView({ block: 'nearest' }); });
}

function onInput() {
  keepActive();
  refreshIfStale();
  lookupBlocks(q.value);
  clearTimeout(timer);
  const lq = q.value.trim().toLowerCase().replace(/^@/, '');
  if (!lq || (lq === gs.dirQ && !(gs.dir && gs.dir.error))) return;
  const my = ++gs.seq;
  gs.dirBusy = true;
  timer = setTimeout(async () => {
    try {
      const r = await api('GET', '/api/search?q=' + encodeURIComponent(lq));
      if (my !== gs.seq) return;
      gs.dir = r;
      gs.dirQ = lq;
    } catch (e) {
      if (my !== gs.seq) return;
      gs.dir = { error: e.message, results: [] };
      gs.dirQ = lq;
    }
    gs.dirBusy = false;
  }, 180);
}

function close() { active.value = -1; lastQ = ''; }

function pick(i) {
  const x = flat.value[i];
  if (!x) return;
  q.value = '';
  close();
  input.value.blur();
  if (x.href) location.hash = x.href; else x.run();
}

function onKey(ev) {
  const n = flat.value.length;
  if (ev.key === 'ArrowDown' && n) { ev.preventDefault(); setActive((active.value + 1) % n); }
  else if (ev.key === 'ArrowUp' && n) { ev.preventDefault(); setActive((active.value - 1 + n) % n); }
  else if (ev.key === 'Enter') { ev.preventDefault(); if (n) pick(active.value >= 0 ? active.value : 0); }
  else if (ev.key === 'Escape') { ev.preventDefault(); if (q.value) { q.value = ''; close(); } else input.value.blur(); }
}
function onFocus() { focused.value = true; refreshIfStale(); keepActive(); }
function onBlur() { setTimeout(() => { focused.value = false; close(); }, 0); }
// Results arriving later (directory, status, block lookup) keep the selection in range.
const activeIdx = computed(() => (active.value >= flat.value.length ? (flat.value.length ? 0 : -1) : active.value));
</script>

<template>
  <div id="gsearch" class="gsearch">
    <Icon name="search" />
    <input id="gq" ref="input" v-model="q" type="search" autocomplete="off" spellcheck="false" maxlength="64" enterkeyhint="search"
           placeholder="Search people or deals"
           role="combobox" :aria-expanded="open ? 'true' : 'false'" aria-controls="gq-results" aria-autocomplete="list"
           :aria-activedescendant="open && activeIdx >= 0 ? 'gq-opt-' + activeIdx : undefined"
           aria-label="Search the network (members, proposals, blocks), the deal directory and my deals"
           @input="onInput" @focus="onFocus" @blur="onBlur" @keydown="onKey">
    <kbd class="kbd" aria-hidden="true">/</kbd>
    <div id="gq-results" ref="box" class="results" role="listbox" aria-label="Search results" :hidden="!open">
      <template v-if="open">
        <template v-for="(r, k) in rows" :key="k">
          <div v-if="r.group" class="r-group">{{ r.group }}</div>
          <div v-else :id="'gq-opt-' + r.idx" :class="{ 'r-item': true, active: r.idx === activeIdx }" role="option" :aria-selected="r.idx === activeIdx ? 'true' : 'false'"
               @mousedown.prevent="pick(r.idx)" @mousemove="activeIdx !== r.idx && setActive(r.idx)">
            <Identicon v-if="r.it.glyph.kind === 'ident'" :id="r.it.glyph.id" />
            <span v-else-if="r.it.glyph.kind === 'icon'" class="r-glyph"><NetIcon :name="r.it.glyph.name" /></span>
            <span v-else-if="r.it.glyph.kind === 'text'" class="r-glyph">{{ r.it.glyph.text }}</span>
            <Avatar v-else :text="r.it.glyph.text" cls="av-sm" />
            <div class="r-main"><span class="r-title">{{ r.it.title }}</span><span class="r-sub mono">{{ r.it.sub }}</span></div>
            <span class="r-kind">{{ r.it.kind }}</span>
          </div>
        </template>
        <div v-if="!flat.length" class="r-empty">{{ emptyText }}</div>
        <div class="r-foot" aria-hidden="true"><span><kbd class="key">↑↓</kbd>navigate</span><span><kbd class="key">↵</kbd>open</span><span><kbd class="key">esc</kbd>close</span></div>
      </template>
    </div>
  </div>
</template>
