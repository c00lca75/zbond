<!-- Home: the whole simple path on one page — your name, your money, deals offered to you, start a deal, your deals.
     Every action is only requested here and approved in the secure window (FE-1 §5). -->
<script setup>
import { notifySupported, setNotify } from '../notify.js';
// А-111: offer notifications once, on Home; the browser asks for permission only after a tap
const askNotify = ref(notifySupported() && Notification.permission === 'default');
async function notifyYes() { askNotify.value = false; await setNotify(true); }
function notifyNo() { askNotify.value = false; }
import { ref, computed, watch, nextTick } from 'vue';
import { st, request, copy, notice, select, go, escrowOn, refresh, loadWallet } from '../store.js';
import { api, faucetInfo, faucet } from '../api.js';
import { personName, hiddenLink, dealStatus, caseTitle } from '../util.js';
import Icon from '../components/Icon.vue';
import Avatar from '../components/Avatar.vue';
import Btn from '../components/Btn.vue';
import QrCode from '../components/QrCode.vue';
import UsdPrice from '../components/UsdPrice.vue';

const name = ref('');
const me = computed(() => (st.prof && st.prof.profile ? st.prof.profile.nick : null));
async function saveName() {
  const n = name.value.trim().replace(/^@/, '').toLowerCase();
  if (!/^[a-z][a-z0-9_]{2,31}$/.test(n)) { notice('A name is 3–32 letters a–z, digits or _, starting with a letter.', true); return; }
  if (await request('/api/profile', { nick: n })) name.value = '';
}

const showAddr = ref(false);
// А-58.4: free test coins from the gateway, when it offers them (test networks only)
const faucetZat = ref(null);
const faucetBusy = ref(false);
const faucetDone = ref(false);
const faucetFrom = ref(0); // balance when the coins were asked for: the hint changes once they arrive
faucetInfo().then((z) => { faucetZat.value = z; });
async function getCoins() {
  if (!w.value || !w.value.ua) return;
  faucetBusy.value = true;
  try {
    faucetFrom.value = w.value.balance_zat || 0;
    await faucet(w.value.ua);
    faucetDone.value = true;
    notice('Free test coins requested.');
  } catch (e) {
    notice('No test coins right now: ' + e.message, true);
  } finally {
    faucetBusy.value = false;
  }
}
const buying = ref(false);
const w = computed(() => st.wallet);

const f = ref({ seller: '', what: '', price: '', days: 30 });
const usdBox = ref(null);
const sellerErr = ref('');
const starting = ref(false);
/** Start deal: check the seller before asking, and keep the form values if anything goes wrong.
 *  A nick must be in the directory; a 64-hex ID is taken as given. */
async function startDeal() {
  if (starting.value) return;
  sellerErr.value = '';
  const seller = f.value.seller.trim().replace(/^@/, '').toLowerCase();
  if (!seller) { sellerErr.value = 'Who are you buying from? Type their name.'; return; }
  const byId = /^[0-9a-f]{64}$/.test(seller);
  if (!byId && !/^[a-z][a-z0-9_]{2,31}$/.test(seller)) {
    sellerErr.value = 'A seller is a name like @anna (3–32 letters, digits or _), or a 64-character ID.';
    return;
  }
  starting.value = true;
  try {
    if (!byId) {
      let found;
      try {
        const r = await api('GET', '/api/search?q=' + encodeURIComponent(seller));
        found = (r.results || []).some((x) => x.nick === seller);
      } catch (e) {
        sellerErr.value = 'Could not check the directory: ' + e.message;
        return;
      }
      if (!found) {
        sellerErr.value = 'No one with that name is in the directory. Check the spelling, or ask them for their ID.';
        return;
      }
    }
    const body = byId ? { peer: seller } : { nick: seller };
    const r = await request('/api/start', { ...body, title: f.value.what, amount: f.value.price.trim().replace(',', '.'), days: Math.min(365, Math.max(1, Math.round(Number(f.value.days) || 30))) });
    if (r) {
      f.value = { seller: '', what: '', price: '', days: 30 };
      if (usdBox.value) usdBox.value.clear();
      buying.value = false;
    } else {
      sellerErr.value = 'The deal did not start. Check the name and your connection, then try again.';
    }
  } finally {
    starting.value = false;
  }
}
function cancelDeal() { buying.value = false; sellerErr.value = ''; }
async function retryWallet() { st.walletError = null; await loadWallet(); }
// "Start deal" pressed in Search or on a member page: open the buy form here with that seller filled in
watch(() => st.buyFrom, (b) => {
  if (!b) return;
  f.value = { ...f.value, seller: b.seller };
  buying.value = true;
  st.buyFrom = null;
  nextTick(() => { const x = document.getElementById('start-what'); if (x) { x.scrollIntoView({ block: 'center' }); x.focus(); } });
}, { immediate: true });
async function judge(c) { await request('/api/escrow/case-accept', { link: c.link }); }
/** Say no to a case: local only, nothing is sent; the buyer picks someone else. */
async function noCase(c) {
  try { await api('POST', '/api/escrow/case-decline', { link: c.link }); await refresh(); notice('Declined. Nothing is sent. Without you no money can go into their safe; they can start again with another arbiter.'); } catch (e) { notice(e.message, true); }
}
/** Hide an invitation here (nothing is sent); with `block`, every one from that person. */
// Block asks once more on the page itself (no browser confirm(): phones and embedded views may drop it silently)
const blocking = ref(null);
async function decline(inv, block) {
  if (block && blocking.value !== inv.deal) { blocking.value = inv.deal; return; }
  blocking.value = null;
  try {
    await api('POST', '/api/invitation/decline', { deal: inv.deal, block });
    st.invites = (st.invites || []).filter((x) => x.deal !== inv.deal && !(block && x.buyer === inv.buyer));
    await refresh(); notice(block ? 'Blocked. You won’t see their requests again.' : 'Hidden. They are not told.'); } catch (e) { notice(e.message, true); }
}
async function accept(inv) { await request('/api/invitation/accept', { deal: inv.deal }); }

const deals = computed(() => st.deals.filter((d) => !hiddenLink(d) && !st.cases.some((c) => c.link === d.deal)));
function open(d) { select(d.deal); go('deals'); }
</script>

<template>
  <section id="view-home" class="view view-page" aria-labelledby="home-h">
    <div class="page home">
      <header class="page-head">
        <h1 id="home-h">{{ me ? 'Hi, @' + me : 'Welcome' }}</h1>
        <p class="sub">Buy and sell safely: the money waits in a shared safe until the buyer gets what they paid for.</p>
      </header>





      <!-- 2. asked to be the arbiter -->
      <section v-for="c in st.cases" :key="c.link" class="card home-card attn home-case">
        <div class="card-head"><Icon name="scale" /><h3>Be the arbiter for {{ personName(c.buyer_nick, c.buyer) }} and {{ personName(c.seller_nick, c.seller) }}?</h3></div>
        <div class="card-body">
          <p class="hint">{{ personName(c.buyer_nick, c.buyer) }} buys from {{ personName(c.seller_nick, c.seller) }} for {{ c.amount }} ZEC. If they disagree, you decide who gets the money. You never hold the money and can’t take it. Nothing to do unless someone opens a dispute.</p>
          <p class="hint">You don’t see what they trade or what they write to each other unless there is a dispute. There is no fee for this in this version.</p>
          <div class="home-actions">
            <Btn cls="btn btn-primary" label="Accept" icon="handshake" @click="judge(c)" />
            <Btn cls="btn home-case-decline" label="Decline" title="Nothing is sent; without you no money can go into their safe" @click="noCase(c)" />
          </div>
        </div>
      </section>
      <!-- 3. people who want to talk to me (a purchase, or a request to be the arbiter) -->
      <section v-for="inv in st.invites" :key="inv.deal" class="card home-card attn home-invite">
        <div class="card-head"><Icon name="chat" /><h3>{{ personName(inv.nick, inv.buyer) }} sent you a private request</h3></div>
        <div class="card-body">
          <p class="hint">Open it to see what it is. Only you can read it. Nothing is agreed or paid yet.</p>
          <div class="home-actions">
            <Btn cls="btn btn-primary" :label="'Open chat with ' + personName(inv.nick, inv.buyer)" icon="chat" @click="accept(inv)" />
            <Btn cls="btn home-decline" label="Not interested" @click="decline(inv, false)" />
            <Btn cls="btn btn-sm home-block" :label="blocking === inv.deal ? 'Yes, block ' + personName(inv.nick, inv.buyer) : 'Block'" title="Hide every request from this person" @click="decline(inv, true)" />
            <Btn v-if="blocking === inv.deal" cls="btn btn-sm" label="Cancel" @click="blocking = null" />
          </div>
        </div>
      </section>
      <!-- 5. my deals -->
      <section v-if="deals.length" id="home-deals" class="card home-card">
        <div class="card-head"><Icon name="deals" /><h3>My deals</h3></div>
        <div class="card-body">
          <ul class="home-list" role="list">
            <li v-for="d in deals" :key="d.deal">
              <button type="button" class="home-deal" @click="open(d)">
                <Avatar :text="caseTitle(d) || d.peer" />
                <span class="hd-main"><span class="hd-title">{{ caseTitle(d) || 'Deal' }}</span><span class="hd-sub">{{ d.link ? 'you judge · chat with the ' + d.link.side + ',' : d.role === 'buyer' ? 'buying from' : 'selling to' }} {{ personName(d.peer_nick, d.peer) }}</span></span>
                <span :class="{ 'hd-status': true, attn: dealStatus(d).attn }">{{ dealStatus(d).text }}</span>
              </button>
            </li>
          </ul>
        </div>
      </section>
      <section v-if="askNotify && st.prof" id="home-notify" class="card home-card">
        <div class="card-head"><Icon name="chat" /><h3>Get notified about new messages?</h3></div>
        <div class="card-body">
          <p class="hint">A notification on this device when someone writes to you or sends a deal request. It says who wrote, never what. You can change it in Profile.</p>
          <div class="home-actions">
            <Btn id="home-notify-yes" cls="btn btn-primary" label="Turn on" icon="check" @click="notifyYes" />
            <Btn id="home-notify-no" cls="btn" label="Not now" @click="notifyNo" />
          </div>
        </div>
      </section>
      <!-- 1. name -->
      <section v-if="st.prof && !me" id="home-name" class="card home-card attn">
        <div class="card-head"><Icon name="user" /><h3>What should people call you?</h3></div>
        <div class="card-body">
          <p class="hint">Others will find you by this name.</p>
          <div class="inline-form">
            <div class="input-affix pre"><span class="affix">@</span><input id="home-nick" v-model="name" placeholder="your name, e.g. alice" autocomplete="off" spellcheck="false" maxlength="32" aria-label="Your name" @keydown.enter="saveName"></div>
            <Btn id="home-save-name" cls="btn btn-primary" label="Save name" @click="saveName" />
          </div>
        </div>
      </section>
      <!-- 2. money -->
      <section v-if="escrowOn" id="home-money" class="card home-card">
        <div class="card-head"><Icon name="bank" /><h3>My money</h3></div>
        <div class="card-body">
          <template v-if="!w && st.walletError">
            <div class="alert" role="alert"><Icon name="warn" /><span>Your wallet is created with your account, but it did not load: {{ st.walletError }}</span></div>
            <Btn cls="btn btn-sm" label="Retry" @click="retryWallet" />
          </template>
          <template v-else-if="!w">
            <p class="hint">Your wallet is created with your account. The address to receive test ZEC appears here as soon as it loads.</p>
            <div class="skeleton sk-line"></div>
          </template>
          <template v-else-if="!w.exists"><p class="hint">Your wallet is created with your account. The address to receive test ZEC will appear here.</p></template>
          <template v-else>
            <div class="home-balance"><span id="home-bal" class="n">{{ w.balance != null ? w.balance : '…' }}</span><span class="u">ZEC</span></div>
            <p v-if="w.error" class="hint">Balance not available right now.</p>
            <p v-if="w.network === 'main'" id="home-mainnet" class="hint">Real ZEC on the Zcash mainnet. This is early software without an outside audit: a deal holds at most 0.1 ZEC, and keep only small amounts here.</p>
            <Btn v-if="faucetZat && w.network !== 'main' && !faucetDone" id="home-faucet" cls="btn btn-primary" :label="faucetBusy ? 'Sending…' : 'Get free test coins'" icon="coin" :disabled="faucetBusy" title="This test version gives you free test ZEC to try a deal. The gateway learns your wallet address." @click="getCoins" />
            <p v-if="!faucetZat && w.network !== 'main'" id="home-faucet-public" class="hint">Free test coins: open faucet.testnet.valargroup.dev or fauzec.com in your browser and paste your address from “Add money”.</p>
            <p v-if="faucetDone && !(st.deals || []).length" class="hint">{{ (w.balance_zat || 0) > faucetFrom ? 'Test coins arrived. You can start a deal.' : 'Free test coins are on the way. They show up here in a few minutes.' }}</p>
            <Btn v-if="!showAddr" id="home-add" :cls="faucetZat && w.network !== 'main' ? 'btn' : 'btn btn-primary'" label="Add money" icon="plus" @click="showAddr = true" />
            <div v-if="showAddr" id="home-addr" class="home-addr">
              <p v-if="w.network !== 'main'" class="hint">This is a test version: use free test coins only. Never send real ZEC here.</p>
              <p v-else>Send ZEC (Zcash) to this address from any Zcash wallet or exchange. It shows up here in a few minutes. Don’t have ZEC yet? Buy it on an exchange that lists Zcash, then withdraw it to this address.</p>
              <p v-if="w.network !== 'main'">Send test ZEC to this address from a test wallet or faucet. It shows up here in a few minutes.</p>
              <QrCode id="home-qr" :text="'zcash:' + w.ua" label="Scan with a Zcash wallet to send money here" />
              <code class="mono">{{ w.ua }}</code>
              <Btn cls="btn btn-sm" label="Copy address" icon="copy" @click="copy(w.ua, 'Address')" />
              <Btn id="home-add-done" cls="btn btn-sm" label="Close" @click="showAddr = false" />
            </div>
          </template>
        </div>
      </section>
      <section v-if="me" id="home-sell" class="card home-card">
        <div class="card-head"><Icon name="coin" /><h3>Selling something?</h3></div>
        <div class="card-body">
          <p class="hint">Tell the buyer your name: <strong>@{{ me }}</strong>. They start the deal, and it shows up here for you.</p>
          <Btn cls="btn btn-sm" label="Copy my name" icon="copy" @click="copy('@' + me, 'Name')" />
        </div>
      </section>
      <!-- 4. start -->
      <section v-if="!deals.length || buying" id="home-start" class="card home-card">
        <div class="card-head"><Icon name="plus" /><h3>Buy something</h3></div>
        <div class="card-body">
          <div class="home-form">
            <label>Seller’s name<div class="input-affix pre"><span class="affix">@</span><input id="start-seller" v-model="f.seller" placeholder="their name" autocomplete="off" spellcheck="false"></div></label>
            <label>What are you buying?<input id="start-what" v-model="f.what" placeholder="e.g. a used laptop" maxlength="200"></label>
            <label>Price<div class="input-affix"><input id="start-price" v-model="f.price" inputmode="decimal" placeholder="1.5"><span class="affix">ZEC</span></div></label>
            <UsdPrice ref="usdBox" v-model="f.price" idp="start" />
            <label>Delivered within<div class="input-affix"><input id="start-days" v-model="f.days" type="number" min="1" max="365" inputmode="numeric"><span class="affix">days</span></div></label>
          </div>
          <p class="hint">{{ st.info && st.info.node ? 'Next the seller accepts your price in a private chat. No arbiter is needed: if you two disagree, the forum network draws one by lot.' : 'Next the seller accepts your price in a private chat, and you pick an arbiter you both trust (they only step in if you disagree).' }}</p>
          <p v-if="sellerErr" class="alert" role="alert"><Icon name="warn" /><span>{{ sellerErr }}</span></p>
          <div class="inline-form">
            <Btn id="start-go" cls="btn btn-primary" :label="starting ? 'Starting…' : 'Start deal'" icon="handshake" :disabled="starting" @click="startDeal" />
            <Btn v-if="buying || starting || sellerErr" cls="btn" label="Cancel" @click="cancelDeal" />
          </div>
        </div>
      </section>
      <p v-if="deals.length && !buying" class="home-more"><Btn id="home-buy" cls="btn" label="Buy something new" icon="plus" @click="buying = true" /></p>
    </div>
  </section>
</template>
