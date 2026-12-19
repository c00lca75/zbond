#!/usr/bin/env python3
"""Test vectors for DC-1 (docs/spec/deal-chat/DC-1.md) from the reference dc_ref.py.

Run with the pinned packages (see dc_ref.py), from this directory:
  python3 gen_dc_vectors.py ../test-vectors/41-deal-chat
Every op records the expected result; every negative op states its expected error code by hand and the
generator asserts the reference returns exactly that code.
"""
import json
import os
import sys

import dc_ref as R
from dc_ref import DcError, enc, H, LE64

hx = bytes.hex


def seed(name):
    return H('ZKF_TestSeed_v1', name.encode())


CHAIN_ID = H('ZKF_TestSeed_v1', b'chain')
DEAL = H('ZKF_TestSeed_v1', b'deal-1')
OTHER_DEAL = H('ZKF_TestSeed_v1', b'deal-2')


def party_json(p):
    return {'seed': hx(p.seed), 'ed_pk': hx(p.ed_pk), 'mldsa_pk': hx(p.mldsa_pk), 'ek': hx(p.ek), 'x_pk': hx(p.x_pk),
            'id': hx(p.id)}


def expect_err(name, fn, *a):
    try:
        fn(*a)
    except DcError as e:
        assert e.name == name, 'expected %s got %s (%s)' % (name, e.name, e)
        return R.E[name]
    raise AssertionError('expected %s, call succeeded' % name)


# ---------------------------------------------------------------- primitives

def primitives():
    out = {}
    k = bytes(range(32))
    out['kdf'] = {'ctx': 'ZKF v1 deal msg', 'in': hx(k), 'out32': hx(R.KDF('ZKF v1 deal msg', k)),
                  'ctx48': 'ZKF v1 deal transcript', 'out48': hx(R.KDF48('ZKF v1 deal transcript', k))}
    out['mac'] = {'key': hx(k), 'in': hx(b'ZKF v2 key commit'), 'out': hx(R.MAC(k, b'ZKF v2 key commit'))}
    ch = R.chain_key(k, 1)
    out['session_keys'] = {'k_root': hx(k), 'deal32': hx(DEAL),
                           'chain0': hx(R.chain_key(k, 0)), 'chain1': hx(ch),
                           'mk1_5': hx(R.mk(ch, DEAL, 5)), 'tag1_5': hx(R.tag(ch, 5)),
                           'kc1_5': hx(R.key_commit(R.mk(ch, DEAL, 5))),
                           'h0_0': hx(R.h0(DEAL, 0)), 'h0_1': hx(R.h0(DEAL, 1))}
    p = R.Party(seed('alice'))
    m = H('ZKF_DcMsgSig_v1', b'test')
    sig = p.sign(m)
    out['party_alice'] = party_json(p)
    out['hybrid_sig'] = {'msg': hx(m), 'ed_sig': hx(sig[0]), 'mldsa_sig': hx(sig[1])}
    out['pad'] = [{'len': n, 'class': R.pick_class(n)} for n in (0, 254, 255, 1022, 1023, 4095, 16383)]
    expect_err('TOO_LONG', R.pick_class, 16384)
    out['pad'].append({'len': 16384, 'err': R.E['TOO_LONG']})
    rs = bytes([7] * 32)
    ct_m, epk, kk = R.kem_send(rs, p.ek, p.x_pk)
    assert R.kem_recv(p, ct_m, epk) == kk
    out['kem'] = {'to': 'alice', 'rseed': hx(rs), 'ct_m': hx(ct_m), 'epk': hx(epk), 'k': hx(kk), 'kc': hx(R.key_commit(kk))}
    return out


# ---------------------------------------------------------------- scenario

class Rec:
    def __init__(self):
        self.ops = []

    def add(self, **kw):
        self.ops.append(kw)


def raw_env(s, d, i, bm, sig, cls=None, padded=None, kc_override=None):
    """Attacker helper: an envelope from session s for direction d, index i, with arbitrary content."""
    cls = cls or R.pick_class(len(bm))
    pt = (padded if padded is not None else R.pad(bm, R.CLASSES[cls])) + sig[0] + sig[1]
    key = R.mk(s.chain[d], s.deal32, i)
    t = R.tag(s.chain[d], i)
    kc = kc_override or R.key_commit(key)
    ad = b'ZKF-DC1' + b'\x01' + t + bytes([cls]) + kc
    return b'\x01' + t + bytes([cls]) + kc + R.aead_seal(key, ad, pt)


def body(s, d, i, prev=None, ack=None, deal=None, kind=0, time=1765600000, text=b'x', dev=0, role=None):
    p = 1 - d
    return enc({0: deal or s.deal32, 1: d if role is None else role, 2: dev, 3: i,
                4: prev if prev is not None else s.h[d][i],
                5: ack if ack is not None else [s.n[p], s.h[p][s.n[p]]], 6: kind, 7: time, 8: text})


def signed(s, who, bm):
    return who.sign(R.msg_sig_msg(s.chain_id, bm))


def flip(b, pos):
    b = bytearray(b)
    b[pos] ^= 1
    return bytes(b)


def forged_hs(chain_id, deal32, sender, seller, rseed, role=0, sig_over=None, kc_bad=False, ct_flip=False):
    ct_m, epk, k = R.kem_send(rseed, seller.ek, seller.x_pk)
    kc = R.key_commit(k)
    T = H('ZKF_DcHsTr_v1', chain_id + deal32 + ct_m + epk + seller.ek + seller.x_pk + seller.id + sender.id)
    inner = enc({0: deal32, 1: role, 2: sender.id, 3: sender.ed_pk, 4: sender.mldsa_pk, 5: 0,
                 6: sender.sign(sig_over or H('ZKF_DcHsSig_v1', T))})
    ct = R.aead_seal(k, b'ZKF-DC1-HS' + ct_m + epk + kc, inner)
    if kc_bad:
        kc = flip(kc, 0)
    if ct_flip:
        ct = flip(ct, 3)
    return b'\x01' + ct_m + epk + kc + ct


def scenario():
    B, S, J, M = (R.Party(seed(n)) for n in ('buyer', 'seller', 'juror', 'mallory'))
    rec = Rec()
    deals_s = {DEAL: B.id}

    # --- handshake negatives (seller has no session yet)
    sess_s = {}
    cases = [
        ('FORMAT', b'\x01' + bytes(100)),
        ('FORMAT', b'\x02' + forged_hs(CHAIN_ID, DEAL, B, S, bytes([1] * 32))[1:]),
        ('KEM', forged_hs(CHAIN_ID, DEAL, B, S, bytes([2] * 32), kc_bad=True)),
        ('AEAD', forged_hs(CHAIN_ID, DEAL, B, S, bytes([3] * 32), ct_flip=True)),
        ('ROLE', forged_hs(CHAIN_ID, DEAL, B, S, bytes([4] * 32), role=1)),
        ('PEER', forged_hs(CHAIN_ID, DEAL, M, S, bytes([5] * 32))),
        ('PEER', forged_hs(CHAIN_ID, OTHER_DEAL, B, S, bytes([6] * 32))),
        ('SIG', forged_hs(CHAIN_ID, DEAL, B, S, bytes([7] * 32), sig_over=H('ZKF_DcHsSig_v1', b'other'))),
        ('SIG', forged_hs(H('ZKF_TestSeed_v1', b'other-chain'), DEAL, B, S, bytes([8] * 32))),
    ]
    for name, hs in cases:
        code = expect_err(name, R.handshake_recv, CHAIN_ID, S, hs, deals_s, sess_s)
        rec.add(op='hs_recv', actor='seller', hs=hx(hs), err=code, note=name)

    # --- real handshake
    rseed = bytes([0xA1] * 32)
    hs, (k_root_b, T) = R.handshake_send(CHAIN_ID, DEAL, B, S.id, S.ek, S.x_pk, rseed)
    rec.add(op='hs_send', actor='buyer', rseed=hx(rseed), hs=hx(hs), k_root=hx(k_root_b))
    deal32, ed, ml, k_root_s = R.handshake_recv(CHAIN_ID, S, hs, deals_s, sess_s)
    assert k_root_s == k_root_b and deal32 == DEAL
    rec.add(op='hs_recv', actor='seller', hs=hx(hs), k_root=hx(k_root_s))
    sb = R.Session(CHAIN_ID, DEAL, B, 0, S.ed_pk, S.mldsa_pk, k_root_b)
    ss = R.Session(CHAIN_ID, DEAL, S, 1, ed, ml, k_root_s)
    sess_s[DEAL] = ss
    code = expect_err('DUP', R.handshake_recv, CHAIN_ID, S, hs, deals_s, sess_s)
    rec.add(op='hs_recv', actor='seller', hs=hx(hs), err=code, note='DUP')

    sess = {'buyer': sb, 'seller': ss}

    def send(actor, text, kind=0, time=1765600000):
        e = sess[actor].send(kind, text, time)
        rec.add(op='send', actor=actor, kind=kind, time=time, body=hx(text), env=hx(e))
        return e

    def recv(actor, e, note=''):
        out = sess[actor].receive(e)
        rec.add(op='recv', actor=actor, env=hx(e), delivered=[[m[3], m[6], m[7], hx(m[8])] for m in out], note=note)

    def recv_err(actor, e, name):
        code = expect_err(name, sess[actor].receive, e)
        rec.add(op='recv', actor=actor, env=hx(e), err=code, note=name)

    def heads():
        for a in ('buyer', 'seller'):
            s = sess[a]
            rec.add(op='heads', actor=a, n0=s.n[0], n1=s.n[1], h0=hx(s.h[0][s.n[0]]), h1=hx(s.h[1][s.n[1]]))

    e0 = send('buyer', 'Привет! Готов оплатить 1.5 ZEC за ноутбук, условия как в объявлении.'.encode())
    recv('seller', e0)
    e1 = send('seller', b'OK. Shipping in 2 days, tracking will follow.', kind=1)
    # concurrent: buyer writes before seeing e1
    e2 = send('buyer', b'Also please include the charger.')
    recv('buyer', e1)
    recv('seller', e2)
    # out of order: seller sends 2, buyer gets #2 first (gap), then #1 releases both
    e3 = send('seller', b'Charger included.')
    e4 = send('seller', b'Tracking: ZX-0001 (sealed box photo in next message).', kind=2)
    code = expect_err('GAP', sess['buyer'].receive, e4)
    rec.add(op='recv', actor='buyer', env=hx(e4), err=code, note='GAP: pending')
    recv('buyer', e3, note='releases pending #2')
    heads()

    # --- receive negatives against the buyer (attacker = holder of the seller session, i.e. the seller himself)
    i = ss.n[1]
    recv_err('buyer', e3, 'REPLAY')
    recv_err('buyer', e0, 'UNKNOWN_TAG')         # own direction: not in the peer window
    recv_err('buyer', b'\x01' + bytes(40), 'FORMAT')
    recv_err('buyer', e3[:17] + b'\x05' + e3[18:], 'FORMAT')
    bm = body(ss, 1, i)
    good = raw_env(ss, 1, i, bm, signed(ss, S, bm))
    recv_err('buyer', good[:-1], 'FORMAT')
    recv_err('buyer', raw_env(ss, 1, i, bm, signed(ss, S, bm), kc_override=bytes(32)), 'KC')
    recv_err('buyer', flip(good, 60), 'AEAD')
    recv_err('buyer', raw_env(ss, 1, i, bm, signed(ss, S, bm), padded=bm + bytes(256 - len(bm))), 'PAD')
    bad_pad = R.pad(bm, 256)[:-1] + b'\x01'           # last non-zero byte is not 0x80
    recv_err('buyer', raw_env(ss, 1, i, bm, signed(ss, S, bm), padded=bad_pad), 'PAD')
    nb = b'\xa1\x00\x00'
    recv_err('buyer', raw_env(ss, 1, i, nb, signed(ss, S, nb)), 'FORMAT')
    for name, kw in (('BIND', dict(deal=OTHER_DEAL)), ('BIND', dict(role=0)), ('BIND', dict(dev=1)),
                     ('CHAIN', dict(prev=ss.h[1][i - 1])),
                     ('ACK', dict(ack=[sb.n[0] + 1, sb.h[0][sb.n[0]]])), ('ACK', dict(ack=[1, sb.h[0][0]]))):
        b2 = body(ss, 1, i, **kw)
        recv_err('buyer', raw_env(ss, 1, i, b2, signed(ss, S, b2)), name)
    b3 = enc({**R.dec(body(ss, 1, i)), 3: i + 1})                    # index in body ≠ tag index
    recv_err('buyer', raw_env(ss, 1, i, b3, signed(ss, S, b3)), 'BIND')
    recv_err('buyer', raw_env(ss, 1, i, bm, signed(ss, M, bm)), 'SIG')
    recv_err('buyer', raw_env(ss, 1, i, bm, [signed(ss, S, bm)[0], signed(ss, M, bm)[1]]), 'SIG')
    code = expect_err('TOO_LONG', sess['buyer'].send, 0, bytes(16384), 1)
    rec.add(op='send', actor='buyer', kind=0, time=1, body_len=16384, err=code, note='TOO_LONG')
    heads()

    # --- anchor #1
    a = sb.anchor_propose()
    rec.add(op='anchor_propose', actor='buyer', anchor=hx(enc(a)))
    bad = {**a, 2: a[2] - 1}
    code = expect_err('ANCHOR', ss.anchor_cosign, bad)
    rec.add(op='anchor_cosign', actor='seller', anchor=hx(enc(bad)), err=code, note='count mismatch')
    bad = {**a, 5: [signed(sb, M, b'x'), None]}
    code = expect_err('ANCHOR', ss.anchor_cosign, bad)
    rec.add(op='anchor_cosign', actor='seller', anchor=hx(enc(bad)), err=code, note='bad buyer sig')
    full = ss.anchor_cosign(a)
    rec.add(op='anchor_cosign', actor='seller', anchor=hx(enc(a)), out=hx(enc(full)))
    tampered = {**full, 4: flip(full[4], 0)}
    code = expect_err('ANCHOR', sb.anchor_accept, tampered)
    rec.add(op='anchor_accept', actor='buyer', anchor=hx(enc(tampered)), err=code, note='head')
    sb.anchor_accept(full)
    rec.add(op='anchor_accept', actor='buyer', anchor=hx(enc(full)))

    # --- after the anchor
    e5 = send('buyer', b'Box arrived damaged; the screen is cracked.', time=1765700000)
    recv('seller', e5)
    e6 = send('seller', b'It was fine when shipped.', time=1765700500)
    recv('buyer', e6)
    e7 = send('buyer', b'Opening a dispute.', kind=4, time=1765701000)
    heads()

    # --- disclosure
    gate_none = R.MockGate({})
    code = expect_err('NOT_DISPUTED', R.disclose, sb, gate_none, J.id, J.ek, J.x_pk, bytes([0xD0] * 32))
    rec.add(op='disclose', actor='buyer', juror='juror', gate=[], rseed=hx(bytes([0xD0] * 32)), err=code,
            note='no finalized DisputeOpen')
    gate = R.MockGate({DEAL: {J.id}})
    code = expect_err('NOT_DISPUTED', R.disclose, sb, gate, M.id, M.ek, M.x_pk, bytes([0xD1] * 32))
    rec.add(op='disclose', actor='buyer', juror='mallory', gate=['juror'], rseed=hx(bytes([0xD1] * 32)), err=code,
            note='not on the panel')
    rs = bytes([0xD2] * 32)
    dsc = R.disclose(sb, gate, J.id, J.ek, J.x_pk, rs)
    rec.add(op='disclose', actor='buyer', juror='juror', gate=['juror'], rseed=hx(rs), out=hx(dsc))
    res = R.juror_open(CHAIN_ID, J, dsc, [B.id, S.id])
    rec.add(op='juror_open', actor='juror', disclosure=hx(dsc), parties=['buyer', 'seller'],
            n0=res['n'][0], n1=res['n'][1], h0=hx(res['heads'][0]), h1=hx(res['heads'][1]), anchor_k=res['anchor'][1],
            texts=[[d, i, hx(m[8])] for d in (0, 1) for i, m in enumerate(res['msgs'][d])])
    # the seller (who has not received e7) discloses too: same anchor, consistent shorter transcript
    rs2 = bytes([0xD3] * 32)
    dsc2 = R.disclose(ss, gate, J.id, J.ek, J.x_pk, rs2)
    rec.add(op='disclose', actor='seller', juror='juror', gate=['juror'], rseed=hx(rs2), out=hx(dsc2))
    res2 = R.juror_open(CHAIN_ID, J, dsc2, [B.id, S.id])
    rec.add(op='juror_open', actor='juror', disclosure=hx(dsc2), parties=['buyer', 'seller'],
            n0=res2['n'][0], n1=res2['n'][1], h0=hx(res2['heads'][0]), h1=hx(res2['heads'][1]),
            anchor_k=res2['anchor'][1], texts=[[d, i, hx(m[8])] for d in (0, 1) for i, m in enumerate(res2['msgs'][d])])

    # --- disclosure negatives: forged packages, sealed honestly to the juror
    def pkg(dirs0, dirs1, anchor, keys=None, by=0):
        return enc({0: DEAL, 1: by, 2: anchor, 3: dirs0, 4: dirs1,
                    5: keys or [B.ed_pk, B.mldsa_pk, S.ed_pk, S.mldsa_pk]})

    def items(s, d, n=None):
        n = s.n[d] if n is None else n
        return [[s.env[d][i], R.mk(s.chain[d], DEAL, i)] for i in range(n)]

    def juror_case(name, p, note, parties=(B.id, S.id), j=J, rseed=bytes([0xE0] * 32)):
        d = R.seal_disclosure(CHAIN_ID, DEAL, p, J.id, J.ek, J.x_pk, rseed)
        code = expect_err(name, R.juror_open, CHAIN_ID, j, d, list(parties))
        rec.add(op='juror_open', actor='juror' if j is J else 'mallory', disclosure=hx(d),
                parties=['buyer' if x == B.id else 'seller' if x == S.id else 'mallory' for x in parties],
                err=code, note=note)

    an = sb.anchors[-1]
    # buyer hides the seller's last message e6, but the buyer's own e7 acks it
    juror_case('INCOMPLETE', pkg(items(sb, 0), items(sb, 1, sb.n[1] - 1), an), 'hidden peer message acked by own')
    # buyer drops seller message #1 from the middle: chain of direction 1 breaks
    d1 = items(sb, 1)
    juror_case('DISCLOSE', pkg(items(sb, 0), d1[:1] + d1[2:], an), 'gap in a chain')
    # wrong message key
    d0 = items(sb, 0)
    d0b = [list(x) for x in d0]
    d0b[1][1] = bytes(32)
    juror_case('DISCLOSE', pkg(d0b, items(sb, 1), an), 'wrong key')
    # anchor head tampered
    juror_case('ANCHOR', pkg(items(sb, 0), items(sb, 1), {**an, 4: flip(an[4], 5)}), 'anchor head')
    # hide everything after anchor up to anchor counts minus one: anchor no longer covered
    juror_case('ANCHOR', pkg(items(sb, 0, an[2] - 1), items(sb, 1, 0), an), 'truncated below anchor')
    juror_case('PEER', pkg(items(sb, 0), items(sb, 1), an, keys=[M.ed_pk, M.mldsa_pk, S.ed_pk, S.mldsa_pk]),
               'buyer keys swapped')
    juror_case('PEER', pkg(items(sb, 0), items(sb, 1), an), 'wrong juror', j=M)
    juror_case('FORMAT', b'\xa0', 'empty pkg')

    # --- §1.1a AddrCert
    cert = R.addr_cert(CHAIN_ID, S)
    rec.add(op='addr_cert', actor='seller', out=hx(cert))
    assert R.verify_addr_cert(CHAIN_ID, cert, S.id)[2] == S.ek
    rec.add(op='addr_verify', cert=hx(cert), expect='seller')
    code = expect_err('PEER', R.verify_addr_cert, CHAIN_ID, cert, M.id)
    rec.add(op='addr_verify', cert=hx(cert), expect='mallory', err=code, note='not the expected party')
    c = R.dec(cert)
    forged = enc({**c, 3: M.ek, 4: M.x_pk})                       # mallory's KEM keys under the seller's ID
    code = expect_err('SIG', R.verify_addr_cert, CHAIN_ID, forged, S.id)
    rec.add(op='addr_verify', cert=hx(forged), expect='seller', err=code, note='swapped KEM keys')
    forged = enc({**c, 1: M.ed_pk, 2: M.mldsa_pk, 5: M.sign(H('ZKF_DcAddr_v1', CHAIN_ID + S.id + M.ek + M.x_pk)),
                  3: M.ek, 4: M.x_pk})
    code = expect_err('PEER', R.verify_addr_cert, CHAIN_ID, forged, S.id)
    rec.add(op='addr_verify', cert=hx(forged), expect='seller', err=code, note='own keys under foreign ID')
    code = expect_err('FORMAT', R.verify_addr_cert, CHAIN_ID, cert[:-1], S.id)
    rec.add(op='addr_verify', cert=hx(cert[:-1]), expect='seller', err=code, note='truncated')

    # --- §4.4 p. 11: a buffered successor that fails on release is dropped
    i3 = sb.n[0] - 1                                             # e7 not yet received by the seller
    bad = body(sb, 0, i3 + 1)
    bad = enc({**R.dec(bad), 4: sb.h[0][i3 + 1], 5: [ss.n[1], ss.h[1][ss.n[1]]]})
    bad_env = raw_env(sb, 0, i3 + 1, bad, signed(sb, M, bad))
    code = expect_err('GAP', ss.receive, bad_env)
    rec.add(op='recv', actor='seller', env=hx(bad_env), err=code, note='GAP: buffered, bad signature')
    out = ss.receive(e7)
    assert [m[3] for m in out] == [i3] and ss.dropped == [(i3 + 1, R.E['SIG'])]
    rec.add(op='recv', actor='seller', env=hx(e7), delivered=[[m[3], m[6], m[7], hx(m[8])] for m in out],
            dropped=[[i3 + 1, R.E['SIG']]], note='releases nothing: buffered successor dropped')
    e8 = send('buyer', b'Photos of the damage are in the next file.', time=1765701100)
    recv('seller', e8, note='index of the dropped message is free again')

    # --- §6.5 merge and equivocation
    m_ok = R.merge(R.juror_open(CHAIN_ID, J, dsc, [B.id, S.id]), R.juror_open(CHAIN_ID, J, dsc2, [B.id, S.id]))
    rec.add(op='merge', a=hx(dsc), b=hx(dsc2), n0=m_ok['n'][0], n1=m_ok['n'][1], h0=hx(m_ok['heads'][0]),
            h1=hx(m_ok['heads'][1]), anchor_k=m_ok['anchor'][1])
    fork = R.Session(CHAIN_ID, DEAL, S, 1, ss.peer_ed, ss.peer_ml, ss.k_root)
    for d in (0, 1):
        fork.env[d] = list(ss.env[d]); fork.h[d] = list(ss.h[d]); fork.n[d] = ss.n[d]
    fork.anchors = list(ss.anchors)
    ea = send('seller', b'Refund 0.5 ZEC offered.', time=1765702000)
    eb = fork.send(0, b'No refund.', 1765702000)
    rec.add(op='send_fork', actor='seller', kind=0, time=1765702000, body=hx(b'No refund.'), env=hx(eb),
            note='seller signs a second version of the same index')
    recv('buyer', ea)
    dA = R.disclose(sb, gate, J.id, J.ek, J.x_pk, bytes([0xD4] * 32))
    dB = R.disclose(fork, gate, J.id, J.ek, J.x_pk, bytes([0xD5] * 32))
    rec.add(op='disclose', actor='buyer', juror='juror', gate=['juror'], rseed=hx(bytes([0xD4] * 32)), out=hx(dA))
    rec.add(op='disclose_fork', actor='seller', juror='juror', rseed=hx(bytes([0xD5] * 32)), out=hx(dB))
    ra, rb = R.juror_open(CHAIN_ID, J, dA, [B.id, S.id]), R.juror_open(CHAIN_ID, J, dB, [B.id, S.id])
    code = expect_err('EQUIVOCATION', R.merge, ra, rb)
    rec.add(op='merge', a=hx(dA), b=hx(dB), err=code, party=1, index=ss.n[1] - 1, note='seller equivocated')

    # --- §6.4 p. 4: an ack pointing inside the disclosed chain with a wrong head
    i0 = sb.n[0]
    bb = body(sb, 0, i0, ack=[1, sb.h[1][0]])                      # buyer claims seller #0 had head h_{1,0}
    env_bad_ack = raw_env(sb, 0, i0, bb, signed(sb, B, bb))
    juror_case('ACK', pkg(items(sb, 0) + [[env_bad_ack, R.mk(sb.chain[0], DEAL, i0)]], items(sb, 1), sb.anchors[-1]),
               'ack head mismatch')

    # --- §4.4 p. 11: two buffered candidates for one index (seller equivocates while the buyer misses a message)
    f2 = R.Session(CHAIN_ID, DEAL, S, 1, ss.peer_ed, ss.peer_ml, ss.k_root)
    for d in (0, 1):
        f2.env[d] = list(ss.env[d]); f2.h[d] = list(ss.h[d]); f2.n[d] = ss.n[d]
    g0 = send('seller', b'Tracking update: delivered.', time=1765703000)
    for d in (0, 1):
        f2.env[d] = list(ss.env[d]); f2.h[d] = list(ss.h[d]); f2.n[d] = ss.n[d]
    g1 = send('seller', b'Version 1 of the next message.', time=1765703100)
    g1b = f2.send(0, b'Version 2 of the next message.', 1765703100)
    rec.add(op='send_fork', actor='seller', kind=0, time=1765703100, body=hx(b'Version 2 of the next message.'),
            env=hx(g1b), note='second version of the same index, from a copy taken after g0')
    for e in (g1, g1b):
        code = expect_err('GAP', sb.receive, e)
        rec.add(op='recv', actor='buyer', env=hx(e), err=code, note='GAP: two candidates for one index')
    out = sb.receive(g0)
    assert [m[3] for m in out] == [g0i for g0i in (ss.n[1] - 2, ss.n[1] - 1)] and sb.dropped[-1] == (ss.n[1] - 1, R.E['REPLAY'])
    rec.add(op='recv', actor='buyer', env=hx(g0), delivered=[[m[3], m[6], m[7], hx(m[8])] for m in out],
            dropped=[[ss.n[1] - 1, R.E['REPLAY']]], note='first candidate accepted, second dropped as replay')

    return rec.ops, {'buyer': party_json(B), 'seller': party_json(S), 'juror': party_json(J), 'mallory': party_json(M)}


def main():
    outdir = sys.argv[1] if len(sys.argv) > 1 else '../test-vectors/41-deal-chat'
    os.makedirs(outdir, exist_ok=True)
    prim = primitives()
    ops, parties = scenario()
    files = {
        'dc-primitives.json': {'spec': 'DC-1 v0.1', 'chain_id': hx(CHAIN_ID), 'deal32': hx(DEAL), **prim},
        'dc-scenario.json': {'spec': 'DC-1 v0.1', 'chain_id': hx(CHAIN_ID), 'deal32': hx(DEAL),
                             'other_deal32': hx(OTHER_DEAL), 'parties': parties, 'codes': R.E, 'ops': ops},
    }
    for name, obj in files.items():
        with open(os.path.join(outdir, name), 'w') as f:
            json.dump(obj, f, indent=1, ensure_ascii=False)
            f.write('\n')
    print('ops', len(ops), 'neg', sum(1 for o in ops if 'err' in o))


if __name__ == '__main__':
    main()
