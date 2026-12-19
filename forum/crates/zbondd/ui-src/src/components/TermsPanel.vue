<!-- Terms card of the inspector: current terms (computed by ZBOND), acceptances, conflict, actions. -->
<script setup>
import { request, openTermsDialog, st as rootSt } from '../store.js';
import { fmtDate, personName } from '../util.js';
import Icon from './Icon.vue';
import Badge from './Badge.vue';
import Btn from './Btn.vue';
import SafeText from './SafeText.vue';
defineProps({ d: { type: Object, required: true }, st: { type: Object, required: true } });
</script>
<template>
  <section class="card">
    <div class="card-head"><Icon name="coin" /><h3>Price</h3></div>
    <div class="card-body">
      <div v-if="!st.session" class="empty-inline"><span>Connecting the private chat…</span></div>
      <div v-else-if="st.terms.conflict.length" class="alert"><Icon name="warn" /><span>Both sides proposed revision {{ st.terms.max_rev }} at the same time. Propose a new revision to resolve it.</span></div>
      <div v-else-if="!st.terms.current" class="empty-inline"><span>No price yet. The buyer proposes it; the seller accepts it.</span></div>
      <template v-else>
        <div class="terms-amount"><span class="big">{{ st.terms.current.amount }}</span><span class="unit">ZEC</span></div>
        <dl class="kv">
          <dt>Deliver by</dt><dd>{{ fmtDate(st.terms.current.deadline) }}</dd>
          <dt>What</dt><dd><SafeText cls="desc" :text="st.terms.current.description || '—'" :hidden="st.terms.current.hidden" /></dd>
        </dl>

        <div class="accepts">
          <Badge v-for="role in ['buyer', 'seller']" :key="role" :text="(role === d.role ? 'You' : personName(d.peer_nick, d.peer)) + (st.terms.accepted[role] ? ' agreed' : (role === d.role ? ' have not agreed yet' : ' has not agreed yet'))"
                 :cls="st.terms.accepted[role] ? 'badge-solid' : 'badge-dash'" :icon="st.terms.accepted[role] ? 'check' : 'hourglass'" />
        </div>
      </template>
    </div>
    <div v-if="st.session" class="card-foot">
      <Btn v-if="st.terms.conflict.length" cls="btn btn-sm btn-primary" :label="'Propose revision ' + (st.terms.max_rev + 1)" icon="file" @click="openTermsDialog()" />
      <Btn v-else-if="!st.terms.current" cls="btn btn-sm btn-primary" label="Propose terms" icon="file" @click="openTermsDialog()" />
      <template v-else>
        <Btn v-if="!st.terms.me_accepted" cls="btn btn-sm btn-primary" label="Accept the price" icon="check" title="Agree to this price. No money moves; you check it again when you join the safe"
             @click="request('/api/accept', { deal: d.deal, terms_hash: st.terms.current.hash })" />
        <Btn v-if="(!rootSt.esc || rootSt.esc.phase === 'NONE' || rootSt.esc.error) && !st.terms.both" cls="btn btn-sm" label="Change price" icon="file" @click="openTermsDialog(st.terms.current)" />
      </template>
    </div>
  </section>
</template>
