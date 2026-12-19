#!/usr/bin/env python3
"""Reference implementation of STF-50G (docs/spec/state-transition/50-governance.md).

Independent from the Rust crate `forum/crates/zbond-gov-core`. Pure Python 3 standard library.
Used to generate test vectors (gen_gov_vectors.py). Not constant-time; never use with real secrets.
"""
import copy
import hashlib

# ---------------------------------------------------------------- §1.2 hashes

def _person(dom):
    d = dom.encode('ascii')
    assert len(d) <= 16, dom
    return d.ljust(16, b'\0')


def H(dom, x):
    return hashlib.blake2b(x, digest_size=32, person=_person(dom)).digest()


def Hq(dom, x):
    return int.from_bytes(hashlib.blake2b(x, digest_size=64, person=_person(dom)).digest(), 'little') % Q


def LE16(x):
    assert 0 <= x < 1 << 16
    return x.to_bytes(2, 'little')


def LE64(x):
    assert 0 <= x < 1 << 64
    return x.to_bytes(8, 'little')

# ---------------------------------------------------------------- §1.1 canonical CBOR


class DecodeError(Exception):
    pass


def _head(major, n):
    if n < 24:
        return bytes([major << 5 | n])
    for ai, size in ((24, 1), (25, 2), (26, 4), (27, 8)):
        if n < 1 << (8 * size):
            return bytes([major << 5 | ai]) + n.to_bytes(size, 'big')
    raise ValueError('int too large')


def enc(v):
    if v is None:
        return b'\xf6'
    if v is True:
        return b'\xf5'
    if v is False:
        return b'\xf4'
    if isinstance(v, int):
        assert v >= 0
        return _head(0, v)
    if isinstance(v, (bytes, bytearray)):
        return _head(2, len(v)) + bytes(v)
    if isinstance(v, str):
        b = v.encode('utf-8')
        return _head(3, len(b)) + b
    if isinstance(v, (list, tuple)):
        return _head(4, len(v)) + b''.join(enc(x) for x in v)
    if isinstance(v, dict):
        items = sorted((enc(k), enc(val)) for k, val in v.items())
        keys = [k for k, _ in items]
        assert len(set(keys)) == len(keys)
        return _head(5, len(v)) + b''.join(k + val for k, val in items)
    raise TypeError(type(v))


def dec(b):
    v, i = _dec(b, 0)
    if i != len(b):
        raise DecodeError('trailing bytes')
    return v


def _dec_head(b, i):
    if i >= len(b):
        raise DecodeError('eof')
    ib = b[i]
    major, ai = ib >> 5, ib & 31
    i += 1
    if ai < 24:
        return major, ai, i
    sizes = {24: 1, 25: 2, 26: 4, 27: 8}
    if ai not in sizes:
        raise DecodeError('indefinite/reserved')
    s = sizes[ai]
    if i + s > len(b):
        raise DecodeError('eof')
    n = int.from_bytes(b[i:i + s], 'big')
    if _head(major, n) != b[i - 1:i + s]:
        raise DecodeError('non-minimal head')
    return major, n, i + s


def _dec(b, i):
    if i < len(b) and b[i] in (0xf4, 0xf5, 0xf6):
        return {0xf4: False, 0xf5: True, 0xf6: None}[b[i]], i + 1
    major, n, i = _dec_head(b, i)
    if major == 0:
        return n, i
    if major in (2, 3):
        if i + n > len(b):
            raise DecodeError('eof')
        raw = b[i:i + n]
        if major == 3:
            try:
                return raw.decode('utf-8'), i + n
            except UnicodeDecodeError:
                raise DecodeError('utf8')
        return bytes(raw), i + n
    if major == 4:
        out = []
        for _ in range(n):
            v, i = _dec(b, i)
            out.append(v)
        return out, i
    if major == 5:
        out = {}
        prev = None
        for _ in range(n):
            ks = i
            k, i = _dec(b, i)
            kb = b[ks:i]
            if not isinstance(k, (int, bytes)) or isinstance(k, bool):
                raise DecodeError('map key type')
            if prev is not None and kb <= prev:
                raise DecodeError('map keys not sorted/unique')
            prev = kb
            v, i = _dec(b, i)
            out[k] = v
        return out, i
    raise DecodeError('major type %d' % major)

# ---------------------------------------------------------------- §1.3 Pallas

P = 0x40000000000000000000000000000000224698fc094cf91b992d30ed00000001
Q = 0x40000000000000000000000000000000224698fc0994a8dd8c46eb2100000001
O = None  # identity
G = (P - 1, 2)


def on_curve(pt):
    if pt is None:
        return True
    x, y = pt
    return (y * y - x * x * x - 5) % P == 0


def padd(a, b):
    if a is None:
        return b
    if b is None:
        return a
    x1, y1 = a
    x2, y2 = b
    if x1 == x2:
        if (y1 + y2) % P == 0:
            return None
        lam = 3 * x1 * x1 * pow(2 * y1, P - 2, P) % P
    else:
        lam = (y2 - y1) * pow(x2 - x1, P - 2, P) % P
    x3 = (lam * lam - x1 - x2) % P
    return (x3, (lam * (x1 - x3) - y1) % P)


def pneg(a):
    return None if a is None else (a[0], (-a[1]) % P)


def psub(a, b):
    return padd(a, pneg(b))


def pmul(k, a):
    k %= Q
    r = None
    while k:
        if k & 1:
            r = padd(r, a)
        a = padd(a, a)
        k >>= 1
    return r


def _sqrt(a):
    """Tonelli-Shanks mod P; returns a root or None."""
    a %= P
    if a == 0:
        return 0
    if pow(a, (P - 1) // 2, P) != 1:
        return None
    s, t = 0, P - 1
    while t % 2 == 0:
        s, t = s + 1, t // 2
    z = 2
    while pow(z, (P - 1) // 2, P) != P - 1:
        z += 1
    m, c, r, u = s, pow(z, t, P), pow(a, (t + 1) // 2, P), pow(a, t, P)
    while u != 1:
        i, uu = 0, u
        while uu != 1:
            uu, i = uu * uu % P, i + 1
        b = pow(c, 1 << (m - i - 1), P)
        m, c, r, u = i, b * b % P, r * b % P, u * b * b % P
    assert r * r % P == a
    return r


def penc(pt):
    if pt is None:
        return bytes(32)
    x, y = pt
    b = bytearray(x.to_bytes(32, 'little'))
    b[31] |= (y & 1) << 7
    return bytes(b)


class Bad(Exception):
    pass


def pdec(b):
    if len(b) != 32:
        raise Bad('len')
    bb = bytearray(b)
    s = bb[31] >> 7
    bb[31] &= 0x7f
    x = int.from_bytes(bb, 'little')
    if x >= P:
        raise Bad('x>=p')
    if x == 0 and s == 0:
        return None
    y = _sqrt(x * x * x + 5)
    if y is None:
        raise Bad('no sqrt')
    if y & 1 != s:
        y = P - y
    if y == 0 and s == 1:
        raise Bad('y=0 sign')
    return (x, y)


def senc(k):
    assert 0 <= k < Q
    return k.to_bytes(32, 'little')


def sdec(b):
    if len(b) != 32:
        raise Bad('len')
    k = int.from_bytes(b, 'little')
    if k >= Q:
        raise Bad('scalar>=q')
    return k

# ---------------------------------------------------------------- §1.4–1.7 ballots

BALLOT_DOM = 'ZKF_BallotPf_v1'
TALLY_DOM = 'ZKF_TallyPf_v1'


def elgamal(pk, m, r):
    return (pmul(r, G), padd(pmul(m, G), pmul(r, pk)))


def or_prove(pk, ctx, A, B, m, r, w, c_fake, z_fake):
    assert m in (0, 1)
    k = 1 - m
    a = [None, None]
    bb = [None, None]
    a[k] = psub(pmul(z_fake, G), pmul(c_fake, A))
    bb[k] = psub(pmul(z_fake, pk), pmul(c_fake, psub(B, pmul(k, G))))
    a[m] = pmul(w, G)
    bb[m] = pmul(w, pk)
    c = Hq(BALLOT_DOM, ctx + penc(A) + penc(B) + penc(a[0]) + penc(bb[0]) + penc(a[1]) + penc(bb[1]))
    cs = [0, 0]
    zs = [0, 0]
    cs[k], zs[k] = c_fake % Q, z_fake % Q
    cs[m] = (c - cs[k]) % Q
    zs[m] = (w + cs[m] * r) % Q
    return senc(cs[0]) + senc(cs[1]) + senc(zs[0]) + senc(zs[1])


def or_verify(pk, ctx, A, B, proof):
    """Raises Bad on decode error; returns bool."""
    c0, c1, z0, z1 = (sdec(proof[i * 32:(i + 1) * 32]) for i in range(4))
    a, bb = [], []
    for j, (cj, zj) in enumerate(((c0, z0), (c1, z1))):
        a.append(psub(pmul(zj, G), pmul(cj, A)))
        bb.append(psub(pmul(zj, pk), pmul(cj, psub(B, pmul(j, G)))))
    c = Hq(BALLOT_DOM, ctx + penc(A) + penc(B) + penc(a[0]) + penc(bb[0]) + penc(a[1]) + penc(bb[1]))
    return (c0 + c1) % Q == c


def ballot_ctx(chain_id, proposal, name_key, idx):
    return chain_id + proposal + name_key + LE64(idx)


CHOICES = {'yes': (1, 0), 'no': (0, 1), 'abstain': (0, 0)}


def vote_enc_make(pk, chain_id, proposal, name_key, choice, r_y, r_n, rand):
    """rand: 9 scalars (w, c_fake, z_fake) for Y, N, S. Returns (ct 4x32B list, proof 384B)."""
    y, n = CHOICES[choice]
    Ay, By = elgamal(pk, y, r_y)
    An, Bn = elgamal(pk, n, r_n)
    As, Bs = padd(Ay, An), padd(By, Bn)
    pf = b''
    for idx, (A, B, m, r) in enumerate(((Ay, By, y, r_y), (An, Bn, n, r_n), (As, Bs, y + n, (r_y + r_n) % Q))):
        w, cf, zf = rand[3 * idx:3 * idx + 3]
        pf += or_prove(pk, ballot_ctx(chain_id, proposal, name_key, idx), A, B, m, r, w, cf, zf)
    return [penc(Ay), penc(By), penc(An), penc(Bn)], pf


def vote_enc_verify(pk, chain_id, proposal, name_key, ct, proof):
    """Raises Bad (-> E_BALLOT_FORM) or returns bool (False -> E_BALLOT_PROOF)."""
    Ay, By, An, Bn = (pdec(c) for c in ct)
    for i in range(12):
        sdec(proof[i * 32:(i + 1) * 32])
    As, Bs = padd(Ay, An), padd(By, Bn)
    for idx, (A, B) in enumerate(((Ay, By), (An, Bn), (As, Bs))):
        if not or_verify(pk, ballot_ctx(chain_id, proposal, name_key, idx), A, B, proof[idx * 128:(idx + 1) * 128]):
            return False
    return True


def dleq_input(chain_id, proposal, member, PKi, SAy, SAn, Dy, Dn, t0, t1, t2):
    return (chain_id + proposal + LE64(member) + penc(PKi) + penc(SAy) + penc(SAn) + penc(Dy) + penc(Dn)
            + penc(t0) + penc(t1) + penc(t2))


def dleq_prove(chain_id, proposal, member, s_i, SAy, SAn, w):
    PKi, Dy, Dn = pmul(s_i, G), pmul(s_i, SAy), pmul(s_i, SAn)
    t0, t1, t2 = pmul(w, G), pmul(w, SAy), pmul(w, SAn)
    c = Hq(TALLY_DOM, dleq_input(chain_id, proposal, member, PKi, SAy, SAn, Dy, Dn, t0, t1, t2))
    z = (w + c * s_i) % Q
    return (penc(Dy), penc(Dn)), senc(c) + senc(z)


def dleq_verify(chain_id, proposal, member, PKi, SAy, SAn, Dy, Dn, proof):
    c, z = sdec(proof[:32]), sdec(proof[32:])
    t0 = psub(pmul(z, G), pmul(c, PKi))
    t1 = psub(pmul(z, SAy), pmul(c, Dy))
    t2 = psub(pmul(z, SAn), pmul(c, Dn))
    return Hq(TALLY_DOM, dleq_input(chain_id, proposal, member, PKi, SAy, SAn, Dy, Dn, t0, t1, t2)) == c


def lagrange0(S):
    out = {}
    for i in S:
        num, den = 1, 1
        for j in S:
            if j != i:
                num = num * j % Q
                den = den * (j - i) % Q
        out[i] = num * pow(den, Q - 2, Q) % Q
    return out


def small_dlog(M, bound):
    acc = None
    for v in range(bound + 1):
        if acc == M:
            return v
        acc = padd(acc, G)
    return None

# ---------------------------------------------------------------- memo hashes (§4.3, §7.2, §10)


def memo_feepay(chain_id, payer_id, msg_type, context, nonce):
    return H('ZKF_FeePay_v1', chain_id + payer_id + LE16(msg_type) + context + nonce)


def memo_payout(chain_id, proposal, amount, recipient_hash):
    return H('ZKF_Payout_v1', chain_id + proposal + LE64(amount) + recipient_hash)


def memo_change(chain_id, proposal):
    return H('ZKF_Change_v1', chain_id + proposal)


def memo_anchor(chain_id, height, block_hash, state_root):
    return H('ZKF_Anchor_v1', chain_id + LE64(height) + block_hash + state_root)


def rcpt_hash(addr):
    return H('ZKF_RcptAddr_v1', addr)

# ---------------------------------------------------------------- errors (§11)

E = dict(
    E_DECODE=0x0001, E_UNKNOWN_TYPE=0x0003, E_RANGE=0x0009, E_DUP_ZC=0x0037, E_FEE_KIND=0x0050, E_FEE_FUNDS=0x0051,
    E_BANNED=0x0070, E_NOT_REGISTERED=0x0071, E_WINDOW=0x0074, E_OVERFLOW=0x0080,
    E_ID_MISMATCH=0x0111, E_NAME_CHARSET=0x0120, E_NAME_TAKEN=0x0122, E_COMMIT_UNKNOWN=0x0124, E_REVEAL_EARLY=0x0126,
    E_REVEAL_LATE=0x0127, E_ZC_TX_UNKNOWN=0x0130, E_ZC_MEMO=0x0131,
    E_PROP_KIND=0x0540, E_PROP_BOND=0x0541, E_PROP_METHOD=0x0542, E_BUDGET=0x0548, E_PROPOSAL_UNKNOWN=0x0550,
    E_VOTE_METHOD=0x0551, E_NO_NICK=0x0552, E_NOT_ELIGIBLE=0x0553, E_CHOICE=0x0554, E_NO_COMMIT=0x0556,
    E_COMMIT_MISMATCH=0x0557, E_CONFIRM_SEAT=0x0562, E_CONFIRM_DUP=0x0563, E_CONFIRM_STATE=0x0564,
    E_REPLAY=0x05E1, E_BALLOT_FORM=0x05E2, E_BALLOT_PROOF=0x05E3, E_TALLY_MEMBER=0x05E4, E_TALLY_DUP=0x05E5,
    E_TALLY_PROOF=0x05E6, E_SPEND_STATE=0x05E7, E_ZC_VIEW=0x05E8, E_BLOCK_LINK=0x05E9, E_ROOT=0x05EA,
    E_ID_EXISTS=0x05EB, E_NAME_LIMIT=0x05EC, E_REVOTE_LIMIT=0x05ED,
)
CODE_NAME = {v: k for k, v in E.items()}


class Rej(Exception):
    def __init__(self, name):
        super().__init__(name)
        self.code = E[name]


def need(cond, name):
    if not cond:
        raise Rej(name)

# ---------------------------------------------------------------- genesis (§3)

PARAM_NAMES = ['zc_conf', 'T_d', 'T_v', 'T_r', 'SNAP_D', 'EXEC_DELAY', 'Q_min', 'Q_frac', 'B_p', 'f_v', 'cap_bp',
               'QUARTER', 'R_max', 'NAME_TTL', 'NAME_MIN_AGE']
DEFAULT_PARAMS = [2, 3, 30, 15, 5, 5, 2, 500, 100_000, 10_000, 1_000, 43_200, 16, 100, 1]


def id_of(ed_pk, mldsa_pk):
    return H('ZKF_Identity_v1', ed_pk + mldsa_pk)


class Genesis:
    def __init__(self, cbor):
        g = dec(cbor)
        self.raw = g
        self.chain_id = H('ZKF_ChainId_v1', cbor)
        assert enc(g) == cbor
        self.p = {name: g[0][i] for i, name in enumerate(PARAM_NAMES)}
        assert set(g[0]) == set(range(len(PARAM_NAMES)))
        self.ids = {}
        for ed, ml in g[1]:
            i = id_of(ed, ml)
            assert i not in self.ids
            self.ids[i] = [ed, ml]
        self.validators = list(g[2])
        com = g[3]
        self.t = com[0]
        self.pk = pdec(com[1])
        self.members = {}
        for idx, mid, pki in com[2]:
            self.members[idx] = (mid, pdec(pki))
        self.banned = set(g[4])
        assert list(g[4]) == sorted(set(g[4]))
        for v in self.validators:
            assert v in self.ids
        idxs = [m[0] for m in com[2]]
        assert idxs == list(range(1, len(idxs) + 1))
        assert 1 <= self.t <= len(idxs)
        assert self.pk is not None and all(pk is not None for _, pk in self.members.values())
        for mid, _ in self.members.values():
            assert mid in self.ids
        from itertools import combinations
        for S in combinations(idxs, self.t):
            lam = lagrange0(S)
            acc = None
            for i in S:
                acc = padd(acc, pmul(lam[i], self.members[i][1]))
            assert acc == self.pk, 'committee key inconsistent'

    @property
    def n_val(self):
        return len(self.validators)


def genesis_state(g):
    return {0: 0, 1: 0, 2: {k: list(v) for k, v in g.ids.items()}, 3: {}, 4: {}, 5: {}, 6: {}, 7: {}, 8: {}, 9: {},
            10: {}, 11: [0, 0, 0], 12: {}}


def state_root(st):
    return H('ZKF_SliceRoot_v1', enc(st))


def msgs_root(ids):
    return H('ZKF_MsgList_v1', enc(list(ids)))


def block_hash(header):
    return H('ZKF_SliceBlk_v1', enc(header))

# ---------------------------------------------------------------- helpers


def ceil_div(a, b):
    return (a + b - 1) // b


def chk64(x):
    if x >= 1 << 64 or x < 0:
        raise Rej('E_OVERFLOW')
    return x


def zk_key(txid, idx):
    if idx > 65535:
        raise Rej('E_RANGE')
    return txid + LE16(idx)


def credit(st, who, amt):
    if amt == 0:
        return
    st[6][who] = chk64(st[6].get(who, 0) + amt)


def pay(st, g, author, msg_type, context, fee_ref, required):
    if fee_ref is not None:
        txid, idx, nonce = fee_ref
        k = zk_key(txid, idx)
        need(k in st[7], 'E_ZC_TX_UNKNOWN')
        e = st[7][k]
        need(not e[3], 'E_DUP_ZC')
        need(e[1] == memo_feepay(g.chain_id, author, msg_type, context, nonce), 'E_ZC_MEMO')
        need(e[0] >= required, 'E_FEE_FUNDS')
        e[3] = True
        credit(st, author, e[0] - required)
    else:
        bal = st[6].get(author, 0)
        need(bal >= required, 'E_FEE_FUNDS')
        if bal - required:
            st[6][author] = bal - required
        else:
            st[6].pop(author, None)


def eligible_at(st, g, s):
    return sum(1 for owner, since, _ in st[4].values() if since <= s and owner not in g.banned)


def treasury_balance(st):
    return sum(e[0] for e in st[7].values() if not e[4])

# ---------------------------------------------------------------- body schemas (§4.1 step 4)

B32 = ('b', 32)
U = ('u',)
T = ('t',)
ANYB = ('b', None)
FEEREF = ('feeref',)


def _is_uint(v):
    return isinstance(v, int) and not isinstance(v, bool)


def _check_field(v, spec):
    kind = spec[0]
    if kind == 'b':
        return isinstance(v, bytes) and (spec[1] is None or len(v) == spec[1])
    if kind == 'u':
        return _is_uint(v)
    if kind == 't':
        return isinstance(v, str)
    if kind == 'feeref':
        return (isinstance(v, list) and len(v) == 3 and isinstance(v[0], bytes) and len(v[0]) == 32 and _is_uint(v[1])
                and isinstance(v[2], bytes) and len(v[2]) == 32)
    if kind == 'arr':
        return isinstance(v, list) and len(v) == len(spec[1]) and all(_check_field(x, s) for x, s in zip(v, spec[1]))
    if kind == 'any':
        return True
    raise AssertionError(spec)


SCHEMAS = {
    0x0002: ({0: B32, 1: ('b', 2592)}, {}),
    0x0100: ({0: B32}, {}),
    0x0101: ({0: T, 1: B32, 2: B32}, {}),
    0x0030: ({0: ('any',), 1: T, 2: T, 3: U, 4: U}, {5: FEEREF, 6: T}),
    0x0033: ({0: B32, 1: B32, 2: B32}, {3: FEEREF}),
    0x0034: ({0: B32, 1: U, 2: B32, 3: B32}, {}),
    0x0036: ({0: B32, 1: B32, 2: ('arr', [B32] * 4), 3: ('b', 384)}, {4: FEEREF}),
    0x0037: ({0: B32, 1: U, 2: ('arr', [B32] * 2), 3: ('b', 64)}, {}),
    0x0113: ({0: B32, 1: U}, {}),
    0x0038: ({0: B32, 1: ('arr', [B32, U])}, {}),
}


def check_schema(t, body):
    req, opt = SCHEMAS[t]
    need(set(req) <= set(body) and set(body) <= set(req) | set(opt), 'E_DECODE')
    for k, v in body.items():
        need(_check_field(v, req.get(k) or opt.get(k)), 'E_DECODE')


def text_ok(s, lo, hi):
    b = s.encode('utf-8')
    if not lo <= len(b) <= hi:
        return False
    return all(ord(ch) >= 0x20 and ord(ch) != 0x7f and not 0x80 <= ord(ch) <= 0x9f for ch in s)

# ---------------------------------------------------------------- message rules (§5–§7)


def vote_check(st, g, h, author, pid, nk, want_method, reveal=False):
    need(pid in st[8], 'E_PROPOSAL_UNKNOWN')
    p = st[8][pid]
    need(p[6] == want_method, 'E_VOTE_METHOD')
    if reveal:
        need(p[3] <= h < p[4], 'E_WINDOW')
    else:
        need(p[2] <= h < p[3], 'E_WINDOW')
    need(nk in st[4] and st[4][nk][0] == author, 'E_NO_NICK')
    need(st[4][nk][1] <= p[5], 'E_NOT_ELIGIBLE')
    return p


def _add_ct(a, b, sign):
    out = []
    for x, y in zip(a, b):
        X, Y = pdec(x), pdec(y)
        out.append(penc(padd(X, Y) if sign > 0 else psub(X, Y)))
    return out


def apply_body(st, g, h, t, author, body, mid):
    p_ = g.p
    if t == 0x0002:
        need(author == id_of(body[0], body[1]), 'E_ID_MISMATCH')
        need(author not in st[2], 'E_ID_EXISTS')
        st[2][author] = [body[0], body[1]]
        return
    need(author in st[2], 'E_NOT_REGISTERED')
    need(author not in g.banned, 'E_BANNED')
    if t == 0x0100:
        st[3][mid] = [author, h, body[0]]
    elif t == 0x0101:
        name, salt, cm = body[0], body[1], body[2]
        need(cm in st[3] and st[3][cm][0] == author, 'E_COMMIT_UNKNOWN')
        ch = st[3][cm][1]
        need(h >= ch + p_['NAME_MIN_AGE'], 'E_REVEAL_EARLY')
        need(h <= ch + p_['NAME_TTL'], 'E_REVEAL_LATE')
        nb = name.encode('utf-8')
        need(3 <= len(nb) <= 24 and all(c in b'abcdefghijklmnopqrstuvwxyz0123456789_' for c in nb), 'E_NAME_CHARSET')
        nk = H('ZKF_NameKey_v1', nb)
        need(st[3][cm][2] == H('ZKF_NameCommit', g.chain_id + nk + author + salt), 'E_COMMIT_MISMATCH')
        need(nk not in st[4], 'E_NAME_TAKEN')
        need(author not in st[5], 'E_NAME_LIMIT')
        st[4][nk] = [author, h, name]
        st[5][author] = nk
        del st[3][cm]
    elif t == 0x0030:
        need(author in st[5], 'E_NO_NICK')
        need(text_ok(body[1], 1, 140) and text_ok(body[2], 1, 2000) and (6 not in body or text_ok(body[6], 0, 512)),
             'E_RANGE')
        k = body[0]
        need(isinstance(k, list) and len(k) == 3 and _is_uint(k[0]) and k[0] == 6 and _is_uint(k[1])
             and isinstance(k[2], bytes), 'E_PROP_KIND')
        need(body[4] in (1, 3), 'E_PROP_METHOD')
        need(body[3] == p_['B_p'], 'E_PROP_BOND')
        amount, to = k[1], k[2]
        need(amount > 0 and 1 <= len(to) <= 256, 'E_BUDGET')
        chk64(amount)
        pay(st, g, author, 0x0030, bytes(32), body.get(5), p_['B_p'])
        vs = chk64(h + p_['T_d'])
        end = chk64(vs + p_['T_v'])
        snap = max(h - p_['SNAP_D'], 0)
        st[8][mid] = {0: author, 1: h, 2: vs, 3: end, 4: chk64(end + p_['T_r']), 5: snap, 6: body[4],
                      7: eligible_at(st, g, snap), 8: amount, 9: to, 10: p_['B_p'], 11: 0, 12: 0, 13: 0, 14: 0,
                      15: [bytes(32)] * 4 if body[4] == 3 else None, 16: {}, 17: 0}
    elif t == 0x0033:
        pid, c, nk = body[0], body[1], body[2]
        p = vote_check(st, g, h, author, pid, nk, 1)
        key = pid + nk
        if key not in st[9]:
            pay(st, g, author, 0x0033, pid, body.get(3), p_['f_v'])
            st[9][key] = [0, c, 0]
            p[11] += 1
        else:
            b = st[9][key]
            need(3 not in body, 'E_FEE_KIND')
            need(b[2] < p_['R_max'], 'E_REVOTE_LIMIT')
            st[9][key] = [0, c, b[2] + 1]
    elif t == 0x0034:
        pid, choice, salt, nk = body[0], body[1], body[2], body[3]
        p = vote_check(st, g, h, author, pid, nk, 1, reveal=True)
        key = pid + nk
        need(key in st[9] and st[9][key][0] == 0, 'E_NO_COMMIT')
        need(choice in (0, 1, 2), 'E_CHOICE')
        need(st[9][key][1] == H('ZKF_VoteCmt_v1', g.chain_id + pid + nk + LE64(choice) + salt), 'E_COMMIT_MISMATCH')
        st[9][key] = [1, choice]
        p[{0: 13, 1: 12, 2: 14}[choice]] += 1
    elif t == 0x0036:
        pid, nk, ct, proof = body[0], body[1], body[2], body[3]
        p = vote_check(st, g, h, author, pid, nk, 3)
        try:
            ok = vote_enc_verify(g.pk, g.chain_id, pid, nk, ct, proof)
        except Bad:
            raise Rej('E_BALLOT_FORM')
        need(ok, 'E_BALLOT_PROOF')
        key = pid + nk
        if key not in st[9]:
            pay(st, g, author, 0x0036, pid, body.get(4), p_['f_v'])
            p[11] += 1
            n = 0
        else:
            b = st[9][key]
            need(4 not in body, 'E_FEE_KIND')
            need(b[2] < p_['R_max'], 'E_REVOTE_LIMIT')
            p[15] = _add_ct(p[15], b[1], -1)
            n = b[2] + 1
        p[15] = _add_ct(p[15], ct, +1)
        st[9][key] = [2, list(ct), n]
    elif t == 0x0037:
        pid, member, d, proof = body[0], body[1], body[2], body[3]
        need(pid in st[8], 'E_PROPOSAL_UNKNOWN')
        p = st[8][pid]
        need(p[6] == 3, 'E_VOTE_METHOD')
        need(p[3] <= h < p[4], 'E_WINDOW')
        need(member in g.members and g.members[member][0] == author, 'E_TALLY_MEMBER')
        need(member not in p[16], 'E_TALLY_DUP')
        try:
            Dy, Dn = pdec(d[0]), pdec(d[1])
            ok = dleq_verify(g.chain_id, pid, member, g.members[member][1], pdec(p[15][0]), pdec(p[15][2]), Dy, Dn, proof)
        except Bad:
            raise Rej('E_BALLOT_FORM')
        need(ok, 'E_TALLY_PROOF')
        p[16][member] = [d[0], d[1]]
    elif t == 0x0113:
        pid, seat = body[0], body[1]
        need(seat < g.n_val and g.validators[seat] == author, 'E_CONFIRM_SEAT')
        need(pid in st[10] and st[10][pid][4] == 0 and h < st[10][pid][0], 'E_CONFIRM_STATE')
        ps = st[10][pid]
        need(seat not in ps[3], 'E_CONFIRM_DUP')
        ps[3] = sorted(ps[3] + [seat])
    elif t == 0x0038:
        pid, (txid, idx) = body[0], body[1]
        need(author in g.validators, 'E_CONFIRM_SEAT')
        need(pid in st[10] and st[10][pid][4] == 1, 'E_SPEND_STATE')
        k = zk_key(txid, idx)
        need(k in st[7], 'E_ZC_TX_UNKNOWN')
        e = st[7][k]
        need(not e[3], 'E_DUP_ZC')
        need(e[1] == memo_change(g.chain_id, pid), 'E_ZC_MEMO')
        e[3] = True
        ps = st[10][pid]
        ps[4] = 2
        ps[5] = k
        st[11][2] -= ps[1]
    else:
        raise AssertionError(t)


def apply_msg(st, g, env_bytes):
    """Returns (msg_id or None, code or 0). Atomic: state changes only on success."""
    try:
        env = dec(env_bytes)
    except DecodeError:
        return None, E['E_DECODE']
    if not (isinstance(env, list) and len(env) == 4 and _is_uint(env[0]) and isinstance(env[1], bytes)
            and len(env[1]) == 32 and isinstance(env[2], dict) and all(_is_uint(k) for k in env[2])
            and isinstance(env[3], list) and len(env[3]) == 2 and all(isinstance(x, bytes) for x in env[3])):
        return None, E['E_DECODE']
    t, author, body = env[0], env[1], env[2]
    mid = H('ZKF_MsgId_v2', enc([t, g.chain_id, author, body]))
    if mid in st[12]:
        return mid, E['E_REPLAY']
    if t not in SCHEMAS:
        return mid, E['E_UNKNOWN_TYPE']
    work = copy.deepcopy(st)
    try:
        check_schema(t, body)
        apply_body(work, g, st[0], t, author, body, mid)
    except Rej as r:
        return mid, r.code
    work[12][mid] = st[0]
    st.clear()
    st.update(work)
    return mid, 0

# ---------------------------------------------------------------- hooks (§8)


def hook_tally(st, g, h):
    p_ = g.p
    due = sorted((p[4], pid) for pid, p in st[8].items() if p[4] <= h and p[17] == 0)
    for _, pid in due:
        p = st[8][pid]
        commits = p[11]
        quorum = max(p_['Q_min'], ceil_div(p_['Q_frac'] * p[7], 10_000))
        refund = None
        if commits < quorum:
            p[17] = 3
            refund = False
        else:
            if p[6] == 1:
                Y, N = p[12], p[13]
                p[14] = commits - Y - N
                failed = False
            else:
                failed = False
                idxs = sorted(p[16])
                if len(idxs) < g.t:
                    failed = True
                else:
                    S = idxs[:g.t]
                    lam = lagrange0(S)
                    res = []
                    for comp, dpos in ((1, 0), (3, 1)):
                        acc = pdec(p[15][comp])
                        for i in S:
                            acc = psub(acc, pmul(lam[i], pdec(p[16][i][dpos])))
                        res.append(small_dlog(acc, commits))
                    if None in res or res[0] + res[1] > commits:
                        failed = True
                    else:
                        Y, N = res
                        p[12], p[13], p[14] = Y, N, commits - Y - N
            if failed:
                p[17] = 4
                refund = True
            else:
                pas = Y + N > 0 and 3 * Y >= 2 * (Y + N)
                spam = Y + N > 0 and 10 * Y < Y + N
                p[17] = 1 if pas else 2
                refund = not spam
                if pas:
                    st[10][pid] = {0: chk64(h + p_['EXEC_DELAY']), 1: p[8], 2: p[9], 3: [], 4: 0, 5: None}
        if refund:
            credit(st, p[0], p[10])
        for k in [k for k in st[9] if k[:32] == pid]:
            del st[9][k]


def hook_exec(st, g, h):
    p_ = g.p
    due = sorted((ps[0], pid) for pid, ps in st[10].items() if ps[0] <= h and ps[4] == 0)
    need_n = ceil_div(2 * g.n_val, 3)
    for _, pid in due:
        ps = st[10][pid]
        tr = st[11]
        q = h // p_['QUARTER']
        if q != tr[0]:
            tr[0], tr[1] = q, 0
        base = max(treasury_balance(st) - sum(st[6].values()) - tr[2], 0)
        amt = ps[1]
        ok = (len(ps[3]) >= need_n and amt <= base and 10_000 * (tr[1] + amt) <= p_['cap_bp'] * (base + tr[1]))
        if ok:
            ps[4] = 1
            tr[1] = chk64(tr[1] + amt)
            tr[2] = chk64(tr[2] + amt)
        else:
            ps[4] = 3

# ---------------------------------------------------------------- block (§4.2, §4.4)


def begin_block(st, g, height, prev, zc_tip, zc_in, zc_spent, prev_hash_expected):
    """Header checks 1-4, ingestion, hooks. Returns 0 or error code; atomic."""
    if height != st[0] + 1 or prev != prev_hash_expected:
        return E['E_BLOCK_LINK']
    if zc_tip < st[1]:
        return E['E_ZC_VIEW']
    keys = []
    for txid, idx, zh, val, mh in zc_in:
        if idx > 65535:
            return E['E_RANGE']
        k = txid + LE16(idx)
        if zh + g.p['zc_conf'] > zc_tip or k in st[7] or (keys and k <= keys[-1]):
            return E['E_ZC_VIEW']
        keys.append(k)
    skeys = []
    for txid, idx in zc_spent:
        if idx > 65535:
            return E['E_RANGE']
        k = txid + LE16(idx)
        if (skeys and k <= skeys[-1]):
            return E['E_ZC_VIEW']
        skeys.append(k)
    work = copy.deepcopy(st)
    work[0] = height
    work[1] = zc_tip
    for (txid, idx, zh, val, mh), k in zip(zc_in, keys):
        work[7][k] = [val, mh, zh, False, False]
    for k in skeys:
        if k not in work[7] or work[7][k][4]:
            return E['E_ZC_VIEW']
        work[7][k][4] = True
    try:
        hook_tally(work, g, height)
        hook_exec(work, g, height)
    except Rej as r:
        return r.code
    st.clear()
    st.update(work)
    return 0


def make_header(height, prev, zc_tip, zc_in, zc_spent, accepted_ids, sroot):
    return {0: height, 1: prev, 2: zc_tip, 3: [list(x) for x in zc_in], 4: [list(x) for x in zc_spent],
            5: msgs_root(accepted_ids), 6: sroot}
