#!/usr/bin/env python3
"""Independent check of DC-1 §12 vectors (escrow over the deal chat, kind = 6) with the Python standard library.

Rebuilds every canonical CBOR body from its fields (the field table of §12.3), recomputes esc_id, link_deal,
dkg_transcript, pczt_hash and the PCZT chunks, and checks that each negative body breaks a §12.3 rule.
Usage: python3 check_dc_escrow.py [path to dc-escrow.json]
"""
import json
import os
import sys

from gov_ref import H, enc, dec

HERE = os.path.dirname(os.path.abspath(__file__))
path = sys.argv[1] if len(sys.argv) > 1 else os.path.join(HERE, '..', 'test-vectors', '41-deal-chat', 'dc-escrow.json')
v = json.load(open(path))
b = bytes.fromhex
chain_id, deal32 = b(v['chain_id']), b(v['deal32'])
i = v['invite']

inv = enc({0: 1, 1: b(i['deal32']), 2: b(i['terms_hash']), 3: i['amount_zat'], 4: i['fee_cap'], 5: i['birthday'],
           6: i['network'], 7: b(i['buyer_id']), 8: b(i['seller_id']), 9: b(i['arbiter_id']), 10: i['buyer_ua'],
           11: b(i['nonce'])})
eid = H('ZKF_DcEscInv_v1', chain_id + inv)
assert eid.hex() == v['esc_id']['value']
for s in (1, 2):
    assert H('ZKF_DcEscLink_v1', chain_id + deal32 + bytes([s])).hex() == v['link_deal']['seat%d' % s]
pk = [b(x) for x in v['dkg_transcript']['packages']]
tr = H('ZKF_DcEscDkg_v1', eid + b''.join(len(p).to_bytes(4, 'little') + p for p in pk))
assert tr.hex() == v['dkg_transcript']['value']

sh = b(v['setup_hash'])
pczt = bytes(j % 251 for j in range(v['pczt']['len']))
ph = H('ZKF_DcEscPczt_v1', pczt)
assert ph.hex() == v['pczt']['pczt_hash']
MAX_CHUNK = 12288
parts = [pczt[k:k + MAX_CHUNK] for k in range(0, len(pczt), MAX_CHUNK)]
assert [enc({0: 7, 1: sh, 2: ph, 3: j, 4: len(parts), 5: d}).hex() for j, d in enumerate(parts)] == v['pczt']['chunks']

want = [
    ('EscrowInvite', inv),
    ('EscrowJoin', enc({0: 2, 1: eid, 2: 2, 3: 'uregtest1sellerpayout'})),
    ('EscrowJoin', enc({0: 2, 1: eid, 2: 3, 3: bytes([0x33] * 32)})),
    ('DkgRound1', enc({0: 3, 1: eid, 2: 1, 3: pk[0]})),
    ('DkgRound2', enc({0: 4, 1: eid, 2: 1, 3: 2, 4: bytes([0xB2] * 48)})),
    ('EscrowSetupAck', enc({0: 5, 1: eid, 2: 2, 3: sh, 4: tr})),
    ('FundingNotice', enc({0: 6, 1: sh, 2: bytes([0xF1] * 32)})),
    ('OutcomeRequest', enc({0: 8, 1: sh, 2: 1, 3: ph, 4: 1})),
    ('OutcomeRequest', enc({0: 8, 1: sh, 2: 2, 3: ph, 4: 3, 5: bytes([0x99] * 64)})),
    ('Round1', enc({0: 9, 1: sh, 2: bytes([0x51] * 32), 3: 1, 4: [bytes([0xC1] * 69)]})),
    ('Round2', enc({0: 10, 1: sh, 2: bytes([0x51] * 32), 3: 2, 4: [bytes([0xC2] * 32)]})),
    ('ReleaseConfirm', enc({0: 11, 1: sh, 2: 1, 3: bytes([0xD0] * 32)})),
    ('Dispute', enc({0: 12, 1: sh, 2: 1, 3: 'not delivered'})),
    ('Ruling', enc({0: 13, 1: sh, 2: 2, 3: bytes([0x77] * 64)})),
    # D-85: seller collateral (optional key 12, only when > 0) and compensate = [3, damage]
    ('EscrowInvite', enc({**dec(inv), 12: 30_000_000})),
    ('OutcomeRequest', enc({0: 8, 1: sh, 2: [3, 200_000], 3: ph, 4: 3, 5: bytes([0x99] * 64)})),
    ('Ruling', enc({0: 13, 1: sh, 2: [3, 200_000], 3: bytes([0x77] * 64)})),
]
assert len(want) == len(v['bodies'])
for (name, body), got in zip(want, v['bodies']):
    assert got['name'] == name and got['cbor'] == body.hex(), name
    assert dec(body)[0] == got['type']

# negatives: each one breaks exactly the rule its name says (a minimal re-statement of §12.3)
MAX_ZAT = 21 * 10 ** 14
KEYS = {1: 12, 2: 4, 3: 4, 4: 5, 5: 5, 6: 3, 7: 6, 8: 5, 9: 5, 10: 5, 11: 4, 12: 4, 13: 4}


def refused(m):
    t = m.get(0)
    if t not in KEYS:
        return True
    keys = sorted(m)
    if keys != list(range(KEYS[t])) and not (t in (1, 8) and keys == list(range(KEYS[t] + 1))):
        return True
    if t == 1 and (m[6] not in ('regtest', 'test') or m[4] > m[3] or m[4] == 0
                   or (12 in m and not 0 < m[12] <= MAX_ZAT - m[3])):
        return True
    if t in (8, 11, 13) and isinstance(m[2], list):  # compensate: [3, 0 < damage <= MAX_ZAT], ruling only
        if not (len(m[2]) == 2 and m[2][0] == 3 and 0 < m[2][1] <= MAX_ZAT) or (t == 8 and m[4] != 3):
            return True
        m = {**m, 2: 2}
    if t == 2 and not ((m[2] == 2 and isinstance(m[3], str)) or (m[2] == 3 and isinstance(m[3], bytes) and len(m[3]) == 32)):
        return True
    if t == 4 and m[2] == m[3]:
        return True
    if t in (11, 13) and m[2] not in (1, 2):
        return True
    if t == 8 and (m[2] not in (1, 2) or (m[4] == 3) != (5 in m)):
        return True
    if t == 7 and not (1 <= m[4] <= 64 and m[3] < m[4]):
        return True
    if t in (9, 10) and not m[4]:
        return True
    if t == 12 and m[2] not in (1, 2):
        return True
    return False


assert not any(refused(dec(b(x['cbor']))) for x in v['bodies'])
for n in v['negatives']:
    assert n['error'] == 0x0D1C and refused(dec(b(n['cbor']))), n['why']
print('dc-escrow.json: %d bodies, naming hashes, %d chunks, %d negatives OK'
      % (len(v['bodies']), len(v['pczt']['chunks']), len(v['negatives'])))
