<!-- Navigation rail (bottom tab bar on phones) and the security status card. -->
<script setup>
import { computed, ref } from 'vue';
import { st, go, navView, waitingCount, unreadCount, copy } from '../store.js';
import { M, S, net, nodeAddr } from '../net/store.js';
import { short } from '../util.js';
import Icon from './Icon.vue';
import Avatar from './Avatar.vue';
const LOGO = 'logo-mark.png';   // served by both: web/pages/ and zbondd's UI_FILES

const openN = computed(() => (S.value && !net.err && M.value.openProps.length ? String(M.value.openProps.length) : ''));
const membersN = computed(() => (S.value && !net.err ? String(M.value.people.length) : ''));
const nick = computed(() => (st.prof && st.prof.profile ? st.prof.profile.nick : null));
const nodeTitle = computed(() => (nodeAddr.value
  ? 'Network pages read node ' + nodeAddr.value + ' through ZBOND (read-only). The node is not trusted: verify with zbond-verify.'
  : 'Started without --node: Network pages are empty.'));
const more = computed(() => !['home', 'deals', 'confirms', 'profile'].includes(navView.value));
const cur = (v) => (navView.value === v ? 'page' : undefined);
// phone: a fifth tab opens a sheet with everything under «More»
const sheet = ref(false);
const MORE = [['search', 'search', 'Find people'], ['overview', 'grid', 'Network'], ['proposals', 'doc', 'Proposals'], ['members', 'users', 'Members'],
  ['treasury', 'bank', 'Treasury'], ['arbiters', 'scale', 'Arbiters'], ['blocks', 'cube', 'Blocks']];
function pick(v) { sheet.value = false; go(v); }
</script>

<template>
  <nav class="rail" aria-label="Main">
    <div class="brand">
      <span class="brand-mark logo"><img :src="LOGO" alt="" width="30" height="30"></span>
      <span class="brand-text"><span class="brand-name">ZBOND</span><span class="brand-sub">Safe private deals</span></span>
    </div>
    <ul class="nav" role="list">
      <li><button type="button" class="nav-item" data-view="home" :aria-current="cur('home')" title="Home" aria-label="Home" @click="go('home')"><Icon name="handshake" /><span class="nav-label">Home</span></button></li>
      <li><button type="button" class="nav-item" data-view="deals" :aria-current="cur('deals')" title="My deals" aria-label="My deals" @click="go('deals')"><Icon name="chat" /><span class="nav-label"><span class="nl-long">My deals</span><span class="nl-short">Deals</span></span><span id="nav-deals-count" class="nav-count" :hidden="!unreadCount">{{ unreadCount }}</span></button></li>
      <li><button type="button" class="nav-item" data-view="confirms" :aria-current="cur('confirms')" title="Approvals" aria-label="Approvals" @click="go('confirms')"><Icon name="inbox" /><span class="nav-label"><span class="nl-long">Approvals</span><span class="nl-short">Approvals</span></span><span id="nav-confirm-count" class="nav-count" :hidden="!waitingCount">{{ waitingCount }}</span></button></li>
      <li><button type="button" class="nav-item" data-view="profile" :aria-current="cur('profile')" title="My profile" aria-label="My profile" @click="go('profile')"><Icon name="user" /><span class="nav-label"><span class="nl-long">My profile</span><span class="nl-short">Profile</span></span></button></li>
      <li class="nav-more-tab"><button type="button" class="nav-item" :aria-current="more ? 'page' : undefined" :aria-expanded="sheet" title="More" aria-label="More" @click="sheet = !sheet"><Icon name="grid" /><span class="nav-label">More</span></button></li>
      <li class="nav-more"><details :open="more">
        <summary class="nav-group" title="More" aria-label="More">More</summary>
        <ul class="nav" role="list">
          <li><button type="button" class="nav-item" data-view="search" :aria-current="cur('search')" title="Find people" aria-label="Find people" @click="go('search')"><Icon name="search" /><span class="nav-label">Find people</span></button></li>
          <li><button type="button" class="nav-item" data-view="overview" :aria-current="cur('overview')" title="Network" aria-label="Network" @click="go('overview')"><Icon name="grid" /><span class="nav-label">Network</span></button></li>
          <li class="nav-sub"><button type="button" class="nav-item" data-view="proposals" :aria-current="cur('proposals')" title="Proposals" aria-label="Proposals" @click="go('proposals')"><Icon name="doc" /><span class="nav-label">Proposals</span><span id="n-open" class="nav-count quiet">{{ openN }}</span></button></li>
          <li class="nav-sub"><button type="button" class="nav-item" data-view="members" :aria-current="cur('members')" title="Members" aria-label="Members" @click="go('members')"><Icon name="users" /><span class="nav-label">Members</span><span id="n-members" class="nav-count quiet">{{ membersN }}</span></button></li>
          <li class="nav-sub"><button type="button" class="nav-item" data-view="treasury" :aria-current="cur('treasury')" title="Treasury" aria-label="Treasury" @click="go('treasury')"><Icon name="bank" /><span class="nav-label">Treasury</span></button></li>
          <li class="nav-sub"><button type="button" class="nav-item" data-view="arbiters" :aria-current="cur('arbiters')" title="Arbiters" aria-label="Arbiters" @click="go('arbiters')"><Icon name="scale" /><span class="nav-label">Arbiters</span></button></li>
          <li class="nav-sub"><button type="button" class="nav-item" data-view="blocks" :aria-current="cur('blocks')" title="Blocks" aria-label="Blocks" @click="go('blocks')"><Icon name="cube" /><span class="nav-label">Blocks</span></button></li>
        </ul>
      </details></li>
    </ul>
    <Teleport to="body"><div v-if="sheet" class="more-sheet" @click.self="sheet = false">
      <div class="more-card" role="menu" aria-label="More">
        <div class="more-grab" aria-hidden="true"></div>
        <button v-for="m in MORE" :key="m[0]" type="button" class="more-item" role="menuitem" :aria-current="cur(m[0])" @click="pick(m[0])"><Icon :name="m[1]" /><span>{{ m[2] }}</span></button>
      </div>
    </div></Teleport>
    <div class="rail-foot">
      <details class="sec-more"><summary class="sec-sum" title="Private: keys stay on this device" aria-label="Private: keys stay on this device"><Icon name="lock" /><span>Keys stay on this device</span></summary>
      <div class="sec-card" aria-label="Security status">
        <div id="pair-state" :class="{ 'sec-row': true, on: st.paired }"><span class="dot" aria-hidden="true"></span><span id="pair-label">{{ st.paired ? 'Paired with ZBOND' : 'Not paired' }}</span></div>
        <div id="node-row" class="sec-row" :title="st.info ? nodeTitle : ''"><Icon name="cube" /><span id="node-label">{{ st.info && st.info.node ? 'Node ' + st.info.node + ' · unverified' : 'No node' }}</span></div>
        <div class="sec-row" title="Private keys are held by the ZBOND process only. This page has no keys and does no cryptography."><Icon name="key" /><span>Keys stay in ZBOND</span></div>
        <div class="sec-row" title="Sessions: ML-KEM-1024 + X25519. Signatures: Ed25519 + ML-DSA-87."><Icon name="atom" /><span>Post-quantum encryption</span></div>
        <div v-if="st.paired && st.info && st.info.release_kind !== 'web'" id="release-row" class="sec-row mono" :title="'UI release (BLAKE3 of ui.lock, verified by ZBOND at start): ' + st.info.release"><Icon name="shield" /><span>UI <span id="release-short">{{ st.info.release.slice(0, 8) }}</span> verified</span></div>
        <div v-else-if="st.paired && st.info" id="release-row" class="sec-row mono" :title="'Web build ' + st.info.release + ' (hash of release.json). A web page cannot check its own code: compare this hash with the one published for the release, or run forum/web/verify-release.sh against this site.'"><Icon name="shield" /><span>Web <span id="release-short">{{ st.info.release.slice(0, 8) }}</span> · compare</span></div>
      </div>
      </details>
      <button v-if="st.paired && st.info" id="copy-id" type="button" class="me-chip" :title="'My ID (click to copy): ' + st.info.id" @click="copy(st.info.id, 'My ID')">
        <Avatar :text="nick || st.info.id" cls="av-sm" aria-hidden="true" />
        <span class="me-text"><span id="me-name" class="me-name">{{ nick ? '@' + nick : 'No name yet' }}</span><span id="me-short" class="me-id mono">{{ short(st.info.id) }}</span></span>
        <Icon name="copy" />
      </button>
    </div>
  </nav>
</template>
