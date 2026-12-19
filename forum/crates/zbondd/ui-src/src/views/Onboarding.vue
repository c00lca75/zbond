<!-- Unpaired / onboarding page (also the revoked state: the 401 message is shown as an alert). -->
<script setup>
import { st } from '../store.js';
import Icon from '../components/Icon.vue';
</script>

<template>
  <main id="unpaired" class="onboard">
    <div class="onboard-card">
      <div class="onboard-glyph" aria-hidden="true"><Icon name="lock" /></div>
      <h1>Pair this tab with ZBOND</h1>
      <p class="lead">This page is only a window. Your keys, sessions and transcripts stay inside the local
        <strong>ZBOND</strong> daemon, and every sensitive action is approved there, not here.</p>
      <ol class="steps">
        <li>
          <span class="step-ico"><Icon name="terminal" /></span>
          <div><h2>Start ZBOND</h2>
            <p>It listens on <code>127.0.0.1</code> only and verifies this UI against <code>ui.lock</code>.</p>
            <pre class="cmd">zbondd --home ~/.zbond --relay ~/.zbond-relay --port 8787 \
     --node http://127.0.0.1:7650</pre>
            <p>The optional <code>--node</code> shows the network read-only, through ZBOND.</p></div>
        </li>
        <li>
          <span class="step-ico"><Icon name="link" /></span>
          <div><h2>Open the pairing link</h2>
            <p>Use the one-time link printed in the ZBOND window. The code is erased from the address bar at once,
              and the session token lives only in this tab's memory.</p>
            <pre class="cmd">http://127.0.0.1:8787/#pair=…</pre></div>
        </li>
        <li>
          <span class="step-ico"><Icon name="shield" /></span>
          <div><h2>Approve in the ZBOND window</h2>
            <p>Deals, terms, sessions, anchors, profile, reputation and disclosure wait for <code>y &lt;id&gt;</code> in ZBOND.</p></div>
        </li>
      </ol>
      <p class="hint">Reloaded the page? Type <code>pair</code> in the ZBOND window for a fresh link.</p>
      <p id="pair-error" class="alert" role="alert" :hidden="!st.pairError"><template v-if="st.pairError"><Icon name="warn" /><span>{{ st.pairError }}</span></template></p>
    </div>
  </main>
</template>
