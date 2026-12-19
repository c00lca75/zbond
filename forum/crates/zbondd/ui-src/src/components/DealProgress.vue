<!-- The deal's progress at the top of its chat: every step with a check mark, and under the current one what to do now
     with its button, so a person never has to look for it in another panel. The full safe card (every option: dispute,
     appeal, guarantee, details) opens as a sheet over the same chat ("All safe options"). Steps come from ZBOND's own
     state (/api/deals terms, /api/escrow phase), never from the other side's words. -->
<script setup>
import { computed, ref, watch } from 'vue';
import { st, curDeal, itemSent, disputing, request, escrowOn } from '../store.js';
import { personName, outcomeDone, outcomeText } from '../util.js';
import Icon from './Icon.vue';
import Btn from './Btn.vue';

const p = defineProps({ hint: { type: String, default: '' }, act: { type: Object, default: null } });
const emit = defineEmits(['sheet']);
const open = ref(false);   // the whole list; folded, only the current step shows

const FINAL = ['RELEASED', 'REFUNDED', 'COMPENSATED'];
const d = computed(() => curDeal.value);
const e = computed(() => (st.esc && d.value && (st.esc.deal === d.value.deal || (d.value.link && st.esc.deal === d.value.link.main)) ? st.esc : null));
const ds = computed(() => (st.dstate && d.value && st.dstate.deal === d.value.deal ? st.dstate : null));
const price = computed(() => (e.value && e.value.setup && e.value.setup.amount) || (ds.value && ds.value.terms && ds.value.terms.current && ds.value.terms.current.amount) || '');
const appeal = computed(() => (e.value && e.value.sealed && e.value.forum && e.value.forum.appeal) || null);

const steps = computed(() => {
  const x = d.value;
  if (!x || x.link) return [];
  const E = e.value || {};
  const ph = E.phase || 'NONE';
  const fin = FINAL.includes(ph) || !!x.escrow_done;
  const buyer = x.role === 'buyer';
  const who = personName(x.peer_nick, x.peer);
  const disputes = (E.disputes || []).length > 0 || !!x.dispute;
  const funded = !!E.funded || ['FUNDED', 'SIGNING'].includes(ph) || fin;
  const safe = funded || (ph !== 'NONE' && ph !== 'SETUP' && ph !== 'FAILED');
  const s = [
    { key: 'started', title: 'Deal started', text: buyer ? 'You asked ' + who + ' to sell' + (x.title ? ' “' + x.title + '”' : '') : who + ' wants to buy' + (x.title ? ' “' + x.title + '”' : ''), done: true },
    { key: 'price', title: (x.terms && x.terms.both) || safe ? 'Price agreed' : 'Agree on the price', text: price.value ? price.value + ' ZEC, accepted by both of you' : 'Both of you accept the same price in the chat', done: !!(x.terms && x.terms.both) || safe },
    { key: 'safe', title: safe ? 'Safe set up' : 'Set up the safe', text: 'Money in it moves only when 2 of 3 agree', done: safe },
    { key: 'paid', title: funded ? (buyer ? 'You paid into the safe' : 'The buyer paid into the safe') : (buyer ? 'You pay into the safe' : 'The buyer pays into the safe'),
      text: funded ? (price.value ? price.value + ' ZEC is locked in the safe' : 'The money is locked in the safe') : E.paid_tx ? 'Payment sent, waiting for the Zcash network to confirm it' : 'Nothing is in the safe yet: 0 ZEC', done: funded },
  ];
  if (!disputes) {
    const sent = itemSent.value || fin;
    s.push({ key: 'sent', title: buyer ? (sent ? 'The seller sent the item' : 'The seller sends the item') : (sent ? 'You sent the item' : 'You send the item'), text: buyer ? 'Got it? Then pay the seller' : 'Tell the buyer in the chat when it is on its way', done: sent });
  } else {
    s.push({ key: 'dispute', title: 'Dispute opened', text: 'The money stays in the safe; an arbiter decides', done: true });
    s.push({ key: 'ruled', title: E.ruling || fin ? 'Arbiter decided' : 'The arbiter decides', text: E.ruling ? outcomeText(E.ruling.outcome || E.ruling) : 'The arbiter reads the chat you both show and decides', done: !!E.ruling || fin });
  }
  s.push({ key: 'done', title: fin ? 'Deal completed' : 'Deal completes', text: E.result && E.result.outcome ? outcomeDone(E.result.outcome) : ph === 'RELEASED' ? 'The money went to the seller' : ph === 'REFUNDED' ? 'The money went back to the buyer' : 'The money leaves the safe', done: fin });
  if (ph === 'FAILED') { const c = s.find((y) => !y.done); if (c) c.alert = true; }
  return s;
});
const cur = computed(() => steps.value.findIndex((x) => !x.done));
// on the price step the next thing is the price itself, in the chat below, whatever the safe would allow
const onPrice = computed(() => cur.value >= 0 && steps.value[cur.value].key === 'price');
const curHint = computed(() => {
  if (!onPrice.value) return p.hint;
  const x = d.value, t = x.terms || {};
  const who = personName(x.peer_nick, x.peer);
  if (t.me_accepted) return 'Waiting for ' + who + ' to accept your price in the chat below.';
  if (t.current) return 'Accept the price in the chat below, or offer another one.';
  return 'Offer a price in the chat below.';
});
const act = computed(() => (onPrice.value ? null : p.act));
const shown = computed(() => (open.value ? steps.value : steps.value.filter((_, i) => i === cur.value || (cur.value < 0 && i === steps.value.length - 1))));
// a new deal opens folded; the list unfolds by a tap
watch(() => d.value && d.value.deal, () => { open.value = false; });

function primary() {
  const a = act.value;
  if (!a) return;
  if (a.sheet) { emit('sheet'); return; }
  request('/api/escrow/' + a.path, Object.assign({ deal: st.esc.deal }, a.extra || {}));
}
function startDispute() { disputing.value = true; emit('sheet'); }
const canDispute = computed(() => !!(e.value && e.value.can && e.value.can.dispute && !(e.value.disputes || []).length));
</script>

<template>
  <section v-if="steps.length" id="deal-progress" class="dp" :class="{ open }" aria-label="Deal progress">
    <button type="button" class="dp-head" :aria-expanded="String(open)" @click="open = !open">
      <span class="dp-count">{{ cur < 0 ? 'Done' : 'Step ' + (cur + 1) + ' of ' + steps.length }}</span>
      <span class="dp-head-t">{{ d.title || 'Deal' }}{{ price ? ' · ' + price + ' ZEC' : '' }}</span>
      <Icon :name="open ? 'chevron-up' : 'chevron-down'" />
    </button>
    <ol class="dp-steps">
      <li v-for="(x, i) in shown" :key="x.key" :class="{ done: x.done, now: steps.indexOf(x) === cur, alert: x.alert }">
        <span class="dp-mark" aria-hidden="true"><Icon v-if="x.done" name="check" /><span v-else class="dp-dot"></span></span>
        <div class="dp-body">
          <strong class="dp-t">{{ x.title }}</strong>
          <span class="dp-x">{{ steps.indexOf(x) === cur && curHint ? curHint : x.text }}</span>
          <div v-if="steps.indexOf(x) === cur || (cur < 0 && i === shown.length - 1)" class="dp-acts">
            <Btn v-if="act" id="dp-act" cls="btn btn-primary" :label="act.label" :icon="act.icon || ''" @click="primary" />
            <Btn v-if="canDispute" id="dp-dispute" cls="btn btn-sm" label="Something wrong? Open a dispute" icon="warn" @click="startDispute" />
            <Btn v-if="appeal && (appeal.can_appeal || appeal.appeal)" id="dp-appeal" cls="btn btn-sm" :label="appeal.appeal ? 'Appeal: see the vote' : 'Disagree with the ruling? Appeal'" icon="scale" @click="emit('sheet')" />
            <Btn v-if="escrowOn && e" id="deal-safe-open" cls="btn btn-sm btn-ghost" label="All safe options" icon="shield" @click="emit('sheet')" />
          </div>
        </div>
      </li>
    </ol>
  </section>
</template>
