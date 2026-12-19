#!/usr/bin/env python3
"""Generate test vectors for STF-50G into docs/spec/test-vectors/50-governance/.

Every scenario message carries the EXPECTED result written by hand from the spec; generation fails if the
reference (gov_ref.py) disagrees. Run:  python3 -I docs/spec/tools/gen_gov_vectors.py
"""
import json
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import gov_ref as R  # noqa: E402

OUT = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'test-vectors', '50-governance')


def rnd(label):
    return R.Hq('ZKF_TestRand_v1', label.encode())


def rbytes(label):
    return R.H('ZKF_TestRand_v1', label.encode())


def hx(b):
    return b.hex()


def keys_of(label):
    ed = rbytes('ed:' + label)
    ml = b''.join(rbytes('ml:%s:%d' % (label, i)) for i in range(81))
    return ed, ml


# ------------------------------------------------------------------ primitive vectors

def gen_hash():
    out = {'H': [], 'Hq': []}
    for dom, x in [('ZKF_MsgId_v2', b''), ('ZKF_Identity_v1', b'abc'), ('ZKF_SliceRoot_v1', bytes(range(200))),
                   ('ZKF_ChainId_v1', b'\xa0')]:
        out['H'].append({'dom': dom, 'in': hx(x), 'out': hx(R.H(dom, x))})
    for dom, x in [('ZKF_BallotPf_v1', b''), ('ZKF_TallyPf_v1', bytes(range(64))), ('ZKF_TestRand_v1', b'x')]:
        out['Hq'].append({'dom': dom, 'in': hx(x), 'out': hx(R.senc(R.Hq(dom, x)))})
    return out


def gen_memo():
    cid, a, p, n = rbytes('m:chain'), rbytes('m:payer'), rbytes('m:prop'), rbytes('m:nonce')
    addr = b'utest1' + rbytes('m:addr') * 3
    rh = R.rcpt_hash(addr)
    return [
        {'kind': 'FeePay', 'fields': {'chain_id': hx(cid), 'payer_id': hx(a), 'msg_type': 0x0030, 'context': hx(bytes(32)),
                                      'nonce': hx(n)}, 'out': hx(R.memo_feepay(cid, a, 0x0030, bytes(32), n))},
        {'kind': 'FeePay', 'fields': {'chain_id': hx(cid), 'payer_id': hx(a), 'msg_type': 0x0033, 'context': hx(p),
                                      'nonce': hx(n)}, 'out': hx(R.memo_feepay(cid, a, 0x0033, p, n))},
        {'kind': 'RcptAddr', 'fields': {'addr': hx(addr)}, 'out': hx(rh)},
        {'kind': 'Payout', 'fields': {'chain_id': hx(cid), 'proposal': hx(p), 'amount': 50_000_000,
                                      'recipient_hash': hx(rh)}, 'out': hx(R.memo_payout(cid, p, 50_000_000, rh))},
        {'kind': 'Change', 'fields': {'chain_id': hx(cid), 'proposal': hx(p)}, 'out': hx(R.memo_change(cid, p))},
        {'kind': 'Anchor', 'fields': {'chain_id': hx(cid), 'height': 30, 'block_hash': hx(rbytes('m:bh')),
                                      'state_root': hx(rbytes('m:sr'))},
         'out': hx(R.memo_anchor(cid, 30, rbytes('m:bh'), rbytes('m:sr')))},
    ]


def gen_pallas():
    mul = []
    for k in [0, 1, 2, 3, 5, R.Q - 1, rnd('p:k1'), rnd('p:k2')]:
        mul.append({'k': hx(R.senc(k)), 'P': hx(R.penc(R.pmul(k, R.G)))})
    rej = []
    pb = bytearray(R.P.to_bytes(32, 'little'))
    rej.append({'bytes': hx(bytes(pb)), 'why': 'x = p'})
    allf = bytearray(b'\xff' * 31 + b'\x7f')
    rej.append({'bytes': hx(bytes(allf)), 'why': 'x > p'})
    x = 1
    while R._sqrt(x ** 3 + 5) is not None:
        x += 1
    rej.append({'bytes': hx(x.to_bytes(32, 'little')), 'why': 'x^3+5 is not a square (x=%d)' % x})
    zs = bytearray(32)
    zs[31] = 0x80
    # x = 0, sign 1: 5 is a square or not decides; record whichever the rule gives
    try:
        R.pdec(bytes(zs))
    except R.Bad as e:
        rej.append({'bytes': hx(bytes(zs)), 'why': 'x=0 sign=1: %s' % e})
    for r in rej:
        try:
            R.pdec(bytes.fromhex(r['bytes']))
            raise AssertionError('should reject ' + r['why'])
        except R.Bad:
            pass
    srej = [hx(R.Q.to_bytes(32, 'little')), hx(b'\xff' * 32)]
    return {'mul': mul, 'decode_reject': rej, 'scalar_reject': srej}


def committee(n=3, t=2, label='c'):
    s = rnd(label + ':s')
    coeffs = [s] + [rnd('%s:a%d' % (label, i)) for i in range(1, t)]
    shares = {i: sum(c * pow(i, j, R.Q) for j, c in enumerate(coeffs)) % R.Q for i in range(1, n + 1)}
    return s, shares


def gen_ballot():
    s, _ = committee()
    pk = R.pmul(s, R.G)
    cid, pid = rbytes('b:chain'), rbytes('b:prop')
    out = []
    for i, choice in enumerate(['yes', 'no', 'abstain']):
        nk = rbytes('b:nk%d' % i)
        ry, rn = rnd('b:ry%d' % i), rnd('b:rn%d' % i)
        rand = [rnd('b:r%d:%d' % (i, j)) for j in range(9)]
        ct, pf = R.vote_enc_make(pk, cid, pid, nk, choice, ry, rn, rand)
        assert R.vote_enc_verify(pk, cid, pid, nk, ct, pf)
        base = {'pk': hx(R.penc(pk)), 'ctx_prefix': {'chain_id': hx(cid), 'proposal': hx(pid), 'name_key': hx(nk)},
                'choice': choice, 'r_y': hx(R.senc(ry)), 'r_n': hx(R.senc(rn)), 'rand': [hx(R.senc(x)) for x in rand],
                'ct': [hx(c) for c in ct], 'proof': hx(pf), 'valid': True}
        out.append(base)
        # copied under another nick -> invalid
        bad = dict(base, ctx_prefix=dict(base['ctx_prefix'], name_key=hx(rbytes('b:other'))), valid=False)
        assert not R.vote_enc_verify(pk, cid, pid, rbytes('b:other'), ct, pf)
        out.append(bad)
        # flipped bit in z -> invalid
        pf2 = bytearray(pf)
        pf2[100] ^= 1
        try:
            v = R.vote_enc_verify(pk, cid, pid, nk, ct, bytes(pf2))
        except R.Bad:
            v = False
        assert not v
        out.append(dict(base, proof=hx(bytes(pf2)), valid=False))
    # (1,1): Y and N proofs honest, S cannot be proven; reuse S proof from a yes-ballot -> invalid
    nk = rbytes('b:nk-double')
    ry, rn = rnd('b:dry'), rnd('b:drn')
    Ay, By = R.elgamal(pk, 1, ry)
    An, Bn = R.elgamal(pk, 1, rn)
    pf = R.or_prove(pk, R.ballot_ctx(cid, pid, nk, 0), Ay, By, 1, ry, rnd('d1'), rnd('d2'), rnd('d3'))
    pf += R.or_prove(pk, R.ballot_ctx(cid, pid, nk, 1), An, Bn, 1, rn, rnd('d4'), rnd('d5'), rnd('d6'))
    As, Bs = R.padd(Ay, An), R.padd(By, Bn)
    pf += R.or_prove(pk, R.ballot_ctx(cid, pid, nk, 2), As, Bs, 1, (ry + rn) % R.Q, rnd('d7'), rnd('d8'), rnd('d9'))
    ct = [R.penc(Ay), R.penc(By), R.penc(An), R.penc(Bn)]
    assert not R.vote_enc_verify(pk, cid, pid, nk, ct, pf)
    out.append({'pk': hx(R.penc(pk)), 'ctx_prefix': {'chain_id': hx(cid), 'proposal': hx(pid), 'name_key': hx(nk)},
                'choice': 'double(1,1)', 'ct': [hx(c) for c in ct], 'proof': hx(pf), 'valid': False})
    return out


def gen_dleq():
    _, shares = committee()
    cid, pid = rbytes('d:chain'), rbytes('d:prop')
    SAy, SAn = R.pmul(rnd('d:say'), R.G), R.pmul(rnd('d:san'), R.G)
    out = []
    for i in (1, 2, 3):
        w = rnd('d:w%d' % i)
        (Dy, Dn), pf = R.dleq_prove(cid, pid, i, shares[i], SAy, SAn, w)
        PKi = R.pmul(shares[i], R.G)
        assert R.dleq_verify(cid, pid, i, PKi, SAy, SAn, R.pdec(Dy), R.pdec(Dn), pf)
        rec = {'chain_id': hx(cid), 'proposal': hx(pid), 'member': i, 's_i': hx(R.senc(shares[i])), 'PK_i': hx(R.penc(PKi)),
               'SA_y': hx(R.penc(SAy)), 'SA_n': hx(R.penc(SAn)), 'w': hx(R.senc(w)), 'D': [hx(Dy), hx(Dn)],
               'proof': hx(pf), 'valid': True}
        out.append(rec)
        assert not R.dleq_verify(cid, pid, i % 3 + 1, PKi, SAy, SAn, R.pdec(Dy), R.pdec(Dn), pf)
        out.append(dict(rec, member=i % 3 + 1, valid=False))
        bad_D = R.penc(R.padd(R.pdec(Dy), R.G))
        assert not R.dleq_verify(cid, pid, i, PKi, SAy, SAn, R.pdec(bad_D), R.pdec(Dn), pf)
        out.append(dict(rec, D=[hx(bad_D), hx(Dn)], valid=False))
    return out


def gen_tally():
    s, shares = committee()
    pk = R.pmul(s, R.G)
    out = {'lagrange': [], 'decrypt': []}
    for S in [(1, 2), (1, 3), (2, 3)]:
        lam = R.lagrange0(S)
        out['lagrange'].append({'S': list(S), 'lambda': {str(i): hx(R.senc(lam[i])) for i in S}})
        assert sum(lam[i] * shares[i] for i in S) % R.Q == s
    votes = [(1, 0), (1, 0), (0, 1), (0, 0), (1, 0)]
    SA = [None, None]
    SB = [None, None]
    for k, (y, n) in enumerate(votes):
        for comp, m in enumerate((y, n)):
            A, B = R.elgamal(pk, m, rnd('t:r%d:%d' % (k, comp)))
            SA[comp], SB[comp] = R.padd(SA[comp], A), R.padd(SB[comp], B)
    for S in [(1, 2), (2, 3)]:
        lam = R.lagrange0(S)
        res = []
        for comp in (0, 1):
            M = SB[comp]
            for i in S:
                M = R.psub(M, R.pmul(lam[i], R.pmul(shares[i], SA[comp])))
            res.append(R.small_dlog(M, len(votes)))
        assert res == [3, 1]
        out['decrypt'].append({'S': list(S), 'SA_y': hx(R.penc(SA[0])), 'SB_y': hx(R.penc(SB[0])), 'SA_n': hx(R.penc(SA[1])),
                               'SB_n': hx(R.penc(SB[1])), 'shares': {str(i): hx(R.senc(shares[i])) for i in S},
                               'yes': res[0], 'no': res[1], 'ballots': len(votes)})
    return out

# ------------------------------------------------------------------ STF scenarios


SLICE_PARAMS = dict(zc_conf=2, T_d=1, T_v=4, T_r=3, SNAP_D=1, EXEC_DELAY=2, Q_min=2, Q_frac=500, B_p=100_000, f_v=10_000,
                    cap_bp=1_000, QUARTER=1_000, R_max=2, NAME_TTL=10, NAME_MIN_AGE=1)


class Sim:
    def __init__(self, name, params=SLICE_PARAMS, banned=('dave',)):
        self.name = name
        self.vkeys = [keys_of('%s:val%d' % (name, i)) for i in range(3)]
        self.vids = [R.id_of(*k) for k in self.vkeys]
        self.s, self.shares = committee(label=name + ':com')
        self.ukeys = {}
        self.uids = {}
        for u in ('alice', 'bob', 'carol', 'dave', 'eve', 'mallory'):
            self.ukeys[u] = keys_of('%s:%s' % (name, u))
            self.uids[u] = R.id_of(*self.ukeys[u])
        g = {0: {i: params[n] for i, n in enumerate(R.PARAM_NAMES)},
             1: [list(k) for k in self.vkeys],
             2: list(self.vids),
             3: {0: 2, 1: R.penc(R.pmul(self.s, R.G)),
                 2: [[i, self.vids[i - 1], R.penc(R.pmul(self.shares[i], R.G))] for i in (1, 2, 3)]},
             4: sorted(self.uids[b] for b in banned),
             5: {0: 'uviewtest1-treasury-placeholder', 1: 'uviewtest1-anchor-placeholder'},
             6: 'zbond-devnet-' + name}
        self.gcbor = R.enc(g)
        self.g = R.Genesis(self.gcbor)
        self.cid = self.g.chain_id
        self.st = R.genesis_state(self.g)
        self.prev = self.cid
        self.zc_tip = 100
        self.blocks = []
        self.salts = {}
        self.nk = {}
        self.ctr = 0

    # --- builders
    def env(self, t, author, body):
        return R.enc([t, author, body, [bytes(64), b'']])

    def who(self, u):
        return self.uids[u] if u in self.uids else self.vids[int(u[1:])]

    def zc_out(self, value, memo, label=None):
        self.ctr += 1
        txid = rbytes('%s:tx:%s' % (self.name, label or self.ctr))
        return [txid, self.ctr % 3, self.zc_tip - self.g.p['zc_conf'], value, memo]

    def fee(self, u, msg_type, context, value, payer=None):
        """Zcash payment by u (memo bound to `payer` or u). Returns (zc_in entry, fee_ref)."""
        nonce = rbytes('%s:nonce:%d' % (self.name, self.ctr + 1))
        memo = R.memo_feepay(self.cid, self.who(payer or u), msg_type, context, nonce)
        z = self.zc_out(value, memo)
        return z, [z[0], z[1], nonce]

    def block(self, msgs=(), zc_in=(), zc_spent=(), expect_begin='ok', height=None, prev=None):
        self.zc_tip += 1
        zc_in = sorted([list(z) for z in zc_in], key=lambda z: z[0] + R.LE16(z[1]))
        zc_spent = sorted([list(z) for z in zc_spent], key=lambda z: z[0] + R.LE16(z[1]))
        h = self.st[0] + 1 if height is None else height
        pv = self.prev if prev is None else prev
        rec = {'height': h, 'prev': hx(pv), 'zc_tip': self.zc_tip,
               'zc_in': [[hx(z[0]), z[1], z[2], z[3], hx(z[4]) if z[4] else None] for z in zc_in],
               'zc_spent': [[hx(z[0]), z[1]] for z in zc_spent]}
        code = R.begin_block(self.st, self.g, h, pv, self.zc_tip, zc_in, zc_spent, self.prev)
        got = 'ok' if code == 0 else code
        want = expect_begin if expect_begin == 'ok' else R.E[expect_begin]
        assert got == want, (self.name, h, 'begin', got, want)
        rec['begin'] = got
        if code:
            self.zc_tip -= 1
            self.blocks.append(rec)
            return None
        rec['msgs'] = []
        ok_ids = []
        out_ids = []
        for env, expect, note in msgs:
            mid, code = R.apply_msg(self.st, self.g, env)
            got = 'ok' if code == 0 else code
            want = 'ok' if expect == 'ok' else R.E[expect]
            assert got == want, (self.name, h, note, got if got == 'ok' else R.CODE_NAME[got], expect)
            rec['msgs'].append({'env': hx(env), 'result': got, 'msg_id': hx(mid) if mid else None, 'note': note})
            if code == 0:
                ok_ids.append(mid)
            out_ids.append(mid)
        sr = R.state_root(self.st)
        hdr = R.make_header(h, pv, self.zc_tip, zc_in, zc_spent, ok_ids, sr)
        bh = R.block_hash(hdr)
        rec['state_root'] = hx(sr)
        rec['block_hash'] = hx(bh)
        self.prev = bh
        self.blocks.append(rec)
        return out_ids

    def empty_until(self, h):
        while self.st[0] + 1 < h:
            self.block()

    # --- message helpers
    def id_register(self, u):
        ed, ml = self.ukeys[u]
        return self.env(0x0002, self.uids[u], {0: ed, 1: ml})

    def name_commit(self, u, name, tag=''):
        nk = R.H('ZKF_NameKey_v1', name.encode())
        salt = rbytes('%s:salt:%s:%s%s' % (self.name, u, name, tag))
        self.salts[(u, name)] = salt
        c = R.H('ZKF_NameCommit', self.cid + nk + self.who(u) + salt)
        e = self.env(0x0100, self.who(u), {0: c})
        return e, R.H('ZKF_MsgId_v2', R.enc([0x0100, self.cid, self.who(u), {0: c}]))

    def name_reveal(self, u, name, commit_id, salt=None):
        return self.env(0x0101, self.who(u), {0: name, 1: salt or self.salts[(u, name)], 2: commit_id})

    def proposal(self, u, amount, method=1, fee_ref=None, bond=None, kind=None, title='Bug bounty pool',
                 body='Allocate ZEC to the bug bounty fund', to=b'utest1recipient-bounty-fund'):
        b = {0: kind if kind is not None else [6, amount, to], 1: title, 2: body,
             3: bond if bond is not None else self.g.p['B_p'], 4: method}
        if fee_ref is not None:
            b[5] = fee_ref
        return self.env(0x0030, self.who(u), b), R.H('ZKF_MsgId_v2', R.enc([0x0030, self.cid, self.who(u), b]))

    def nkey(self, name):
        return R.H('ZKF_NameKey_v1', name.encode())

    def vote_commit(self, u, pid, name, choice, tag='', fee_ref=None):
        salt = rbytes('%s:vsalt:%s:%s:%s' % (self.name, u, choice, tag))
        self.salts[('v', u, pid, tag)] = (choice, salt)
        nk = self.nkey(name)
        c = R.H('ZKF_VoteCmt_v1', self.cid + pid + nk + R.LE64(choice) + salt)
        b = {0: pid, 1: c, 2: nk}
        if fee_ref is not None:
            b[3] = fee_ref
        return self.env(0x0033, self.who(u), b)

    def vote_reveal(self, u, pid, name, tag='', choice=None, salt=None, author=None):
        ch, s = self.salts[('v', u, pid, tag)]
        return self.env(0x0034, self.who(author or u), {0: pid, 1: ch if choice is None else choice, 2: salt or s,
                                                         3: self.nkey(name)})

    def vote_enc(self, u, pid, name, choice, tag='', fee_ref=None, author=None, tamper=None):
        nk = self.nkey(name)
        rand = [rnd('%s:enc:%s:%s:%d' % (self.name, u, tag, j)) for j in range(9)]
        ct, pf = R.vote_enc_make(self.g.pk, self.cid, pid, nk, choice, rnd('%s:ry:%s:%s' % (self.name, u, tag)),
                                 rnd('%s:rn:%s:%s' % (self.name, u, tag)), rand)
        if tamper == 'proof':
            pf = bytearray(pf)
            pf[300] ^= 1
            pf = bytes(pf)
        if tamper == 'point':
            ct = [b'\xff' * 31 + b'\x7f'] + ct[1:]
        b = {0: pid, 1: nk, 2: ct, 3: pf}
        if fee_ref is not None:
            b[4] = fee_ref
        return self.env(0x0036, self.who(author or u), b), (ct, pf)

    def tally_share(self, member, pid, author=None, tamper=False):
        p = self.st[8][pid]
        SAy, SAn = R.pdec(p[15][0]), R.pdec(p[15][2])
        (Dy, Dn), pf = R.dleq_prove(self.cid, pid, member, self.shares[member], SAy, SAn,
                                    rnd('%s:dleq:%d' % (self.name, member)))
        if tamper:
            Dy = R.penc(R.padd(R.pdec(Dy), R.G))
        return self.env(0x0037, author or self.vids[member - 1], {0: pid, 1: member, 2: [Dy, Dn], 3: pf})

    def confirm(self, seat, pid, author=None):
        return self.env(0x0113, author or self.vids[seat], {0: pid, 1: seat})

    def spend_done(self, seat, pid, z):
        return self.env(0x0038, self.vids[seat], {0: pid, 1: [z[0], z[1]]})

    def dump(self):
        return {'name': self.name, 'genesis': hx(self.gcbor), 'chain_id': hx(self.cid), 'blocks': self.blocks}


def setup_users(sim):
    """Blocks 1-3: identities and nicks alice, bob, carol (eligible); dave banned; mallory without nick."""
    donation = sim.zc_out(1_000_000_000, None, 'donation')
    sim.block([
        (sim.id_register('alice'), 'ok', 'IdRegister alice'),
        (sim.id_register('bob'), 'ok', 'IdRegister bob'),
        (sim.id_register('carol'), 'ok', 'IdRegister carol'),
        (sim.id_register('dave'), 'ok', 'IdRegister dave (banned ID still registers)'),
        (sim.id_register('eve'), 'ok', 'IdRegister eve'),
        (sim.id_register('mallory'), 'ok', 'IdRegister mallory'),
        (sim.id_register('alice'), 'E_REPLAY', 'same IdRegister again'),
        (sim.env(0x0002, sim.vids[0], {0: sim.vkeys[0][0], 1: sim.vkeys[0][1]}), 'E_ID_EXISTS', 'genesis ID again'),
        (sim.env(0x0002, sim.uids['bob'], {0: sim.ukeys['alice'][0], 1: sim.ukeys['alice'][1]}), 'E_ID_MISMATCH',
         'author != H(keys)'),
        (sim.env(0x0999, sim.uids['alice'], {}), 'E_UNKNOWN_TYPE', 'unknown type'),
        (b'\x84\x00', 'E_DECODE', 'truncated envelope'),
    ], zc_in=[donation])
    ca, ca_id = sim.name_commit('alice', 'alice')
    cb, cb_id = sim.name_commit('bob', 'bob')
    cc, cc_id = sim.name_commit('carol', 'carol')
    cc2, cc2_id = sim.name_commit('carol', 'carol2')
    ce, ce_id = sim.name_commit('eve', 'alice')
    cm, cm_id = sim.name_commit('mallory', 'Mal')
    cd, _ = sim.name_commit('dave', 'dave')
    ghost = keys_of(sim.name + ':ghost')
    sim.block([
        (ca, 'ok', 'NameCommit alice'), (cb, 'ok', 'NameCommit bob'), (cc, 'ok', 'NameCommit carol'),
        (cc2, 'ok', 'NameCommit carol2'), (ce, 'ok', 'NameCommit eve->alice'), (cm, 'ok', 'NameCommit mallory->Mal'),
        (cd, 'E_BANNED', 'banned dave'),
        (sim.env(0x0100, R.id_of(*ghost), {0: bytes(32)}), 'E_NOT_REGISTERED', 'unregistered author'),
        (sim.name_reveal('alice', 'alice', ca_id), 'E_REVEAL_EARLY', 'reveal in commit block'),
    ])
    sim.block([
        (sim.name_reveal('bob', 'bob', ca_id), 'E_COMMIT_UNKNOWN', 'reveal of foreign commit'),
        (sim.name_reveal('alice', 'alice', ca_id, salt=bytes(32)), 'E_COMMIT_MISMATCH', 'wrong salt'),
        (sim.name_reveal('alice', 'alice', ca_id), 'ok', 'NameReveal alice'),
        (sim.name_reveal('bob', 'bob', cb_id), 'ok', 'NameReveal bob'),
        (sim.name_reveal('carol', 'carol', cc_id), 'ok', 'NameReveal carol'),
        (sim.name_reveal('carol', 'carol2', cc2_id), 'E_NAME_LIMIT', 'second nick for carol'),
        (sim.name_reveal('eve', 'alice', ce_id), 'E_NAME_TAKEN', 'eve takes alice'),
        (sim.name_reveal('mallory', 'Mal', cm_id), 'E_NAME_CHARSET', 'uppercase'),
    ])
    return donation


def scenario_method1():
    sim = Sim('m1')
    donation = setup_users(sim)
    # block 4: proposal; snapshot = 3 -> alice, bob, carol eligible (eligible = 3)
    zp, fp = sim.fee('alice', 0x0030, bytes(32), 100_000)
    zb, fb = sim.fee('bob', 0x0030, bytes(32), 100_000)
    zsmall, fsmall = sim.fee('carol', 0x0030, bytes(32), 99_999)
    ce, ce_id = sim.name_commit('eve', 'eve')
    prop, pid = sim.proposal('alice', 50_000_000, fee_ref=fp)
    sim.block([
        (sim.proposal('mallory', 1, fee_ref=fp)[0], 'E_NO_NICK', 'mallory has no nick'),
        (sim.proposal('alice', 1, title='', fee_ref=fp)[0], 'E_RANGE', 'empty title'),
        (sim.proposal('alice', 1, title='bad\x07bell', fee_ref=fp)[0], 'E_RANGE', 'control char'),
        (sim.proposal('alice', 1, kind=[1, 5, 7], fee_ref=fp)[0], 'E_PROP_KIND', 'ParamChange not in slice'),
        (sim.proposal('alice', 1, method=2, fee_ref=fp)[0], 'E_PROP_METHOD', 'anonymous method'),
        (sim.proposal('alice', 1, method=0, fee_ref=fp)[0], 'E_PROP_METHOD', 'open method'),
        (sim.proposal('alice', 1, bond=1, fee_ref=fp)[0], 'E_PROP_BOND', 'bond != B_p'),
        (sim.proposal('alice', 0, fee_ref=fp)[0], 'E_BUDGET', 'amount 0'),
        (sim.proposal('alice', 1, to=b'', fee_ref=fp)[0], 'E_BUDGET', 'empty recipient'),
        (sim.proposal('alice', 7, fee_ref=[R.H('x', b'nope'), 0, bytes(32)])[0], 'E_ZC_TX_UNKNOWN', 'unknown output'),
        (sim.proposal('alice', 7, fee_ref=[fp[0], 70_000, fp[2]])[0], 'E_RANGE', 'action_idx > 65535'),
        (sim.proposal('alice', 7, fee_ref=fb)[0], 'E_ZC_MEMO', "bob's payment used by alice"),
        (sim.proposal('carol', 7, fee_ref=fsmall)[0], 'E_FEE_FUNDS', 'paid B_p - 1'),
        (sim.proposal('carol', 7)[0], 'E_FEE_FUNDS', 'no fee_ref, empty balance'),
        (prop, 'ok', 'Proposal alice BudgetSpend 0.5 ZEC method 1'),
        (sim.proposal('bob', 7, fee_ref=fp)[0], 'E_DUP_ZC', 'output already used'),
        (sim.vote_commit('alice', pid, 'alice', 1, fee_ref=fp), 'E_WINDOW', 'commit before vote_start'),
        (ce, 'ok', 'NameCommit eve'),
    ], zc_in=[zp, zb, zsmall])
    # block 5: votes
    za, fa = sim.fee('alice', 0x0033, pid, 10_000)
    zb, fb = sim.fee('bob', 0x0033, pid, 10_000)
    zc, fc = sim.fee('carol', 0x0033, pid, 15_000)
    sim.block([
        (sim.name_reveal('eve', 'eve', ce_id), 'ok', 'eve nick after snapshot'),
        (sim.vote_commit('eve', pid, 'eve', 1), 'E_NOT_ELIGIBLE', 'nick newer than snapshot'),
        (sim.vote_commit('mallory', pid, 'alice', 1, fee_ref=fa), 'E_NO_NICK', "mallory votes alice's nick"),
        (sim.vote_commit('alice', R.H('x', b'p'), 'alice', 1, fee_ref=fa), 'E_PROPOSAL_UNKNOWN', 'unknown proposal'),
        (sim.vote_enc('alice', pid, 'alice', 'yes', fee_ref=fa)[0], 'E_VOTE_METHOD', 'VoteEnc on method 1'),
        (sim.vote_commit('alice', pid, 'alice', 1, fee_ref=fa), 'ok', 'alice commits yes'),
        (sim.vote_commit('bob', pid, 'bob', 2, fee_ref=fa), 'E_DUP_ZC', "reuse of alice's fee output"),
        (sim.vote_commit('bob', pid, 'bob', 2), 'E_FEE_FUNDS', 'bob no fee'),
        (sim.vote_commit('bob', pid, 'bob', 0, fee_ref=fb), 'ok', 'bob commits no'),
        (sim.vote_commit('carol', pid, 'carol', 0, fee_ref=fc), 'ok', 'carol commits no, overpays 5000'),
    ], zc_in=[za, zb, zc])
    zx, fx = sim.fee('bob', 0x0033, pid, 10_000)
    sim.block([
        (sim.vote_commit('bob', pid, 'bob', 2, tag='r1'), 'ok', 'bob re-votes abstain, no fee'),
        (sim.vote_commit('bob', pid, 'bob', 1, tag='rx', fee_ref=fx), 'E_FEE_KIND', 're-vote with fee_ref'),
        (sim.vote_commit('bob', pid, 'bob', 1, tag='r2'), 'ok', 'bob re-votes yes'),
        (sim.vote_commit('bob', pid, 'bob', 0, tag='r3'), 'E_REVOTE_LIMIT', 'R_max = 2 replacements'),
    ], zc_in=[zx])
    sim.empty_until(9)  # end = 9
    sim.block([
        (sim.vote_commit('carol', pid, 'carol', 1, tag='late'), 'E_WINDOW', 'commit at end'),
        (sim.vote_reveal('alice', pid, 'alice'), 'ok', 'alice reveals yes'),
        (sim.vote_reveal('alice', pid, 'alice'), 'E_REPLAY', 'same reveal again'),
        (sim.vote_reveal('alice', pid, 'alice', salt=rbytes('other')), 'E_NO_COMMIT', 'reveal after reveal'),
        (sim.vote_reveal('bob', pid, 'bob'), 'E_COMMIT_MISMATCH', "bob reveals the replaced commit"),
        (sim.vote_reveal('bob', pid, 'bob', tag='r2'), 'ok', 'bob reveals latest (yes)'),
        (sim.vote_reveal('carol', pid, 'carol', choice=3), 'E_CHOICE', 'choice 3'),
        (sim.vote_reveal('carol', pid, 'carol', choice=1), 'E_COMMIT_MISMATCH', 'carol claims yes'),
        (sim.vote_reveal('carol', pid, 'carol', author='mallory'), 'E_NO_NICK', "mallory reveals carol's commit"),
        (sim.vote_reveal('carol', pid, 'carol'), 'ok', 'carol reveals no'),
    ])
    sim.empty_until(12)  # reveal_end = 12: tally yes 2, no 1 -> passed; pending not_before 14
    sim.block([
        (sim.vote_reveal('alice', pid, 'alice', salt=rbytes('late')), 'E_WINDOW', 'reveal at reveal_end'),
        (sim.spend_done(0, pid, [R.H('x', b'c'), 0]), 'E_SPEND_STATE', 'executed before approval'),
        (sim.confirm(0, pid), 'ok', 'validator 0 confirms'),
        (sim.confirm(1, pid), 'ok', 'validator 1 confirms'),
        (sim.confirm(0, pid, author=sim.vids[0]) + b'', 'E_REPLAY', 'same confirm'),
        (sim.confirm(1, pid, author=sim.vids[0]), 'E_CONFIRM_SEAT', 'seat of another validator'),
        (sim.confirm(0, pid, author=sim.uids['alice']), 'E_CONFIRM_SEAT', 'user confirms'),
        (sim.confirm(2, R.H('x', b'p')), 'E_CONFIRM_STATE', 'no pending spend'),
    ])
    p = sim.st[8][pid]
    assert (p[17], p[12], p[13], p[14]) == (1, 2, 1, 0), p
    assert sim.st[6][sim.uids['alice']] == 100_000 and sim.st[6][sim.uids['carol']] == 5_000
    sim.block([(sim.confirm(2, pid), 'ok', 'validator 2 confirms')])
    sim.block([(sim.env(0x0113, sim.vids[0], {0: pid, 1: 0, 2: 1}), 'E_DECODE', 'extra field'),
               (sim.env(0x0113, sim.vids[2], {0: pid, 1: 2, }), 'E_REPLAY', 'confirm replay after approval')])
    assert sim.st[10][pid][4] == 1
    change = sim.zc_out(1_000_000_000 - 50_000_000 - 10_000, R.memo_change(sim.cid, pid))
    junk = sim.zc_out(1, R.memo_change(sim.cid, R.H('x', b'other')))
    sim.block([
        (sim.spend_done(0, pid, junk), 'E_ZC_MEMO', 'change memo of another proposal'),
        (sim.spend_done(0, pid, [change[0], change[1] + 1]), 'E_ZC_TX_UNKNOWN', 'wrong action index'),
        (sim.spend_done(0, pid, change), 'ok', 'SpendExecuted by change output'),
        (sim.spend_done(1, pid, change), 'E_SPEND_STATE', 'already executed'),
    ], zc_in=[change, junk], zc_spent=[donation[:2]])
    assert sim.st[10][pid][4] == 2 and sim.st[11][2] == 0
    # header negatives (state unchanged, chain continues)
    sim.block(expect_begin='E_BLOCK_LINK', height=sim.st[0] + 2)
    sim.block(expect_begin='E_BLOCK_LINK', prev=bytes(32))
    sim.zc_tip += 0
    fresh = [rbytes('fresh'), 0, sim.zc_tip + 1, 5, None]  # height + conf > tip
    sim.block(zc_in=[fresh], expect_begin='E_ZC_VIEW')
    sim.block(zc_in=[change], expect_begin='E_ZC_VIEW')  # already ingested
    sim.block(zc_spent=[donation[:2]], expect_begin='E_ZC_VIEW')  # already spent
    quick = sim.zc_out(7, None, 'quick')
    sim.block(zc_in=[quick], zc_spent=[quick[:2]])  # received and spent in one block (v0.1.1)
    assert sim.st[7][quick[0] + R.LE16(quick[1])][4]
    sim.block()
    return sim


def scenario_method3():
    sim = Sim('m3')
    donation = setup_users(sim)
    zp, fp = sim.fee('alice', 0x0030, bytes(32), 100_000)
    prop, pid = sim.proposal('alice', 40_000_000, method=3, fee_ref=fp)
    sim.block([(prop, 'ok', 'Proposal method 3'),
               (sim.proposal('alice', 1, method=3)[0], 'E_FEE_FUNDS', 'second proposal unpaid')], zc_in=[zp])
    za, fa = sim.fee('alice', 0x0036, pid, 10_000)
    zb, fb = sim.fee('bob', 0x0036, pid, 10_000)
    zc, fc = sim.fee('carol', 0x0036, pid, 10_000)
    zd, fd = sim.fee('carol', 0x0033, pid, 10_000)
    alice_env, (alice_ct, alice_pf) = sim.vote_enc('alice', pid, 'alice', 'yes', fee_ref=fa)
    copy_env = sim.env(0x0036, sim.uids['carol'], {0: pid, 1: sim.nkey('carol'), 2: alice_ct, 3: alice_pf, 4: fc})
    sim.block([
        (sim.vote_commit('carol', pid, 'carol', 1, fee_ref=fd), 'E_VOTE_METHOD', 'VoteCommit on method 3'),
        (sim.vote_enc('alice', pid, 'alice', 'yes', tag='bad', fee_ref=fa, tamper='proof')[0], 'E_BALLOT_PROOF',
         'tampered proof'),
        (sim.vote_enc('alice', pid, 'alice', 'yes', tag='bad2', fee_ref=fa, tamper='point')[0], 'E_BALLOT_FORM',
         'invalid point'),
        (alice_env, 'ok', 'alice encrypted yes'),
        (copy_env, 'E_BALLOT_PROOF', "carol copies alice's ballot"),
        (sim.vote_enc('bob', pid, 'bob', 'no', fee_ref=fb)[0], 'ok', 'bob encrypted no'),
        (sim.vote_enc('carol', pid, 'carol', 'abstain', fee_ref=fc)[0], 'ok', 'carol encrypted abstain'),
        (sim.vote_enc('mallory', pid, 'bob', 'yes', tag='m')[0], 'E_NO_NICK', "mallory uses bob's nick"),
    ], zc_in=[za, zb, zc, zd])
    sim.block([
        (sim.vote_enc('bob', pid, 'bob', 'yes', tag='r1', fee_ref=fb)[0], 'E_FEE_KIND', 're-vote with fee_ref'),
        (sim.vote_enc('bob', pid, 'bob', 'yes', tag='r1')[0], 'ok', 'bob re-votes yes (sums updated)'),
        (sim.tally_share(1, pid), 'E_WINDOW', 'share before end'),
    ])
    sim.empty_until(9)
    sim.block([
        (sim.vote_enc('carol', pid, 'carol', 'yes', tag='late')[0], 'E_WINDOW', 'ballot at end'),
        (sim.tally_share(1, pid), 'ok', 'member 1 share'),
        (sim.tally_share(2, pid, tamper=True), 'E_TALLY_PROOF', 'member 2 wrong share'),
        (sim.tally_share(2, pid, author=sim.vids[0]), 'E_TALLY_MEMBER', 'validator 0 posts as member 2'),
        (sim.env(0x0037, sim.uids['alice'], {0: pid, 1: 9, 2: [bytes(32), bytes(32)], 3: bytes(64)}),
         'E_TALLY_MEMBER', 'no member 9'),
        (sim.tally_share(3, pid), 'ok', 'member 3 share'),
        (sim.env(0x0037, sim.vids[0], {0: pid, 1: 1, 2: [bytes(32), bytes(32)], 3: bytes(64)}), 'E_TALLY_DUP',
         'member 1 again'),
    ])
    sim.empty_until(12)
    sim.block([(sim.confirm(0, pid), 'ok', 'confirm 0'), (sim.confirm(2, pid), 'ok', 'confirm 2')])
    p = sim.st[8][pid]
    assert (p[17], p[12], p[13], p[14]) == (1, 2, 0, 1), p
    sim.block()
    sim.block()
    assert sim.st[10][pid][4] == 1
    change = sim.zc_out(1_000_000_000 - 40_000_000 - 10_000, R.memo_change(sim.cid, pid))
    sim.block([(sim.spend_done(1, pid, change), 'ok', 'SpendExecuted')], zc_in=[change], zc_spent=[donation[:2]])
    return sim


def scenario_failures():
    sim = Sim('fail')
    setup_users(sim)
    fees = {}
    props = {}
    msgs = []
    zin = []
    for i, (label, amount, method) in enumerate([('noquorum', 1_000, 1), ('spam', 1_000, 1), ('tallyfail', 1_000, 3),
                                                 ('fewconfirms', 1_000_000, 1), ('overcap', 200_000_000, 1)]):
        z, f = sim.fee('alice', 0x0030, bytes(32), 100_000)
        e, pid = sim.proposal('alice', amount, method=method, fee_ref=f, title='P-' + label)
        zin.append(z)
        msgs.append((e, 'ok', 'proposal ' + label))
        props[label] = pid
    sim.block(msgs, zc_in=zin)
    msgs, zin = [], []

    def pay_vote(u, label, mt=0x0033):
        z, f = sim.fee(u, mt, props[label], 10_000)
        zin.append(z)
        return f
    msgs.append((sim.vote_commit('alice', props['noquorum'], 'alice', 1, fee_ref=pay_vote('alice', 'noquorum')), 'ok',
                 'single voter'))
    for u in ('alice', 'bob', 'carol'):
        msgs.append((sim.vote_commit(u, props['spam'], u, 0, fee_ref=pay_vote(u, 'spam')), 'ok', u + ' no'))
        msgs.append((sim.vote_commit(u, props['fewconfirms'], u, 1, fee_ref=pay_vote(u, 'fewconfirms')), 'ok', u + ' yes'))
        msgs.append((sim.vote_commit(u, props['overcap'], u, 1, fee_ref=pay_vote(u, 'overcap')), 'ok', u + ' yes'))
    for u in ('alice', 'bob'):
        msgs.append((sim.vote_enc(u, props['tallyfail'], u, 'yes', fee_ref=pay_vote(u, 'tallyfail', 0x0036))[0], 'ok',
                     u + ' enc yes'))
    sim.block(msgs, zc_in=zin)
    sim.empty_until(9)
    msgs = []
    for u in ('alice', 'bob', 'carol'):
        for lab in ('spam', 'fewconfirms', 'overcap'):
            msgs.append((sim.vote_reveal(u, props[lab], u), 'ok', '%s reveals %s' % (u, lab)))
    msgs.append((sim.tally_share(2, props['tallyfail']), 'ok', 'only one share'))
    sim.block(msgs)
    bal_before = sim.st[6].get(sim.uids['alice'], 0)
    sim.empty_until(12)
    sim.block([(sim.confirm(0, props['fewconfirms']), 'ok', 'only one confirm'),
               (sim.confirm(0, props['overcap']), 'ok', 'c0'), (sim.confirm(1, props['overcap']), 'ok', 'c1')])
    st = sim.st
    assert st[8][props['noquorum']][17] == 3
    assert st[8][props['spam']][17] == 2
    assert st[8][props['tallyfail']][17] == 4
    assert st[8][props['fewconfirms']][17] == 1 and st[8][props['overcap']][17] == 1
    # refunds: tallyfail, fewconfirms, overcap (3 bonds); noquorum and spam burned
    assert st[6][sim.uids['alice']] - bal_before == 300_000, (st[6][sim.uids['alice']], bal_before)
    # alice pays a new proposal from her balance (no fee_ref)
    e, pid6 = sim.proposal('alice', 5, title='from balance')
    sim.block([(e, 'ok', 'proposal paid from balance')])
    sim.block()
    assert st[10][props['fewconfirms']][4] == 3, 'too few confirms'
    assert st[10][props['overcap']][4] == 3, 'over quarter cap'
    return sim


def main():
    os.makedirs(OUT, exist_ok=True)
    files = {
        'hash.json': gen_hash(), 'memo.json': gen_memo(), 'pallas.json': gen_pallas(), 'ballot.json': gen_ballot(),
        'dleq.json': gen_dleq(), 'tally.json': gen_tally(),
        'stf-01-method1.json': scenario_method1().dump(),
        'stf-02-method3.json': scenario_method3().dump(),
        'stf-03-failures.json': scenario_failures().dump(),
    }
    for name, data in files.items():
        with open(os.path.join(OUT, name), 'w') as f:
            json.dump(data, f, indent=1)
            f.write('\n')
    print('wrote', ', '.join(sorted(files)))


if __name__ == '__main__':
    main()
