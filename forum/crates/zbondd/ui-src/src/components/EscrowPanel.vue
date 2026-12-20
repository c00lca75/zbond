<!-- Escrow card of the inspector (DC-1 §12, FE-1 §8d). Read-only: everything shown is computed by ZBOND from the chat
     and its own lightwalletd. Every button only *requests* an action; money moves or a key signs only after
     `y <id>` in the ZBOND window (WYSIWYS summary + fingerprint). Opening a dispute sends a chat message only. -->
<script setup>
import { ref, computed, watch, onUnmounted, nextTick } from 'vue';
import { st, escrowOn, escDeal, request, openDispute, curDeal, notice, itemSent, copy, disputing, sent as isSent, sentDone, maskCan } from '../store.js';
import { api } from '../api.js';
import { HEX64, short, outcomeText, outcomeDone, escNext, knownNicks, isSealed, sealSteps, personName } from '../util.js';
import Icon from './Icon.vue';
import Badge from './Badge.vue';
import Btn from './Btn.vue';
import Fingerprint from './Fingerprint.vue';
import Alert from './Alert.vue';

const e = computed(() => (st.esc && st.esc.deal === escDeal.value ? st.esc : null));
const w = computed(() => st.wallet);
// an approved action hides its button until the forum chain and this device's replay show the result
const can = computed(() => maskCan(e.value && e.value.can, escDeal.value));
const waitingChain = computed(() => !!e.value && sentDone(escDeal.value));
const arbiter = ref('');
// People you already know from your other chats, as arbiter suggestions. Built on this device from your own deal
// list; nothing is looked up or sent. The seller of this deal and you are left out.
const knownPeople = computed(() => knownNicks(st.deals, curDeal.value, st.prof && st.prof.profile ? st.prof.profile.nick : null));
const arbErr = ref('');
const reason = ref('');
watch(() => st.esc && st.esc.deal, () => { disputing.value = false; });
// opening the form puts the cursor in it and brings "Send dispute" into view (on a phone it may sit below the fold)
const setDisputing = (v) => {
  disputing.value = v;
  if (v) nextTick(() => {
    const t = document.getElementById('esc-reason'), b = document.getElementById('esc-dispute-send');
    if (t) t.focus({ preventScroll: true });
    if (b) b.scrollIntoView({ block: 'nearest', behavior: 'smooth' });
  });
};
const PHASES = ['SETUP', 'FUNDING', 'FUNDED', 'SIGNING', 'RELEASED', 'REFUNDED', 'COMPENSATED'];
const FINAL = ['RELEASED', 'REFUNDED', 'COMPENSATED'];
const collateral = ref('');
const damage = ref('');
const damageErr = ref('');
// "1.5" ZEC → 150000000 zat, exactly (no floating point); null if not a valid amount
function zat(txt) {
  const m = /^(\d{1,8})(?:\.(\d{1,8}))?$/.exec(String(txt).trim());
  if (!m) return null;
  return Number(m[1]) * 1e8 + Number((m[2] || '').padEnd(8, '0'));
}
// А-60.1: with a forum node the arbiter seat is sealed to the validators: nobody is named, one is drawn by lot after a
// dispute (the progress comes from ZBOND's own replay of the forum chain, `forum{…}` of the escrow status)
const sealed = computed(() => isSealed(e.value, st.info));
const F = computed(() => (e.value && e.value.sealed && e.value.forum) || null);
// А-110: appeal of the ruling and the arbiter's stake cover, from ZBOND's own replay of the forum chain
const AP = computed(() => {
  const a = F.value && F.value.appeal;
  if (!a) return null;
  return { ...a, can_appeal: a.can_appeal && !isSent('/api/escrow/appeal', escDeal.value),
    cover: a.cover && { ...a.cover, can_set: a.cover.can_set && !isSent('/api/escrow/cover', escDeal.value) } };
});
/** The drawn arbiter's name: the party's own (hidden) link chat to it carries the directory name. */
const arbName = computed(() => {
  const a = F.value && F.value.arbiter;
  if (!a) return '';
  const d = st.deals.find((x) => x.peer === a && x.peer_nick);
  return d ? '@' + d.peer_nick : '';
});
const steps = computed(() => (e.value ? sealSteps(e.value, arbName.value) : []));
// the chain refused my seal (ZBOND then asks again): say so next to the button, in ZBOND's own words
const sealErr = computed(() => {
  if (!can.value.seal) return '';
  const x = [...((e.value && e.value.events) || [])].reverse().find((t) => /EscrowSeal: /.test(t));
  const m = x && /EscrowSeal: (.+)$/.exec(x);
  return m ? 'The forum chain did not take your last seal (' + m[1] + '). Seal again.' : '';
});
// the buyer's payment waits for the validators' checks (deposit gate, from the own replay)
const depositLocked = computed(() => !!(F.value && e.value.seat === 1 && e.value.agreed && !e.value.funded && !F.value.deposit_allowed && !e.value.disputes.length));
const offReason = computed(() => (st.info && st.info.escrow && st.info.escrow.reason) || 'not in this build');

// D-104 (А-92): the arbiter's stake must cover the deal. On a forum chain with arbiter stakes (D-87) the lottery
// draws only an arbiter whose free stake covers the case; `cover` is the largest free stake now (ZBOND's own replay).
// A named arbiter (no forum node) holds no stake.
const cover = ref({ staked: false, best_zat: 0, best: '0' });
async function loadCover() { try { cover.value = await api('GET', '/api/escrow/cover'); } catch (x) { /* no node */ } }
loadCover();
const STAKE = computed(() => (sealed.value && cover.value.staked ? cover.value.best : '0'));
/** zat of a "1.5" ZEC string (display only) */
function zatOf(v) { const n = Number(String(v || '').replace(/[^0-9.]/g, '')); return Math.round(n * 1e8); }
const curTerms = computed(() => (st.dstate && st.dstate.terms && st.dstate.terms.current) || null);   // the deal's /api/state
const termsZat = computed(() => (curTerms.value ? zatOf(curTerms.value.amount) : 0));
// D-100: on the mainnet a deal holds at most `deal_cap_zat` (price + the seller's guarantee)
const isMain = computed(() => !!(st.info && st.info.escrow && st.info.escrow.network === 'main'));
const dealCapZat = computed(() => (st.info && st.info.escrow && st.info.escrow.deal_cap_zat) || 0);
const capLeft = computed(() => (dealCapZat.value ? Math.max(0, dealCapZat.value - termsZat.value) / 1e8 : 0));
const covered = (amt) => sealed.value && cover.value.staked && cover.value.best_zat >= amt;
// Each party accepts it in its own secure window: the approval text carries the same warning (ZBOND).
function create() {
  const a = arbiter.value.trim().replace(/^@/, '').toLowerCase();
  if (!a && !sealed.value) { arbErr.value = 'Type the name of the arbiter you both agreed on.'; return; }
  const who = sealed.value ? {} : HEX64.test(a) ? { arbiter: a } : { arbiter_nick: a };
  let c = 0;
  if (collateral.value.trim() !== '') {
    c = zat(collateral.value);
    if (c === null) { arbErr.value = 'Collateral: an amount in ZEC, like 0.5 (up to 8 decimals).'; return; }
  }
  if (isMain.value && dealCapZat.value && termsZat.value + c > dealCapZat.value) {
    arbErr.value = 'On the Zcash mainnet a deal holds at most ' + (dealCapZat.value / 1e8) + ' ZEC together with the seller’s guarantee: the price is ' +
      (curTerms.value ? curTerms.value.amount : '?') + ' ZEC, so the guarantee can be at most ' + capLeft.value + ' ZEC.';
    return;
  }
  arbErr.value = '';
  request('/api/escrow/create', { deal: escDeal.value, ...who, collateral_zat: c, pay: true });
}
async function sent() {
  try { await api('POST', '/api/send', { deal: escDeal.value, text: 'I’ve sent the item. It is on its way.' }); notice('Told the buyer the item is on its way'); } catch (x) { notice(x.message, true); }
}
const act = (path, extra) => request('/api/escrow/' + path, Object.assign({ deal: escDeal.value }, extra || {}));
const side = ref('');
async function sendSide() { if (await openDispute(escDeal.value, side.value)) side.value = ''; }
async function dispute() {
  const r = await openDispute(escDeal.value, reason.value);
  if (r) {
    reason.value = ''; disputing.value = false;
    // the arbiter reads the chat only if this side shows it: offer it at once (the window may say no). With a sealed
    // seat there is no arbiter yet: the offer comes once the chain has drawn one.
    if (r === 'sent') act('disclose');
  }
}
// Arbiter: the deal chat as the parties showed it (ZBOND verifies and merges both copies). Polled while the dispute is open.
const tr = ref(null);
let trTimer = null;
async function loadTr() {
  if (!e.value || e.value.seat !== 3 || !e.value.disputes.length) { tr.value = null; return; }
  try { tr.value = await api('GET', '/api/escrow/transcript?deal=' + e.value.deal); } catch (x) { tr.value = null; }
}
watch(() => (e.value && e.value.seat === 3 && e.value.disputes.length ? e.value.deal : ''), (d) => {
  clearInterval(trTimer); trTimer = null; tr.value = null;
  if (d) { loadTr(); trTimer = setInterval(loadTr, 5000); }
}, { immediate: true });
onUnmounted(() => clearInterval(trTimer));
function compensate() {
  const d = zat(damage.value);
  if (!d) { damageErr.value = 'Compensation: an amount in ZEC above 0.'; return; }
  if (d > e.value.setup.collateral_zat) { damageErr.value = 'At most the collateral (' + e.value.setup.collateral + ' ZEC).'; return; }
  damageErr.value = '';
  act('outcome', { outcome: 'compensate:' + d });
}
const notes = computed(() => (e.value && e.value.chain && e.value.chain.notes) || []);

// Shown inside the Safe payment card itself, so it points down instead of at the card.
const next = computed(() => { const t = escNext(e.value, itemSent.value, !!(curDeal.value && curDeal.value.terms && curDeal.value.terms.both), disputing.value, st.info); return t && t.replace(' in the Safe payment card', ' below'); });
/** The arbiter has not joined (maybe declined: that is silent). No money can be in this safe yet, so the buyer may
 *  simply start the same purchase again as a new deal and pick someone else there. */
const noArbiter = computed(() => !!e.value && !sealed.value && e.value.seat === 1 && e.value.phase === 'SETUP' && e.value.dkg
  && !e.value.dkg.joined.includes('arbiter') && !!e.value.invite && !!curDeal.value && !!curDeal.value.peer);
const restarted = ref({});   // deal -> a new deal was already asked for (one click, one new deal)
async function startAgain() {
  const d = curDeal.value, i = e.value.invite;
  if (restarted.value[d.deal]) return;
  restarted.value[d.deal] = true;
  const t = st.dstate && st.dstate.deal === d.deal && st.dstate.terms && st.dstate.terms.current;
  const days = t && t.deadline ? Math.min(365, Math.max(1, Math.round((t.deadline - Date.now() / 1000) / 86400))) : undefined;
  if (await request('/api/start', { peer: d.peer, title: d.title || 'Deal', amount: String(i.amount).replace(/[^0-9.]/g, ''), days }))
    notice('A new deal with the same seller, item and price waits for your approval. Choose another arbiter there.');
  else restarted.value[d.deal] = false;
}
/** The payout waiting for my signature, in my own words (I am the one who gets the money, or not). */
function forMe(o, seat) {
  if (seat === 1 && o === 'refund') return 'you get your money back';
  if (seat === 1 && /^compensate:/.test(o || '')) return 'you get your money back, plus compensation';
  if (seat === 2 && o === 'release') return 'the money goes to you';
  return outcomeText(o);
}
const reqLine = computed(() => {
  const r = e.value && e.value.request;
  if (!r) return '';
  if (r.from === 'arbiter') return 'The arbiter decided: ' + forMe(r.outcome, e.value.seat) + '.';
  if (r.from === 'buyer' && r.outcome === 'release') return e.value.seat === 2 ? 'The buyer confirmed they got the item: the money goes to you.' : 'The buyer confirmed they got the item.';
  if (r.from === 'seller' && r.outcome === 'refund') return e.value.seat === 1 ? 'The seller agreed to give your money back.' : 'The seller agreed to refund the buyer.';
  return 'The ' + r.from + ' asks to ' + outcomeText(r.outcome) + '.';
});
const signLabel = computed(() => {
  const r = e.value && e.value.request;
  if (!r) return 'Sign';
  const s = e.value.seat;
  if (s === 1 && r.outcome !== 'release') return 'Get my money back';
  if (s === 2 && r.outcome === 'release') return 'Receive the money';
  return 'Sign: ' + outcomeText(r.outcome);
});
const outcome = computed(() => (e.value && e.value.result && e.value.result.outcome) || (curDeal.value && curDeal.value.escrow_done) || null);
// the payout is sent but not mined yet: say so, or the card and the banner disagree
const onWay = computed(() => !!(e.value && e.value.result && e.value.result.chain && e.value.result.chain.mined === false));
const done = computed(() => !!e.value && (FINAL.includes(e.value.phase) || !!outcome.value));
const step = computed(() => {
  const x = e.value; if (!x) return 0;
  if (FINAL.includes(x.phase) || outcome.value) return 5;
  if (x.phase === 'FUNDED' || x.phase === 'SIGNING') return 4;
  if (x.agreed) return 3;
  return x.phase === 'NONE' ? (can.value.create ? 2 : 1) : 2;
});
// a dispute replaces "Deliver": the arbiter decides; after a refund the last step is not "Done" but "Closed"
const STEPS = computed(() => ['Price', 'Safe', 'Pay',
  e.value && e.value.disputes && e.value.disputes.length ? 'Dispute' : 'Deliver',
  outcome.value && outcome.value !== 'release' ? 'Closed' : 'Done']);
// a new step puts its next action at the top of the panel: scroll back there, or the step pills and the hint stay hidden
const box = ref(null);
const debug = /[?&]debug\b/.test(location.search) || /[?&]debug\b/.test(location.hash) || !!globalThis.__zbondWalk;
watch(step, (n, o) => {
  if (!box.value || n === o) return;
  for (let el = box.value.parentElement; el; el = el.parentElement) {
    if (el.scrollHeight > el.clientHeight && /(auto|scroll)/.test(getComputedStyle(el).overflowY)) { el.scrollTo({ top: 0, behavior: 'smooth' }); break; }
  }
});
</script>
<template>
  <section id="escrow" ref="box" class="card">
    <div class="card-head"><Icon name="escrow" /><h3>Safe payment</h3>
      <Badge v-if="e && e.phase === 'FAILED'" id="esc-phase" :text="e.phase" :cls="FINAL.includes(e.phase) ? 'badge-solid' : e.phase === 'FAILED' ? 'badge-alert' : 'badge-quiet'" />
    </div>
    <div class="card-body esc">
      <div v-if="!escrowOn" class="empty-inline"><span id="esc-off">Escrow: {{ offReason }}</span></div>
      <template v-else-if="e && e.error"><Alert :msg="e.error" /></template>
      <div v-else-if="!e" class="skeleton sk-card"></div>
      <template v-else>
        <ol class="esc-progress" aria-label="Deal steps"><li v-for="(x, i) in STEPS" :key="x" :class="{ on: i + 1 === step, past: i + 1 < step }">{{ i + 1 }} {{ x }}</li></ol>
        <div v-if="done" id="esc-done" class="esc-done" :class="{ back: outcome !== 'release' }"><Icon :name="outcome === 'release' ? 'check' : 'shield'" /><div><strong>{{ outcome === 'release' ? (e.seat === 2 ? 'Paid to you' : 'Deal complete') : outcome === 'refund' ? (e.seat === 1 ? 'Refunded to you' : 'Refunded to the buyer') : 'Deal closed by the arbiter' }}{{ onWay ? ' · sent, confirming' : '' }}</strong>
          <p>{{ outcome === 'release' ? (e.seat === 2 ? 'The money is yours: it was sent from the safe to your wallet.' : 'The money was sent from the safe to the seller.') : outcome === 'refund' ? (e.seat === 1 ? 'Your money came back from the safe to your wallet.' : e.seat === 2 ? 'The money went back to the buyer, so this deal pays you nothing. If you already sent the item, ask the buyer in the chat to send it back.' : 'The money went back to the buyer.') : 'The buyer got the payment back plus compensation; the rest of the guarantee went to the seller.' }}
            <template v-if="e.result && e.result.chain && e.result.chain.value"> {{ outcome === 'release' ? (e.seat === 2 ? 'You got' : 'The seller got') : outcome === 'refund' ? (e.seat === 1 ? 'You got back' : 'The buyer got back') : 'Paid out:' }} {{ e.result.chain.value }} ZEC (the price minus a tiny network fee).</template><template v-if="e.seat !== 3 && (outcome === 'release') === (e.seat === 2)"> It shows in your balance within a few minutes.</template></p></div></div>
        <details v-if="done && e.seat !== 3 && curDeal && curDeal.session && !curDeal.link" id="esc-proof" class="esc-opt"><summary>Proof that this deal happened</summary>
          <p class="card-note">{{ curDeal.anchor_k ? 'You both sealed this chat (seal #' + curDeal.anchor_k + '). It counts in your Profile under “Deals you can prove”.' : 'Seal the chat history: you sign how many messages there were, the other person co-signs, and the deal counts in both your Profiles as proven. Nothing you wrote is revealed.' }}</p>
          <Btn v-if="!curDeal.anchor_k && !isSent('/api/anchor', curDeal.deal)" id="esc-seal" cls="btn btn-sm" label="Seal the chat as proof" icon="shield" title="The other person co-signs it — approve in the secure window" @click="request('/api/anchor', { deal: curDeal.deal })" />
        </details>
        <details v-if="done && e.result && e.result.chain && e.result.chain.receipts && e.result.chain.receipts.length" id="esc-receipts" class="esc-opt"><summary>Proof of payment for someone else</summary>
          <p class="card-note">Copy the proof and send it to whoever needs it. They see only this one payment (amount, address, memo), nothing else about the deal, and check it on the Zcash chain.</p>
          <div v-for="r in e.result.chain.receipts" :key="r.action" class="esc-receipt">
            <span class="lbl">{{ r.value }} ZEC to the {{ r.to.replace(' payout', '').replace(' refund', '').replace(' fee', '') }}</span>
            <Btn cls="btn btn-sm" label="Copy proof" icon="copy" @click="copy(r.cmd, 'Proof of payment')" />
            <details class="esc-opt"><summary>For experts: what is copied</summary><code class="mono esc-cmd">{{ r.cmd }}</code></details>
          </div>
        </details>
        <template v-if="!done">
        <div v-if="e.prepay && !e.paid_tx" class="esc-cover ok" data-test="prepay" role="status">
          <strong>Your {{ e.prepay }} ZEC go into the safe by themselves</strong>
          <span>You already approved this payment. It is sent as soon as the seller joins and your app has checked the safe. Nothing more to press.</span>
          <span v-if="e.prepay_err" class="bad-text">Waiting: {{ e.prepay_err }}</span>
        </div>
        <div v-else-if="e.paid_tx && e.phase === 'FUNDING'" class="esc-cover ok" data-test="paid" role="status">
          <strong>Paid. The money is on its way into the safe</strong>
          <span>It shows here in a few minutes. Don’t pay again.</span>
        </div>
        <p class="card-note">{{ sealed ? 'Money in the safe moves only when 2 of 3 agree: you two, or one of you and an arbiter drawn by lot after a dispute.' : 'Money in the safe moves only when 2 of 3 people agree: buyer, seller, arbiter.' }}</p>
        <p id="esc-next" class="esc-next"><Icon name="info" /><span>{{ next }}</span></p>
        <Btn v-if="noArbiter && !restarted[curDeal.deal]" id="esc-again" cls="btn btn-sm" label="Start again with another arbiter" icon="plus" title="Opens a new deal with the same seller, item and price; nothing was paid into this safe" @click="startAgain" />

        <!-- member wallet (buyer pays from it, seller is paid to its address) -->
        <div v-if="e.seat !== 3 && w" class="esc-block">
          <span class="lbl">Your wallet</span>
          <template v-if="w.exists">
            <dl class="kv"><dt :title="'Address: ' + w.ua">Balance</dt><dd class="tnum">{{ w.balance != null ? w.balance + ' ZEC' : '—' }}<span v-if="w.error" class="card-note"> · {{ w.error }}</span><span v-else-if="e.seat === 2 && !(w.balance_zat > 0) && !(e.setup && e.setup.collateral_zat)" class="card-note"> · no guarantee was asked for in this deal, so you pay nothing in; the arbiter can award the buyer only what a seller put in as a guarantee</span><span v-else-if="e.seat === 2 && e.setup && e.setup.collateral_zat" class="card-note"> · the buyer asked for a guarantee of {{ e.setup.collateral }} ZEC: you put it into the safe first; for proven damage the arbiter can give the buyer part of it</span></dd></dl>
          </template>
          <p v-else class="card-note">Setting up your wallet on this device…</p>
        </div>

        <!-- create / join -->
        <div v-if="can.create" class="esc-block">
          <span class="lbl">Set up the safe for this deal</span>
          <div v-if="sealed" id="esc-sealed-note" class="arb-pick">
            <span class="arb-pick-ico"><Icon name="shield" /></span>
            <span>Your money goes into a safe that opens only when you and the seller agree. <strong>No arbiter is chosen now.</strong> If you open a dispute, the forum network draws one by lot. Until then nobody else holds a key to this safe.</span>
          </div>
          <div v-else class="arb-pick">
            <span class="arb-pick-ico"><Icon name="handshake" /></span>
            <span>Your money goes into a safe that opens only when 2 of 3 people agree: you, the seller, and an arbiter you both trust. If all goes well the arbiter does nothing.</span>
          </div>
          <div v-if="!sealed" class="field"><label for="esc-arbiter">Arbiter <span class="opt">decides only if you two disagree</span></label>
            <div class="input-affix pre"><span class="affix">@</span><input id="esc-arbiter" v-model="arbiter" autocomplete="off" spellcheck="false" placeholder="name"></div>
            <span v-if="knownPeople.length" class="arb-known"><span class="card-note">People you know:</span><button v-for="n in knownPeople" :key="n" type="button" class="btn btn-sm" @click="arbiter = n">@{{ n }}</button></span>
            <span class="card-note">Type the name of someone you both trust. Don’t know anyone? Ask the seller in the chat whom they would accept.</span></div>
          <p v-if="!collateral.trim()" id="esc-no-guarantee" class="card-note"><strong>No guarantee from the seller.</strong> If the seller cheats, nothing of the seller’s can compensate you: ask for one below.</p>
          <details class="esc-opt"><summary>Ask the seller for a guarantee (optional)</summary>
          <div class="field"><label for="esc-collateral">Seller’s guarantee <span class="opt">ZEC</span></label>
            <input id="esc-collateral" v-model="collateral" class="tnum" inputmode="decimal" autocomplete="off" placeholder="0 = none">
            <span class="card-note">The seller puts it into the same safe before you pay. It goes back to the seller unless the arbiter gives you part of it for damage.</span>
            <p v-if="isMain && dealCapZat" class="card-note">Mainnet: the price plus the guarantee stays at or below {{ dealCapZat / 1e8 }} ZEC, so this guarantee can be at most {{ capLeft }} ZEC.</p></div></details>
          <div v-if="covered(termsZat)" class="esc-cover ok" data-test="arb-cover">
            <strong>The arbiter guarantees this deal with their own money.</strong>
            <span>If you two argue, an arbiter is drawn by lot to decide. Only one who has locked up at least this deal’s amount can be drawn. If they decide unfairly, that money pays you back.</span>
            <span>Their fee, at most {{ cover.fee_max_bp / 100 }} % of the deal, is paid only if there is a dispute.</span>
          </div>
          <div v-else class="esc-cover" role="alert" data-test="arb-cover">
            <strong>No money guarantee from the arbiter</strong>
            <span>If you two argue, an arbiter decides. {{ sealed ? (cover.staked ? 'Arbiters here have locked up at most ' + STAKE + ' ZEC, less than this deal.' : 'Arbiters here have locked up no money.') : 'The arbiter you name has locked up no money.' }} If they decide unfairly, {{ cover.staked && sealed ? 'you get back at most ' + STAKE + ' ZEC' : 'nothing pays you back' }}.</span>
            <span>Your money is still safe from the other side: neither of you can take it alone. You can go ahead.</span>
          </div>
          <Alert :msg="arbErr" />
          <Btn id="esc-create" cls="btn btn-sm btn-primary" :label="termsZat ? 'Pay ' + curTerms.amount + ' ZEC safely' : 'Set up the safe'" icon="shield" title="One approval: the safe is set up and your payment goes in by itself once the seller joins" @click="create" />
        </div>
        <div v-else-if="e.phase === 'NONE' && e.seat === 1" class="empty-inline"><span>{{ w && !w.exists ? 'Create your wallet first (Home page).' : 'First you both agree on the price.' }}</span></div>

        <div v-if="e.invite && !e.agreed && !e.setup" class="esc-block">
          <span class="lbl">{{ e.seat === 1 ? 'Your safe' : 'The safe the buyer proposes' }}</span>
          <dl class="kv"><dt>To pay in</dt><dd class="tnum">{{ e.invite.amount }} ZEC</dd>
            <template v-if="e.invite.collateral_zat"><dt>Collateral</dt><dd class="tnum">{{ e.invite.collateral }} ZEC from the seller</dd></template>
            <dt>Arbiter</dt><dd :title="e.invite.arbiter">{{ sealed ? 'none yet: drawn by lot if there is a dispute' : e.invite.arbiter_nick ? '@' + e.invite.arbiter_nick : short(e.invite.arbiter) }}</dd></dl>
          <div v-if="(can.join || e.seat === 2) && covered(e.invite.amount_zat || zatOf(e.invite.amount))" class="esc-cover ok" data-test="arb-cover-join">
            <strong>The arbiter guarantees this deal with their own money.</strong>
          </div>
          <div v-else-if="can.join || e.seat === 2" class="esc-cover" role="alert" data-test="arb-cover-join">
            <strong>No money guarantee from the arbiter</strong>
            <span>If you two argue and the arbiter decides unfairly, no money of theirs pays you back. Neither of you can take the money alone. You can go ahead.</span>
          </div>
          <Btn v-if="can.join" id="esc-join" cls="btn btn-sm btn-primary" label="Join the safe" icon="handshake" title="Approve in the ZBOND window" @click="act('join')" />
        </div>

        <!-- DKG and setup -->
        <div v-if="e.setup && (can.confirm_setup || !e.agreed)" class="esc-block">
          <span class="lbl">The safe is ready</span>
          <dl class="kv"><dt>To pay in</dt><dd class="tnum">{{ e.setup.amount }} ZEC</dd>
            <template v-if="e.invite"><dt>Arbiter</dt><dd :title="e.invite.arbiter">{{ sealed ? 'none yet: drawn by lot if there is a dispute' : e.invite.arbiter_nick ? '@' + e.invite.arbiter_nick : short(e.invite.arbiter) }}</dd></template>
            <template v-if="e.setup.collateral_zat"><dt>Collateral</dt><dd class="tnum">{{ e.setup.collateral }} ZEC (seller)</dd></template></dl>
          <Btn v-if="can.confirm_setup" id="esc-confirm" cls="btn btn-sm btn-primary" label="Confirm the safe" icon="check" title="Approve it in the secure window" @click="act('confirm-setup')" />
        </div>

        <!-- А-60.1/60.3: the sealed arbiter seat, as this ZBOND's own replay of the forum chain shows it -->
        <div v-if="F && e.agreed && (steps.length || can.seal || F.error)" id="esc-seal-box" class="esc-block">
          <span class="lbl">{{ e.seat === 3 ? 'Your case' : F.dispute_open || F.my_dispute_approved ? 'Dispute on the forum chain' : 'Arbiter seat' }}</span>
          <p v-if="can.seal" class="card-note">The arbiter’s key piece is locked away with the forum validators. Nobody can use it unless one of you opens a dispute; then the forum network draws an arbiter by lot.</p>
          <Btn v-if="can.seal" id="esc-seal-seat" cls="btn btn-sm btn-primary" label="Seal the arbiter seat" icon="shield" title="Posted on the forum chain, signed by you — approve in the secure window" @click="act('seal')" />
          <Alert v-if="F.error" :msg="'Can’t read the forum chain: ' + F.error" />
          <Alert v-if="sealErr" :msg="sealErr" />
          <ol v-if="steps.length" class="esc-seal-steps" aria-label="Sealed arbiter seat">
            <li v-for="x in steps" :key="x.id" :class="x.state" :data-step="x.id"><Icon :name="x.state === 'done' ? 'check' : x.state === 'now' ? 'hourglass' : 'lock'" /><span>{{ x.text }}</span></li>
          </ol>
          <!-- the reason is the step just above it: "Adding money unlocks after N checks" -->
          <Btn v-if="depositLocked" id="esc-deposit-locked" cls="btn btn-sm" :label="'Pay ' + e.setup.amount + ' ZEC into the safe'" icon="coin" disabled :title="'Adding money unlocks after ' + F.acks_needed + ' validator checks'" />
        </div>

        <!-- funds, from this ZBOND's own lightwalletd -->
        <div v-if="e.chain && !FINAL.includes(e.phase)" class="esc-block">
          <span class="lbl">In the safe</span>
          <div v-if="e.chain.error" class="alert"><Icon name="warn" /><span>{{ e.chain.error }}</span></div>
          <dl v-else class="kv"><dt>In the safe</dt><dd id="esc-unspent" class="tnum">{{ e.chain.unspent }} ZEC</dd><dt>Paid by the buyer</dt><dd class="tnum">{{ e.chain.deposited }} ZEC</dd>
            <template v-if="e.setup && e.setup.collateral_zat"><dt>Collateral</dt><dd id="esc-coll-in" class="tnum">{{ e.chain.collateral }} of {{ e.setup.collateral }} ZEC</dd></template></dl>
          <p v-if="can.wait_collateral" id="esc-wait-coll" class="card-note">Waiting for the seller's collateral. You can pay once it is confirmed in the escrow.</p>
          <Btn v-if="can.deposit_collateral" id="esc-deposit-coll" cls="btn btn-sm btn-primary" :label="'Deposit collateral ' + e.setup.collateral + ' ZEC'" icon="coin" title="Moves money from your wallet — approve in the ZBOND window" @click="act('deposit')" />
          <Btn v-if="can.deposit" id="esc-deposit" cls="btn btn-sm btn-primary" :label="'Pay ' + e.setup.amount + ' ZEC into the safe'" icon="coin" title="Moves money from your wallet — approve in the ZBOND window" @click="act('deposit')" />
        </div>

        <!-- outcome -->
        <div v-if="e.request && !FINAL.includes(e.phase)" class="esc-block">
          <span class="lbl">Payout</span>
          <p class="esc-line">{{ reqLine }}</p>
          <Btn v-if="can.cosign" id="esc-cosign" cls="btn btn-sm btn-attn" :label="signLabel" icon="key" title="ZBOND checks the PCZT on its own copy; approve in the ZBOND window" @click="act('cosign', { pczt_hash: e.request.pczt_hash })" />
          <p v-else-if="e.request.mine" class="card-note">The {{ e.request.to }}’s app checks it and adds the second signature by itself.</p>
        </div>
        <div v-if="can.release || e.seat === 2 && e.phase === 'FUNDED' && !e.disputes.length" class="esc-actions">
          <Btn v-if="e.seat === 2 && e.phase === 'FUNDED' && !e.disputes.length && !itemSent" id="esc-sent" cls="btn btn-sm btn-primary" label="I’ve sent the item" icon="send" @click="sent" />
          <Btn v-if="can.release && !disputing && !e.disputes.length" id="esc-release" :cls="!itemSent ? 'btn btn-sm' : 'btn btn-sm btn-primary'" label="I got it — pay the seller" icon="check" title="Pays the seller — approve in the ZBOND window" @click="act('outcome', { outcome: 'release' })" />
        </div>
        <div v-if="e.disputes.length || e.ruling" id="esc-dispute-box" class="esc-block">
          <span class="lbl">Dispute</span>
          <p v-for="(d, i) in e.disputes" :key="i" class="esc-line">{{ d.by === (e.seat === 1 ? 'buyer' : e.seat === 2 ? 'seller' : '') ? 'You' : d.by[0].toUpperCase() + d.by.slice(1) }}: {{ d.reason }}</p>
          <p v-if="e.ruling" class="esc-line">Arbiter’s ruling: {{ outcomeText(e.ruling) }}</p>
          <div v-if="can.dispute && e.disputes.length" class="esc-side">
            <div class="field"><label for="esc-side">Your side <span class="opt">sent to the other side and the arbiter</span></label>
              <textarea id="esc-side" v-model="side" maxlength="500" rows="3" autocomplete="off" placeholder="What happened, in a sentence or two"></textarea></div>
            <Btn id="esc-side-send" cls="btn btn-sm" label="Send your side" icon="send" :disabled="!side.trim()" @click="sendSide" />
          </div>
          <template v-if="can.disclose && !e.ruling">
            <p class="card-note">{{ e.shared ? 'You showed this deal’s chat to the arbiter. Share again to add newer messages.' : 'The arbiter sees only the chat that each of you chooses to show. Show your copy, signed by both of you, so they decide on what was really said.' }}</p>
            <Btn id="esc-disclose" :cls="e.shared ? 'btn btn-sm' : 'btn btn-sm btn-primary'" :label="e.shared ? 'Share the chat again' : 'Show our chat to the arbiter'" icon="shield" title="Every message of this deal chat, signed: approve in the ZBOND window" @click="act('disclose')" />
          </template>
        </div>
        <div v-if="e.seat === 3 && e.disputes.length && tr" id="esc-transcript" class="esc-block">
          <span class="lbl">What they wrote to each other</span>
          <p class="card-note">{{ tr.shared_by.length ? 'Shown by the ' + tr.shared_by.join(' and the ') + '. Signed by both: nobody can change or drop a message.' : 'Not shown yet: the buyer and the seller each choose to show you their chat.' }}{{ tr.shared_by.length === 1 ? ' The ' + (tr.shared_by[0] === 'buyer' ? 'seller' : 'buyer') + ' has not shown theirs yet.' : '' }}</p>
          <Alert v-if="tr.conflict" msg="The two copies differ: one side shows messages the other never had. Decide carefully." />
          <ol v-if="tr.messages.length" class="esc-transcript">
            <li v-for="m in tr.messages" :key="m.from + m.i" :class="'esc-said ' + m.from"><span class="who">{{ m.from === 'buyer' ? 'Buyer' : 'Seller' }}</span><span class="what">{{ m.text }}</span></li>
          </ol>
        </div>
        <div v-if="can.rule" class="esc-actions">
          <Btn v-if="can.rule" id="esc-rule-release" cls="btn btn-sm" label="Seller gets the money" icon="scale" title="Your ruling — approve in the ZBOND window" @click="act('outcome', { outcome: 'release' })" />
          <Btn v-if="can.rule" id="esc-rule-refund" cls="btn btn-sm" label="Buyer gets it back" icon="scale" title="Your ruling — approve in the ZBOND window" @click="act('outcome', { outcome: 'refund' })" />
          <template v-if="can.rule && e.setup && e.setup.collateral_zat">
            <input id="esc-damage" v-model="damage" class="tnum esc-damage" inputmode="decimal" autocomplete="off" :placeholder="'≤ ' + e.setup.collateral + ' ZEC'" aria-label="Compensation to the buyer, ZEC">
            <Btn id="esc-rule-comp" cls="btn btn-sm" label="Buyer gets it back + compensation" icon="scale" title="Refund the buyer's payment plus this amount from the seller's collateral — approve in the ZBOND window" @click="compensate" />
          </template>
        </div>
        <details v-if="(can.agree_refund || can.dispute && !e.disputes.length || can.release && e.disputes.length) && e.phase === 'FUNDED' && !e.ruling" class="esc-opt"><summary>{{ e.disputes.length ? 'Settle it between you instead?' : 'Problem with this deal? Open a dispute' }}</summary>
          <div class="esc-actions">
            <!-- after a dispute the buyer can still settle by paying; tucked away so it is never a misclick -->
            <Btn v-if="can.release && e.disputes.length" id="esc-release" cls="btn btn-sm" label="Pay the seller anyway" icon="check" title="Pays the seller — approve in the secure window" @click="act('outcome', { outcome: 'release' })" />
            <Btn v-if="can.agree_refund" id="esc-refund" cls="btn btn-sm" label="Agree to refund" icon="back" title="Pays the buyer back — approve in the secure window" @click="act('outcome', { outcome: 'refund' })" />
            <Btn v-if="can.dispute && !disputing && !e.disputes.length" id="esc-dispute" cls="btn btn-sm" :label="sealed ? 'Open a dispute: an arbiter is drawn by lot' : 'Ask the arbiter to decide'" icon="warn" @click="setDisputing(true)" />
          </div></details>
        <Alert :msg="damageErr" />
        <div v-if="disputing" class="esc-block">
          <div class="field"><label for="esc-reason">What went wrong? <span class="opt">{{ sealed ? 'the other side reads it, and the arbiter once drawn' : 'the other side and the arbiter read it' }}</span></label>
            <textarea id="esc-reason" v-model="reason" rows="3" maxlength="500" autocomplete="off"></textarea></div>
          <div class="esc-actions"><Btn id="esc-dispute-send" cls="btn btn-sm btn-primary" label="Send dispute" icon="send" :title="sealed ? 'Recorded on the forum chain — approve in the secure window' : undefined" @click="dispute" /><Btn cls="btn btn-sm" label="Cancel" @click="setDisputing(false)" /></div>
        </div>

        <div v-if="e.result" class="esc-block">
          <span class="lbl">Payout · {{ outcomeDone(e.result.outcome) }} · sent by the {{ e.result.by }}</span>
          <dl class="kv"><dt>txid</dt><dd id="esc-txid" class="mono" :title="e.result.txid">{{ e.result.txid }}</dd>
            <dt>On chain</dt><dd>{{ e.result.chain.mined ? 'mined at ' + e.result.chain.height + ' · ' + e.result.chain.value + ' ZEC to the ' + (e.result.outcome === 'release' ? 'seller' : e.result.outcome === 'refund' ? 'buyer' : 'buyer and seller') : 'not seen yet by your lightwalletd' }}</dd></dl>
        </div>

        <div v-if="AP && AP.cover && AP.cover.can_set" id="esc-cover" class="esc-block">
          <span class="lbl">Arbiter's guarantee</span>
          <p class="card-note">If you open a dispute, the arbiter drawn by lot must hold a stake of at least {{ AP.cover.need_pct }} % of this deal. If its ruling is then overturned on appeal, you are paid back from that stake. You may both accept an arbiter with a smaller stake (down to 50 %): more arbiters can take the case, but compensation can be lower.</p>
          <p v-if="AP.cover.theirs" class="card-note">The other side accepts {{ AP.cover.theirs / 100 }} %.</p>
          <Btn id="esc-cover-50" cls="btn btn-sm" label="Accept a 50 % stake" icon="shield" title="Posted on the forum chain — approve in the secure window" @click="act('cover', { cover: 5000 })" />
        </div>
        <div v-if="AP && (AP.can_appeal || AP.appeal)" id="esc-appeal" class="esc-block">
          <span class="lbl">Appeal{{ AP.ruling ? ' · ruling: ' + AP.ruling : '' }}</span>
          <template v-if="AP.appeal">
            <p v-if="!AP.appeal.result" id="esc-appeal-open" class="card-note">Appealed. Members with completed deals vote in secret until forum block {{ AP.appeal.vote_ends }}; they read the chat you published and check it against both your signatures.</p>
            <p v-else-if="AP.appeal.result.upheld" id="esc-appeal-upheld" class="card-note"><strong>The appeal was upheld.</strong> The arbiter is removed and its whole stake is slashed; the other side lost this deal's reputation.
              <template v-if="AP.appeal.owed"> The court pool pays {{ AP.appeal.by_me ? 'you' : 'the appellant' }} {{ AP.appeal.owed_zec }} ZEC to {{ AP.appeal.payout_address }} · validators signed {{ AP.appeal.sigs }} of {{ AP.appeal.sigs_needed }}.</template></p>
            <p v-else id="esc-appeal-rejected" class="card-note">The appeal was not upheld: the ruling stands.</p>
          </template>
          <template v-else>
            <p class="card-note">Do you think the arbiter ruled unfairly, or worked with the other side? Appeal until forum block {{ AP.appeal_until }}. Your whole chat in this deal is published for the voters (it cannot be taken back). If they agree with you, the arbiter loses its stake and its role, and you are paid back up to the deal amount.</p>
            <Btn id="esc-appeal-btn" cls="btn btn-sm btn-attn" label="Appeal the ruling" icon="scale" title="Publishes the deal chat and opens a vote — approve in the secure window" @click="act('appeal')" />
          </template>
        </div>

        <p v-if="waitingChain" id="esc-sent" class="card-note"><Icon name="check" /> Approved and sent. It shows here once the forum chain has it in a block and this device has checked it (usually under a minute).</p>
        <div v-if="e.errors.length" class="esc-block">
          <div v-for="(x, i) in e.errors" :key="i" class="alert"><Icon name="warn" /><span>{{ x }}</span></div>
        </div>
        </template>
        <!-- the raw state of the safe: not for people; kept in the page for the walk test and for anyone checking (?debug) -->
        <details v-if="debug" class="esc-events esc-tech"><summary>Raw state of the safe (debug)</summary>
          <p class="card-note">FROST 2-of-3 on Zcash {{ e.network }} (Ironwood pool) · {{ e.chain_src }}</p>
          <dl v-if="F && !F.error" class="kv"><dt>Arbiter's key</dt><dd>locked with {{ F.validators }} forum validators; {{ F.t_seal }} of them together can hand it to the drawn arbiter, only after a dispute · forum block {{ F.height }}</dd>
            <dt>Validators who checked the lock</dt><dd>{{ (F.acks_seats || []).join(', ') || '—' }}{{ F.naks && F.naks.length ? ' · refused: ' + F.naks.join(', ') : '' }}</dd>
            <template v-if="F.arbiter"><dt>Arbiter drawn by lot</dt><dd class="mono" :title="F.arbiter">{{ short(F.arbiter) }} (forum block {{ F.assigned_height }})</dd><dt>Key parts handed to the arbiter</dt><dd>{{ F.releases }} of {{ F.releases_needed }}</dd></template></dl>
          <ol class="esc-steps" aria-label="Safe stages (raw)">
            <li v-for="p in PHASES" :key="p" :class="{ on: p === e.phase, past: PHASES.indexOf(p) < PHASES.indexOf(e.phase) }">{{ p }}</li>
          </ol>
          <dl class="kv"><dt>In the deal</dt><dd>{{ e.dkg.joined.join(', ') || '—' }}</dd><dt>Made their part of the key</dt><dd>{{ e.dkg.round1.join(', ') || '—' }}</dd>
            <dt>My part of the key</dt><dd>{{ e.dkg.share ? 'saved on this device' : 'not yet' }}</dd><dt>Safe approved by</dt><dd>{{ e.dkg.acks.join(', ') || '—' }}</dd>
            <template v-if="e.setup"><dt>Safe's fingerprint</dt><dd>{{ e.setup.fp }}</dd><dt>Safe's address</dt><dd class="mono" :title="e.setup.escrow_ua">{{ e.setup.escrow_ua_short }}</dd>
              <dt>Safe's public key</dt><dd class="mono" :title="e.setup.group_vk">{{ short(e.setup.group_vk) }}</dd></template>
            <template v-if="e.chain && !e.chain.error"><dt>Zcash block now</dt><dd class="tnum">{{ e.chain.tip }}</dd></template></dl>
          <table v-if="notes.length" class="esc-notes"><thead><tr><th>txid</th><th>height</th><th>conf.</th><th>value</th></tr></thead>
            <tbody><tr v-for="n in notes" :key="n.txid"><td class="mono" :title="n.txid">{{ short(n.txid) }}</td><td class="tnum">{{ n.height }}</td><td class="tnum">{{ n.confirmations }}</td><td class="tnum">{{ n.value }}{{ n.spent ? ' · spent' : '' }}</td></tr></tbody></table>
          <p v-for="(x, i) in (e.events || []).slice(-12)" :key="i" class="esc-line mono">{{ x }}</p></details>
      </template>
    </div>
  </section>
</template>
