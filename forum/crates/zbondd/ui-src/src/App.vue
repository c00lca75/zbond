<!-- ZBOND UI (FE-1 v0.2 + §8b + §8c): one app — Network pages (read-only, from the local node through ZBOND's proxy)
     and My deals (chat). No keys, no crypto. Text is rendered only through {{ }} (textContent); no raw-HTML directive,
     no inline styles, no browser storage. Templates are precompiled with static hoisting off (no HTML parsing at runtime). -->
<script setup>
import { onMounted, onBeforeUnmount } from 'vue';
import { st, view, request, retrySync } from './store.js';
import Rail from './components/Rail.vue';
import TopBar from './components/TopBar.vue';
import Icon from './components/Icon.vue';
import Btn from './components/Btn.vue';
import Onboarding from './views/Onboarding.vue';
import NetView from './views/NetView.vue';
import DealsView from './views/DealsView.vue';
import HomeView from './views/HomeView.vue';
import SearchView from './views/SearchView.vue';
import ProfileView from './views/ProfileView.vue';
import ConfirmsView from './views/ConfirmsView.vue';
import ApproveToast from './components/ApproveToast.vue';
import TrustedPanel from './components/TrustedPanel.vue';
import { WEB } from './api.js';
import Notice from './components/Notice.vue';
import NewDealDialog from './dialogs/NewDealDialog.vue';
import TermsDialog from './dialogs/TermsDialog.vue';
import PresentDialog from './dialogs/PresentDialog.vue';
import ArbitrateDialog from './dialogs/ArbitrateDialog.vue';

// "/" focuses the global search; a click outside closes open dispute menus.
function onKey(e) {
  const typing = /^(INPUT|TEXTAREA)$/.test(document.activeElement && document.activeElement.tagName);
  if (e.key === '/' && !typing && st.paired && !document.querySelector('dialog[open]')) {
    e.preventDefault();
    const q = document.getElementById('gq');
    if (q) { q.focus(); q.select(); }
  }
}
function onClick(e) {
  for (const m of document.querySelectorAll('details.menu[open]')) if (e.target.isConnected && !m.contains(e.target)) m.open = false;   // a button the click replaced is not "outside"
}
onMounted(() => { document.addEventListener('keydown', onKey); document.addEventListener('click', onClick); });
onBeforeUnmount(() => { document.removeEventListener('keydown', onKey); document.removeEventListener('click', onClick); });
</script>

<template>
  <div id="shell" :class="{ shell: true, unpaired: !st.paired, 'on-net': st.paired && view === 'net', 'on-deals': st.paired && view === 'deals', 'view-chat': st.viewChat }">
    <Rail />
    <Onboarding v-if="!st.paired" />
    <main v-else id="app" class="app">
      <TopBar />
      <!-- the first sync can take minutes and the engine's single thread blocks everything behind it: say so, never leave a skeleton alone -->
      <div v-if="st.syncError" id="sync-note" class="withheld" role="alert">
        <strong>Your chats did not sync.</strong>
        <span>{{ st.syncError }}</span>
        <span><Btn cls="btn btn-sm btn-primary" label="Retry" @click="retrySync" /></span>
      </div>
      <div v-else-if="st.syncing && (st.syncSec >= 2 || !st.syncDone)" id="sync-note" class="alert sync-note" role="status" aria-live="polite">
        <Icon name="hourglass" cls="spin" />
        <span>Syncing your chats — the first visit can take a few minutes.<span v-if="st.syncSec" class="tnum"> {{ st.syncSec }} s</span></span>
        <Btn v-if="st.syncSec >= 60" cls="btn btn-sm" label="Retry" @click="retrySync" />
      </div>
      <!-- А-99: the chain took my message (a validator signed a receipt) and keeps it out of its blocks -->
      <div v-if="st.withheld.length" id="withheld" class="withheld" role="alert">
        <strong>The forum chain is holding back {{ st.withheld.length === 1 ? st.withheld[0].what : st.withheld.length + ' of your records' }}.</strong>
        <span>A validator signed that it received {{ st.withheld.length === 1 ? 'it' : 'them' }} {{ st.withheld[0].blocks_late }} blocks ago, and {{ st.withheld.length === 1 ? 'it is' : 'they are' }} still not in a block. This is censorship or a broken node; your app keeps the signed receipt as proof anyone can check{{ st.withheld.some((w) => w.proof_posted) ? ', and has sent that proof to the chain: it puts the record in and marks the validator' : '' }}.</span>
      </div>
      <div v-if="st.repin" id="repin" class="withheld" role="alert">
        <strong>The forum network was started anew.</strong>
        <span>This device still follows the old one, so names, arbiters and stakes are not shown. Switch to the new one (your account, wallet and chats stay; safes set up on the old network cannot finish).</span>
        <button id="repin-go" type="button" class="btn btn-sm btn-primary" @click="request('/api/forum/repin', {})">Switch to the new network</button>
      </div>
      <HomeView v-if="view === 'home'" />
      <NetView v-if="view === 'net'" />
      <DealsView :hidden="view !== 'deals'" />
      <SearchView v-if="view === 'search'" />
      <ProfileView v-if="view === 'profile'" />
      <ConfirmsView v-if="view === 'confirms'" />
    </main>
  </div>
  <ApproveToast v-if="st.paired" />
  <TrustedPanel v-if="WEB" />
  <Notice />
  <NewDealDialog />
  <TermsDialog />
  <PresentDialog />
  <ArbitrateDialog />
</template>
