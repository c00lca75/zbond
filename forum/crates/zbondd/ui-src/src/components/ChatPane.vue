<!-- Conversation column: banner, messages (text via SafeText only), typed cards, composer. Sending a message needs
     no approval (FE-1 §5); everything else is a request to the ZBOND window. -->
<script setup>
import { ref, computed, watch, nextTick } from 'vue';
import { api, WEB } from '../api.js';
import { st, curDeal, request, refresh, notice, go, itemSent, disputing, maskCan, showSent } from '../store.js';
import { fmtTime, fmtDay, escLabel, outcomeDone, outcomeText, peerLabel, personName, escNext } from '../util.js';
import Icon from './Icon.vue';
import Btn from './Btn.vue';
import SafeText from './SafeText.vue';
import TermsMessage from './TermsMessage.vue';
import HistoryCard from './HistoryCard.vue';
import DealProgress from './DealProgress.vue';
import EscrowPanel from './EscrowPanel.vue';
// the safe card as a sheet over the chat; opens by itself when the person starts writing a dispute
const sheet = ref(false);
watch(() => disputing.value, (v) => { if (v) sheet.value = true; });
watch(() => curDeal.value && curDeal.value.deal, () => { sheet.value = false; });

// The other side by name ("@bob"); in an arbiter's case chat, by role ("Seller").
const peerWho = computed(() => { const d = curDeal.value; return !d ? 'They' : d.link && d.link.arbiter ? peerLabel(d) : personName(d.peer_nick, d.peer); });

// The payout may be sent over the arbiter's link chats, which this chat never shows: close the story here.
// The arbiter's decision reaches each party in its own chat with the arbiter; show it in the deal chat too.
const escRuling = computed(() => {
  const d = curDeal.value, e = st.esc;
  return d && !d.link && e && e.seat !== 3 && e.ruling ? outcomeText(e.ruling) : '';
});
const escClosed = computed(() => (st.esc && st.esc.result && st.esc.result.outcome ? outcomeDone(st.esc.result.outcome) : ''));

const scroller = ref(null);
const text = ref(null);
const draft = ref('');
const sending = ref(false);

const banner = computed(() => {
  const d = curDeal.value;
  if (st.offline) return 'offline';
  if (d && d.peer_anchor) return 'anchor';
  // a price offer to accept: its button is in the offer itself (TermsMessage), not in a banner over the chat
  return '';
});

const empty = computed(() => {
  const d = curDeal.value;
  if (!d) {
    if (!st.dealsLoaded) {
      if (st.dealsError) return { glyph: 'warn', title: 'Could not load your deals', text: st.dealsError, btn: 'retry' };
      return { glyph: 'hourglass', title: 'Loading deals…', text: WEB ? 'Your app is reading your chats on this device. The first time after sign-in this can take a few minutes.' : 'Talking to ZBOND on 127.0.0.1.', wait: true };
    }
    if (!st.deals.length) return { glyph: 'deals', title: 'No deals yet', text: 'Name the seller, what you buy and the price: the money waits in a safe until you get it. Or find someone in Search.', btn: 'new' };
    return { glyph: 'chat', title: 'Select a deal', text: 'Pick a conversation on the left.' };
  }
  if (!d.session) {
    if (d.role === 'buyer') return { glyph: 'lock', title: 'Open a post-quantum session', text: 'First contact: ZBOND checks the seller’s signed address certificate and runs an ML-KEM-1024 + X25519 handshake. You approve it in the ZBOND window.', btn: 'open' };
    return { glyph: 'hourglass', title: 'Waiting for the buyer', text: 'The buyer opens the session. Messages appear here as soon as the handshake arrives.', wait: true };
  }
  if (st.msgs && st.msgs.deal === d.deal && !st.msgs.list.length) return { glyph: 'lock', title: 'End-to-end encrypted', text: 'ZBOND encrypts every message to your counterparty only, with post-quantum keys. Say hello, then propose terms.' };
  return null;
});

/** Rows to render: day separators and messages; the history card is shown once per card (at its first part). */
const rows = computed(() => {
  const d = curDeal.value;
  if (!d || !d.session || !st.msgs || st.msgs.deal !== d.deal) return [];
  const cards = st.dstate && st.dstate.deal === d.deal ? st.dstate.cards : null;
  const out = [];
  let day = '';
  let disputed = false;
  const arbLink = !!(d.link && st.esc && st.esc.seat === 3);
  for (const m of st.msgs.list) {
    const dd = new Date(m.time * 1000).toDateString();
    if (dd !== day) { day = dd; out.push({ key: 'day' + dd, day: fmtDay(m.time) }); }
    const key = m.d + ':' + m.i + ':' + m.fp;
    if (m.kind === 5) {
      if (!(m.typed || {}).first) continue;
      out.push({ key, m, card: cards ? cards.find((x) => x.d === m.d && x.first_i === m.i) || null : null });
    } else if (m.kind === 6) {
      // escrow protocol: only the steps a person cares about, as one quiet line each
      let esc = escLabel(m);
      if (esc === 'opened a dispute') { if (disputed) esc = 'answered the dispute'; disputed = true; }
      let who = null;
      if (arbLink) {   // the arbiter's chat with one side: the payout is the safe's doing, the ruling is mine
        if (m.mine && esc === 'asked for the payout') esc = 'sent the decision';
        else if (!m.mine && esc === 'opened a dispute') esc = 'sent their side of the dispute';   // this chat alone cannot tell who opened it
        else if (m.mine && esc === 'arbiter’s ruling') esc = 'decided the dispute';
      }
      if (esc === 'payout sent') who = 'Safe';   // the safe pays out once 2 of 3 signed, whoever's app sent it
      if (esc) out.push({ key, m, esc, who });
    } else if (m.kind === 1 && m.typed && m.typed.type === 'accept' && out.length && out[out.length - 1].m && out[out.length - 1].m.kind === 1
      && out[out.length - 1].m.typed && out[out.length - 1].m.typed.type === 'terms' && out[out.length - 1].m.mine === m.mine) {
      continue;   // the proposer's own acceptance of the offer it just made: implied, not news
    } else out.push({ key, m });
  }
  return out;
});

function covered(d, m) {
  if (!d || !d.anchor_k) return false;
  return m.i < (m.d === 0 ? d.anchor_n0 : d.anchor_n1);
}

// Keep the view pinned to the newest message when it was at the bottom (or a deal was just opened).
let shownDeal = null;
watch(() => [st.msgs, st.dstate && st.dstate.cards], () => {
  const sc = scroller.value;
  if (!sc || !st.msgs) return;
  const first = shownDeal !== st.msgs.deal;
  const atBottom = first || sc.scrollTop + sc.clientHeight >= sc.scrollHeight - 60;
  shownDeal = st.msgs.deal;
  if (atBottom) nextTick(() => { sc.scrollTop = sc.scrollHeight; });
}, { flush: 'pre' });

function grow() { if (text.value) text.value.rows = Math.min(6, Math.max(1, draft.value.split('\n').length)); }

async function send() {
  const t = draft.value;
  if (!t.trim() || !st.current) return;
  sending.value = true;
  try {
    await api('POST', '/api/send', { deal: st.current, text: t });
    draft.value = '';
    await showSent();
    nextTick(grow);
  } catch (e) {
    notice(e.message, true);
  } finally {
    sending.value = false;
    nextTick(() => text.value && text.value.focus());
  }
  refresh();
}
function onKey(e) { if (e.key === 'Enter' && !e.shiftKey && !e.isComposing) { e.preventDefault(); send(); } }
/** The one button for the current step, next to the sentence that asks for it. */
const escAct = computed(() => {
  const e = st.esc;
  if (!escHint.value || !e || !e.can) return null;
  const c = maskCan(e.can, e.deal);
  if (c.create) return { label: 'Set up the safe', sheet: true, icon: 'shield' };
  if (c.confirm_setup) return { label: 'Confirm the safe', path: 'confirm-setup', icon: 'check' };
  if (c.rule) return { label: 'Decide the case', sheet: true, icon: 'scale' };
  if (c.join) return { label: 'Join the safe', path: 'join' };
  if (c.seal) return { label: 'Seal the arbiter seat', path: 'seal' };
  if (c.deposit) return { label: 'Pay ' + e.setup.amount + ' ZEC', path: 'deposit' };
  if (c.deposit_collateral) return { label: 'Pay the guarantee', path: 'deposit' };
  if (c.cosign && e.request) return { label: e.seat === 2 && e.request.outcome === 'release' ? 'Receive the money' : e.seat === 1 && e.request.outcome === 'refund' ? 'Get my money back' : 'Sign', path: 'cosign', extra: { pczt_hash: e.request.pczt_hash } };
  if (c.disclose && !e.shared) return { label: 'Show our chat to the arbiter', path: 'disclose' };
  // the buyer is offered "pay the seller" as the step only once the seller says the item is on its way
  if (c.release && !e.disputes.length && itemSent.value && !disputing.value) return { label: 'I got it — pay the seller', path: 'outcome', extra: { outcome: 'release' } };
  return null;
});
const escHint = computed(() => {
  const d = curDeal.value;
  // The arbiter's case lives in its link chats, so it sees its next step there; the two parties see it in the deal chat.
  if (!d || (d.link && st.esc && st.esc.seat !== 3) || d.escrow_done || !st.esc || st.esc.error || !st.esc.can) return '';
  return escNext(st.esc, itemSent.value, !!(curDeal.value && curDeal.value.terms && curDeal.value.terms.both), disputing.value, st.info);
});
</script>

<template>
  <section class="chat-col" aria-label="Conversation">
    <div id="banner" :class="{ banner: true, err: banner === 'offline' }" :hidden="!banner">
      <template v-if="banner === 'offline'"><Icon name="warn" /><span>{{ WEB ? 'The app on this page stopped answering. Retrying… If this stays, reload the page.' : 'Cannot reach ZBOND on 127.0.0.1. Retrying…' }}</span></template>
      <template v-else-if="banner === 'anchor'"><Icon name="anchor" /><span>{{ peerWho }} asks you to co-sign a proof of this chat (it shows only how many messages there were, never what was written). Nothing is signed on its own: review it in the {{ WEB ? 'secure window' : 'ZBOND window' }}.</span>
        <Btn id="anchor-cosign" cls="btn btn-sm btn-primary" label="Review and co-sign" @click="request('/api/anchor', { deal: curDeal.deal })" /></template>
    </div>
    <DealProgress v-if="!banner && curDeal && !curDeal.link" :hint="escHint" :act="escAct" @sheet="sheet = true" />
    <div v-if="!banner && escHint && curDeal && curDeal.link" id="next-banner" class="next-banner"><Icon name="info" /><span>{{ escHint }}</span>
      <Btn v-if="escAct && !escAct.sheet" id="next-act" cls="btn btn-sm btn-primary" :label="escAct.label" @click="request('/api/escrow/' + escAct.path, Object.assign({ deal: st.esc.deal }, escAct.extra || {}))" />
      <!-- narrow screens: the safe panel is on the other tab, so the hint gets a button that opens it -->
      <button v-else-if="st.esc.can.create || st.esc.phase !== 'NONE'" id="next-open" type="button" class="btn btn-sm btn-primary" @click="sheet = true">{{ st.esc.can.create ? 'Set up the safe' : st.esc.seat === 3 ? 'Open the case' : 'See the safe' }}</button></div>
    <div id="scroller" ref="scroller" class="scroller" tabindex="-1">
      <ol id="messages" class="messages" aria-live="polite" aria-relevant="additions">
        <template v-for="r in rows" :key="r.key">
          <li v-if="r.day" class="day">{{ r.day }}</li>
          <li v-else-if="r.m.kind === 4" class="sysmsg" :title="'fingerprint ' + r.m.fp"><Icon name="anchor" /><span>{{ r.m.mine ? 'You' : 'Counterparty' }} · transcript anchor record</span><span class="t">{{ fmtTime(r.m.time) }}</span></li>
          <li v-else-if="r.esc" class="sysmsg esc-sys"><Icon name="shield" /><span>{{ r.who || (r.m.mine ? 'You' : peerWho) }} · {{ r.esc }}</span><span class="t">{{ fmtTime(r.m.time) }}</span></li>
          <TermsMessage v-else-if="r.m.kind === 1" :m="r.m" :peer="peerWho" />
          <HistoryCard v-else-if="r.m.kind === 5" :m="r.m" :c="r.card" :d="curDeal" />
          <li v-else :class="{ msg: true, mine: r.m.mine, flagged: r.m.hidden }" tabindex="-1">
            <div class="bubble">
              <div v-if="r.m.hidden" class="warn-chip" title="This message contains invisible or text-direction characters. They are shown as ⟦U+XXXX⟧."><Icon name="warn" />Hidden characters revealed</div>
              <SafeText cls="body" :text="r.m.safe_text" :hidden="r.m.hidden" />
              <div class="meta"><span>{{ fmtTime(r.m.time) }}</span><span v-if="covered(curDeal, r.m)" :title="'Covered by transcript anchor #' + curDeal.anchor_k"><Icon name="anchor" /></span><span v-if="r.m.mine" title="Encrypted by ZBOND and posted to the relay"><Icon name="checks" /></span></div>
            </div>
          </li>
        </template>
        <li v-if="escRuling" id="esc-ruling" class="sysmsg esc-sys"><Icon name="shield" /><span>The arbiter decided · {{ escRuling }}</span></li>
        <li v-if="escClosed" id="esc-closed" class="sysmsg esc-sys"><Icon name="shield" /><span>{{ st.esc.result.outcome === 'release' ? 'Deal complete' : 'Deal closed' }} · {{ escClosed }}</span></li>
      </ol>
      <div id="chat-empty" class="chat-empty" :hidden="!empty">
        <div v-if="empty" class="empty-card">
          <div class="empty-glyph"><Icon :name="empty.glyph" :cls="empty.wait ? 'spin' : ''" /></div>
          <h3>{{ empty.title }}</h3>
          <p>{{ empty.text }}</p>
          <Btn v-if="empty.btn === 'new'" cls="btn btn-primary" label="New deal" icon="plus" @click="go('home')" />
          <Btn v-else-if="empty.btn === 'retry'" cls="btn btn-primary" label="Retry" @click="refresh" />
          <Btn v-else-if="empty.btn === 'open'" cls="btn btn-primary" label="Open PQ session" icon="lock" @click="request('/api/open', { deal: curDeal.deal })" />
        </div>
      </div>
    </div>
    <!-- the safe card with every option, over this chat (not in another panel) -->
    <div v-if="sheet && curDeal" id="safe-sheet" class="sheet-wrap" @click.self="sheet = false">
      <div class="sheet" role="dialog" aria-modal="true" aria-label="Safe payment">
        <div class="sheet-head"><strong>Safe payment</strong><button id="safe-sheet-close" type="button" class="icon-btn" aria-label="Close" @click="sheet = false"><Icon name="x" /></button></div>
        <div class="sheet-body"><EscrowPanel /></div>
      </div>
    </div>
    <div id="composer" class="composer" :hidden="!(curDeal && curDeal.session)">
      <div class="composer-box">
        <label for="text" class="visually-hidden">Message</label>
        <textarea id="text" ref="text" v-model="draft" rows="1" maxlength="8000" placeholder="Write a private message…" @input="grow" @keydown="onKey"></textarea>
        <button id="send" type="button" class="btn btn-primary btn-icon" aria-label="Send message" :disabled="sending" @click="send"><Icon name="send" /></button>
      </div>
      <p class="composer-hint">{{ st.esc && st.esc.shared ? 'Only you and the other person can read this chat — and the arbiter, since you showed it to them.' : 'Only you and the other person can read this chat.' }}</p>
    </div>
  </section>
</template>
