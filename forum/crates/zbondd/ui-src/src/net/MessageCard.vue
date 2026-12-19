<!-- "Message / start deal" on a member page (FE-1 §8b). The governance identity (this page) and a chat identity (deal
     directory) are different keys. A directory record with the same nick is offered only as "a separate chat key with
     this fingerprint"; starting a deal goes through the trusted window, which shows the chat ID in full. -->
<script setup>
import { reveal, plural } from '../util.js';
import { openDealDialog } from '../store.js';
import NetCard from './NetCard.vue';
import NetIcon from './NetIcon.vue';
import Empty from './Empty.vue';
import Note from './Note.vue';
defineProps({ r: { type: Object, required: true }, dir: { type: Object, required: true } });
defineEmits(['lookup']);
</script>
<template>
  <NetCard title="Message / start deal" aside="deal directory" cls="msg-card" foot="Starting a deal is a request: the ZBOND window shows the chat ID in full and waits for y <id>.">
    <div class="card-body">
      <p class="prose"><strong>Different keys. </strong>This governance identity and a deal-chat identity are separate keys, and nothing here links them. A directory record with the same nick may belong to someone else: compare the fingerprint with them over another channel.</p>
      <div class="dir-out">
        <button v-if="dir.state === 'idle'" type="button" class="btn" @click="$emit('lookup')"><NetIcon name="search" /><span>{{ r.nick !== null ? 'Look up @' + reveal(r.nick) + ' in the deal directory' : 'Look up in the deal directory' }}</span></button>
        <div v-else-if="dir.state === 'loading'"><span class="sk sk-line sk-w70"></span><span class="sk sk-line sk-w50"></span></div>
        <Empty v-else-if="dir.state === 'nonick'" icon="user" title="No nick to look up" text="This identity has no nick. Ask them for their chat ID and start a deal from Chats." />
        <Note v-else-if="dir.state === 'error'" icon="info">Directory search failed: {{ dir.error }}</Note>
        <template v-else>
          <Empty v-if="!dir.results.length" icon="search" :title="'No directory record @' + dir.nick" text="No verified record with this nick in the deal directory. Ask them for their chat ID; the governance key cannot be used for chat." />
          <div v-for="x in dir.results" :key="x.id" :class="x.conflict.length ? 'dir-rec conflict' : 'dir-rec'">
            <div class="dir-title">Directory record @{{ x.nick }} — separate chat key, fingerprint</div>
            <div class="dir-fp"><span v-for="(w, i) in x.fp.split(' ')" :key="i" class="fpw">{{ w }}</span></div>
            <div class="mono dim dir-id">{{ x.id }}</div>
            <div class="dir-badges">
              <span class="chip chip-plain">Signature verified by ZBOND</span>
              <span v-if="x.conflict.length" class="chip chip-muted">Nick conflict · {{ plural(x.conflict.length, 'other key') }}</span>
              <span v-if="x.me" class="chip chip-solid">Your own record</span>
            </div>
            <div v-if="!x.me" class="dir-act"><button type="button" class="btn btn-primary" @click="openDealDialog({ id: x.id, nick: x.nick, conflict: x.conflict.length, fp: x.fp })"><NetIcon name="chat" /><span>Start deal with this chat key</span></button></div>
          </div>
          <Note v-if="dir.invalid" icon="info">{{ plural(dir.invalid, 'record') }} claiming @{{ dir.nick }} failed verification and {{ dir.invalid === 1 ? 'is' : 'are' }} not offered.</Note>
        </template>
      </div>
    </div>
  </NetCard>
</template>
