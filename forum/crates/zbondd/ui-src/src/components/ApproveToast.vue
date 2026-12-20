<!-- Pending confirmation toast (WYSIWYS, FE-1 §5): shows the newest waiting request exactly as /api/pending returns it,
     (no check words are shown, D-106). After approval/refusal it stays 5 s. -->
<script setup>
import { computed, watch } from 'vue';
import { st } from '../store.js';
import { WEB, openTrusted } from '../api.js';
const place = () => (!WEB ? 'ZBOND window' : 'secure window');
import { plainAction } from '../util.js';
import Icon from './Icon.vue';
import PasskeyApprove from './PasskeyApprove.vue';
import { load as loadPasskey } from '../passkey.js';
if (!WEB) loadPasskey();

const waiting = computed(() => st.pendings.filter((x) => x.state === 'waiting' && !st.dismissed[x.id]));

function sync() {
  const w = waiting.value;
  if (w.length) {
    const x = w[w.length - 1];
    if (st.toast.id !== x.id || st.toast.until) st.toast = { id: x.id, until: 0 };
    return;
  }
  if (st.toast.id === null) return;
  const y = st.pendings.find((p) => p.id === st.toast.id);
  if (y && y.state !== 'waiting' && !st.dismissed[y.id]) {
    if (!st.toast.until) { st.toast.until = Date.now() + (y.state === 'done' ? 8000 : 6000); st.now = Date.now(); }
    if (st.now < st.toast.until) return;
  }
  st.toast = { id: null, until: 0 };
}
watch(() => [st.pendings, st.dismissed, st.now, st.toast.id], sync, { deep: true, immediate: true });

const x = computed(() => (st.toast.id === null ? null : st.pendings.find((p) => p.id === st.toast.id) || null));
const bad = computed(() => x.value && ['failed', 'declined', 'expired'].includes(x.value.state));
const title = computed(() => {
  const s = x.value.state;
  if (s === 'waiting') return 'Approve it in the ' + place();
  return s === 'done' ? 'Approved' : s === 'failed' ? 'It did not work' : s === 'declined' ? 'Declined' : 'Request ' + s;
});
const glyph = computed(() => (x.value.state === 'waiting' ? 'terminal' : x.value.state === 'done' ? 'check' : 'warn'));
function hide() { st.dismissed[x.value.id] = true; }
</script>

<template>
  <div id="approve" :class="{ approve: true, waiting: x && x.state === 'waiting', bad }" role="status" aria-live="polite" :hidden="!x">
    <template v-if="x">
      <div class="ap-head">
        <div class="ap-glyph"><Icon :name="glyph" /></div>
        <div><div class="ap-title">{{ title }}</div><div class="ap-what">{{ plainAction(x.what) }}</div></div>
        <button type="button" class="icon-btn ap-close" aria-label="Hide" @click="hide"><Icon name="x" /></button>
      </div>
      <template v-if="x.state === 'waiting'">
        <button v-if="WEB" type="button" class="btn btn-primary btn-sm ap-open" @click="openTrusted()">Open the secure window</button>
        <div v-else class="ap-cmd"><span>Read it in the {{ place() }}, then type</span><kbd>y {{ x.id }}</kbd><span>there, or</span><kbd>n {{ x.id }}</kbd></div>
        <PasskeyApprove v-if="!WEB" :id="x.id" />
        <div v-if="waiting.length > 1" class="ap-more">{{ waiting.length - 1 }} more waiting — see Approvals.</div>
      </template>
      <div v-else-if="x.detail && x.state !== 'done'" class="ap-detail">{{ x.detail }}</div>
    </template>
  </div>
</template>
