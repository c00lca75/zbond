#!/usr/bin/env python3
"""Independent check of DC-1 v0.2 vectors (§9 Terms / AcceptTerms, §11 profile digest) with the Python standard library.

Rebuilds the canonical CBOR from the fields and recomputes the BLAKE2b hashes; signatures (ML-DSA-87) and the BLAKE3-based
card_id are checked by the Rust test `zbond-deal-chat/tests/typed_vectors.rs`.
Usage: python3 check_dc_typed.py [path to dc-typed.json]
"""
import json
import os
import sys

from gov_ref import H, enc, dec

HERE = os.path.dirname(os.path.abspath(__file__))
path = sys.argv[1] if len(sys.argv) > 1 else os.path.join(HERE, '..', 'test-vectors', '41-deal-chat', 'dc-typed.json')
v = json.load(open(path))
b = bytes.fromhex
chain_id, deal32 = b(v['chain_id']), b(v['deal32'])

for r in ('rev1', 'rev2'):
    t = v['terms'][r]
    terms = enc({0: 1, 1: deal32, 2: t['rev'], 3: b(t['prev']), 4: t['amount_zat'], 5: t['deadline'], 6: t['description']})
    assert terms.hex() == t['cbor'], r
    assert H('ZKF_DcTerms_v1', chain_id + terms).hex() == t['terms_hash'], r
    assert dec(terms)[6] == t['description']
assert v['terms']['rev2']['prev'] == v['terms']['rev1']['terms_hash']
for r, a in (('rev1', 'accept_rev1'), ('rev2', 'accept_rev2')):
    assert enc({0: 2, 1: deal32, 2: b(v['terms'][r]['terms_hash'])}).hex() == v['terms'][a]

p = v['profile']
ed, ml = b(p['ed_pk']), b(p['mldsa_pk'])
assert H('ZKF_Identity_v1', ed + ml).hex() == p['id']
p0 = enc({0: 1, 1: p['nick'], 2: b(p['id']), 3: ed, 4: ml, 5: p['created_at']})
assert H('ZKF_DcProfile_v1', chain_id + p0).hex() == p['p_msg']
rec = dec(b(p['record']))
assert sorted(rec) == list(range(7)) and rec[1] == p['nick'] and len(rec[6][0]) == 64 and len(rec[6][1]) == 4627
assert enc({k: rec[k] for k in range(6)}) == p0

for c in v['rep']['cases']:
    for j, part in enumerate(c['parts']):
        m = dec(b(part))
        assert m[0] == 1 and m[5] == j and m[4] == len(c['parts']) and m[3] == v['rep']['since']
        item = dec(m[6])
        anchor = dec(item[2])
        assert sorted(item) == [0, 1, 2] and sorted(anchor) == list(range(6))
print('dc-typed.json: terms, accept, profile digest and card shape OK')
