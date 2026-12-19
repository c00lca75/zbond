<!-- The chat's ⋯ menu: clear or delete the chat on this device (`45` §1), and the dispute tool (disclose to a juror). -->
<script setup>
import { ref } from 'vue';
import { api } from '../api.js';
import { st, request, notice, refresh } from '../store.js';
import Icon from './Icon.vue';
import Btn from './Btn.vue';
const p = defineProps({ deal: { type: String, required: true }, session: { type: Boolean, default: false } });
const det = ref(null);
const juror = ref('');
const ask = ref('');   // '' | 'clear' | 'delete': the question shown on the page before it happens
async function disclose() {
  const r = await request('/api/disclose', { deal: p.deal, juror: juror.value.trim() });
  if (r) det.value.open = false;
}
async function doIt() {
  const what = ask.value;
  try {
    await api('POST', '/api/chat/' + what, { deal: p.deal });
    st.msgs = null;
    if (what === 'delete') st.current = null;
    notice(what === 'delete' ? 'Chat deleted from this device' : 'Chat cleared on this device');
    ask.value = '';
    det.value.open = false;
    refresh();
  } catch (e) { notice(e.message, true); }
}
</script>
<template>
  <details ref="det" class="menu" @toggle="(e) => { if (!e.target.open) ask = '' }">
    <summary class="icon-btn" aria-label="Chat menu" title="Chat menu" data-test="chat-menu"><Icon name="dots" /></summary>
    <div class="menu-pop">
      <template v-if="!ask">
        <button type="button" class="menu-item" data-test="chat-clear" @click="ask = 'clear'"><Icon name="x" /><span>Clear messages on this device</span></button>
        <button type="button" class="menu-item danger" data-test="chat-delete" @click="ask = 'delete'"><Icon name="warn" /><span>Delete chat from this device</span></button>
      </template>
      <div v-else class="menu-ask" role="alert">
        <strong>{{ ask === 'clear' ? 'Clear all messages here?' : 'Delete this chat here?' }}</strong>
        <p class="sub">{{ ask === 'clear'
          ? 'Your messages and theirs go from this device. The price and the safe stay, so the deal goes on. The other person keeps their copy.'
          : 'The chat, its messages and its keys go from this device. You can’t read it again. The other person keeps their copy. A deal whose safe holds money can’t be deleted.' }}</p>
        <div class="row"><Btn cls="btn btn-sm btn-danger" :label="ask === 'clear' ? 'Yes, clear' : 'Yes, delete'" data-test="chat-confirm" @click="doIt" /><Btn cls="btn btn-sm" label="Cancel" @click="ask = ''" /></div>
      </div>
      <template v-if="session && !ask">
        <hr>
        <h3><Icon name="scale" />Show this chat to the arbiter</h3>
        <p class="sub">Only after a dispute is opened and this arbiter is on its panel. You see exactly what is shown before you approve.</p>
        <label class="visually-hidden" :for="'juror-' + deal.slice(0, 8)">Arbiter ID</label>
        <input :id="'juror-' + deal.slice(0, 8)" v-model="juror" class="mono" placeholder="arbiter ID (64 hex)" autocomplete="off" spellcheck="false">
        <Btn cls="btn btn-sm" label="Show to the arbiter" icon="shield" @click="disclose" />
      </template>
    </div>
  </details>
</template>
