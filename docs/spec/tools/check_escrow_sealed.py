#!/usr/bin/env python3
"""Independent check of the D-84 sealed-arbiter escrow vectors with the Python standard library only.

1. `53-escrow-sealed/es-crypto.json` (ES-1): recomputes the two-dealer DKG (Feldman commitments, commit-before-reveal,
   Schnorr PoK with its derived nonce), the shares s_1..s_3 and Y, Y_j (even ỹ), the sub-sharing of f_i(3) with
   D_i0 = C_i0 + 3·C_i1, every piece check, Lagrange reconstruction and the AD byte strings of the KEM seals.
   The generator G (RedPallas SpendAuth base) is taken from the file: Python cannot run hash-to-curve without a
   lot of code, so only "G is a point of Pallas, not O" is checked here; its equality with reddsa's FROST
   generator is a Rust test (zbond-testnet `sealed_generator_is_reddsa`).
2. `50-governance/stf-04-escrow.json` (STF-50G §15): replays every block with an independent model of the escrow
   rules on top of gov_ref.py (envelope, replay, header), checks each message's result code, the lottery
   (arbiter = registry[LE64(H(ZKF_EscArbLot_v1, prev ‖ setup_hash))[0..8] mod |eligible|]), the canonical
   EscrowRec bytes, state_root (State field 13 only when non-empty) and block_hash.

3. `53-escrow-sealed/es-collateral.json` (ES-1 §12, D-85): the seller-collateral payout formula for every case,
   the outcome encoding, the compensation / collateral memos and the ruling digests v1 / v2.

Usage: python3 check_escrow_sealed.py [es-crypto.json [stf-04-escrow.json [es-collateral.json]]]
"""
import copy
import hashlib
import json
import os
import sys

import gov_ref as R
from gov_ref import H, enc, dec, padd, psub, pmul, penc, pdec, on_curve, Q

HERE = os.path.dirname(os.path.abspath(__file__))
VEC = os.path.join(HERE, '..', 'test-vectors')
b = bytes.fromhex

# ---------------------------------------------------------------- ES-1 hashes


def _blake(n, dom, parts):
    d = dom.encode('ascii')
    assert len(d) <= 255
    h = hashlib.blake2b(digest_size=n, person=b'ZKF_EscrowH_v1\0\0')
    h.update(bytes([len(d)]) + d)
    for p in parts:
        h.update(p)
    return h.digest()


def h_esc(dom, *parts):
    return _blake(32, dom, parts)


def hq_esc(dom, *parts):
    return int.from_bytes(_blake(64, dom, parts), 'little') % Q


def senc(k):
    return (k % Q).to_bytes(32, 'little')


def sdec(x):
    k = int.from_bytes(x, 'little')
    assert k < Q
    return k


def lagrange0(pts):
    acc = 0
    for i, (xi, yi) in enumerate(pts):
        num, den = 1, 1
        for j, (xj, _) in enumerate(pts):
            if i != j:
                num = num * xj % Q
                den = den * (xj - xi) % Q
        acc = (acc + yi * num * pow(den, Q - 2, Q)) % Q
    return acc


def check_crypto(path):
    v = json.load(open(path))
    G = pdec(b(v['G']))
    assert G is not None and on_curve(G) and G != R.G
    assert h_esc('ab', b'c').hex() == v['h_esc']['out']
    assert senc(hq_esc('ab', b'c')).hex() == v['hq_esc']['out']
    c = v['ctx']
    ctx = h_esc('ZKF_EscrowSealedCtx_v1', b(c['chain_id']), b(c['deal32']), b(c['terms_hash']), b(c['buyer_id']), b(c['seller_id']))
    assert ctx.hex() == c['ctx_hash']

    def scal(label, i):
        return hq_esc('ZKF_EscrowVector_v1', label.encode(), i.to_bytes(8, 'little'))

    ctr = v['ctr']
    Cs, F = {}, {}
    for d in v['dealers']:
        seat = d['seat']
        a0, a1 = sdec(b(d['a0'])), sdec(b(d['a1']))
        assert (a0, a1) == (scal('a%d0' % seat, ctr), scal('a%d1' % seat, ctr))
        C0, C1 = pmul(a0, G), pmul(a1, G)
        assert penc(C0).hex() == d['C0'] and penc(C1).hex() == d['C1']
        k = hq_esc('ZKF_EscrowDkgNonce_v1', senc(a0), senc(a1), ctx, bytes([seat]))
        Rp = pmul(k, G)
        ch = hq_esc('ZKF_EscrowDkgPok_v1', ctx, bytes([seat]), penc(C0), penc(C1), penc(Rp))
        z = (k + ch * a0) % Q
        assert penc(Rp).hex() == d['pok_R'] and senc(z).hex() == d['pok_z']
        # verifier's equation, from public data only
        assert pmul(z, G) == padd(Rp, pmul(ch, C0))
        reveal = penc(C0) + penc(C1) + penc(Rp) + senc(z)
        assert reveal.hex() == d['reveal']
        assert h_esc('ZKF_EscrowDkgCommit_v1', ctx, bytes([seat]), reveal).hex() == d['commit']
        # a rogue key C0' = C0 − C_other with the same proof must fail the equation
        assert pmul(z, G) != padd(Rp, pmul(ch, psub(C0, G)))
        f = [(a0 + a1 * j) % Q for j in (1, 2, 3)]
        assert [senc(x).hex() for x in f] == d['f']
        for j, fj in zip((1, 2, 3), f):
            assert pmul(fj, G) == padd(C0, pmul(j, C1)), 'Feldman share check'
        Cs[seat], F[seat] = (C0, C1), f
    for o in v['odd_y_reruns']:
        assert b(o['group_key'])[31] & 0x80
    g = v['group']
    Y = padd(Cs[1][0], Cs[2][0])
    assert penc(Y).hex() == g['Y'] and penc(Y)[31] & 0x80 == 0, 'even ỹ'
    for j in (1, 2, 3):
        Yj = padd(padd(Cs[1][0], pmul(j, Cs[1][1])), padd(Cs[2][0], pmul(j, Cs[2][1])))
        assert penc(Yj).hex() == g['Y%d' % j]
        sj = (F[1][j - 1] + F[2][j - 1]) % Q
        assert senc(sj).hex() == g['s%d' % j] and pmul(sj, G) == Yj
    # any two seats interpolate to the group secret
    s = [sdec(b(g['s%d' % j])) for j in (1, 2, 3)]
    for pair in ((1, 2), (1, 3), (2, 3)):
        assert pmul(lagrange0([(j, s[j - 1]) for j in pair]), G) == Y
    revs = [b(d['reveal']) for d in v['dealers']]
    assert h_esc('ZKF_EscrowSealedDkg_v1', ctx, revs[0], revs[1]).hex() == g['transcript']
    sh, arb, t, n = b(v['setup_hash']), b(v['arbiter_id']), v['t'], v['n']
    cid = b(c['chain_id'])
    for sub in v['sub']:
        dl = sub['dealer']
        sigma = F[dl][2]
        assert senc(sigma).hex() == sub['sigma']
        D0 = padd(Cs[dl][0], pmul(3, Cs[dl][1]))
        assert penc(D0).hex() == sub['D0'] and pmul(sigma, G) == D0
        bs = [sdec(b(x)) for x in sub['b']]
        assert len(bs) == t - 1 and bs[0] == scal('b1', dl)
        D = [pmul(x, G) for x in bs]
        assert [penc(p).hex() for p in D] == sub['D']
        pieces = [sdec(b(x)) for x in sub['pieces']]
        assert len(pieces) == n
        for vseat, p in enumerate(pieces):
            x = vseat + 1
            assert p == (sigma + sum(bk * pow(x, k + 1, Q) for k, bk in enumerate(bs))) % Q
            want = D0
            for k, Dk in enumerate(D):
                want = padd(want, pmul(pow(x, k + 1, Q), Dk))
            assert pmul(p, G) == want, 'piece check'
            assert pmul((p + 1) % Q, G) != want, 'a wrong piece fails'
            assert sub['seal_ad'][vseat] == (b'ZKF-ESC-SEAL' + cid + sh + bytes([dl]) + vseat.to_bytes(8, 'little')).hex()
            assert sub['release_ad'][vseat] == (b'ZKF-ESC-REL' + cid + sh + bytes([dl]) + vseat.to_bytes(8, 'little') + arb).hex()
        rec = lagrange0([(1, pieces[0]), (3, pieces[2])])
        assert rec == sigma and senc(rec).hex() == sub['reconstruct_from_seats_0_2']
    assert pmul((F[1][2] + F[2][2]) % Q, G) == pdec(b(g['Y3']))
    print('es-crypto.json: OK (DKG, PoK, shares, Y_j, sub-sharing, pieces, AD, reconstruction)')

# ---------------------------------------------------------------- STF-50G §15 model


T_DISPUTE, T_SEAL, T_ACK, T_REL, T_DONE = 0x00C2, 0x00C4, 0x00C5, 0x00C6, 0x00C7
ESC = dict(E_ESC_CONFIG=0x05F0, E_ESC_UNKNOWN=0x05F1, E_ESC_DEALER=0x05F2, E_ESC_FORM=0x05F3, E_ESC_SEAT=0x05F4,
           E_ESC_DUP=0x05F5, E_ESC_STATE=0x05F6, E_ESC_NOT_PARTY=0x05F7, E_ESC_NO_ARBITER=0x05F8, E_ESC_DONE=0x05F9,
           E_ESC_NOT_ACKED=0x05FA, E_ESC_TERMS=0x05FB, E_ARB_NOT_ARBITER=0x05FD)
PIECE_LEN = 1568 + 32 + 32 + 32 + 16


class Rej(Exception):
    def __init__(self, code):
        super().__init__(code)
        self.code = code


def need(c, name):
    if not c:
        raise Rej(ESC[name] if name in ESC else R.E[name])


def is_b32(x):
    return isinstance(x, bytes) and len(x) == 32


def is_uint(x):
    return isinstance(x, int) and not isinstance(x, bool)


def schema(t, body):
    keys = {T_SEAL: {0, 1, 2, 3, 4, 5}}.get(t, {0, 1, 2})
    need(set(body) == keys, 'E_DECODE')
    need(is_b32(body[0]), 'E_DECODE')
    if t == T_SEAL:
        need(is_uint(body[1]) and is_b32(body[2]), 'E_DECODE')
        need(isinstance(body[3], list) and len(body[3]) == 2 and all(is_b32(x) for x in body[3]), 'E_DECODE')
        need(isinstance(body[4], list) and all(is_b32(x) for x in body[4]), 'E_DECODE')
        need(isinstance(body[5], list) and all(isinstance(x, bytes) for x in body[5]), 'E_DECODE')
    elif t == T_ACK:
        need(is_uint(body[1]) and isinstance(body[2], bool), 'E_DECODE')
    elif t == T_DISPUTE:
        need(is_uint(body[1]) and is_b32(body[2]), 'E_DECODE')
    elif t == T_REL:
        need(is_uint(body[1]) and isinstance(body[2], list) and len(body[2]) == 2 and all(isinstance(x, bytes) for x in body[2]), 'E_DECODE')
    elif t == T_DONE:
        need(is_uint(body[1]) and is_b32(body[2]), 'E_DECODE')


def point_ok(x):
    try:
        p = pdec(x)
    except R.Bad:
        raise Rej(ESC['E_ESC_FORM'])
    need(p is not None, 'E_ESC_FORM')


def parse_cfg(gcbor):
    g = dec(gcbor)
    if 7 not in g:
        return None
    e = g[7]
    assert set(e) == {0, 1, 2}
    return {'t': e[0], 'kem': e[1], 'arb': [a[0] for a in e[2]]}


def tied(st, sh, parties):
    # А-79: everyone who was the other party of an opened escrow (other than sh) with one of the parties
    t = set()
    for k, r in st.get(13, {}).items():
        if k == sh or r[5] is None:
            continue
        if r[0] in parties:
            t.add(r[1])
        if r[1] in parties:
            t.add(r[0])
    return t


def lottery(g, cfg, prev, sh, buyer, seller, st=None):
    td = tied(st, sh, (buyer, seller)) if st is not None else set()
    r = H('ZKF_EscArbLot_v1', prev + sh)
    for strict in (True, False):
        el = [a for a in cfg['arb'] if a not in (buyer, seller) and a not in g.banned and not (strict and a in td)]
        if el:
            return el[int.from_bytes(r[:8], 'little') % len(el)]
    return None


def esc_apply(st, g, cfg, h, t, author, body, mid):
    need(cfg is not None, 'E_ESC_CONFIG')
    n = g.n_val
    E = st.setdefault(13, {})
    sh = body[0]

    def seat_ok(seat):
        need(seat < n and g.validators[seat] == author, 'E_ESC_SEAT')
    if t == T_SEAL:
        dealer, peer, C, D, enc_ = body[1], body[2], body[3], body[4], body[5]
        need(dealer in (1, 2), 'E_ESC_DEALER')
        need(len(D) == cfg['t'] - 1 and len(enc_) == n and all(len(x) == PIECE_LEN for x in enc_), 'E_ESC_FORM')
        for p in C + D:
            point_ok(p)
        need(peer != author and peer in st[2] and peer not in g.banned, 'E_ESC_DEALER')
        buyer, seller = (author, peer) if dealer == 1 else (peer, author)
        terms = [body[6], body[7]] if 6 in body else None
        named = body.get(8)
        if named is not None:
            need(named in cfg['arb'], 'E_ARB_NOT_ARBITER')
            need(named not in (buyer, seller), 'E_ESC_FORM')
        # §15.4, А-31.7: a seal waits in State field 15 (key setup_hash ‖ author) until the peer it names answers
        # with the other dealer's seal naming it back; only that pair creates the EscrowRec.
        W = st.setdefault(15, {})
        need(sh not in E and sh + author not in W, 'E_ESC_DUP')
        me = [mid, C[0], C[1], list(D)]
        w = W.get(sh + peer)
        if w is None or w[0] != 3 - dealer or w[1] != author:
            W[sh + author] = [dealer, peer, me, terms, named, h]
            return
        need(w[3] == terms and w[4] == named, 'E_ESC_TERMS')
        seals = [None, None]
        seals[dealer - 1] = me
        seals[w[0] - 1] = w[2]
        rec = {0: buyer, 1: seller, 2: seals, 3: [], 4: [], 5: None, 6: None, 7: None, 8: {}, 9: {}, 10: None}
        if terms is not None:
            rec[11] = terms
        if named is not None:
            rec[13] = [named, None]
        E[sh] = rec
        for k in [k for k in W if k[:32] == sh]:
            del W[k]
        return
    need(sh in E, 'E_ESC_UNKNOWN')
    rec = E[sh]
    if t == T_ACK:
        seat, ok = body[1], body[2]
        seat_ok(seat)
        need(None not in rec[2], 'E_ESC_STATE')
        need(seat not in rec[3] and seat not in rec[4], 'E_ESC_DUP')
        rec[3 if ok else 4] = sorted(rec[3 if ok else 4] + [seat])
        if rec[5] is None and len(rec[3]) >= cfg['t']:
            rec[5] = h
    elif t == T_DISPUTE:
        need(rec[10] is None, 'E_ESC_DONE')
        need(rec[5] is not None and rec[6] is None, 'E_ESC_STATE')
        need(body[1] in (1, 2) and rec[body[1] - 1] == author, 'E_ESC_NOT_PARTY')
        rec[6] = [body[1], body[2], h]
    elif t == T_REL:
        seat = body[1]
        seat_ok(seat)
        need(rec[10] is None, 'E_ESC_DONE')
        need(rec[7] is not None, 'E_ESC_NO_ARBITER')
        need(seat in rec[3], 'E_ESC_NOT_ACKED')
        need(seat not in rec[8], 'E_ESC_DUP')
        need(all(len(x) == PIECE_LEN for x in body[2]), 'E_ESC_FORM')
        rec[8][seat] = mid
    elif t == T_DONE:
        seat, txid = body[1], body[2]
        seat_ok(seat)
        need(rec[10] is None, 'E_ESC_DONE')
        need(rec[5] is not None, 'E_ESC_STATE')
        need(seat not in rec[9], 'E_ESC_DUP')
        rec[9][seat] = txid
        if sum(1 for x in rec[9].values() if x == txid) >= cfg['t']:
            rec[10] = [txid, h]


def apply_msg(st, g, cfg, env_bytes):
    env = dec(env_bytes)
    t = env[0]
    if t not in (T_DISPUTE, T_SEAL, T_ACK, T_REL, T_DONE):
        return R.apply_msg(st, g, env_bytes)
    author, body = env[1], env[2]
    mid = H('ZKF_MsgId_v2', enc([t, g.chain_id, author, body]))
    if mid in st[12]:
        return mid, R.E['E_REPLAY']
    work = copy.deepcopy(st)
    try:
        schema(t, body)
        need(author in st[2], 'E_NOT_REGISTERED')
        need(author not in g.banned, 'E_BANNED')
        esc_apply(work, g, cfg, st[0], t, author, body, mid)
    except Rej as r:
        return mid, r.code
    work[12][mid] = st[0]
    st.clear()
    st.update(work)
    return mid, 0


def state_root(st):
    s = {k: v for k, v in st.items() if k not in (13, 15) or v}
    return H('ZKF_SliceRoot_v1', enc(s))


def check_stf(path):
    v = json.load(open(path))
    gc = b(v['genesis'])
    g = R.Genesis(gc)
    assert g.chain_id.hex() == v['chain_id']
    cfg = parse_cfg(gc)
    assert cfg and cfg['t'] == 2 and len(cfg['kem']) == g.n_val and len(cfg['arb']) >= 3
    st = R.genesis_state(g)
    prev = g.chain_id
    sh = b(v['setup_hash'])
    nmsg = 0
    for blk in v['blocks']:
        h = blk['height']
        assert b(blk['prev']) == prev
        assert R.begin_block(st, g, h, prev, st[1], [], [], prev) == 0
        # §15.6 hook: every dispute without an arbiter (accepted before h) draws from prev = block_hash(h − 1);
        # one that finds nobody is retried in the next block (А-34.25)
        for k in sorted(st.get(13, {})):
            rec = st[13][k]
            if rec[6] is not None and rec[7] is None and rec[6][2] < h:
                a = lottery(g, cfg, prev, k, rec[0], rec[1], st)
                if a is not None:
                    rec[7] = [a, h]
        ids = []
        for m in blk['msgs']:
            mid, code = apply_msg(st, g, cfg, b(m['env']))
            want = 0 if m['result'] == 'ok' else m['result']
            assert code == want, (m['note'], hex(code), m['result'])
            assert mid.hex() == m['msg_id']
            if code == 0:
                ids.append(mid)
            nmsg += 1
        sroot = state_root(st)
        assert sroot.hex() == blk['state_root'], 'state_root h=%d' % h
        hd = R.make_header(h, prev, st[1], [], [], ids, sroot)
        prev = R.block_hash(hd)
        assert prev.hex() == blk['block_hash'], 'block_hash h=%d' % h
        if 'escrow' in blk:
            rec = st[13][sh]
            assert enc(rec).hex() == blk['escrow']['canonical'], 'EscrowRec h=%d' % h
            if blk['escrow']['arbiter']:
                assert rec[7][0].hex() == blk['escrow']['arbiter']['id']
                assert rec[7][0] not in (rec[0], rec[1]) and rec[7][0] in cfg['arb']
    print('stf-04-escrow.json: OK (%d blocks, %d messages: codes, lottery, EscrowRec, state_root, block_hash)' % (len(v['blocks']), nmsg))


# ---------------------------------------------------------------- ES-1 §12: seller collateral (D-85)


def parse_outcome(name):
    if name in ('release', 'refund'):
        return (name, 0)
    k, _, d = name.partition(':')
    assert k == 'compensate' and d.isdigit() and str(int(d)) == d and int(d) > 0, name
    return ('compensate', int(d))


def outcome_encode(o):
    k, d = o
    return bytes([{'release': 1, 'refund': 2, 'compensate': 3}[k]]) + (d.to_bytes(8, 'little') if k == 'compensate' else b'')


def payouts(amount, coll, o, avail, paid):
    """ES-1 §12 formula; None = outcome not allowed (setup, or unpaid buyer for release/compensate)."""
    k, d = o
    if k == 'compensate' and (coll == 0 or d == 0 or d > coll):
        return None
    if coll > 0 and k in ('release', 'compensate') and paid < amount:
        return None
    if k == 'release':
        b, s = 0, avail
    elif k == 'refund' and coll == 0:
        b, s = avail, 0
    elif k == 'refund':
        b = min(paid, avail)
        s = avail - b
    else:
        b = min(paid + d, avail)
        s = avail - b
    out = ([['buyer', b]] if b else []) + ([['seller', s]] if s else [])
    return out or None


def check_collateral(path):
    v = json.load(open(path, encoding='utf-8'))
    n = 0
    for c in v['payout_cases']:
        want = payouts(c['amount'], c['collateral'], parse_outcome(c['outcome']), c['avail'], c['paid'])
        assert c['error'] == (want is None) and c['payouts'] == want, c
        if want:
            assert sum(x[1] for x in want) == c['avail'], c
            if c['outcome'] != 'release' and c['collateral'] > 0:
                # the buyer never gets more than what it paid + the damage: the seller never pays more than D
                k, d = parse_outcome(c['outcome'])
                assert dict(want).get('buyer', 0) <= c['paid'] + d, c
        n += 1
    for e in v['outcome_encoding']:
        assert outcome_encode(parse_outcome(e['outcome'])).hex() == e['encode'], e
        n += 1
    sh, ch, arb = b(v['setup_hash']), b(v['chain_id']), b(v['arbiter_id'])
    dom = {'release': 'ZKF_EscrowRelease_v1', 'refund': 'ZKF_EscrowRefund_v1', 'compensate': 'ZKF_EscrowCompensate_v1'}
    for e in v['digests']:
        o = parse_outcome(e['outcome'])
        enc_o = outcome_encode(o)
        assert h_esc('ZKF_EscrowRuling_v1', sh, enc_o).hex() == e['ruling_v1'], e
        assert h_esc('ZKF_EscrowRuling_v2', sh, ch, arb, enc_o).hex() == e['ruling_v2'], e
        memo = h_esc(dom[o[0]], sh, o[1].to_bytes(8, 'little')) if o[0] == 'compensate' else h_esc(dom[o[0]], sh)
        assert memo.hex() == e['memo'], e
        n += 3
    assert h_esc('ZKF_EscrowCollateral_v1', sh).hex() == v['collateral_memo']
    print(f'es-collateral.json: {n + 1} checks OK (payout formula, outcome encoding, memos, ruling digests v1/v2)')


if __name__ == '__main__':
    check_crypto(sys.argv[1] if len(sys.argv) > 1 else os.path.join(VEC, '53-escrow-sealed', 'es-crypto.json'))
    check_stf(sys.argv[2] if len(sys.argv) > 2 else os.path.join(VEC, '50-governance', 'stf-04-escrow.json'))
    check_collateral(sys.argv[3] if len(sys.argv) > 3 else os.path.join(VEC, '53-escrow-sealed', 'es-collateral.json'))
