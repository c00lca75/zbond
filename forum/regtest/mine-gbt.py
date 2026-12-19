#!/usr/bin/env python3
"""Mine regtest blocks via getblocktemplate + submitblock (no `generate`).

Usage: mine-gbt.py N [rpc_url]     (default http://127.0.0.1:18232)

Why: zebrad's `generate`/`generatetoaddress` put a RANDOM 512-byte memo into a
shielded coinbase output (to make coinbase txs unique). A random memo is not
valid UTF-8 text, and zingo-cli 0.5.0 (pepper-sync 0.7.0) stops syncing with
"scan error: invalid memo bytes" when such an output belongs to its wallet.
getblocktemplate uses the configured `mining.miner_address` and
`mining.miner_memo` as is, so the coinbase memo is the configured text.

Regtest has PoW disabled, so the Equihash solution is all zeros (as Zebra's own
proposal blocks). Header layout: Zcash protocol spec §7.6.
"""
import json
import sys
import time
import urllib.request


def rpc(url, method, params=None):
    body = json.dumps({"jsonrpc": "2.0", "id": 1, "method": method, "params": params or []}).encode()
    req = urllib.request.Request(url, body, {"content-type": "application/json"})
    opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
    r = json.load(opener.open(req, timeout=600))
    if r.get("error"):
        raise SystemExit(f"rpc {method} error: {r['error']}")
    return r["result"]


def compact_size(n):
    if n < 0xFD:
        return bytes([n])
    if n <= 0xFFFF:
        return b"\xfd" + n.to_bytes(2, "little")
    if n <= 0xFFFFFFFF:
        return b"\xfe" + n.to_bytes(4, "little")
    return b"\xff" + n.to_bytes(8, "little")


def block_from_template(t):
    roots = t["defaultroots"]
    header = (
        t["version"].to_bytes(4, "little")
        + bytes.fromhex(t["previousblockhash"])[::-1]
        + bytes.fromhex(roots["merkleroot"])[::-1]
        + bytes.fromhex(roots["blockcommitmentshash"])[::-1]
        + t["curtime"].to_bytes(4, "little")
        + int(t["bits"], 16).to_bytes(4, "little")
        + bytes(32)  # nonce
        + compact_size(1344) + bytes(1344)  # null Equihash solution (PoW disabled)
    )
    txs = [t["coinbasetxn"]["data"]] + [x["data"] for x in t["transactions"]]
    return header + compact_size(len(txs)) + b"".join(bytes.fromhex(x) for x in txs)


def fresh_template(url, wait=30.0):
    """A template that includes every tx now in the mempool.

    Zebra precomputes templates in the background, so one fetched right after a
    tx entered the mempool can still be the older template without it.
    """
    want = set(rpc(url, "getrawmempool"))
    deadline = time.monotonic() + wait
    while True:
        t = rpc(url, "getblocktemplate", [])
        have = {x["hash"] for x in t["transactions"]}
        if want <= have or time.monotonic() > deadline:
            if not want <= have:
                print(f"warning: template lacks mempool txs {sorted(want - have)}", file=sys.stderr)
            return t
        time.sleep(0.5)


def main():
    n = int(sys.argv[1]) if len(sys.argv) > 1 else 1
    url = sys.argv[2] if len(sys.argv) > 2 else "http://127.0.0.1:18232"
    for _ in range(n):
        t = fresh_template(url)
        res = rpc(url, "submitblock", [block_from_template(t).hex()])
        if res not in (None, "duplicate"):
            raise SystemExit(f"submitblock at height {t['height']}: {res}")
    print(f"height={rpc(url, 'getblockcount')}")


if __name__ == "__main__":
    main()
