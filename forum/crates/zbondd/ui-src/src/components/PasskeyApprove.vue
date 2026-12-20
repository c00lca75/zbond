<!-- Desktop: approve one waiting confirmation with the passkey, after reading its full text and check words here
     (the same text and words the ZBOND window shows). The console's `y <id>` keeps working. -->
<script setup>
import { ref } from 'vue';
import { pk, review, decide } from '../passkey.js';
import Icon from './Icon.vue';

const props = defineProps({ id: { type: Number, required: true } });
const c = ref(null);
const busy = ref(false);
const err = ref('');
async function open() {
  err.value = ''; busy.value = true;
  try { c.value = await review(props.id); } catch (e) { err.value = e.message; } finally { busy.value = false; }
}
async function go(approve) {
  err.value = ''; busy.value = true;
  try { await decide(props.id, c.value, approve); c.value = null; } catch (e) { err.value = e.message; c.value = null; } finally { busy.value = false; }
}
</script>
<template>
  <div v-if="pk.registered" class="pk-approve">
    <button v-if="!c" :id="'pk-review-' + props.id" type="button" class="btn btn-sm btn-primary" :disabled="busy" @click="open"><Icon name="lock" /><span>Review and approve with passkey</span></button>
    <template v-else>
      <pre :id="'pk-text-' + props.id" class="pk-text">{{ c.display }}</pre>
      <p class="hint">Check words: <strong>{{ c.fp }}</strong> (the ZBOND window shows the same).</p>
      <div class="pk-row">
        <button :id="'pk-yes-' + props.id" type="button" class="btn btn-sm btn-primary" :disabled="busy" @click="go(true)"><Icon name="check" /><span>Approve with passkey</span></button>
        <button :id="'pk-no-' + props.id" type="button" class="btn btn-sm" :disabled="busy" @click="go(false)"><span>Decline</span></button>
      </div>
    </template>
    <p v-if="err" class="hint bad">{{ err }}</p>
  </div>
</template>
<style scoped>
.pk-approve { display: grid; gap: var(--s2); margin-top: var(--s2); }
.pk-row { display: flex; gap: var(--s2); flex-wrap: wrap; }
.pk-text { white-space: pre-wrap; font-size: 13px; margin: 0; padding: var(--s2); background: var(--bg-2); border-radius: var(--r3); max-height: 40vh; overflow: auto; }
.bad { color: var(--alert, inherit); }
</style>
