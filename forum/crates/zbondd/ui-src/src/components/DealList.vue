<!-- Deal list (left pane of Chats). -->
<script setup>
import { st, select, unreadOf, go, refresh } from '../store.js';
import { computed } from 'vue';
import { personName, fmtWhen, escLabel, hiddenLink, outcomeDone, roleOf, caseTitle, peerLabel } from '../util.js';
import Icon from './Icon.vue';
import Avatar from './Avatar.vue';
// Next to the other person's name, say what *you* do, so “@alice · seller” is never read as “alice sells”.
const YOU = { buyer: 'you buy', seller: 'you sell', arbiter: 'you judge' };

function preview(m, d) {
  if (!m) return '';
  const who = m.mine ? 'You: ' : (d.link && d.link.arbiter ? peerLabel(d) : personName(d.peer_nick, d.peer)) + ': ';
  if (m.kind === 4) return who + 'transcript anchor';
  if (m.kind === 5) return who + 'presented deal history';
  if (m.kind === 6) { let l = m.answered ? 'answered the dispute' : escLabel(m);
    if (d.link && d.link.arbiter && !m.mine && l === 'opened a dispute') l = 'sent their side of the dispute';   // one side's chat cannot tell who opened it
    if (d.link && d.link.arbiter && m.mine && l === 'asked for the payout') l = 'sent the ruling to be co-signed';
    if (d.link && d.link.arbiter && m.mine && l === 'arbiter’s ruling') l = 'decided the dispute';
    return l === 'payout sent' ? 'Payout sent' : who + (l || 'safe payment in progress'); }
  if (m.kind === 1 && m.typed) {
    if (m.typed.type === 'terms') return who + 'offered ' + m.typed.amount + ' ZEC';
    if (m.typed.type === 'accept') return who + 'agreed to the price';
    return who + 'invalid terms message';
  }
  return who + (m.hidden ? '⚠ ' : '') + m.safe_text.replace(/\s+/g, ' ');
}

function sub(d) {
  if (d.escrow_done) return { text: 'Done · ' + outcomeDone(d.escrow_done), attn: false };
  if (d.peer_anchor) return { text: 'The other side wants to seal the chat history — review', attn: true };
  if (d.terms && d.terms.current && !d.terms.me_accepted) return { text: 'New terms wait for your acceptance', attn: true };
  if (!d.session) return { text: d.role === 'buyer' ? 'No session yet — open it' : 'Waiting for the buyer to open the session', attn: false };
  const p = st.previews[d.deal];
  if (!p || !p.last) return { text: 'Chat open · no messages yet', attn: false };
  return { text: preview(p.last, d), attn: !!p.last.hidden };
}

function marks(d) {
  const t = d.terms || {};
  if (d.escrow_done) return ['done', 'done', 'done', 'done'];
  return [true, !!(t.current || t.conflict), !!t.both, !!d.anchor_k].map((on, i) => (i === 1 && t.conflict ? 'alert' : on ? 'done' : ''));
}

// An arbiter has one chat with each side of a case: keep the two next to each other under one case heading.
const arb = (d) => !!(d.link && d.link.arbiter);
const shown = computed(() => {
  const list = st.deals.filter((d) => !hiddenLink(d)), out = [], seen = new Set();
  for (const d of list) {
    if (seen.has(d.deal)) continue;
    if (!arb(d)) { out.push({ d, head: false }); continue; }
    const pair = list.filter((x) => arb(x) && x.link.main === d.link.main).sort((a, b) => (a.link.side === 'buyer' ? -1 : 1) - (b.link.side === 'buyer' ? -1 : 1));
    pair.forEach((x, i) => { seen.add(x.deal); out.push({ d: x, head: i === 0 }); });
  }
  return out;
});

function unread(d) { return unreadOf(d); }
</script>

<template>
  <ul id="deals" class="deal-list" aria-label="Deal list">
    <template v-if="!st.dealsLoaded"><li v-for="i in 4" :key="i" class="skeleton sk-row"></li></template>
    <li v-else-if="st.dealsError" class="list-empty" role="alert">
      <Icon name="warn" />
      <p>Could not load your deals.</p>
      <span class="hint">{{ st.dealsError }}</span>
      <Btn cls="btn btn-sm" label="Retry" @click="refresh" />
    </li>
    <li v-else-if="!shown.length" class="list-empty">
      <Icon name="deals" />
      <p>No deals yet.</p>
    </li>
    <template v-for="{ d, head } in shown" v-else :key="d.deal">
    <li v-if="head" class="case-head"><Icon name="scale" /><span>{{ caseTitle(d) }}</span><span class="case-you">you judge</span></li>
    <li :class="{ 'case-chat': arb(d) }">
      <button type="button" :class="{ deal: true, sel: d.deal === st.current }" :aria-current="d.deal === st.current ? 'true' : undefined" @click="select(d.deal)">
        <Avatar :text="arb(d) ? (d.peer_nick || d.link.side) : caseTitle(d)" />
        <span class="deal-main">
          <span class="deal-top"><span class="deal-title">{{ arb(d) ? 'Chat with the ' + d.link.side : caseTitle(d) }}</span><span v-if="st.previews[d.deal] && st.previews[d.deal].last" class="deal-time">{{ fmtWhen(st.previews[d.deal].last.time) }}</span></span>
          <span :class="{ 'deal-sub': true, attn: sub(d).attn }">{{ sub(d).text }}</span>
          <span class="deal-meta"><span>{{ personName(d.peer_nick, d.peer) }}</span><template v-if="!(d.link && d.link.arbiter)"><span class="sep"></span><span class="role">{{ YOU[roleOf(d)] || roleOf(d) }}</span></template><span v-if="!d.link" class="mini-steps" title="Created · terms proposed · accepted by both · anchored"><i v-for="(c, i) in marks(d)" :key="i" :class="c || undefined"></i></span></span>
        </span>
        <span class="deal-side"><span v-if="unread(d) > 0" class="unread" :aria-label="unread(d) + ' new'">{{ unread(d) }}</span></span>
      </button>
    </li>
    </template>
  </ul>
</template>
