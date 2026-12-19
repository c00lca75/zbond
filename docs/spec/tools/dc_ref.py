#!/usr/bin/env python3
"""Reference implementation of DC-1, the deal chat (docs/spec/deal-chat/DC-1.md).

Independent from the Rust crate `forum/crates/zbond-deal-chat`. Needs (pinned for vectors):
  blake3==1.0.12  kyber-py==1.2.0  dilithium-py==1.5.1  cryptography>=44
Not constant-time; never use with real secrets.
"""
import blake3
from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey, Ed25519PublicKey
from cryptography.hazmat.primitives.asymmetric.x25519 import X25519PrivateKey, X25519PublicKey
from cryptography.hazmat.primitives.ciphers.aead import ChaCha20Poly1305
from cryptography.hazmat.primitives import serialization
from cryptography.exceptions import InvalidSignature, InvalidTag
from kyber_py.ml_kem import ML_KEM_1024
from dilithium_py.ml_dsa import ML_DSA_87

from gov_ref import H, enc, dec, DecodeError, LE64

# ---------------------------------------------------------------- §7 codes
E = dict(FORMAT=0x0D01, KEM=0x0D02, AEAD=0x0D03, ROLE=0x0D04, PEER=0x0D05, SIG=0x0D06, DUP=0x0D07,
         UNKNOWN_TAG=0x0D08, REPLAY=0x0D09, KC=0x0D0A, PAD=0x0D0B, BIND=0x0D0C, GAP=0x0D0D, CHAIN=0x0D0E,
         ACK=0x0D0F, ANCHOR=0x0D10, NOT_DISPUTED=0x0D11, DISCLOSE=0x0D12, INCOMPLETE=0x0D13, TOO_LONG=0x0D14,
         EQUIVOCATION=0x0D15)


class DcError(Exception):
    def __init__(self, name, detail=''):
        super().__init__('%s %s' % (name, detail))
        self.name = name
        self.code = E[name]


def req(cond, name, detail=''):
    if not cond:
        raise DcError(name, detail)

# ---------------------------------------------------------------- §1 primitives


def LE32(x):
    return x.to_bytes(4, 'little')


def KDF(ctx, x):
    return blake3.blake3(x, derive_key_context=ctx).digest(32)


def KDF48(ctx, x):
    return blake3.blake3(x, derive_key_context=ctx).digest(48)


def MAC(k, x):
    return blake3.blake3(x, key=k).digest(32)


def B3(x):
    return blake3.blake3(x).digest(32)


NONCE0 = bytes(12)


def aead_seal(k, ad, pt):
    return ChaCha20Poly1305(k).encrypt(NONCE0, pt, ad)


def aead_open(k, ad, ct):
    try:
        return ChaCha20Poly1305(k).decrypt(NONCE0, ct, ad)
    except InvalidTag:
        raise DcError('AEAD')


def x25519_pub(sk):
    return X25519PrivateKey.from_private_bytes(sk).public_key().public_bytes(
        serialization.Encoding.Raw, serialization.PublicFormat.Raw)


def x25519(sk, pk):
    try:
        return X25519PrivateKey.from_private_bytes(sk).exchange(X25519PublicKey.from_public_bytes(pk))
    except ValueError:      # cryptography rejects an all-zero shared secret
        return bytes(32)


ED_SIG = 64
ML_SIG = 4627
SIG_LEN = ED_SIG + ML_SIG
ML_PK = 2592
EK_LEN = 1568
CT_M = 1568
CLASSES = {1: 256, 2: 1024, 3: 4096, 4: 16384}


class Party:
    """§1.1 keys from a seed."""

    def __init__(self, seed):
        self.seed = seed
        self.ed_sk = KDF('ZKF dc v1 ed25519', seed)
        self._ed = Ed25519PrivateKey.from_private_bytes(self.ed_sk)
        self.ed_pk = self._ed.public_key().public_bytes(serialization.Encoding.Raw, serialization.PublicFormat.Raw)
        self.mldsa_pk, self.mldsa_sk = ML_DSA_87._keygen_internal(KDF('ZKF dc v1 mldsa87', seed))
        self.ek, self.dk = ML_KEM_1024._keygen_internal(KDF('ZKF dc v1 mlkem d', seed), KDF('ZKF dc v1 mlkem z', seed))
        self.x_sk = KDF('ZKF dc v1 x25519', seed)
        self.x_pk = x25519_pub(self.x_sk)
        self.id = H('ZKF_Identity_v1', self.ed_pk + self.mldsa_pk)

    def sign(self, m):
        return [self._ed.sign(m), ML_DSA_87.sign(self.mldsa_sk, m, b'', deterministic=True)]


def addr_cert(chain_id, p):
    """§1.1a"""
    m = H('ZKF_DcAddr_v1', chain_id + p.id + p.ek + p.x_pk)
    return enc({0: p.id, 1: p.ed_pk, 2: p.mldsa_pk, 3: p.ek, 4: p.x_pk, 5: p.sign(m)})


def verify_addr_cert(chain_id, cert, expected_id):
    """§1.1a: returns (ed_pk, mldsa_pk, ek, x_pk) of expected_id."""
    c = _dec_strict(cert)
    req(isinstance(c, dict) and sorted(c) == list(range(6)) and _is_bytes(c[0], 32) and _is_bytes(c[1], 32)
        and _is_bytes(c[2], ML_PK) and _is_bytes(c[3], EK_LEN) and _is_bytes(c[4], 32), 'FORMAT', 'addr cert')
    req(c[0] == expected_id and id_of(c[1], c[2]) == expected_id, 'PEER', 'addr id')
    req(verify_hybrid(c[1], c[2], H('ZKF_DcAddr_v1', chain_id + c[0] + c[3] + c[4]), c[5]), 'SIG', 'addr')
    return c[1], c[2], c[3], c[4]


def id_of(ed_pk, mldsa_pk):
    return H('ZKF_Identity_v1', ed_pk + mldsa_pk)


def verify_hybrid(ed_pk, mldsa_pk, m, sig):
    if not (isinstance(sig, list) and len(sig) == 2 and isinstance(sig[0], bytes) and isinstance(sig[1], bytes)
            and len(sig[0]) == ED_SIG and len(sig[1]) == ML_SIG):
        return False
    try:
        Ed25519PublicKey.from_public_bytes(ed_pk).verify(sig[0], m)
    except (InvalidSignature, ValueError):
        return False
    try:
        return ML_DSA_87.verify(mldsa_pk, m, sig[1], b'')
    except Exception:
        return False

# ---------------------------------------------------------------- §2 KEM combiner


def kem_send(rseed, ek, x_pk):
    m = KDF('ZKF dc v1 rseed', rseed + b'\x30')
    esk = KDF('ZKF dc v1 rseed', rseed + b'\x31')
    ss_m, ct_m = ML_KEM_1024._encaps_internal(ek, m)
    epk = x25519_pub(esk)
    ss_x = x25519(esk, x_pk)
    req(ss_x != bytes(32), 'KEM', 'zero dh')
    k = KDF('ZKF v2 kem', ss_m + ss_x + ct_m + epk + ek + x_pk)
    return ct_m, epk, k


def kem_recv(me, ct_m, epk):
    ss_m = ML_KEM_1024.decaps(me.dk, ct_m)
    ss_x = x25519(me.x_sk, epk)
    req(ss_x != bytes(32), 'KEM', 'zero dh')
    return KDF('ZKF v2 kem', ss_m + ss_x + ct_m + epk + me.ek + me.x_pk)


def key_commit(k):
    return MAC(k, b'ZKF v2 key commit')

# ---------------------------------------------------------------- §3 keys


def chain_key(k_root, d, dev=0):
    return MAC(MAC(k_root, b'dir' + bytes([d])), b'dev' + LE32(dev))


def mk(chain, deal32, i):
    return KDF('ZKF v1 deal msg', chain + deal32 + LE64(i))


def tag(chain, i):
    return MAC(MAC(chain, b'tag'), b'ZKF tag' + LE64(i))[:16]


def h0(deal32, d):
    return KDF48('ZKF v1 deal transcript init', deal32 + bytes([d]))


def h_next(h, env):
    return KDF48('ZKF v1 deal transcript', h + B3(env))


def anchor_head(deal32, n0, h0_, n1, h1_):
    return KDF48('ZKF v1 deal anchor head', deal32 + LE64(n0) + h0_ + LE64(n1) + h1_)


def anchor_msg(chain_id, deal32, k, head):
    return H('ZKF_DcAnchor_v1', chain_id + deal32 + LE64(k) + head)


def msg_sig_msg(chain_id, body_map):
    return H('ZKF_DcMsgSig_v1', chain_id + B3(body_map))


def pad(x, c):
    req(len(x) + 1 <= c, 'TOO_LONG')
    return x + b'\x80' + bytes(c - len(x) - 1)


def unpad(p):
    j = len(p) - 1
    while j >= 0 and p[j] == 0:
        j -= 1
    req(j >= 0 and p[j] == 0x80, 'PAD')
    return p[:j]


def pick_class(n):
    for c in (1, 2, 3, 4):
        if n + 1 <= CLASSES[c]:
            return c
    raise DcError('TOO_LONG')


def _dec_strict(b):
    try:
        return dec(b)
    except (DecodeError, IndexError):
        raise DcError('FORMAT', 'cbor')


def _is_bytes(v, n=None):
    return isinstance(v, bytes) and (n is None or len(v) == n)


def _is_uint(v):
    return isinstance(v, int) and not isinstance(v, bool) and 0 <= v < 1 << 64

# ---------------------------------------------------------------- §2 handshake + session


class Session:
    def __init__(self, chain_id, deal32, me, role, peer_ed, peer_ml, k_root):
        self.chain_id, self.deal32, self.me, self.role = chain_id, deal32, me, role
        self.peer_ed, self.peer_ml = peer_ed, peer_ml
        self.k_root = k_root
        self.chain = {0: chain_key(k_root, 0), 1: chain_key(k_root, 1)}
        self.n = {0: 0, 1: 0}
        self.h = {0: [h0(deal32, 0)], 1: [h0(deal32, 1)]}     # h[d][i] = head after i messages
        self.env = {0: [], 1: []}
        self.seen = set()
        self.pending = {}
        self.dropped = []
        self.anchors = []

    @property
    def peer(self):
        return 1 - self.role

    def keys(self, d):
        return (self.me.ed_pk, self.me.mldsa_pk) if d == self.role else (self.peer_ed, self.peer_ml)

    # §4.2–4.3
    def send(self, kind, body, time):
        d, i = self.role, self.n[self.role]
        p = self.peer
        bm = enc({0: self.deal32, 1: d, 2: 0, 3: i, 4: self.h[d][i], 5: [self.n[p], self.h[p][self.n[p]]],
                  6: kind, 7: time, 8: body})
        sig = self.me.sign(msg_sig_msg(self.chain_id, bm))
        cls = pick_class(len(bm))
        pt = pad(bm, CLASSES[cls]) + sig[0] + sig[1]
        key = mk(self.chain[d], self.deal32, i)
        t = tag(self.chain[d], i)
        kc = key_commit(key)
        ad = b'ZKF-DC1' + b'\x01' + t + bytes([cls]) + kc
        env = b'\x01' + t + bytes([cls]) + kc + aead_seal(key, ad, pt)
        self._append(d, env)
        return env

    def _append(self, d, env):
        self.env[d].append(env)
        self.h[d].append(h_next(self.h[d][-1], env))
        self.n[d] += 1

    def expected_tags(self, d, window=64):
        return {tag(self.chain[d], i): i for i in range(self.n[d], self.n[d] + window)}

    # §4.4 — returns the decoded body map, raises DcError
    def receive(self, env):
        p = self.peer
        req(len(env) >= 1 + 16 + 1 + 32 and env[0] == 1, 'FORMAT', 'header')
        t, cls, kc, ct = env[1:17], env[17], env[18:50], env[50:]
        req(cls in CLASSES and len(ct) == CLASSES[cls] + SIG_LEN + 16, 'FORMAT', 'class/len')
        if t in self.seen:
            raise DcError('REPLAY')
        exp = self.expected_tags(p)
        req(t in exp, 'UNKNOWN_TAG')
        i = exp[t]
        key = mk(self.chain[p], self.deal32, i)
        req(key_commit(key) == kc, 'KC')
        ad = b'ZKF-DC1' + b'\x01' + t + bytes([cls]) + kc
        pt = aead_open(key, ad, ct)
        bm = unpad(pt[:CLASSES[cls]])
        sig = [pt[CLASSES[cls]:CLASSES[cls] + ED_SIG], pt[CLASSES[cls] + ED_SIG:]]
        m = parse_body(bm)
        req(m[0] == self.deal32 and m[1] == p and m[2] == 0 and m[3] == i, 'BIND')
        if i > self.n[p]:
            q = self.pending.setdefault(i, [])
            if env not in q and len(q) < 4 and sum(len(x) for x in self.pending.values()) < 256:
                q.append(env)
            if not q:
                del self.pending[i]
            raise DcError('GAP')
        req(m[4] == self.h[p][i], 'CHAIN')
        req(verify_hybrid(self.peer_ed, self.peer_ml, msg_sig_msg(self.chain_id, bm), sig), 'SIG')
        an, ah = m[5]
        req(an <= self.n[self.role] and ah == self.h[self.role][an], 'ACK')
        self.seen.add(t)
        self._append(p, env)
        out = [m]
        # §4.4 p. 11: release buffered successors; a failing one is dropped, accepted ones stay accepted
        # several candidates for one index (peer equivocation): the first that passes wins, the rest -> REPLAY
        while self.n[p] in self.pending:
            j = self.n[p]
            cands = self.pending.pop(j)
            got = False
            for nxt in cands:
                if got:
                    self.dropped.append((j, E['REPLAY']))
                    continue
                try:
                    out += self.receive(nxt)
                    got = True
                except DcError as e:
                    self.dropped.append((j, e.code))
            if not got:
                break
        return out

    # §5
    def anchor_head(self):
        return anchor_head(self.deal32, self.n[0], self.h[0][self.n[0]], self.n[1], self.h[1][self.n[1]])

    def anchor_propose(self):
        k = len(self.anchors) + 1
        head = self.anchor_head()
        sig = self.me.sign(anchor_msg(self.chain_id, self.deal32, k, head))
        sigs = [sig, None] if self.role == 0 else [None, sig]
        return {0: self.deal32, 1: k, 2: self.n[0], 3: self.n[1], 4: head, 5: sigs}

    def _check_anchor(self, a):
        """§5: k = last + 1, counts not decreasing, prefixes of my chains, head recomputed."""
        last = self.anchors[-1] if self.anchors else {2: 0, 3: 0}
        req(a[0] == self.deal32 and a[1] == len(self.anchors) + 1, 'ANCHOR', 'k')
        req(last[2] <= a[2] <= self.n[0] and last[3] <= a[3] <= self.n[1], 'ANCHOR', 'n')
        req(a[4] == anchor_head(self.deal32, a[2], self.h[0][a[2]], a[3], self.h[1][a[3]]), 'ANCHOR', 'head')

    def anchor_cosign(self, a):
        """Check the proposal against my copy; return the fully signed anchor."""
        check_anchor_shape(a, partial=True)
        self._check_anchor(a)
        am = anchor_msg(self.chain_id, self.deal32, a[1], a[4])
        p = self.peer
        req(a[5][self.role] is None and a[5][p] is not None and verify_hybrid(self.peer_ed, self.peer_ml, am, a[5][p]), 'ANCHOR', 'peer sig')
        a = {**a, 5: list(a[5])}
        a[5][self.role] = self.me.sign(am)
        self.anchors.append(a)
        return a

    def anchor_accept(self, a):
        check_anchor_shape(a, partial=False)
        self._check_anchor(a)
        am = anchor_msg(self.chain_id, self.deal32, a[1], a[4])
        for r in (0, 1):
            req(verify_hybrid(*self.keys(r), am, a[5][r]), 'ANCHOR', 'sig %d' % r)
        self.anchors.append(a)


def check_anchor_shape(a, partial):
    req(isinstance(a, dict) and sorted(a) == [0, 1, 2, 3, 4, 5], 'FORMAT', 'anchor keys')
    req(_is_bytes(a[0], 32) and _is_uint(a[1]) and a[1] >= 1 and _is_uint(a[2]) and _is_uint(a[3])
        and _is_bytes(a[4], 48) and isinstance(a[5], list) and len(a[5]) == 2, 'FORMAT', 'anchor types')
    if not partial:
        req(all(s is not None for s in a[5]), 'FORMAT', 'anchor sigs')


def parse_body(bm):
    m = _dec_strict(bm)
    req(isinstance(m, dict) and sorted(m) == list(range(9)), 'FORMAT', 'body keys')
    ok = (_is_bytes(m[0], 32) and m[1] in (0, 1) and not isinstance(m[1], bool) and _is_uint(m[2]) and _is_uint(m[3])
          and _is_bytes(m[4], 48) and isinstance(m[5], list) and len(m[5]) == 2 and _is_uint(m[5][0])
          and _is_bytes(m[5][1], 48) and _is_uint(m[6]) and _is_uint(m[7]) and _is_bytes(m[8]))
    req(ok, 'FORMAT', 'body types')
    return m


def handshake_send(chain_id, deal32, buyer, seller_id, seller_ek, seller_xpk, rseed):
    """§2.1: returns (handshake bytes, Session for the buyer)."""
    ct_m, epk, k = kem_send(rseed, seller_ek, seller_xpk)
    kc = key_commit(k)
    T = H('ZKF_DcHsTr_v1', chain_id + deal32 + ct_m + epk + seller_ek + seller_xpk + seller_id + buyer.id)
    k_root = KDF('ZKF v1 deal root', k + T + deal32)
    inner = enc({0: deal32, 1: 0, 2: buyer.id, 3: buyer.ed_pk, 4: buyer.mldsa_pk, 5: 0,
                 6: buyer.sign(H('ZKF_DcHsSig_v1', T))})
    ct = aead_seal(k, b'ZKF-DC1-HS' + ct_m + epk + kc, inner)
    return b'\x01' + ct_m + epk + kc + ct, (k_root, T)


def handshake_recv(chain_id, seller, hs, deals, sessions):
    """§2.2. deals: {deal32: buyer_id} where I am the seller. Returns (deal32, buyer ed_pk, mldsa_pk, k_root)."""
    req(len(hs) >= 1 + CT_M + 32 + 32 + 16 and hs[0] == 1, 'FORMAT', 'hs header')
    ct_m, epk, kc, ct = hs[1:1 + CT_M], hs[1 + CT_M:1 + CT_M + 32], hs[1 + CT_M + 32:1 + CT_M + 64], hs[1 + CT_M + 64:]
    k = kem_recv(seller, ct_m, epk)
    req(key_commit(k) == kc, 'KEM', 'kc')
    inner = _dec_strict(aead_open(k, b'ZKF-DC1-HS' + ct_m + epk + kc, ct))
    req(isinstance(inner, dict) and sorted(inner) == list(range(7)), 'FORMAT', 'hs keys')
    req(_is_bytes(inner[0], 32) and _is_uint(inner[1]) and _is_bytes(inner[2], 32) and _is_bytes(inner[3], 32)
        and _is_bytes(inner[4], ML_PK) and _is_uint(inner[5]) and isinstance(inner[6], list), 'FORMAT', 'hs types')
    deal32, role, bid, ed, ml, dev, sig = (inner[j] for j in range(7))
    req(role == 0, 'ROLE')
    req(deal32 in deals and deals[deal32] == bid and id_of(ed, ml) == bid, 'PEER')
    req(dev == 0, 'FORMAT', 'dev')
    T = H('ZKF_DcHsTr_v1', chain_id + deal32 + ct_m + epk + seller.ek + seller.x_pk + seller.id + bid)
    req(verify_hybrid(ed, ml, H('ZKF_DcHsSig_v1', T), sig), 'SIG')
    req(deal32 not in sessions, 'DUP')
    return deal32, ed, ml, KDF('ZKF v1 deal root', k + T + deal32)

# ---------------------------------------------------------------- §6 disclosure


class MockGate:
    """DisputeGate: {deal32: set(juror ids)} for finalized DisputeOpen."""

    def __init__(self, panels):
        self.panels = panels

    def allowed(self, deal32, juror_id):
        return juror_id in self.panels.get(deal32, set())


def disclose(s, gate, juror_id, juror_ek, juror_xpk, rseed):
    req(gate.allowed(s.deal32, juror_id), 'NOT_DISPUTED')
    keys = [None, None]
    keys[s.role] = [s.me.ed_pk, s.me.mldsa_pk]
    keys[s.peer] = [s.peer_ed, s.peer_ml]
    dirs = {d: [[s.env[d][i], mk(s.chain[d], s.deal32, i)] for i in range(s.n[d])] for d in (0, 1)}
    pkg = enc({0: s.deal32, 1: s.role, 2: s.anchors[-1] if s.anchors else None, 3: dirs[0], 4: dirs[1],
               5: keys[0] + keys[1]})
    return seal_disclosure(s.chain_id, s.deal32, pkg, juror_id, juror_ek, juror_xpk, rseed)


def seal_disclosure(chain_id, deal32, pkg, juror_id, juror_ek, juror_xpk, rseed):
    ct_m, epk, k = kem_send(rseed, juror_ek, juror_xpk)
    kc = key_commit(k)
    T = H('ZKF_DcDiscl_v1', chain_id + deal32 + juror_id + ct_m + epk)
    kD = KDF('ZKF v1 deal disclosure', k + T)
    blob = aead_seal(kD, b'ZKF-DC1-DS' + T + kc, pkg)
    return enc({0: deal32, 1: juror_id, 2: ct_m + epk + kc, 3: blob})


def _open_disclosed(chain_id, deal32, d, i, env, key, ed, ml, h_prev):
    req(isinstance(env, bytes) and len(env) >= 50 and env[0] == 1, 'DISCLOSE', 'fmt %d/%d' % (d, i))
    t, cls, kc, ct = env[1:17], env[17], env[18:50], env[50:]
    req(cls in CLASSES and len(ct) == CLASSES[cls] + SIG_LEN + 16, 'DISCLOSE', 'len %d/%d' % (d, i))
    req(_is_bytes(key, 32) and key_commit(key) == kc, 'DISCLOSE', 'kc %d/%d' % (d, i))
    try:
        pt = aead_open(key, b'ZKF-DC1' + b'\x01' + t + bytes([cls]) + kc, ct)
        m = parse_body(unpad(pt[:CLASSES[cls]]))
    except DcError:
        raise DcError('DISCLOSE', 'open %d/%d' % (d, i))
    sig = [pt[CLASSES[cls]:CLASSES[cls] + ED_SIG], pt[CLASSES[cls] + ED_SIG:]]
    req(m[0] == deal32 and m[1] == d and m[2] == 0 and m[3] == i and m[4] == h_prev, 'DISCLOSE', 'bind %d/%d' % (d, i))
    req(verify_hybrid(ed, ml, msg_sig_msg(chain_id, unpad(pt[:CLASSES[cls]])), sig), 'DISCLOSE', 'sig %d/%d' % (d, i))
    return m


def juror_open(chain_id, juror, disclosure, party_ids):
    """§6.4. party_ids = [buyer_id, seller_id] from the chain. Returns verified transcript dict."""
    dsc = _dec_strict(disclosure)
    req(isinstance(dsc, dict) and sorted(dsc) == [0, 1, 2, 3] and _is_bytes(dsc[0], 32) and _is_bytes(dsc[1], 32)
        and _is_bytes(dsc[2], CT_M + 64) and _is_bytes(dsc[3]), 'FORMAT', 'disclosure')
    deal32 = dsc[0]
    req(dsc[1] == juror.id, 'PEER', 'juror')
    ct_m, epk, kc = dsc[2][:CT_M], dsc[2][CT_M:CT_M + 32], dsc[2][CT_M + 32:]
    k = kem_recv(juror, ct_m, epk)
    req(key_commit(k) == kc, 'KEM', 'kc')
    T = H('ZKF_DcDiscl_v1', chain_id + deal32 + juror.id + ct_m + epk)
    pkg = _dec_strict(aead_open(KDF('ZKF v1 deal disclosure', k + T), b'ZKF-DC1-DS' + T + kc, dsc[3]))
    req(isinstance(pkg, dict) and sorted(pkg) == [0, 1, 2, 3, 4, 5] and pkg[0] == deal32 and pkg[1] in (0, 1)
        and isinstance(pkg[3], list) and isinstance(pkg[4], list) and isinstance(pkg[5], list) and len(pkg[5]) == 4,
        'FORMAT', 'pkg')
    ks = pkg[5]
    req(all(_is_bytes(x) for x in ks) and len(ks[0]) == 32 and len(ks[2]) == 32, 'FORMAT', 'pkg keys')
    keys = {0: (ks[0], ks[1]), 1: (ks[2], ks[3])}
    req(id_of(*keys[0]) == party_ids[0] and id_of(*keys[1]) == party_ids[1], 'PEER')
    hs = {0: [h0(deal32, 0)], 1: [h0(deal32, 1)]}
    msgs = {0: [], 1: []}
    for d in (0, 1):
        for i, item in enumerate(pkg[3 + d]):
            req(isinstance(item, list) and len(item) == 2, 'FORMAT', 'item')
            env, key = item
            msgs[d].append(_open_disclosed(chain_id, deal32, d, i, env, key, *keys[d], hs[d][i]))
            hs[d].append(h_next(hs[d][i], env))
    n = {d: len(msgs[d]) for d in (0, 1)}
    for d in (0, 1):
        for i, m in enumerate(msgs[d]):
            an, ah = m[5]
            req(an <= n[1 - d], 'INCOMPLETE', 'ack %d/%d -> %d' % (d, i, an))
            req(ah == hs[1 - d][an], 'ACK', 'ack head %d/%d' % (d, i))
    a = pkg[2]
    if a is not None:
        check_anchor_shape(a, partial=False)
        req(a[0] == deal32 and a[2] <= n[0] and a[3] <= n[1], 'ANCHOR', 'n')
        req(a[4] == anchor_head(deal32, a[2], hs[0][a[2]], a[3], hs[1][a[3]]), 'ANCHOR', 'head')
        am = anchor_msg(chain_id, deal32, a[1], a[4])
        for r in (0, 1):
            req(verify_hybrid(*keys[r], am, a[5][r]), 'ANCHOR', 'sig')
    return {'deal32': deal32, 'by': pkg[1], 'n': n, 'msgs': msgs, 'anchor': a,
            'heads': {d: hs[d][n[d]] for d in (0, 1)}, 'hs': hs, 'keys': keys}


def merge(a, b):
    """§6.5: combine two verified juror_open results."""
    req(a['deal32'] == b['deal32'] and a['keys'] == b['keys'], 'PEER', 'deal/keys')
    out = {'deal32': a['deal32'], 'n': {}, 'msgs': {}, 'heads': {}, 'hs': {}, 'keys': a['keys']}
    for d in (0, 1):
        m = min(a['n'][d], b['n'][d])
        if a['hs'][d][m] != b['hs'][d][m]:
            i = next(j for j in range(m) if a['hs'][d][j + 1] != b['hs'][d][j + 1])
            raise DcError('EQUIVOCATION', 'party %d at %d' % (d, i))
        long_ = a if a['n'][d] >= b['n'][d] else b                # equal length: A
        out['n'][d] = long_['n'][d]
        out['msgs'][d] = long_['msgs'][d]
        out['heads'][d] = long_['heads'][d]
        out['hs'][d] = long_['hs'][d]
    anchors = [x['anchor'] for x in (a, b) if x['anchor'] is not None]
    out['anchor'] = max(anchors, key=lambda x: x[1]) if anchors else None   # max() keeps the first on ties: A
    return out
