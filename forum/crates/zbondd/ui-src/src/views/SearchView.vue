<!-- Deal-directory search: every record's signature is checked by ZBOND; failed records are shown, never hidden. -->
<script setup>
import { onMounted, ref } from 'vue';
import { st, runSearch, copy, openDealDialog } from '../store.js';
import { fmtDate } from '../util.js';
import Icon from '../components/Icon.vue';
import Avatar from '../components/Avatar.vue';
import Badge from '../components/Badge.vue';
import Btn from '../components/Btn.vue';
import Fingerprint from '../components/Fingerprint.vue';

const q = ref(null);
let timer = null;
function onInput() { clearTimeout(timer); timer = setTimeout(() => runSearch(st.search.input), 220); }
onMounted(() => q.value.focus());
const s = st.search;
const ident = (n, one, many) => n + ' ' + (n === 1 ? one : many);
</script>
<template>
  <section id="view-search" class="view view-page" aria-labelledby="search-h">
    <div class="page">
      <header class="page-head">
        <h1 id="search-h">Search</h1>
        <p class="sub">Find a counterparty by username or ID in the deal directory (chat keys, separate from governance identities). Every record's signature is checked by ZBOND before it is shown.</p>
      </header>
      <div class="search-box">
        <Icon name="search" />
        <label for="q" class="visually-hidden">Username or ID</label>
        <input id="q" ref="q" v-model="s.input" type="search" autocomplete="off" spellcheck="false" maxlength="64" placeholder="@username, or an ID (at least 8 hex characters)" @input="onInput">
      </div>
      <div id="search-out" class="search-out" aria-live="polite">
        <template v-if="s.loading && !s.data"><div v-for="i in 3" :key="i" class="skeleton sk-card"></div></template>
        <div v-else-if="s.data && s.data.error" class="alert" role="alert"><Icon name="warn" /><span>{{ s.data.error }}</span><Btn cls="btn btn-sm" label="Retry" @click="runSearch(s.q)" /></div>
        <template v-else-if="s.data">
          <div class="res-meta">
            <span class="tnum">{{ ident(s.data.results.length, 'verified result', 'verified results') }}</span><span class="sep"></span>
            <span>{{ s.data.query ? (s.data.id_search ? 'nick or ID prefix “' + s.data.query + '”' : 'nick prefix “' + s.data.query + '”') : 'whole directory' }}</span><span class="sep"></span>
            <span class="tnum">{{ s.data.total_records }} records checked</span>
          </div>
          <div v-if="!s.data.results.length && !s.data.invalid.length" class="search-empty">
            <Icon name="search" />
            <strong>{{ s.data.query ? 'Nothing found for “' + s.data.query + '”' : 'No one found' }}</strong>
            <span>{{ s.data.query && /^[0-9a-f]{1,7}$/.test(s.data.query) ? 'ID search needs at least 8 hex characters.' : 'Usernames are lowercase letters, digits and _. Ask your counterparty for their ID.' }}</span>
            <Btn cls="btn btn-sm" label="Search again" @click="runSearch(s.q)" />
          </div>
          <article v-for="x in s.data.results" :key="x.id" :class="{ res: true, conflict: x.conflict.length }">
            <Avatar :text="x.nick" :cls="x.me ? 'av-inv' : ''" />
            <div class="res-main">
              <div class="res-name"><strong>@{{ x.nick }}</strong><Badge text="Signature verified" cls="badge-quiet" icon="badge" /><Badge v-if="x.me" text="You" cls="badge-solid" /></div>
              <div v-if="s.data.id_search && x.id.startsWith(s.data.query)" class="res-id"><b>{{ x.id.slice(0, s.data.query.length) }}</b>{{ x.id.slice(s.data.query.length) }}</div>
              <div v-else class="res-id">{{ x.id }}</div>
              <div class="res-fp"><span class="l">chat key</span><Fingerprint :fp="x.fp" /></div>
              <div class="res-sub">
                <span>Profile since {{ fmtDate(x.created_at) }}</span>
                <template v-if="x.deals_with"><span class="sep"></span><span class="tnum">{{ ident(x.deals_with, 'deal', 'deals') }} with you</span></template>
                <template v-if="x.superseded"><span class="sep"></span><span>{{ ident(x.superseded, 'older record', 'older records') }}</span></template>
              </div>
            </div>
            <div class="res-actions">
              <Btn cls="btn btn-sm" label="Copy ID" icon="copy" @click="copy(x.id, 'ID')" />
              <Btn v-if="!x.me" cls="btn btn-sm btn-primary" label="Start deal" icon="handshake" @click="openDealDialog({ id: x.id, nick: x.nick, conflict: x.conflict.length, fp: x.fp })" />
            </div>
            <div v-if="x.conflict.length" class="res-warn"><Icon name="warn" />
              <div><strong>Nick conflict. </strong>@{{ x.nick }} is also claimed by {{ ident(x.conflict.length, 'other identity', 'other identities') }}. This demo directory has no consensus on who owns a name — confirm the full ID with your counterparty over another channel.<div v-for="o in x.conflict" :key="o" class="mono">{{ o }}</div></div>
            </div>
          </article>
          <template v-if="s.data.invalid.length || s.data.unreadable.length">
            <div class="section-label">Records that failed verification</div>
            <article v-for="(x, i) in s.data.invalid" :key="i" class="res invalid">
              <span class="avatar av-dash"><Icon name="warn" /></span>
              <div class="res-main">
                <div class="res-name"><strong>{{ x.nick ? 'Claims @' + x.nick : 'Unnamed record' }}</strong><Badge :text="'Not verified · ' + x.code" cls="badge-alert" icon="warn" /></div>
                <div class="res-sub">{{ x.reason }}. It is shown so nothing is hidden from you — do not trust it.</div>
                <div v-if="x.id" class="res-id">claims ID {{ x.id }}</div>
                <div class="res-id">file {{ x.file }}</div>
              </div>
            </article>
            <div v-if="s.data.unreadable.length" class="alert"><Icon name="warn" /><span>{{ ident(s.data.unreadable.length, 'unreadable record', 'unreadable records') }} in the directory (no nick or ID could be read): {{ s.data.unreadable.join(', ') }}</span></div>
          </template>
        </template>
      </div>
    </div>
  </section>
</template>
