#!/usr/bin/env python3
"""Independent check of the Zcash-beacon lottery (D-94, А-31.4) and the seat-key epochs (D-93, А-31.3), Python
standard library only.

`50-governance/stf-07-escrow-beacon-epochs.json` (STF-50G §15.14–15.15): replays every block with a model written from
the spec on top of gov_ref.py and check_escrow_sealed.py: EscrowSeal.9 (key epoch = current or last), SeatKey (next
epoch only, one per seat and epoch), SealRotate (acked seat, current epoch, later than the seat's piece epoch),
DisputeOpen fixing z = zc_tip + beacon_k, BeaconVote (t_seal equal hashes fix the beacon), the begin-block hook
(drop of waiting seals older than the last epoch, pruning of seat keys not in effect from the last epoch on, the
lottery H("ZKF_EscArbLot_v2", hash_z ‖ setup_hash) only after the beacon was fixed in an earlier block). Checks each
result code, MsgId, the canonical EscrowRec bytes, State field 16, the number of waiting seals, state_root (fields
13, 15, 16 only when non-empty) and block_hash.

Usage: python3 check_escrow_epochs.py [stf-07-escrow-beacon-epochs.json]
"""
import copy
import json
import os
import sys

import gov_ref as R
from gov_ref import H, enc, dec
import check_escrow_sealed as S
from check_escrow_sealed import Rej, need, is_b32, is_uint

b = bytes.fromhex
T_VOTE, T_KEY, T_ROT = 0x00D9, 0x00DA, 0x00DB
S.ESC.update(E_BEACON_Z=0x0608, E_EPOCH=0x0609)
KEM_EK_LEN = 1568
# X25519 points of small order, top bit masked (А-39.1)
LOW_ORDER = {bytes(32), bytes([1]) + bytes(31)} | {bytes.fromhex(x) for x in (
    'e0eb7a7c3b41b8ae1656e3faf19fc46ada098deb9c32b1fd866205165f49b800',
    '5f9c95bca3508c24b1d0b1559c83ef5b04445cc4581c8e86d8224eddd09f1157',
    'ecffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff7f',
    'edffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff7f',
    'eeffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff7f')}


def kem_addr_ok(ek, x):
    # §15.15 (А-39.1): ML-KEM-1024 modulus check (FIPS 203 §7.2) and no small-order X25519 key
    if len(ek) != KEM_EK_LEN:
        return False
    for i in range(0, 1536, 3):
        a = ek[i] | (ek[i + 1] & 0x0f) << 8
        b = ek[i + 1] >> 4 | ek[i + 2] << 4
        if a >= 3329 or b >= 3329:
            return False
    return bytes(x[:31]) + bytes([x[31] & 0x7f]) not in LOW_ORDER


def parse_cfg(gcbor):
    e = dec(gcbor)[7]
    assert set(e) == {0, 1, 2, 5, 6}, sorted(e)
    assert e[5] >= 1 and e[6] >= 1
    return {'t': e[0], 'kem': e[1], 'arb': [a[0] for a in e[2]], 'beacon_k': e[5], 'epoch_len': e[6]}


def epoch(cfg, h):
    return h // cfg['epoch_len']


def schema(t, body):
    if t == S.T_SEAL:
        need(set(body) in ({0, 1, 2, 3, 4, 5}, {0, 1, 2, 3, 4, 5, 9}), 'E_DECODE')
        S.schema(t, {k: v for k, v in body.items() if k != 9})
        if 9 in body:
            need(is_uint(body[9]), 'E_DECODE')
    elif t == T_VOTE:
        need(set(body) == {0, 1, 2, 3} and is_b32(body[0]) and is_uint(body[1]) and is_uint(body[2]) and is_b32(body[3]), 'E_DECODE')
    elif t == T_KEY:
        need(set(body) == {0, 1, 2, 3} and is_uint(body[0]) and is_uint(body[1]) and isinstance(body[2], bytes) and is_b32(body[3]), 'E_DECODE')
    elif t == T_ROT:
        need(set(body) == {0, 1, 2, 3} and is_b32(body[0]) and is_uint(body[1]) and is_uint(body[2]), 'E_DECODE')
        need(isinstance(body[3], list) and len(body[3]) == 2 and all(isinstance(x, bytes) for x in body[3]), 'E_DECODE')
    else:
        S.schema(t, body)


def piece_epoch(rec, seat):
    # §15.15: the seat's latest re-seal, else the older of the two seals' key epochs
    rot = rec.get(15, {})
    if seat in rot:
        return rot[seat][0]
    return min(s[4] if len(s) > 4 else 0 for s in rec[2])


def apply(st, g, cfg, h, t, author, body, mid):
    E = st.setdefault(13, {})
    cur = epoch(cfg, h)

    def seat_ok(seat):
        need(seat < g.n_val and g.validators[seat] == author, 'E_ESC_SEAT')
    if t == S.T_SEAL:
        need(body[1] in (1, 2), 'E_ESC_DEALER')
        need(9 in body, 'E_ESC_FORM')
        need(body[9] in (cur, cur - 1), 'E_EPOCH')
        S.esc_apply(st, g, cfg, h, t, author, {k: v for k, v in body.items() if k != 9}, mid)
        # the seal as the state keeps it carries its key epoch as a fifth element
        for w in st.get(15, {}).values():
            if w[2][0] == mid:
                w[2].append(body[9])
        rec = E.get(body[0])
        if rec is not None:
            for s in rec[2]:
                if s[0] == mid:
                    s.append(body[9])
        return
    if t == S.T_DISPUTE:
        S.esc_apply(st, g, cfg, h, t, author, body, mid)
        rec = E[body[0]]
        # А-39.2: the lottery's candidates are fixed at the dispute (no stake config here: not a party, not banned)
        cands = [i for i, a in enumerate(cfg['arb']) if a not in (rec[0], rec[1]) and a not in g.banned]
        rec[14] = [st[1] + cfg['beacon_k'], {}, None, cands]
        return
    if t in (S.T_ACK, S.T_REL, S.T_DONE):
        S.esc_apply(st, g, cfg, h, t, author, body, mid)
        return
    if t == T_VOTE:
        sh, seat, z, hz = body[0], body[1], body[2], body[3]
        need(sh in E, 'E_ESC_UNKNOWN')
        rec = E[sh]
        seat_ok(seat)
        need(rec[10] is None, 'E_ESC_DONE')
        need(14 in rec and rec[7] is None and rec[14][2] is None, 'E_ESC_STATE')
        need(z == rec[14][0], 'E_BEACON_Z')
        need(seat not in rec[14][1], 'E_ESC_DUP')
        rec[14][1][seat] = hz
        if sum(1 for x in rec[14][1].values() if x == hz) >= cfg['t']:
            rec[14][2] = [hz, h]
    elif t == T_KEY:
        seat, e, ek, x = body[0], body[1], body[2], body[3]
        seat_ok(seat)
        need(e == cur + 1, 'E_EPOCH')
        need(kem_addr_ok(ek, x), 'E_ESC_FORM')
        K = st.setdefault(16, {}).setdefault(seat, {})
        need(e not in K, 'E_ESC_DUP')
        K[e] = [ek, x]
    elif t == T_ROT:
        sh, seat, e, encs = body[0], body[1], body[2], body[3]
        need(sh in E, 'E_ESC_UNKNOWN')
        rec = E[sh]
        seat_ok(seat)
        need(rec[10] is None, 'E_ESC_DONE')
        need(seat in rec[3], 'E_ESC_NOT_ACKED')
        need(e == cur and e > piece_epoch(rec, seat), 'E_EPOCH')
        need(all(len(x) == S.PIECE_LEN for x in encs), 'E_ESC_FORM')
        rec.setdefault(15, {})[seat] = [e, mid]
    else:
        raise AssertionError('type %x not in this vector' % t)


def apply_msg(st, g, cfg, env_bytes):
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
        apply(work, g, cfg, st[0], t, author, body, mid)
    except Rej as r:
        return mid, r.code
    work[12][mid] = st[0]
    st.clear()
    st.update(work)
    return mid, 0


def hook(st, g, cfg, h):
    last = max(epoch(cfg, h) - 1, 0)
    W = st.get(15, {})
    for k in [k for k, w in W.items() if len(w[2]) > 4 and w[2][4] < last]:
        del W[k]
    for K in st.get(16, {}).values():
        old = [e for e in K if e <= last]
        if old:
            keep = max(old)
            for e in [e for e in K if e < keep]:
                del K[e]
    for k in sorted(st.get(13, {})):
        rec = st[13][k]
        if rec[6] is None or rec[7] is not None or rec[6][2] >= h:
            continue
        fixed = rec[14][2]
        if fixed is None or fixed[1] >= h:
            continue  # §15.14: the lottery waits for the beacon
        x = int.from_bytes(H('ZKF_EscArbLot_v2', fixed[0] + k)[:8], 'little')

        td = S.tied(st, k, (rec[0], rec[1]))  # А-79

        def ok(a, strict):
            return a not in (rec[0], rec[1]) and a not in g.banned and not (strict and a in td)
        # §15.14: walk the snapshot cyclically from x mod |cands|, then all arbiters from x mod n; first passing over
        # arbiters who dealt with a party (А-79)
        for strict, lst in ((True, rec[14][3]), (True, list(range(len(cfg['arb'])))),
                            (False, rec[14][3]), (False, list(range(len(cfg['arb']))))):
            pick = next((cfg['arb'][lst[(x + j) % len(lst)]] for j in range(len(lst))
                         if ok(cfg['arb'][lst[(x + j) % len(lst)]], strict)), None)
            if pick is not None:
                rec[7] = [pick, h]
                break


def state_root(st):
    s = {k: v for k, v in st.items() if k not in (13, 15, 16) or v}
    return H('ZKF_SliceRoot_v1', enc(s))


def rec_enc(rec):
    return enc({k: v for k, v in rec.items() if k != 15 or v})


def check_stf(path):
    v = json.load(open(path, encoding='utf-8'))
    gc = b(v['genesis'])
    g = R.Genesis(gc)
    assert g.chain_id.hex() == v['chain_id']
    cfg = parse_cfg(gc)
    st = R.genesis_state(g)
    prev = g.chain_id
    nmsg = nrej = drawn = 0
    for blk in v['blocks']:
        h = blk['height']
        assert b(blk['prev']) == prev
        assert R.begin_block(st, g, h, prev, blk['zc_tip'], [], [], prev) == 0
        before = sum(1 for r in st.get(13, {}).values() if r[7] is not None)
        hook(st, g, cfg, h)
        drawn += sum(1 for r in st.get(13, {}).values() if r[7] is not None) - before
        ids = []
        for m in blk['msgs']:
            mid, code = apply_msg(st, g, cfg, b(m['env']))
            want = 0 if m['result'] == 'ok' else m['result']
            assert code == want, (h, m['note'], hex(code), m['result'])
            assert mid.hex() == m['msg_id']
            if code == 0:
                ids.append(mid)
            else:
                nrej += 1
            nmsg += 1
        for k, want in blk['escrows'].items():
            assert rec_enc(st[13][b(k)]).hex() == want, 'EscrowRec %s h=%d' % (k[:8], h)
        assert enc(st.get(16, {})).hex() == blk['seat_keys'], 'seat_keys h=%d' % h
        assert len(st.get(15, {})) == blk['seal_wait'], 'seal_wait h=%d' % h
        sroot = state_root(st)
        assert sroot.hex() == blk['state_root'], 'state_root h=%d' % h
        hd = R.make_header(h, prev, st[1], [], [], ids, sroot)
        prev = R.block_hash(hd)
        assert prev.hex() == blk['block_hash'], 'block_hash h=%d' % h
    print(os.path.basename(path) + ': OK (%d blocks, %d messages, %d refusals, %d draw(s) from the Zcash beacon: codes, '
          'EscrowRec, seat keys, waiting seals, state_root, block_hash)' % (len(v['blocks']), nmsg, nrej, drawn))


if __name__ == '__main__':
    p = sys.argv[1] if len(sys.argv) > 1 else os.path.join(S.VEC, '50-governance', 'stf-07-escrow-beacon-epochs.json')
    check_stf(p)
