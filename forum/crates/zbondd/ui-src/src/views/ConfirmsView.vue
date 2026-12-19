<!-- Confirmations: every request exactly as /api/pending returns it (WYSIWYS), newest first. -->
<script setup>
import { computed } from 'vue';
import { st, loadPending, refresh } from '../store.js';
import { WEB, openTrusted } from '../api.js';
import { plainAction, plainDetail } from '../util.js';
import Icon from '../components/Icon.vue';
import Badge from '../components/Badge.vue';
import PasskeyApprove from '../components/PasskeyApprove.vue';
import { pk, load as loadPasskey } from '../passkey.js';
if (!WEB) loadPasskey();
import Btn from '../components/Btn.vue';
async function retry() {
  if (st.syncError) { refresh(); return; }
  await loadPending();
}
const STATE = {
  waiting: ['badge-solid', 'Waiting'], done: ['badge-quiet', 'Approved'], declined: ['badge-dash', 'Declined'],
  failed: ['badge-alert', 'Refused'], expired: ['badge-dash', 'Expired'],
};
const list = computed(() => st.pendings.slice().reverse());
const badge = (x) => STATE[x.state] || ['badge-dash', x.state];
</script>
<template>
  <section id="view-confirms" class="view view-page" aria-labelledby="confirms-h">
    <div class="page">
      <header class="page-head">
        <h1 id="confirms-h">Approvals</h1>
        <p v-if="WEB" class="sub">Anything that moves money or speaks for you waits in the secure window. Read it there, then press Approve.</p>
        <p v-else class="sub">Privileged actions wait in the ZBOND window. Read them there, then type <code>y &lt;id&gt;</code> to approve or <code>n &lt;id&gt;</code> to decline<template v-if="pk.registered">, or approve here with your passkey</template>.</p>
        <p v-if="WEB"><button type="button" class="btn btn-primary btn-sm" @click="openTrusted()">Open the secure window</button></p>
      </header>
      <ul id="pending" class="pending-list">
        <template v-if="!st.pendingLoaded">
          <li v-if="st.pendingError || st.syncError" class="pend-empty" role="alert">
            <Icon name="warn" /><strong>Could not load approvals</strong>
            <span>{{ st.pendingError || st.syncError }}</span>
            <Btn cls="btn btn-sm" label="Retry" @click="retry" />
          </li>
          <template v-else><li v-for="i in 3" :key="i" class="skeleton sk-card"></li></template>
        </template>
        <li v-else-if="!list.length" class="pend-empty"><Icon name="inbox" /><strong>Nothing to approve</strong><span>Requests you make appear here and in the secure window.</span></li>
        <li v-for="x in list" v-else :key="x.id" :class="'pend ' + x.state">
          <span class="pend-id">#{{ x.id }}</span><span class="pend-what" :title="x.what">{{ plainAction(x.what) }}</span><Badge :text="badge(x)[1]" :cls="badge(x)[0]" />
          <PasskeyApprove v-if="!WEB && x.state === 'waiting'" :id="x.id" />
          <div v-if="x.detail" :class="{ 'pend-detail': true, bad: x.state === 'failed' }" :title="x.detail">{{ x.state === 'failed' ? x.detail : plainDetail(x.detail, x.what) }}</div>
        </li>
      </ul>
    </div>
  </section>
</template>
