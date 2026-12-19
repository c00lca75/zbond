<!-- Deal page header: title, counterparty card (nick from the directory), my role, actions. -->
<script setup>
import { st, curDeal, request, openTermsDialog } from '../store.js';
import { WEB } from '../api.js';
import { short, personName, roleOf, chatTitle, caseTitle } from '../util.js';
import Icon from './Icon.vue';
import Avatar from './Avatar.vue';
import Badge from './Badge.vue';
import Btn from './Btn.vue';
import DisclosureMenu from './DisclosureMenu.vue';

const cpTitle = (d) => 'Counterparty ID ' + d.peer + (d.peer_nick ? ' · directory profile @' + d.peer_nick + ' (signature verified by ZBOND)' : ' · no directory profile');
</script>
<template>
  <header id="deal-head" class="deal-head">
    <button type="button" class="icon-btn back" aria-label="Back to deals" @click="st.viewChat = false"><Icon name="back" /></button>
    <div v-if="!curDeal" class="head-main"><div class="head-meta">{{ !st.dealsLoaded ? 'Loading…' : st.deals.length ? 'Select a deal' : 'No deals yet' }}</div></div>
    <template v-else>
      <Avatar :text="caseTitle(curDeal)" />
      <div class="head-main">
        <div class="head-title"><h2>{{ chatTitle(curDeal) }}</h2><Badge :text="roleOf(curDeal) === 'buyer' ? 'You buy' : roleOf(curDeal) === 'seller' ? 'You sell' : 'Arbiter'" cls="badge-quiet role" /></div>
        <div class="head-meta">
          <span class="cp" :title="cpTitle(curDeal)"><Avatar :text="curDeal.peer_nick || curDeal.peer" /><span class="cp-name">{{ personName(curDeal.peer_nick, curDeal.peer) }}</span><Icon v-if="curDeal.peer_nick" name="badge" /></span>
          <span class="sep"></span>
          <span v-if="curDeal.session" title="DC-1 session: ML-KEM-1024 + X25519, messages signed with Ed25519 + ML-DSA-87">private chat</span>
          <span v-else>No session</span>
          <span class="sep peer-id"></span>
          <span class="mono peer-id" :title="curDeal.link && curDeal.link.main ? 'deal ' + curDeal.link.main + ' (this chat ' + curDeal.deal + ')' : 'deal ' + curDeal.deal">deal {{ short(curDeal.link && curDeal.link.main ? curDeal.link.main : curDeal.deal) }}</span>
        </div>
      </div>
      <div v-if="curDeal.session && !curDeal.link" class="head-actions">
        <Btn v-if="(!st.esc || st.esc.phase === 'NONE' || st.esc.error) && !(curDeal.terms && curDeal.terms.both)" cls="btn btn-sm" label="Change price" icon="file" title="Propose new terms — approve in the secure window" @click="openTermsDialog()" />
        <Btn v-if="curDeal.peer_anchor" cls="btn btn-sm btn-attn" label="Co-sign the chat seal" icon="anchor"
             :title="'The other person sealed this chat as proof. Review and co-sign it in the ' + (WEB ? 'secure window' : 'ZBOND window')"
             @click="request('/api/anchor', { deal: curDeal.deal })" />
      </div>
      <DisclosureMenu :key="curDeal.deal" :deal="curDeal.deal" :session="!!curDeal.session && !curDeal.link" />
    </template>
  </header>
</template>
