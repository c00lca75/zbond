<!-- Web build (D-88) of Onboarding.vue: ZBOND runs inside this browser (a SharedWorker); keys are unlocked and every
     sensitive action is approved in the secure (trusted) window, a dialog over this page (D-103). Shown until the tab is paired. -->
<script setup>
const LOGO = 'logo-mark.png';
import { reactive } from 'vue';
import { st } from '../store.js';
import { openTrusted, setStateHook, engineState } from '../api.js';
import Icon from '../components/Icon.vue';

const es = reactive({ ...engineState });
setStateHook((s) => Object.assign(es, s));
// D-103: the secure window opens over this page
function start() { openTrusted(); }
</script>

<template>
  <main id="unpaired" class="onboard onb2">
    <div class="onb-phone">
      <header class="onb-top"><span class="onb-brand"><img class="onb-mark" :src="LOGO" alt="" width="26" height="26">zbond</span>
        <span class="onb-chip">Zcash testnet</span></header>
      <!-- a quiet showcase: the three things a deal is made of, one after another -->
      <div class="onb-hero" aria-hidden="true">
        <div class="onb-stage">
          <div class="onb-card c1">
            <div class="onb-row"><span class="onb-av">A</span><b>@alice</b><span class="onb-t">2m</span></div>
            <p>Is the phone still for sale? I can pay 1 ZEC.</p>
            <div class="onb-row onb-me"><p>Yes. Pay into the safe, I ship today.</p></div>
            <div class="onb-foot"><Icon name="lock" /> end-to-end, post-quantum</div>
          </div>
          <div class="onb-card c2">
            <span class="onb-lbl">In the safe</span>
            <div class="onb-big">1.00 <small>ZEC</small></div>
            <div class="onb-seats"><span class="on">Buyer</span><span class="on">Seller</span><span>Arbiter</span></div>
            <div class="onb-foot">money moves when 2 of 3 agree</div>
          </div>
          <div class="onb-card c3">
            <span class="onb-lbl">Dispute</span>
            <div class="onb-dice"><span></span><span></span><span></span><span></span></div>
            <p>An arbiter is drawn by lot from a Zcash block. Until then nobody knows the deal exists.</p>
          </div>
        </div>
      </div>
      <h1 class="onb-h">Buy and sell with anyone, privately</h1>
      <p class="onb-sub">Your payment waits in a shielded Zcash safe until you get what you paid for. Your keys stay in this browser.</p>
      <button id="open-trusted" class="onb-btn onb-primary" type="button" @click="start()">{{ es.vault === 'locked' ? 'Sign in' : 'Get started' }}</button>
      <button v-if="es.vault !== 'open'" id="have-account" class="onb-btn onb-ghost" type="button" @click="openTrusted(true)">{{ es.vault === 'locked' ? 'Use another account' : 'I already have an account' }}</button>
      <p class="onb-note" v-if="es.vault === 'open'">Signed in — opening your account…</p>
      <p class="onb-note" v-else>A small <strong>secure window</strong> opens over this page. You {{ es.vault === 'locked' ? 'enter your password' : 'choose a password' }} there, and approve payments in it.</p>
      <details class="onboard-more onb-more"><summary>How is this safe?</summary>
        <p>Your keys, chats and wallet stay inside this browser, encrypted with your password (Argon2id + AES-256-GCM),
          in a worker this page cannot read. Every sensitive action waits for your approval in the secure window. Post-quantum encryption: ML-KEM-1024 + X25519. The safe is a 2-of-3 Zcash
          wallet shared by buyer, seller and an arbiter. Open this app only from its published release.</p>
      </details>
      <p id="pair-error" class="alert" role="alert" :hidden="!st.pairError && !es.dead"><template v-if="st.pairError || es.dead"><Icon name="warn" /><span>{{ es.dead || st.pairError }}</span></template></p>
    </div>
  </main>
</template>
