// Passkey (WebAuthn) of the web version: page side (А-36.4, А-36.16). The ZBOND engine refuses an approval (`y <id>`),
// the seed backup and a new pairing link without an assertion of the account's passkey made with user verification
// for a challenge the Worker issued for exactly that action. A script on the same origin can ask for a challenge but
// cannot produce the assertion: the authenticator asks the person (biometrics / PIN) every time.
// Used by the trusted window (trusted.js) and the e2e harness; the verification is in engine.js.

export const b64u = (u8) => btoa(String.fromCharCode(...u8)).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');
export function unb64u(s) {
  s = String(s).replace(/-/g, '+').replace(/_/g, '/');
  while (s.length % 4) s += '=';
  return Uint8Array.from(atob(s), (c) => c.charCodeAt(0));
}

export const supported = () => !!(globalThis.PublicKeyCredential && navigator.credentials);

/** Whether this device has a built-in fingerprint/face/PIN authenticator. A browser may expose WebAuthn and still
 *  have none (a laptop without a reader): offering a passkey there ends in a two-minute timeout and a raw error. */
export async function platformAvailable() {
  try {
    return !!(globalThis.PublicKeyCredential
      && PublicKeyCredential.isUserVerifyingPlatformAuthenticatorAvailable
      && await PublicKeyCredential.isUserVerifyingPlatformAuthenticatorAvailable());
  } catch (_) { return false; }
}

/** Registers the account's passkey (ES256, user verification required). → {id, spki, rpId} for the Worker. */
export async function create() {
  const rpId = location.hostname;
  const cred = await navigator.credentials.create({
    publicKey: {
      rp: { name: 'ZBOND', id: rpId },
      user: { id: crypto.getRandomValues(new Uint8Array(16)), name: 'zbond@' + rpId, displayName: 'ZBOND in this browser' },
      challenge: crypto.getRandomValues(new Uint8Array(32)),
      pubKeyCredParams: [{ type: 'public-key', alg: -7 }],
      authenticatorSelection: { userVerification: 'required', residentKey: 'preferred' },
      attestation: 'none',
      timeout: 30000,
    },
  });
  if (!cred) throw new Error('passkey: not created');
  const r = cred.response;
  if (r.getPublicKeyAlgorithm && r.getPublicKeyAlgorithm() !== -7) throw new Error('passkey: the authenticator offers no ES256 key');
  const spki = r.getPublicKey && r.getPublicKey();
  if (!spki) throw new Error('passkey: this browser does not expose the public key');
  return { id: b64u(new Uint8Array(cred.rawId)), spki: b64u(new Uint8Array(spki)), rpId };
}

/** Signs a Worker challenge ({challenge, credId, rpId}) → the assertion the Worker verifies. */
export async function sign(c) {
  const cred = await navigator.credentials.get({
    publicKey: {
      challenge: unb64u(c.challenge),
      rpId: c.rpId,
      allowCredentials: [{ type: 'public-key', id: unb64u(c.credId) }],
      userVerification: 'required',
      timeout: 120000,
    },
  });
  if (!cred) throw new Error('passkey: cancelled');
  const r = cred.response;
  return {
    id: b64u(new Uint8Array(cred.rawId)),
    authData: b64u(new Uint8Array(r.authenticatorData)),
    clientData: b64u(new Uint8Array(r.clientDataJSON)),
    sig: b64u(new Uint8Array(r.signature)),
  };
}

/**
 * Sends `msg` to the Worker with an assertion for `purpose` ('y:<id>', 'seed', 'pair') when the account has a passkey.
 * `send(m)` = the port request function; `has` = whether the account has a passkey (state().passkey).
 */
export async function withPasskey(send, has, purpose, msg) {
  if (!has) return send(msg);
  const c = await send({ t: 'challenge', for: purpose });
  return send({ ...msg, assertion: await sign(c) });
}
