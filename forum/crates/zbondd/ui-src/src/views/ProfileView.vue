<!-- My directory profile and the verifiable deal history built from co-signed anchors on this device. -->
<script setup>
import { ref, onMounted } from 'vue';
import { api, WEB, openNetSwitch, privacyInfo } from '../api.js';
import { pk, load as loadPasskey, offer as offerPasskey, supported as passkeySupported } from '../passkey.js';
import { reactive } from 'vue';
const SW = WEB ? 'secure window' : 'ZBOND window';
// notifications about new messages (this device only)
const notifs = ref(false);
const pkMsg = ref('');
const pkBusy = ref(false);
if (!WEB) loadPasskey();
async function setUpPasskey() {
  pkMsg.value = ''; pkBusy.value = true;
  try {
    const fp = await offerPasskey();
    pkMsg.value = 'Check words ' + fp + '. Type  passkey yes  in the ZBOND window to use it.';
    // the console accepts it: show it here as soon as it does (for up to 5 minutes)
    const until = Date.now() + 300000;
    const t = setInterval(async () => { await loadPasskey(); if (pk.registered || Date.now() > until) { clearInterval(t); if (pk.registered) pkMsg.value = ''; } }, 3000);
  }
  catch (e) { pkMsg.value = e.message; } finally { pkBusy.value = false; }
}
const priv = ref({ onTor: false, onion: null, proxied: false });
privacyInfo().then((p) => { priv.value = { ...priv.value, ...p }; });
async function toggleNotify() {
  notifs.value = await setNotify(!notifs.value);
  if (!notifs.value && notifySupported() && Notification.permission === 'denied') notice('Your browser blocks notifications for this site: allow them in the site settings, then try again.', true);
  else notice(notifs.value ? 'Notifications on: you get one when someone writes to you.' : 'Notifications off.');
}
import { st, request, copy, notice, loadProfile, loadWallet } from '../store.js';
import { notifySupported, notifyOn, setNotify } from '../notify.js';
import { fmtDate, short, personName } from '../util.js';
import Icon from '../components/Icon.vue';
import Avatar from '../components/Avatar.vue';
import Badge from '../components/Badge.vue';
import Btn from '../components/Btn.vue';
import Card from '../components/Card.vue';
import QrCode from '../components/QrCode.vue';

// My Zcash wallet (from the account seed): balance and the address to top it up
const showAddr = ref(false);
onMounted(() => { notifs.value = notifyOn(); });
onMounted(loadWallet);
setInterval(() => { if (document.getElementById('profile-wallet')) loadWallet(); }, 15000);
/** The name card could not be read: say so and offer another try instead of two empty skeletons. */
async function retryProfile() { st.profError = null; await loadProfile(); }

const nick = ref('');
// send ZEC out of the in-app wallet (approved in the secure window, which shows the address and the amount again)
const showSend = ref(false);
const sendTo = ref('');
const sendZec = ref('');
async function sendOut() {
  const z = Number(String(sendZec.value).replace(',', '.'));
  if (!(z > 0) || !sendTo.value.trim()) { notice('Enter the address and an amount above zero.', true); return; }
  const zat = Math.round(z * 1e8);
  if (await request('/api/wallet/send', { to: sendTo.value.trim(), zat })) { showSend.value = false; sendTo.value = ''; sendZec.value = ''; loadWallet(); }
}
async function publish() {
  const n = nick.value.trim().replace(/^@/, '').toLowerCase();
  if (!/^[a-z][a-z0-9_]{2,31}$/.test(n)) { notice('Username: 3–32 characters, a–z, 0–9 and _, starting with a letter.', true); return; }
  if (await request('/api/profile', { nick: n })) nick.value = '';
}
// Panic button (`45` §1): asked on the page first, then approved in the secure window (a script cannot erase).
const panicAsk = ref(false);
async function panic() { const r = await request('/api/erase', {}); if (r) panicAsk.value = false; }
const blocked = ref([]);
async function loadBlocked() { try { blocked.value = await api('GET', '/api/blocked'); } catch (e) { blocked.value = []; } }
async function unblock(b) {
  try { await api('POST', '/api/unblock', { id: b.id }); notice('Unblocked. You’ll see their new requests again.'); } catch (e) { notice(e.message, true); }
  await loadBlocked();
}
onMounted(loadBlocked);
const arbKeys = () => JSON.stringify(st.prof.keys);

// D-86/D-87: my fee and my stake as an arbiter (only on a forum chain that takes arbiter stakes)
const stk = ref(null);
async function loadStake() { try { stk.value = await api('GET', '/api/escrow/stake'); } catch (e) { stk.value = null; } }
onMounted(loadStake);
setInterval(() => { if (document.getElementById('profile-stake')) loadStake(); }, 10000);
const feePct = ref('');
const stakeZec = ref('');
const lockBlocks = ref('');
async function setFee() {
  const p = Number(String(feePct.value).replace(',', '.'));
  const bp = Math.round(p * 100);
  if (!(bp >= 1 && bp <= stk.value.rules.fee_max_bp)) { notice('Fee: 0.01 … ' + stk.value.rules.fee_max_bp / 100 + ' % of a deal.', true); return; }
  if (await request('/api/escrow/arb-register', { fee_bp: bp })) { feePct.value = ''; loadStake(); }
}
async function deposit() {
  const m = /^(\d+)(?:[.,](\d{1,8}))?$/.exec(String(stakeZec.value).trim());
  if (!m) { notice('Stake: an amount in ZEC, like 1.5.', true); return; }
  const zat = Number(m[1]) * 1e8 + Number((m[2] || '').padEnd(8, '0'));
  // default about a day of Zcash blocks: the lottery draws only a stake locked ≥ min_lock past the current tip, so
  // a lock of a few blocks stops counting within the hour (seen on the testnet)
  const blocks = Number(lockBlocks.value) || Math.max(stk.value.rules.min_lock * 2, 1200);
  if (await request('/api/escrow/stake', { zat, blocks })) { stakeZec.value = ''; loadStake(); }
}
async function refund() { if (await request('/api/escrow/stake-refund', {})) loadStake(); }
const STATE = { active: 'Active: you can be drawn', checking: 'Validators are checking it on Zcash', refused: 'Refused by the validators', unlocked: 'Unlocked: you can take it back', slashed: 'Burnt (two different rulings)' };
const others = (n) => n + ' other identit' + (n === 1 ? 'y' : 'ies');
</script>
<template>
  <section id="view-profile" class="view view-page" aria-labelledby="profile-h">
    <div class="page">
      <header class="page-head">
        <h1 id="profile-h">My profile</h1>
        <p class="sub">Your name card that others find you by, and the deals you can prove to others.</p>
      </header>
      <div id="profile-out" class="profile-out">
        <template v-if="!st.prof">
          <div v-if="st.profError" class="alert" role="alert"><Icon name="warn" /><span>Your profile did not load: {{ st.profError }}</span></div>
          <div v-if="st.profError" class="inline-form"><Btn cls="btn btn-primary btn-sm" label="Retry" @click="retryProfile" /></div>
          <div v-else v-for="i in 2" :key="i" class="skeleton sk-card"></div>
        </template>
        <template v-else>
          <Card title="Directory profile" icon="user">
            <div class="prof-id">
              <Avatar :text="st.prof.profile ? st.prof.profile.nick : st.prof.id" :cls="st.prof.profile ? 'av-lg av-inv' : 'av-lg av-dash'" />
              <div class="who">
                <strong>{{ st.prof.profile ? '@' + st.prof.profile.nick : 'No public username yet' }}</strong>
                <span class="sub">{{ st.prof.profile ? 'Published ' + fmtDate(st.prof.profile.created_at) + ' · signed by you' : 'Publish a signed profile so counterparties can find you by name.' }}</span>
                <span class="mono">{{ st.prof.id }}</span>
              </div>
              <Btn cls="btn btn-sm" label="Copy ID" icon="copy" @click="copy(st.prof.id, 'ID')" />
            </div>
            <div v-if="st.prof.conflict.length" class="alert"><Icon name="warn" /><span>Your username is also claimed by {{ others(st.prof.conflict.length) }}. Searchers see a conflict warning; share your full ID to be sure.</span></div>
            <div class="inline-form">
              <div class="input-affix pre"><span class="affix">@</span><input id="nick" v-model="nick" :placeholder="st.prof.profile ? 'new username' : 'username'" autocomplete="off" spellcheck="false" maxlength="32" aria-label="Username" @keydown.enter="publish"></div>
              <Btn cls="btn btn-primary" :label="st.prof.profile ? 'Update' : 'Publish'" icon="shield" @click="publish" />
            </div>
            <p class="card-note">Your name, ID, public keys and the date, signed with your key on this device and put in the public directory so people can find you. You approve publishing in the {{ SW }}.</p>
          </Card>
          <section v-if="notifySupported()" id="profile-notify" class="card">
            <div class="card-head"><Icon name="chat" /><h3>Notifications</h3><Badge :text="notifs ? 'On' : 'Off'" :cls="notifs ? 'badge-solid' : 'badge-quiet'" /></div>
            <div class="card-body">
              <p class="hint">Get a notification on this device when someone writes to you or sends you a deal request. It says only who wrote, not what. It works while ZBOND is open, also in a background tab; with it closed, nothing arrives (there is no push server that would learn when you get messages).</p>
              <div class="inline-form"><Btn id="profile-notify-toggle" cls="btn btn-sm" :label="notifs ? 'Turn off' : 'Turn on notifications'" icon="chat" @click="toggleNotify" /></div>
            </div>
          </section>
          <section v-if="!WEB && st.wallet && st.wallet.exists" id="profile-net" class="card">
            <div class="card-head"><Icon name="grid" /><h3>Zcash network</h3><Badge :text="st.wallet.network === 'main' ? 'Mainnet · real ZEC' : 'Testnet'" :cls="st.wallet.network === 'main' ? 'badge-warn' : 'badge-quiet'" /></div>
            <div class="card-body">
              <p class="hint" v-if="st.wallet.network === 'main'">You are on the Zcash mainnet: your wallet holds real ZEC. Your name and keys are the same on both networks; your testnet wallet is kept.</p>
              <p class="hint" v-else>You are on the Zcash testnet: coins are free and worth nothing. Your name and keys are the same on both networks.</p>
              <p class="hint">To switch, type <code>{{ st.wallet.network === 'main' ? 'net test' : 'net main real-zec' }}</code> in the ZBOND window, then start ZBOND again. The page cannot switch it for you.</p>
            </div>
          </section>
          <section id="profile-privacy" class="card">
            <div class="card-head"><Icon name="shield" /><h3>Hide your IP address</h3></div>
            <div class="card-body">
              <template v-if="WEB">
                <p v-if="priv.onTor" class="hint">You opened ZBOND over Tor: this server does not see your IP address.</p>
                <p v-else-if="priv.onion" class="hint">This server sees your IP address and when you are online (never your chats or money). To hide it, open <code>{{ ['http','://'].join('') }}{{ priv.onion }}</code> in Tor Browser and sign in there with your recovery key.</p>
                <p v-else class="hint">This server sees your IP address and when you are online (never your chats or money). To hide it, use a ZBOND site with an onion address in Tor Browser, or run your own gateway or the desktop app with Tor.</p>
              </template>
              <template v-else>
                <p v-if="priv.proxied" class="hint">ZBOND reaches lightwalletd, the price service and the faucet through Tor or your proxy: they do not see your IP address.</p>
                <p v-else class="hint">lightwalletd sees your IP address. To hide it, start ZBOND with <code>--tor</code> (Tor listening on 127.0.0.1:9050) or <code>--proxy socks5h://HOST:PORT</code>.</p>
              </template>
            </div>
          </section>
          <section v-if="!WEB" id="profile-passkey" class="card">
            <div class="card-head"><Icon name="lock" /><h3>Passkey</h3><Badge :text="pk.registered ? 'On · ' + pk.fp : 'Off'" :cls="pk.registered ? 'badge-solid' : 'badge-quiet'" /></div>
            <div class="card-body">
              <p class="hint">With a passkey you approve payments and signatures here, with your fingerprint, face or PIN, after reading the same text and check words the ZBOND window shows. Typing <code>y &lt;id&gt;</code> in the ZBOND window keeps working.</p>
              <p v-if="!pk.usable_here" class="hint">Browsers allow passkeys only on a named host: open ZBOND at <code>{{ ['http','://'].join('') }}localhost:PORT</code> instead of 127.0.0.1.</p>
              <p v-else-if="!passkeySupported()" class="hint">This browser has no passkeys.</p>
              <div v-else-if="!pk.registered" class="inline-form"><Btn id="profile-passkey-setup" cls="btn btn-sm" :label="pkBusy ? 'Waiting for the passkey…' : 'Set up a passkey'" icon="lock" :disabled="pkBusy" @click="setUpPasskey" /></div>
              <p v-else class="hint">To remove it, type <code>passkey off</code> in the ZBOND window.</p>
              <p v-if="pkMsg" id="profile-passkey-msg" class="hint">{{ pkMsg }}</p>
            </div>
          </section>
          <section v-if="!WEB" id="profile-recovery" class="card">
            <div class="card-head"><Icon name="lock" /><h3>Recovery key</h3></div>
            <div class="card-body">
              <p class="hint">Your 64-character recovery key brings back your account and money on any device. Type <code>seed</code> in the ZBOND window to see it, and write it down. It is never shown in this page.</p>
              <p class="hint">To restore it: <code>zbond-chat --home DIR init --seed KEY</code>, or “I have a recovery key” on the web version.</p>
            </div>
          </section>
          <section v-if="WEB" id="profile-net" class="card">
            <div class="card-head"><Icon name="grid" /><h3>Zcash network</h3><Badge :text="st.wallet && st.wallet.network === 'main' ? 'Mainnet · real ZEC' : 'Testnet'" :cls="st.wallet && st.wallet.network === 'main' ? 'badge-warn' : 'badge-quiet'" /></div>
            <div class="card-body">
              <p class="hint" v-if="st.wallet && st.wallet.network === 'main'">You are on the Zcash mainnet: your wallet holds real ZEC. Your name and keys are the same on both networks; your testnet wallet is kept.</p>
              <p class="hint" v-else>You are on the Zcash testnet: coins are free and worth nothing. Switch to mainnet to get a wallet with real ZEC under the same name.</p>
              <div class="inline-form"><Btn id="profile-net-switch" cls="btn btn-sm" :label="st.wallet && st.wallet.network === 'main' ? 'Switch to testnet' : 'Switch to mainnet (real ZEC)'" icon="lock" @click="openNetSwitch()" /></div>
              <p class="hint">You confirm the switch in the secure window, then sign in again with your password.</p>
            </div>
          </section>
          <section v-if="st.wallet && st.wallet.exists" id="profile-wallet" class="card">
            <div class="card-head"><Icon name="bank" /><h3>My wallet</h3><Badge :text="st.wallet.network === 'main' ? 'Zcash' : 'Zcash testnet'" cls="badge-quiet" /></div>
            <div class="card-body">
              <div class="home-balance"><span id="profile-bal" class="n">{{ st.wallet.balance != null ? st.wallet.balance : '…' }}</span><span class="u">ZEC</span></div>
              <p v-if="st.wallet.error" class="hint">Balance not available right now.</p>
              <p v-if="stk && stk.stake" class="hint">Plus {{ stk.stake.value }} ZEC locked as your arbiter stake.</p>
              <p class="hint">Address <span class="mono">{{ st.wallet.ua_short }}</span>. Shielded: only you see this balance. It comes from your account’s secret, so your account backup brings it back.</p>
              <div class="inline-form">
                <Btn cls="btn btn-sm" label="Copy address" icon="copy" @click="copy(st.wallet.ua, 'Address')" />
                <Btn v-if="!showAddr" id="profile-add" cls="btn btn-sm" label="Add money" icon="plus" @click="showAddr = true" />
                <Btn v-if="!showSend" id="profile-send" cls="btn btn-sm" label="Send" icon="send" @click="showSend = true" />
              </div>
              <div v-if="showSend" id="profile-send-form" class="home-form">
                <label>To (a Zcash unified address){{ st.wallet.network === 'main' ? ' — real ZEC' : '' }}<input v-model="sendTo" class="mono" autocomplete="off" spellcheck="false" :placeholder="st.wallet.network === 'main' ? 'u1…' : 'utest1…'"></label>
                <label>Amount<span class="input-affix"><input v-model="sendZec" inputmode="decimal" placeholder="0.01"><span class="affix">ZEC</span></span></label>
                <div class="inline-form"><Btn cls="btn btn-primary btn-sm" label="Send" @click="sendOut()" /><Btn cls="btn btn-sm" label="Cancel" @click="showSend = false" /></div>
                <p class="hint">You approve it in the secure window, which shows the address and amount again. The network fee comes on top.</p>
              </div>
              <div v-if="showAddr" class="home-addr">
                <p v-if="st.wallet.network !== 'main'" class="hint">This is a test version: send test ZEC only, never real ZEC.</p>
                <QrCode :text="'zcash:' + st.wallet.ua" label="Scan with a Zcash wallet to send money here" />
                <code class="mono">{{ st.wallet.ua }}</code>
                <Btn cls="btn btn-sm" label="Close" @click="showAddr = false" />
              </div>
            </div>
          </section>
          <section class="card">
            <div class="card-head"><Icon name="badge" /><h3>Deals you can prove</h3><Badge text="Local proof" cls="badge-quiet" /></div>
            <div class="stats">
              <div class="stat"><span class="n">{{ st.prof.history.deals }}</span><span class="l">Proven deals</span></div>
              <div class="stat"><span class="n">{{ st.prof.history.counterparties }}</span><span class="l">Different people</span></div>
              <div class="stat"><span class="n">{{ st.prof.history.since ? fmtDate(st.prof.history.since) : '—' }}</span><span class="l">First activity</span></div>
            </div>
            <div v-if="!st.prof.history.items.length" class="card-body"><div class="empty-inline"><span>None yet. When a deal is done, press “Seal the chat as proof” on its Safe payment card; once the other person co-signs, the deal shows here. To prove a payment itself, use “Proof of payment for someone else” on the same card.</span></div></div>
            <table v-else class="table">
              <thead><tr><th>Deal</th><th>Counterparty</th><th class="hide-sm">Role</th><th class="r">Seal</th><th class="r hide-sm" title="messages, terms and deal steps">Chat records</th></tr></thead>
              <tbody>
                <tr v-for="it in st.prof.history.items" :key="it.deal">
                  <td :title="it.deal"><div class="t1">{{ it.title || ((st.deals || []).find((d) => d.deal === it.deal) || {}).title || 'New deal' }}</div><div class="t2 mono">{{ short(it.deal) }}</div></td>
                  <td :title="it.counterparty"><div class="t1">{{ personName(it.counterparty_nick, it.counterparty) }}</div><div class="t2 mono">{{ short(it.counterparty) }}</div></td>
                  <td class="role hide-sm">{{ it.my_role }}</td>
                  <td class="r">#{{ it.k }}</td>
                  <td class="r hide-sm">{{ it.n0 + it.n1 }}</td>
                </tr>
              </tbody>
            </table>
            <div class="card-body">
              <div class="callout"><Icon name="eye-off" /><div><strong>What presenting reveals</strong><p>The deal IDs, the IDs of the people you dealt with, and how many messages each deal had. Never what you wrote. You show it from a deal’s page and approve it in the {{ SW }}.</p></div></div>
              <p class="card-note">Each proof is signed by both people in the deal, and whoever receives it checks both signatures. It does not prove amounts, or that the other people are really different people.</p>
            </div>
          </section>
          <section v-if="st.prof.keys" id="profile-arbiter" class="card">
            <div class="card-head"><Icon name="shield" /><h3>Be an arbiter</h3></div>
            <div class="card-body">
              <p class="hint">Arbiters are drawn by lot, only for deals that go to a dispute. To be in the draw, the forum network must list your public keys. Send them to whoever runs the arbiter registry.</p>
              <div class="inline-form"><Btn cls="btn btn-sm" label="Copy my arbiter keys" icon="copy" @click="copy(arbKeys(), 'Arbiter keys')" /></div>
              <p class="card-note">Public keys only. Nothing here lets anyone sign or read for you.</p>
              <code id="arb-keys" hidden>{{ arbKeys() }}</code>
            </div>
          </section>
          <section v-if="stk && stk.available" id="profile-stake" class="card">
            <div class="card-head"><Icon name="coin" /><h3>My arbiter fee and stake</h3><Badge id="stake-net" :text="stk.network === 'main' ? 'Mainnet stake · real ZEC' : 'Testnet stake'" :cls="stk.network === 'main' ? 'badge-warn' : 'badge-quiet'" /></div>
            <div class="card-body">
              <p class="card-note">Your testnet stake and your mainnet stake are two separate deposits: each lives on its own network’s forum chain and covers only that network’s deals. Switch the network to see or deposit the other one.</p>
              <p v-if="!stk.arbiter" class="hint">You are not an arbiter on this forum chain yet. Stand in Network → Elections first; then set your fee and deposit your stake here.</p>
              <template v-else>
                <p class="hint">The lottery draws you only for deals your free stake covers ({{ stk.rules.rho_bp / 100 }} % of your open cases must stay covered) and only if your fee fits the deal. Signing two different rulings on one deal burns your stake.</p>
                <dl class="kv">
                  <dt>Fee</dt><dd>{{ stk.reg ? stk.reg.fee_bp / 100 + ' % of a deal, paid only when you rule on a dispute' : 'not set: you cannot be drawn' }}</dd>
                  <dt>Stake</dt><dd>{{ stk.stake ? stk.stake.value + ' ZEC · ' + (STATE[stk.stake.state] || stk.stake.state) + ' · ' + stk.stake.acks + ' of ' + stk.stake.needed + ' validator checks' : stk.pending ? stk.pending.value + ' ZEC paid · ' + stk.pending.note : 'none' }}</dd>
                  <template v-if="stk.stake"><dt>Locked until</dt><dd>Zcash block {{ stk.stake.refund_after }}{{ stk.stake.blocks_left ? ' (' + stk.stake.blocks_left + ' blocks left)' : '' }}</dd>
                    <dt>Free stake</dt><dd>{{ (stk.free_zat / 1e8).toFixed(8).replace(/0+$/, '').replace(/\.$/, '') }} ZEC</dd></template>
                  <dt>Rules</dt><dd>at least {{ stk.rules.s_min }} ZEC, locked ≥ {{ stk.rules.min_lock }} Zcash blocks; fee ≤ {{ stk.rules.fee_max_bp / 100 }} %</dd>
                </dl>
                <div class="inline-form"><input id="stake-fee" v-model="feePct" inputmode="decimal" placeholder="fee, %" aria-label="My fee in percent">
                  <Btn id="stake-fee-go" cls="btn btn-sm" :label="stk.reg ? 'Change my fee' : 'Set my fee'" icon="check" @click="setFee" /></div>
                <div v-if="!stk.stake && !stk.pending" class="inline-form">
                  <input id="stake-amount" v-model="stakeZec" inputmode="decimal" :placeholder="'stake, ZEC (≥ ' + stk.rules.s_min + ')'" aria-label="Stake in ZEC">
                  <input id="stake-blocks" v-model="lockBlocks" inputmode="numeric" :placeholder="'lock, Zcash blocks (default 1200 ≈ 1 day)'" aria-label="Lock in Zcash blocks">
                  <Btn id="stake-go" cls="btn btn-sm btn-primary" label="Deposit my stake" icon="coin" :title="'Moves money from your wallet: approve in the ' + SW" @click="deposit" /></div>
                <div v-if="stk.can_refund" class="inline-form">
                  <Btn id="stake-refund" cls="btn btn-sm" label="Take my stake back" icon="coin" @click="refund" /></div>
                <p class="card-note">This is money you lock up as a guarantee that you judge fairly. Anyone can see the amount, but not your deals. After the lock ends, only you can take it back. It is taken from you only if you give two different decisions in one deal.</p>
              </template>
            </div>
          </section>
          <section id="profile-panic" class="card danger-card">
            <div class="card-head"><Icon name="warn" /><h3>Erase this device</h3></div>
            <div class="card-body">
              <p class="card-note">Erases this account from this device at once: keys, wallet, chats, deals. Nothing is left to read. Other people keep their copies of your chats.</p>
              <Btn v-if="!panicAsk" id="panic" cls="btn btn-sm btn-danger" label="Erase everything on this device" icon="warn" @click="panicAsk = true" />
              <div v-else class="menu-ask" role="alert">
                <strong>Erase everything here?</strong>
                <p class="sub">Money in your wallet is lost unless you have your account backup (seed). This can’t be undone. You confirm in the {{ SW }}.</p>
                <div class="row"><Btn id="panic-yes" cls="btn btn-sm btn-danger" label="Yes, erase" @click="panic" /><Btn cls="btn btn-sm" label="Cancel" @click="panicAsk = false" /></div>
              </div>
            </div>
          </section>
          <section v-if="blocked.length" id="profile-blocked" class="card">
            <div class="card-head"><Icon name="eye-off" /><h3>Blocked people</h3></div>
            <div class="card-body">
              <p class="hint">You don’t see requests from them. They are not told.</p>
              <ul class="home-list" role="list">
                <li v-for="b in blocked" :key="b.id" class="blocked-row">
                  <span>{{ personName(b.nick, b.id) }} <span class="mono hint">{{ short(b.id) }}</span></span>
                  <Btn cls="btn btn-sm" label="Unblock" @click="unblock(b)" />
                </li>
              </ul>
            </div>
          </section>
        </template>
      </div>
    </div>
  </section>
</template>
