#!/usr/bin/env python3
"""GetLightdInfo against a plaintext lightwalletd, printed as JSON.

Usage: lwd-info.py [host:port]   (default 127.0.0.1:9067)

Decodes the LightdInfo protobuf by hand (no generated stubs): field numbers
from lightwallet-protocol service.proto.
"""
import json
import sys

import grpc

FIELDS = {
    1: "version", 2: "vendor", 3: "taddrSupport", 4: "chainName",
    5: "saplingActivationHeight", 6: "consensusBranchId", 7: "blockHeight",
    8: "gitCommit", 9: "branch", 10: "buildDate", 11: "buildUser",
    12: "estimatedHeight", 13: "zcashdBuild", 14: "zcashdSubversion",
    15: "donationAddress", 16: "upgradeName", 17: "upgradeHeight",
    18: "lightwalletProtocolVersion",
}


def varint(b, i):
    v = s = 0
    while True:
        c = b[i]
        i += 1
        v |= (c & 0x7F) << s
        s += 7
        if c < 0x80:
            return v, i


def decode(b):
    out, i = {}, 0
    while i < len(b):
        key, i = varint(b, i)
        fn, wt = key >> 3, key & 7
        name = FIELDS.get(fn, f"field{fn}")
        if wt == 0:
            out[name], i = varint(b, i)
        elif wt == 2:
            n, i = varint(b, i)
            raw = b[i:i + n]
            i += n
            try:
                out[name] = raw.decode()
            except UnicodeDecodeError:
                out[name] = raw.hex()
        elif wt == 1:
            out[name] = b[i:i + 8].hex()
            i += 8
        elif wt == 5:
            out[name] = b[i:i + 4].hex()
            i += 4
        else:
            break
    return out


def main():
    target = sys.argv[1] if len(sys.argv) > 1 else "127.0.0.1:9067"
    ch = grpc.insecure_channel(target, options=[("grpc.enable_http_proxy", 0)])
    f = ch.unary_unary(
        "/cash.z.wallet.sdk.rpc.CompactTxStreamer/GetLightdInfo",
        request_serializer=lambda x: x,
        response_deserializer=lambda x: x,
    )
    print(json.dumps(decode(f(b"", timeout=15)), indent=1))


if __name__ == "__main__":
    main()
