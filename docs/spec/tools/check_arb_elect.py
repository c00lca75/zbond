#!/usr/bin/env python3
"""Независимая проверка вектора stf-08-arb-elect-weights.json (§15.16, А-80…А-82): право голоса (deal_rep),
вес бюллетеня по формуле репутации (36 §1.1, data-structures §14.14) и правило победы. Написано по тексту
спецификации, без кода Rust."""
import json
import os
import sys

V = os.path.join(os.path.dirname(__file__), "..", "test-vectors", "50-governance", "stf-08-arb-elect-weights.json")


def log2_q16(x):
    assert x >= 1 << 16
    ip = x.bit_length() - 1 - 16
    x >>= ip
    y = ip << 16
    b = 1 << 15
    for _ in range(16):
        x = (x * x) >> 16
        if x >= 2 << 16:
            x >>= 1
            y += b
        b >>= 1
    return y


def deal_weight_milli(v, k, vref):
    r = ((v + vref) << 16) // vref
    r = min(r, (1 << 64) - 1)
    return min(4000, (log2_q16(r) * 1000) >> 16) // k


def completed(esc, who, at, min_zat):
    """(done_h, setup_hash, other, amount) of `who`'s completed escrows up to `at`, by (done_h, setup_hash)."""
    out = []
    for e in esc:
        if e["done_h"] is None or e["done_h"] > at:
            continue
        if min_zat is not None and (e["amount"] is None or e["amount"] < min_zat):
            continue
        if e["buyer"] == who:
            other = e["seller"]
        elif e["seller"] == who:
            other = e["buyer"]
        else:
            continue
        out.append((e["done_h"], bytes.fromhex(e["setup_hash"]), other, e["amount"]))
    return sorted(out)


def deal_rep(esc, who, at, min_zat):
    return len({o for _, _, o, _ in completed(esc, who, at, min_zat)})


def weight(esc, who, at, min_zat, vref, half):
    seen = {}
    milli = 0
    for dh, _, other, amount in completed(esc, who, at, min_zat):
        seen[other] = seen.get(other, 0) + 1
        w = deal_weight_milli(vref if amount is None else amount, seen[other], vref)
        n = (at - dh) // half
        milli += 0 if n >= 64 else w >> n
    return min(milli, 40000) // 100


def passed(y, n, quorum_points):
    return y >= 10 * quorum_points and 3 * y >= 2 * (y + n)


def main():
    v = json.load(open(V))
    # §14.14 vectors of the formula itself
    assert [log2_q16(x) for x in (65536, 98304, 131072, 1048576, 4294967295)] == [0, 38336, 65536, 262144, 1048575]
    assert [deal_weight_milli(a, k, 10_000_000) for a, k in ((1_000_000, 1), (100_000_000, 2), (10_000_000_000, 3))] == [137, 1729, 1333]
    bad = 0
    for q in v["queries"]:
        r = deal_rep(v["escrows"], q["who"], q["at"], q["min_zat"])
        w = weight(v["escrows"], q["who"], q["at"], q["min_zat"], v["v_ref"], v["half_life"])
        if (r, w) != (q["deal_rep"], q["weight"]):
            bad += 1
            print("MISMATCH", q, (r, w))
    for p in v["polls"]:
        if passed(p["yes"], p["no"], p["quorum_points"]) != p["passed"]:
            bad += 1
            print("MISMATCH poll", p)
    if bad:
        sys.exit(f"stf-08: {bad} mismatches")
    print(f"stf-08-arb-elect-weights: {len(v['queries'])} weights, {len(v['polls'])} tallies OK")


if __name__ == "__main__":
    main()
