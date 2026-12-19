<!-- New deal: the request goes to the ZBOND window; nothing is added until it is approved there. Opened from Search or a
     member page, it shows the directory record (separate chat key + fingerprint) the counterparty ID came from. -->
<script setup>
import { ref, watch, nextTick } from 'vue';
import { api, WEB } from '../api.js';
import { st, announced, loadPending } from '../store.js';
import { HEX64 } from '../util.js';
import Icon from '../components/Icon.vue';
import Avatar from '../components/Avatar.vue';
import Badge from '../components/Badge.vue';
import Alert from '../components/Alert.vue';
import Fingerprint from '../components/Fingerprint.vue';

const sendLabel = WEB ? 'Request in the secure window' : 'Request in ZBOND';
const dlg = ref(null);
const titleIn = ref(null);
const title = ref('');
const role = ref('buyer');
const deal = ref('');
const peerId = ref('');
const peer = ref(null);   // { id, nick, conflict, fp } when opened from Search / a member page
const error = ref('');
const busy = ref(false);

function randomDeal() {
  const b = crypto.getRandomValues(new Uint8Array(32));
  deal.value = Array.from(b, (x) => x.toString(16).padStart(2, '0')).join('');
}

watch(() => st.dialog.deal, (req) => {
  if (!req) return;
  peer.value = req.peer;
  error.value = '';
  if (peer.value) peerId.value = peer.value.id;
  if (!deal.value) randomDeal();
  if (!dlg.value.open) dlg.value.showModal();
  nextTick(() => titleIn.value.focus());
});

function onPeerInput() { if (peer.value && peerId.value.trim() !== peer.value.id) peer.value = null; }
function close() { dlg.value.close(); }
function onClose() { st.dialog.deal = null; }

async function submit() {
  const d = deal.value.trim().toLowerCase();
  const p = peerId.value.trim().toLowerCase();
  if (!HEX64.test(d)) { error.value = 'Deal ID must be 64 hex characters.'; return; }
  if (!HEX64.test(p)) { error.value = 'Counterparty ID must be 64 hex characters.'; return; }
  busy.value = true;
  try {
    const r = await api('POST', '/api/deal', { deal: d, role: role.value, peer: p, title: title.value });
    announced(r.pending);
    close();
    deal.value = ''; peerId.value = ''; title.value = '';
    await loadPending();
  } catch (e) {
    error.value = e.message;
  } finally {
    busy.value = false;
  }
}
</script>
<template>
  <dialog id="nd-dialog" ref="dlg" class="dialog" aria-labelledby="nd-title-h" @close="onClose">
    <div class="dialog-head">
      <h2 id="nd-title-h">New deal</h2>
      <button id="nd-close" type="button" class="icon-btn" aria-label="Close" @click="close"><Icon name="x" /></button>
    </div>
    <p class="sub">The request goes to the ZBOND window. Nothing is added until you approve it there.</p>
    <div id="nd-peer-card" class="peer-note" :hidden="!peer">
      <template v-if="peer">
        <Avatar :text="peer.nick" />
        <div class="who"><strong>Directory record @{{ peer.nick }} — separate chat key, fingerprint</strong><Fingerprint v-if="peer.fp" :fp="peer.fp" /><span class="mono">{{ peer.id }}</span></div>
        <Badge v-if="peer.conflict" text="Nick conflict" cls="badge-alert" icon="warn" />
      </template>
    </div>
    <div class="field">
      <label for="nd-title">Title</label>
      <input id="nd-title" ref="titleIn" v-model="title" autocomplete="off" maxlength="200" placeholder="e.g. ThinkPad X1 Carbon, 2 units">
    </div>
    <div class="field">
      <span id="nd-role-l" class="label">I am the</span>
      <div class="seg" role="radiogroup" aria-labelledby="nd-role-l">
        <label><input v-model="role" type="radio" name="nd-role" value="buyer"><span>Buyer</span></label>
        <label><input v-model="role" type="radio" name="nd-role" value="seller"><span>Seller</span></label>
      </div>
    </div>
    <div class="field">
      <label for="nd-deal">Deal ID <span class="opt">32 bytes, hex</span></label>
      <div class="input-row">
        <input id="nd-deal" v-model="deal" class="mono" autocomplete="off" spellcheck="false" placeholder="64 hex characters">
        <button id="nd-random" type="button" class="icon-btn" title="Random deal ID (demo)" aria-label="Generate a random deal ID" @click="randomDeal"><Icon name="dice" /></button>
      </div>
    </div>
    <div class="field">
      <label for="nd-peer">Counterparty ID <span class="opt">64 hex · or pick from Search</span></label>
      <input id="nd-peer" v-model="peerId" class="mono" autocomplete="off" spellcheck="false" placeholder="64 hex characters" @input="onPeerInput">
    </div>
    <Alert id="nd-error" :msg="error" />
    <div class="dialog-foot">
      <button id="nd-cancel" type="button" class="btn" @click="close">Cancel</button>
      <button id="nd-add" type="button" class="btn btn-primary" :disabled="busy" @click="submit"><Icon name="shield" /><span>{{ sendLabel }}</span></button>
    </div>
  </dialog>
</template>
