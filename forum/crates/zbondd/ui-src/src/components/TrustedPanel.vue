<!-- D-103, web only: the secure window is a dialog over this page (D-99 made it a choice; now it is the only way). It is the same trusted.html in a same-origin frame:
     its own port to the engine, the same passkey. The panel opens when the trusted page says it
     needs the person (sign-in, a request waiting, the recovery key) and folds away when there is nothing to do. -->
<script setup>
import { reactive, watch, onMounted, onBeforeUnmount } from 'vue';
import { approveMode, setPanelHook, trustedPort } from '../api.js';
import Icon from './Icon.vue';

const tp = reactive({ mode: approveMode(), open: false, need: false, asked: false, locked: false });
setPanelHook((x) => {
  tp.mode = x.mode;
  if (x.open) { tp.open = true; tp.asked = true; }
  // "I already have an account": the trusted page shows the recovery-key form (or asks to remove the account here)
  if (x.net) setTimeout(() => { if (frame && frame.contentWindow) frame.contentWindow.postMessage({ t: 'zbond-net' }, location.origin); }, 400);
  if (x.restore) setTimeout(() => { if (frame && frame.contentWindow) frame.contentWindow.postMessage({ t: 'zbond-restore' }, location.origin); }, 400);
});
let frame = null;
function onMsg(e) {
  // only the trusted page in our own frame, from our own origin
  if (e.origin !== location.origin || !frame || e.source !== frame.contentWindow) return;
  const m = e.data || {};
  if (m.t !== 'zbond-trusted') return;
  // Android Chrome (no SharedWorker): the frame asks for a port into this page's engine
  if (m.wantPort) { const p = trustedPort(); if (p) frame.contentWindow.postMessage({ t: 'zbond-port' }, location.origin, [p]); return; }
  // "Close" and "Back to ZBOND" inside the secure window: hide the dialog; a waiting request brings it back
  if (m.close) { tp.open = false; return; }
  // the frame reports its own content height: the idle console is short, a request makes it grow (style max-height caps it).
  // Set through CSSOM (not a style attribute): the page's CSP allows style-src 'self' only.
  if (m.height) {
    // CSP forbids inline styles: pick a prebuilt height class (the frame's content reports its own size)
    if (frame) {
      const steps = [200, 260, 320, 380, 440, 500, 560, 620, 680, 740];
      const h = steps.find((x) => x >= m.height) || 740;
      frame.className = 'tpanel-frame fh-' + h;
    }
    return;
  }
  tp.need = !!m.need;
  if (typeof m.locked === 'boolean') tp.locked = m.locked;
  // the sign-in form waits for "Get started" / "Sign in"; requests and the recovery key open the dialog by themselves
  tp.open = tp.need && (!m.setup || tp.asked);
}
// the approval toast moves aside while the panel is open, so the panel never hides it
watch(() => tp.open && tp.mode === 'page', (v) => document.documentElement.classList.toggle('tp-open', v), { immediate: true });
onMounted(() => window.addEventListener('message', onMsg));
onBeforeUnmount(() => window.removeEventListener('message', onMsg));
</script>

<template>
  <section v-if="tp.mode === 'page'" id="trusted-panel" :class="{ tpanel: true, open: tp.open }" aria-label="Approvals">
    <div class="tpanel-card" role="dialog" aria-modal="true" aria-label="Secure window">
    <header class="tpanel-head">
      <Icon name="lock" /><span class="t">Secure window</span>
      <span class="mute">{{ tp.locked ? 'locked' : tp.need ? 'waiting for you' : 'nothing to approve' }}</span>
      <button type="button" class="tpanel-x" aria-label="Close" title="Close (it comes back when something needs you)" @click="tp.open = false">✕</button>
    </header>
    <iframe :ref="(el) => { frame = el; }" id="trusted-frame" class="tpanel-frame" src="./trusted.html?embed=1" title="Secure window" :hidden="!tp.open"></iframe>
    </div>
  </section>
</template>
