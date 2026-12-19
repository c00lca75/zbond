// Notifications about new messages, on this device only. Nothing is sent anywhere to make them: the app shows them
// itself while it is open (also in a background tab). With the app closed nothing arrives: there is no push server,
// which would learn when you get messages. The text says only who wrote; what they wrote stays in the app.
import { notifier } from './api.js';

const KEY = 'zbond.notify';
let reg = null;

export function notifySupported() { return typeof Notification === 'function'; }
export function notifyOn() { return notifySupported() && Notification.permission === 'granted' && localStorage.getItem(KEY) === '1'; }

/** Turn on (asks the browser for permission: call it from a tap) or off. Returns the state. */
export async function setNotify(on) {
  if (!on) { localStorage.setItem(KEY, '0'); return false; }
  if (!notifySupported()) return false;
  const p = Notification.permission === 'granted' ? 'granted' : await Notification.requestPermission();
  if (p !== 'granted') { localStorage.setItem(KEY, '0'); return false; }
  localStorage.setItem(KEY, '1');
  reg = reg || await notifier();
  return true;
}

/** Show one notification. `tag` groups them: a new one of the same deal replaces the old one. */
export async function notify(title, body, tag, hash) {
  if (!notifyOn()) return;
  const o = { body, tag, renotify: true, icon: './icon-192.png', badge: './icon-64.png', data: { hash: hash || '' } };
  try {
    reg = reg || await notifier();
    if (reg) { await reg.showNotification(title, o); return; }
    const n = new Notification(title, o);
    n.onclick = () => { window.focus(); if (hash) location.hash = hash; n.close(); };
  } catch (e) { /* the browser refused: nothing to show */ }
}
