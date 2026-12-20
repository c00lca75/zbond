// Passkey approvals of the desktop app (zbondd `passkey.rs`): the same WebAuthn calls as the web version's
// web/runtime/passkey.js. zbondd verifies every assertion itself; setting a passkey up needs `passkey yes` in the
// ZBOND window, so a script in this page alone can neither register one nor approve without the person's fingerprint,
// face or PIN.
import { reactive } from 'vue';
import { api } from './api.js';

export const b64u = (u8) => btoa(String.fromCharCode(...u8)).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');
export function unb64u(s) {
  s = String(s).replace(/-/g, '+').replace(/_/g, '/');
  while (s.length % 4) s += '=';
  return Uint8Array.from(atob(s), (c) => c.charCodeAt(0));
}
export const supported = () => !!(globalThis.PublicKeyCredential && navigator.credentials);

/** {registered, fp, offered, usable_here} from zbondd, refreshed with load(). */
export const pk = reactive({ loaded: false, registered: false, fp: null, offered: null, usable_here: false });
export async function load() {
  try { Object.assign(pk, await api('GET', '/api/passkey'), { loaded: true }); } catch (_) { pk.loaded = true; }
}

/** Makes a passkey (ES256, user verification) and offers it to zbondd → the check words to compare in the console. */
export async function offer() {
  const rpId = location.hostname;
  const cred = await navigator.credentials.create({
    publicKey: {
      rp: { name: 'ZBOND', id: rpId },
      user: { id: crypto.getRandomValues(new Uint8Array(16)), name: 'zbond@' + rpId, displayName: 'ZBOND desktop' },
      challenge: crypto.getRandomValues(new Uint8Array(32)),
      pubKeyCredParams: [{ type: 'public-key', alg: -7 }],
      authenticatorSelection: { userVerification: 'required', residentKey: 'preferred' },
      attestation: 'none',
      timeout: 120000,
    },
  });
  if (!cred) throw new Error('passkey: not created');
  const r = cred.response;
  if (r.getPublicKeyAlgorithm && r.getPublicKeyAlgorithm() !== -7) throw new Error('passkey: the authenticator offers no ES256 key');
  const spki = r.getPublicKey && r.getPublicKey();
  if (!spki) throw new Error('passkey: this browser does not expose the public key');
  const j = await api('POST', '/api/passkey/offer', { id: b64u(new Uint8Array(cred.rawId)), spki: b64u(new Uint8Array(spki)), rpId });
  await load();
  return j.fp;
}

/** The full text and check words of confirmation `id`, with a fresh challenge for it. */
export async function review(id) { return api('GET', '/api/passkey/challenge?id=' + encodeURIComponent(id)); }

/** Signs challenge `c` (from review) and approves (or declines) confirmation `id` with it. */
export async function decide(id, c, approve) {
  const cred = await navigator.credentials.get({
    publicKey: { challenge: unb64u(c.challenge), rpId: c.rpId, allowCredentials: [{ type: 'public-key', id: unb64u(c.credId) }], userVerification: 'required', timeout: 120000 },
  });
  if (!cred) throw new Error('passkey: cancelled');
  const r = cred.response;
  const assertion = {
    id: b64u(new Uint8Array(cred.rawId)), authData: b64u(new Uint8Array(r.authenticatorData)),
    clientData: b64u(new Uint8Array(r.clientDataJSON)), sig: b64u(new Uint8Array(r.signature)),
  };
  return api('POST', '/api/passkey/approve', { id, approve, assertion });
}
