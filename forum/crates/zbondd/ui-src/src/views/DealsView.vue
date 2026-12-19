<!-- Chats: deal list, deal page (header, tabs on narrow screens, chat, inspector). -->
<script setup>
import { st, curDeal, go, openArbitrateDialog, escrowOn } from '../store.js';
function beArbiter() {
  if (/[?&]debug\b/.test(location.search) || globalThis.__zbondDebug) { openArbitrateDialog(); return; }
  go('profile');
  setTimeout(() => { const el = document.getElementById('profile-stake') || document.getElementById('profile-arbiter'); if (el) el.scrollIntoView({ block: 'start' }); }, 300);
}
import Icon from '../components/Icon.vue';
import DealList from '../components/DealList.vue';
import DealHead from '../components/DealHead.vue';
import ChatPane from '../components/ChatPane.vue';
import Inspector from '../components/Inspector.vue';
</script>
<template>
  <section id="view-deals" class="view view-deals" aria-label="Deals">
    <div class="list-pane">
      <header class="pane-head">
        <h1 class="nowrap">My deals</h1>
        <div class="pane-actions">
          <button id="new-deal" type="button" class="btn btn-sm" aria-haspopup="dialog" @click="go('home')"><Icon name="plus" /><span>New deal</span></button>
          <!-- arbiters are drawn by lot and get their cases by themselves: the button leads to the profile (fee and stake);
               the manual form (deal/buyer/seller IDs, a named arbiter) stays for ?debug only -->
          <button v-if="escrowOn" id="arbitrate" type="button" class="btn btn-sm" title="Judge disputes of other people’s deals for a fee" @click="beArbiter"><Icon name="scale" /><span>Be an arbiter</span></button>
        </div>
      </header>
      <DealList />
    </div>
    <div id="deal-page" :class="{ 'deal-page': true, 'no-deal': !curDeal }">
      <DealHead />
      <div id="deal-tabs" class="deal-tabs" role="tablist" aria-label="Deal sections" :hidden="!curDeal">
        <button id="tab-chat" type="button" role="tab" class="tab" :aria-selected="String(!st.detailsTab)" @click="st.detailsTab = false">Chat</button>
        <button id="tab-details" type="button" role="tab" class="tab" :aria-selected="String(st.detailsTab)" @click="st.detailsTab = true">Terms &amp; details</button>
      </div>
      <div id="deal-body" :class="{ 'deal-body': true, 'show-details': st.detailsTab }">
        <ChatPane />
        <Inspector />
      </div>
    </div>
  </section>
</template>
