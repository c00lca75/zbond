#!/usr/bin/env python3
"""Independent check of the arbiter fee (D-86) and stake (D-87) vectors, Python standard library only.

1. `50-governance/stf-05-escrow-stake.json` (STF-50G §15.7–15.11): replays every block with an independent model of
   the rules (written from the spec, on top of gov_ref.py and check_escrow_sealed.py): ArbRegister, StakeLock,
   StakeAck, seals with terms, the lottery by fee cap, live stake and open-case capacity with the fee snapshot,
   StakeSlash, StakeSlashSig. Checks each result code, MsgId, the canonical EscrowRec / ArbRec bytes, state_root
   (fields 13 and 14 only when non-empty) and block_hash.
   Not checked here: the hybrid signatures of the slash evidence (Python has no ML-DSA-87); the vector's
   `ev_sig_ok` flags stand in for them, and everything else of the evidence (outcome encodings, equality, the
   assigned arbiter, the stake state) is recomputed.
2. `53-escrow-sealed/es-arb-fee.json` (ES-1 §13): the payout formula with the arbiter's fee for every case, and the
   fee memo.

Usage: python3 check_escrow_stake.py [stf-05-escrow-stake.json [es-arb-fee.json]]
"""
import copy
import hashlib
import json
import os
import sys

import gov_ref as R
from gov_ref import H, enc, dec
import check_escrow_sealed as S
from check_escrow_sealed import Rej, need, is_b32, is_uint, h_esc, parse_outcome

b = bytes.fromhex
T_REG, T_LOCK, T_SACK, T_SLASH, T_SSIG = 0x00D0, 0x00B7, 0x00BC, 0x00B9, 0x00BD
T_ACCEPT = 0x00D6  # named arbiter's consent (§15.12)
NEW = dict(E_ESC_TERMS=0x05FB, E_ARB_FEE=0x05FC, E_ARB_NOT_ARBITER=0x05FD, E_STAKE_UNKNOWN=0x05FE, E_STAKE_DUP=0x05FF,
           E_STAKE_LOW=0x0600, E_SLASH_EVIDENCE=0x0601, E_ARB_NOT_NAMED=0x0602)
S.ESC.update(NEW)
MAX_MONEY = 21_000_000 * 100_000_000


def parse_cfg(gcbor):
    e = dec(gcbor)[7]
    assert set(e) <= {0, 1, 2, 3, 4}
    assert e.get(4, 1) >= 1
    st = e.get(3)
    if st is not None:
        assert set(st) == {0, 1, 2, 3, 4}
        assert len(st[3]) == len(e[1]) and len(set(st[3])) == len(st[3]) and all(len(k) == 33 and k[0] in (2, 3) for k in st[3])
        assert 1 <= st[2] <= 10_000 and st[1] <= 10_000
        st = {'s_min': st[0], 'rho': st[1], 'fee_max': st[2], 'committee': st[3], 'min_lock': st[4]}
    return {'t': e[0], 'kem': e[1], 'arb': [a[0] for a in e[2]], 'stake': st, 't_case': e.get(4)}


# the height of the block being applied (the begin-block hook and every message of the block see it)
CUR = {'h': 0}


def case_open(r, h, t_case):
    # §15.13: assigned, not done and younger than t_case blocks
    return r[10] is None and r[7] is not None and (t_case is None or h < r[7][1] + t_case)


def outcome_ok(o):
    return isinstance(o, bytes) and (o in (b'\x01', b'\x02') or (len(o) == 9 and o[0] == 3 and int.from_bytes(o[1:], 'little') > 0))


def schema(t, body):
    if t == S.T_SEAL:
        need(set(body) in ({0, 1, 2, 3, 4, 5}, {0, 1, 2, 3, 4, 5, 6, 7}, {0, 1, 2, 3, 4, 5, 6, 7, 8}), 'E_DECODE')
        S.schema(t, {k: v for k, v in body.items() if k < 6})
        if 6 in body:
            need(is_uint(body[6]) and is_uint(body[7]), 'E_DECODE')
        if 8 in body:
            need(is_b32(body[8]), 'E_DECODE')
    elif t == T_REG:
        need(set(body) == {0, 1} and isinstance(body[0], str) and is_uint(body[1]), 'E_DECODE')
    elif t == T_ACCEPT:
        need(set(body) == {0, 1} and is_b32(body[0]) and is_uint(body[1]), 'E_DECODE')
    elif t == T_LOCK:
        need(set(body) == {0, 1, 2, 3, 4, 5}, 'E_DECODE')
        need(is_b32(body[0]) and all(is_uint(body[k]) for k in (1, 2, 3)), 'E_DECODE')
        need(isinstance(body[4], bytes) and len(body[4]) == 33, 'E_DECODE')
        need(isinstance(body[5], list) and len(body[5]) == 3 and all(isinstance(x, bytes) for x in body[5]), 'E_DECODE')
    elif t in (T_SACK, T_SSIG):
        need(set(body) == {0, 1, 2} and is_b32(body[0]) and is_uint(body[1]), 'E_DECODE')
        need(isinstance(body[2], bool) if t == T_SACK else isinstance(body[2], bytes), 'E_DECODE')
    elif t == T_SLASH:
        need(set(body) == {0, 1, 2} and is_b32(body[0]), 'E_DECODE')
        for ev in (body[1], body[2]):
            need(isinstance(ev, list) and len(ev) == 3 and isinstance(ev[0], bytes) and isinstance(ev[1], bytes) and len(ev[1]) == 64 and isinstance(ev[2], bytes), 'E_DECODE')
    else:
        S.schema(t, body)


def stake_needed(sc, E, a, sh, amount, h=0, t_case=None):
    open_ = sum(r[11][0] for k, r in E.items()
                if k != sh and r[7] is not None and r[7][0] == a and 11 in r and case_open(r, h, t_case))
    need_ = (sc['rho'] * (open_ + amount) + 9_999) // 10_000
    return max(sc['s_min'], need_)


def live(A, a):
    st = A.get(a, {}).get(1)
    return st if st is not None and st[8] is not None and st[9] is None else None


def can_take(g, cfg, st, a, sh):
    rec = st[13][sh]
    if a in (rec[0], rec[1]) or a in g.banned:
        return False
    if cfg['stake'] is None:
        return True
    stk = live(st.get(14, {}), a)
    if stk is None or 11 not in rec:
        return False
    if stk[4] < st[1] + cfg['stake']['min_lock']:  # refund_after too close to the Zcash tip (А-34.24)
        return False
    return stk[3] >= stake_needed(cfg['stake'], st[13], a, sh, rec[11][0], CUR['h'], cfg['t_case'])


def named_ok(g, cfg, st, sh):
    # §15.12: the named arbiter, if it accepted and can take the case -> (arbiter, [fee, payout])
    nm = st[13][sh].get(13)
    if nm is None or nm[1] is None or not can_take(g, cfg, st, nm[0], sh):
        return None
    return nm[0], [nm[1][0], nm[1][1]]


def lottery(g, cfg, st, prev, sh):
    rec = st[13][sh]
    A = st.get(14, {})
    td = S.tied(st, sh, (rec[0], rec[1]))  # А-79
    r = H('ZKF_EscArbLot_v1', prev + sh)
    for strict in (True, False):
        el = []
        for a in cfg['arb']:
            if strict and a in td:
                continue
            if cfg['stake'] is not None:
                reg = A.get(a, {}).get(0)
                if reg is None or 11 not in rec or reg[1] > rec[11][1]:
                    continue
            if can_take(g, cfg, st, a, sh):
                el.append(a)
        if el:
            return el[int.from_bytes(r[:8], 'little') % len(el)]
    return None


def apply(st, g, cfg, h, t, author, body, mid, ev_ok):
    need(cfg is not None, 'E_ESC_CONFIG')
    sc = cfg['stake']
    A = st.setdefault(14, {})
    E = st.setdefault(13, {})

    def seat_ok(seat):
        need(seat < g.n_val and g.validators[seat] == author, 'E_ESC_SEAT')
    if t == S.T_SEAL:
        need(body[1] in (1, 2), 'E_ESC_DEALER')
        terms = [body[6], body[7]] if 6 in body else None
        if sc is not None:
            need(terms is not None and 1 <= terms[0] <= MAX_MONEY and terms[1] <= 10_000, 'E_ESC_FORM')
        else:
            need(terms is None, 'E_ESC_FORM')
        S.esc_apply(st, g, cfg, h, t, author, body, mid)
        return
    if t in (S.T_ACK, S.T_DISPUTE, S.T_REL, S.T_DONE):
        S.esc_apply(st, g, cfg, h, t, author, body, mid)
        return
    need(sc is not None, 'E_ESC_CONFIG')
    if t == T_REG:
        need(author in cfg['arb'], 'E_ARB_NOT_ARBITER')
        need(1 <= len(body[0].encode()) <= 512, 'E_ESC_FORM')
        need(1 <= body[1] <= sc['fee_max'], 'E_ARB_FEE')
        A.setdefault(author, {0: None, 1: None})[0] = [body[0], body[1], h]
    elif t == T_LOCK:
        need(author in cfg['arb'], 'E_ARB_NOT_ARBITER')
        need(A.get(author, {}).get(1) is None, 'E_STAKE_DUP')
        need(sc['s_min'] <= body[2] <= MAX_MONEY, 'E_STAKE_LOW')
        need(0 < body[3] < 500_000_000 and body[4][0] in (2, 3), 'E_ESC_FORM')
        need(all(1 <= len(p) <= 4096 for p in body[5]), 'E_ESC_FORM')
        A.setdefault(author, {0: None, 1: None})[1] = {0: mid, 1: body[0], 2: body[1], 3: body[2], 4: body[3], 5: body[4],
                                                       6: [], 7: [], 8: None, 9: None, 10: {}}
    elif t == T_SACK:
        seat_ok(body[1])
        stk = A.get(body[0], {}).get(1)
        need(stk is not None, 'E_STAKE_UNKNOWN')
        need(body[1] not in stk[6] and body[1] not in stk[7], 'E_ESC_DUP')
        k = 6 if body[2] else 7
        stk[k] = sorted(stk[k] + [body[1]])
        if stk[8] is None and len(stk[6]) >= cfg['t']:
            stk[8] = h
    elif t == T_SLASH:
        need(body[0] in E, 'E_ESC_UNKNOWN')
        rec = E[body[0]]
        need(rec[7] is not None, 'E_ESC_NO_ARBITER')
        a = rec[7][0]
        stk = A.get(a, {}).get(1)
        need(stk is not None and stk[8] is not None, 'E_STAKE_UNKNOWN')
        need(stk[9] is None, 'E_STAKE_DUP')
        oa, ob = body[1][0], body[2][0]
        need(outcome_ok(oa) and outcome_ok(ob) and oa != ob, 'E_SLASH_EVIDENCE')
        need(ev_ok is not None and all(ev_ok), 'E_SLASH_EVIDENCE')
        stk[9] = [h, mid]
    elif t == T_ACCEPT:
        reg = A.get(author, {}).get(0)
        need(reg is not None, 'E_ARB_NOT_ARBITER')
        need(body[0] in E, 'E_ESC_UNKNOWN')
        rec = E[body[0]]
        need(13 in rec and rec[13][0] == author, 'E_ARB_NOT_NAMED')
        need(rec[13][1] is None, 'E_ESC_DUP')
        need(rec[10] is None, 'E_ESC_DONE')
        need(rec[6] is None, 'E_ESC_STATE')
        need(body[1] == reg[1] and body[1] <= rec[11][1], 'E_ARB_FEE')
        rec[13][1] = [body[1], reg[0], h]
    elif t == T_SSIG:
        seat_ok(body[1])
        stk = A.get(body[0], {}).get(1)
        need(stk is not None, 'E_STAKE_UNKNOWN')
        need(stk[9] is not None, 'E_ESC_STATE')
        need(body[1] not in stk[10], 'E_ESC_DUP')
        need(9 <= len(body[2]) <= 73, 'E_ESC_FORM')
        stk[10][body[1]] = body[2]


def apply_msg(st, g, cfg, env_bytes, ev_ok):
    env = dec(env_bytes)
    t, author, body = env[0], env[1], env[2]
    mid = H('ZKF_MsgId_v2', enc([t, g.chain_id, author, body]))
    if mid in st[12]:
        return mid, R.E['E_REPLAY']
    work = copy.deepcopy(st)
    try:
        schema(t, body)
        need(author in st[2], 'E_NOT_REGISTERED')
        need(author not in g.banned, 'E_BANNED')
        apply(work, g, cfg, st[0], t, author, body, mid, ev_ok)
    except Rej as r:
        return mid, r.code
    work[12][mid] = st[0]
    st.clear()
    st.update(work)
    return mid, 0


def state_root(st):
    s = {k: v for k, v in st.items() if k not in (13, 14, 15) or v}
    return H('ZKF_SliceRoot_v1', enc(s))


def check_stf(path):
    v = json.load(open(path, encoding='utf-8'))
    gc = b(v['genesis'])
    g = R.Genesis(gc)
    assert g.chain_id.hex() == v['chain_id']
    cfg = parse_cfg(gc)
    assert cfg['stake'] is not None
    st = R.genesis_state(g)
    prev = g.chain_id
    nmsg = assigned = named_n = 0
    for blk in v['blocks']:
        h = blk['height']
        assert b(blk['prev']) == prev
        assert R.begin_block(st, g, h, prev, blk.get('zc_tip', st[1]), [], [], prev) == 0
        CUR['h'] = h
        if cfg['t_case'] is not None:
            # §15.13 (А-31.12): a waiting seal without its pair for t_case blocks is dropped
            W = st.get(15, {})
            for k in [k for k, w in W.items() if w[5] + cfg['t_case'] <= h]:
                del W[k]
        # §15.6: every dispute without an arbiter is drawn again in each block until one can take it (А-34.25)
        for k in sorted(st.get(13, {})):
            rec = st[13][k]
            if rec[6] is not None and rec[7] is None and rec[6][2] < h:
                nm = named_ok(g, cfg, st, k)
                if nm is not None:
                    rec[7] = [nm[0], h]
                    rec[12] = nm[1]
                    assigned += 1
                    named_n += 1
                    continue
                a = lottery(g, cfg, st, prev, k)
                if a is not None:
                    rec[7] = [a, h]
                    reg = st[14][a][0]
                    rec[12] = [reg[1], reg[0]]
                    assigned += 1
        ids = []
        for m in blk['msgs']:
            mid, code = apply_msg(st, g, cfg, b(m['env']), m.get('ev_sig_ok'))
            want = 0 if m['result'] == 'ok' else m['result']
            assert code == want, (m['note'], hex(code), m['result'])
            assert mid.hex() == m['msg_id']
            if code == 0:
                ids.append(mid)
            nmsg += 1
        sroot = state_root(st)
        for k, want in blk['escrows'].items():
            assert enc(st[13][b(k)]).hex() == want, 'EscrowRec %s h=%d' % (k[:8], h)
        for k, want in blk['arbs'].items():
            assert enc(st[14][b(k)]).hex() == want, 'ArbRec %s h=%d' % (k[:8], h)
        assert sroot.hex() == blk['state_root'], 'state_root h=%d' % h
        hd = R.make_header(h, prev, st[1], [], [], ids, sroot)
        prev = R.block_hash(hd)
        assert prev.hex() == blk['block_hash'], 'block_hash h=%d' % h
    print(os.path.basename(path) + ': OK (%d blocks, %d messages, %d assignments, %d of them by the parties\' choice: codes, EscrowRec, ArbRec, state_root, block_hash)'
          % (len(v['blocks']), nmsg, assigned, named_n))


def payouts(amount, coll, fee_bp, cap, o, avail, paid):
    """ES-1 §12 + §13.1; None = not allowed."""
    base = S.payouts(amount, coll, o, avail, paid)
    if base is None or fee_bp > cap:
        return None
    d = dict(base)
    bb, ss = d.get('buyer', 0), d.get('seller', 0)
    price = min(paid, amount) if coll > 0 else min(avail, amount)
    f = -(-price * fee_bp // 10_000)
    if o[0] == 'release':
        f = min(f, ss)
        ss -= f
    else:
        f = min(f, bb)
        bb -= f
    out = ([['buyer', bb]] if bb else []) + ([['seller', ss]] if ss else []) + ([['arbiter', f]] if f else [])
    return out or None


def check_fee(path):
    v = json.load(open(path, encoding='utf-8'))
    n = 0
    for c in v['payout_cases']:
        o = parse_outcome(c['outcome'])
        want = payouts(c['amount'], c['collateral'], c['fee_bp'], v['arb_fee_cap_bp'], o, c['avail'], c['paid'])
        assert c['error'] == (want is None) and c['payouts'] == want, c
        if want:
            assert sum(x[1] for x in want) == c['avail'], c
            fee = dict(want).get('arbiter', 0)
            price = min(c['paid'], c['amount']) if c['collateral'] else min(c['avail'], c['amount'])
            assert fee <= -(-price * c['fee_bp'] // 10_000), c
        n += 1
    sh = b(v['setup_hash'])
    for m in v['fee_memo']:
        assert h_esc('ZKF_EscrowArbFee_v1', sh, m['fee'].to_bytes(8, 'little')).hex() == m['memo']
        n += 1
    print(f'es-arb-fee.json: {n} checks OK (payout formula with the arbiter fee, fee memo)')


# ---- es-stake.json (ES-1 §14, D-87): scripts, HASH160, Base58Check P2SH, penalty amounts, from first principles
P_ = 2**256 - 2**32 - 977
N_ = 0xFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFEBAAEDCE6AF48A03BBFD25E8CD0364141
G_ = (0x79BE667EF9DCBBAC55A06295CE870B07029BFCDB2DCE28D959F2815B16F81798,
      0x483ADA7726A3C4655DA4FBFC0E1108A8FD17B448A68554199C47D08FFB10D4B8)


def ec_add(a, b_):
    if a is None:
        return b_
    if b_ is None:
        return a
    if a[0] == b_[0] and (a[1] + b_[1]) % P_ == 0:
        return None
    if a == b_:
        l = 3 * a[0] * a[0] * pow(2 * a[1], -1, P_) % P_
    else:
        l = (b_[1] - a[1]) * pow(b_[0] - a[0], -1, P_) % P_
    x = (l * l - a[0] - b_[0]) % P_
    return (x, (l * (a[0] - x) - a[1]) % P_)


def ec_pub(label):
    k = int.from_bytes(hashlib.sha256(label.encode()).digest(), 'big')
    assert 0 < k < N_
    r, q = None, G_
    while k:
        if k & 1:
            r = ec_add(r, q)
        q, k = ec_add(q, q), k >> 1
    return bytes([2 + (r[1] & 1)]) + r[0].to_bytes(32, 'big')


def push_data(d):
    if len(d) < 0x4c:
        return bytes([len(d)]) + d
    if len(d) <= 0xff:
        return bytes([0x4c, len(d)]) + d
    return bytes([0x4d]) + len(d).to_bytes(2, 'little') + d


def push_num(n):
    if n == 0:
        return b'\x00'
    if n == -1:
        return b'\x4f'
    if 1 <= n <= 16:
        return bytes([0x50 + n])
    a, v = abs(n), bytearray()
    while a:
        v.append(a & 0xff)
        a >>= 8
    if v[-1] & 0x80:
        v.append(0x80 if n < 0 else 0)
    elif n < 0:
        v[-1] |= 0x80
    return push_data(bytes(v))


def multisig(t, pks):
    return push_num(t) + b''.join(push_data(k) for k in pks) + push_num(len(pks)) + b'\xae'


def hash160(x):
    return hashlib.new('ripemd160', hashlib.sha256(x).digest()).digest()


B58 = '123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz'


def b58check(payload):
    d = payload + hashlib.sha256(hashlib.sha256(payload).digest()).digest()[:4]
    n, out = int.from_bytes(d, 'big'), ''
    while n:
        n, r = divmod(n, 58)
        out = B58[r] + out
    return '1' * (len(d) - len(d.lstrip(b'\0'))) + out


def check_stake(path):
    v = json.load(open(path, encoding='utf-8'))
    n = 0
    arb = ec_pub('zkf-stake-arbiter')
    com = [ec_pub(f'zkf-stake-seat-{i}') for i in range(len(v['committee']))]
    assert arb.hex() == v['arb_pk'] and [c.hex() for c in com] == v['committee']
    n += 1 + len(com)
    for e in v['push_num']:
        assert push_num(e['n']).hex() == e['push'], e
        n += 1
    redeem = (b'\x63' + push_num(v['refund_after']) + b'\xb1\x75' + push_data(arb) + b'\xac\x67' + push_data(arb)
              + b'\xad' + multisig(v['t'], com) + b'\x68')
    court = multisig(v['t'], com)
    assert redeem.hex() == v['redeem_stake'] and court.hex() == v['redeem_court']
    h = hash160(redeem)
    assert h.hex() == v['redeem_stake_hash160']
    assert (b'\xa9\x14' + h + b'\x87').hex() == v['stake_script_pubkey']
    assert b58check(bytes([0x1C, 0xBA]) + h) == v['stake_address_testnet']
    assert b58check(bytes([0x1C, 0xBD]) + h) == v['stake_address_mainnet']
    assert b58check(bytes([0x1C, 0xBA]) + hash160(court)) == v['court_address_testnet']
    assert v['stake_address_testnet'].startswith('t2') and v['stake_address_mainnet'].startswith('t3')
    n += 8
    val, fee = v['value'], v['fee_t']
    for p in v['penalties']:
        k = p['k']
        x = val * k // 100 if k < 100 else val - fee
        assert (p['to_court'], p['back_to_stake']) == (x, val - x - fee), p
        assert p['to_court'] + p['back_to_stake'] + fee == val
        n += 1
    print(f'es-stake.json: {n} checks OK (keys, redeem/court scripts, HASH160, P2SH addresses, penalty amounts)')


if __name__ == '__main__':
    check_stf(sys.argv[1] if len(sys.argv) > 1 else os.path.join(S.VEC, '50-governance', 'stf-05-escrow-stake.json'))
    if len(sys.argv) <= 1:
        check_stf(os.path.join(S.VEC, '50-governance', 'stf-06-escrow-case-timeout.json'))
    check_fee(sys.argv[2] if len(sys.argv) > 2 else os.path.join(S.VEC, '53-escrow-sealed', 'es-arb-fee.json'))
    check_stake(sys.argv[3] if len(sys.argv) > 3 else os.path.join(S.VEC, '53-escrow-sealed', 'es-stake.json'))
