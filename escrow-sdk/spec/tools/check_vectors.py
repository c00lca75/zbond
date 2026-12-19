#!/usr/bin/env python3
"""EP-1: вторая, независимая реализация для тест-векторов `spec/test-vectors/*.json`.

Чистый Python 3 (только стандартная библиотека). Не использует ни строчки Rust-кода: всё пересчитывается
по первоисточникам.
  * Pallas, RedPallas, GroupHash^P — спецификация Zcash v2026.9.1 (docs/reference/zcash-spec/*.txt):
    §5.4.9.6 (кривая, repr_P/abst_P), §5.4.9.8 (GroupHash^P: hash_to_field XMD:BLAKE2b, SSWU, iso_map),
    §5.4.7 (RedPallas: H*, Validate, RandomizePublic), §5.4.1.2 (BLAKE2b).
  * Адаптор, FROST 2 из 2, оракул — уравнения в doc-комментариях `zbond-escrow-adaptor` (adaptor.rs, frost2.rs,
    oracle.rs) и SECURITY.md §3.
  * Сетка — docs/functional/b-deals-escrow.md §2.2–2.3 (формулы), индексы — DS §14.9,
    неоднозначности — crates/zbond-escrow-grid/NOTES.md.
  * log2_q16 — docs/spec/data-structures.md §14.14.

Запуск:  python3 -I check_vectors.py [DIR]      (DIR по умолчанию ../test-vectors относительно скрипта)
Код возврата 0 — все проверки прошли; 1 — есть расхождения (печатаются).
"""

from __future__ import annotations

import hashlib
import json
import math
import os
import sys

# ---------------------------------------------------------------- поле и группа Pallas (§5.4.9.6)
P = 0x40000000000000000000000000000000224698FC094CF91B992D30ED00000001  # q_P: поле координат
Q = 0x40000000000000000000000000000000224698FC0994A8DD8C46EB2100000001  # r_P = q_V: порядок группы
B = 5
O = None  # нейтральный элемент


def inv(a: int, m: int) -> int:
    return pow(a, -1, m)


def is_square(a: int, m: int = P) -> bool:
    a %= m
    return a == 0 or pow(a, (m - 1) // 2, m) == 1


def sqrt_mod(a: int, m: int = P):
    """Tonelli–Shanks; None, если корня нет (спецификация: не предполагать, что корень существует)."""
    a %= m
    if a == 0:
        return 0
    if not is_square(a, m):
        return None
    s, t = 0, m - 1
    while t % 2 == 0:
        s, t = s + 1, t // 2
    z = 2
    while is_square(z, m):
        z += 1
    mm, c, tt, r = s, pow(z, t, m), pow(a, t, m), pow(a, (t + 1) // 2, m)
    while tt != 1:
        i, t2 = 0, tt
        while t2 != 1:
            t2, i = t2 * t2 % m, i + 1
        b = pow(c, 1 << (mm - i - 1), m)
        mm, c, tt, r = i, b * b % m, tt * b * b % m, r * b % m
    assert r * r % m == a
    return r


def on_curve(pt, a=0, b=B) -> bool:
    if pt is O:
        return True
    x, y = pt
    return (y * y - (x * x * x + a * x + b)) % P == 0


def add(p1, p2, a=0):
    """Сложение в аффинных координатах на y² = x³ + a·x + b над F_p."""
    if p1 is O:
        return p2
    if p2 is O:
        return p1
    x1, y1 = p1
    x2, y2 = p2
    if x1 == x2:
        if (y1 + y2) % P == 0:
            return O
        lam = (3 * x1 * x1 + a) * inv(2 * y1, P) % P
    else:
        lam = (y2 - y1) * inv(x2 - x1, P) % P
    x3 = (lam * lam - x1 - x2) % P
    return (x3, (lam * (x1 - x3) - y1) % P)


def neg(pt):
    return O if pt is O else (pt[0], (-pt[1]) % P)


def mul(k: int, pt):
    k %= Q
    acc = O
    while k:
        if k & 1:
            acc = add(acc, pt)
        pt = add(pt, pt)
        k >>= 1
    return acc


def mul_noreduce(k: int, pt):
    acc = O
    while k:
        if k & 1:
            acc = add(acc, pt)
        pt = add(pt, pt)
        k >>= 1
    return acc


def repr_p(pt) -> bytes:
    """repr_P (§5.4.9.6): I2LEBSP_256(x + 2^255·ỹ), O → 0."""
    if pt is O:
        return bytes(32)
    x, y = pt
    return (x + ((y & 1) << 255)).to_bytes(32, "little")


BOT = "BOT"  # ⊥


def abst_p(b: bytes):
    """abst_P (§5.4.9.6, p.113), дословно по шагам спецификации."""
    assert len(b) == 32
    n = int.from_bytes(b, "little")
    x, ytil = n & ((1 << 255) - 1), n >> 255
    if x >= P:
        return BOT
    y = sqrt_mod(x * x * x + B)
    if x == 0 and ytil == 0:
        return O
    if y is None:
        return BOT
    return (x, y) if y % 2 == ytil else (x, P - y)


def dec_point(h: str):
    """Каноническое декодирование: abst_P ≠ ⊥ и repr_P(abst_P(b)) = b (ZIP-216)."""
    b = bytes.fromhex(h)
    pt = abst_p(b)
    if pt is BOT or repr_p(pt) != b:
        return BOT
    return pt


def enc(pt) -> str:
    return repr_p(pt).hex()


def sc_enc(s: int) -> str:
    return (s % Q).to_bytes(32, "little").hex()


def sc_dec(h: str) -> int:
    v = int.from_bytes(bytes.fromhex(h), "little")
    assert v < Q, "non-canonical scalar in vector"
    return v


def wide(b: bytes) -> int:
    return int.from_bytes(b, "little") % Q


# ---------------------------------------------------------------- BLAKE2b и H* (§5.4.1.2, §5.4.7)
def blake2b_512(person: bytes, data: bytes) -> bytes:
    return hashlib.blake2b(data, digest_size=64, person=person).digest()


def hstar(person: bytes, *parts: bytes) -> int:
    return int.from_bytes(blake2b_512(person, b"".join(parts)), "little") % Q


PERS_H = b"Zcash_RedPallasH"
PERS_NONCE = b"ZKF_EP1_AdaNonce"
PERS_RHO = b"ZKF_EP1_AdaptRho"
PERS_ALPHA = b"ZKF_EP1_AlphaRnd"
PERS_ORACLE = b"ZKF_EP1_OracleCh"
PERS_MU = b"ZKF_EP1_OracleMu"
ORACLE_DOMAIN = b"ZBOND EP-1 oracle"

# ---------------------------------------------------------------- GroupHash^P (§5.4.9.8)
A_ISO = 0x18354A2EB0EA8C9C49BE2D7258370742B74134581A27A59F92BB4B0B657A014B
B_ISO = 1265
Z_ISO = (-13) % P
C_ISO = [
    None,  # 1-индексация как в спецификации
    0x0E38E38E38E38E38E38E38E38E38E38E4081775473D8375B775F6034AAAAAAAB,
    0x3509AFD51872D88E267C7FFA51CF412A0F93B82EE4B994958CF863B02814FB76,
    0x17329B9EC525375398C7D7AC3D98FD13380AF066CFEB6D690EB64FAEF37EA4F7,
    0x1C71C71C71C71C71C71C71C71C71C71C8102EEA8E7B06EB6EEBEC06955555580,
    0x1D572E7DDC099CFF5A607FCCE0494A799C434AC1C96B6980C47F2AB668BCD71F,
    0x325669BECAECD5D11D13BF2A7F22B105B4ABF9FB9A1FC81C2AA3AF1EAE5B6604,
    0x1A12F684BDA12F684BDA12F684BDA12F7642B01AD461BAD25AD985B5E38E38E4,
    0x1A84D7EA8C396C47133E3FFD28E7A09507C9DC17725CCA4AC67C31D8140A7DBB,
    0x3FB98FF0D2DDCADD303216CCE1DB9FF11765E924F745937802E2BE87D225B234,
    0x025ED097B425ED097B425ED097B425ED0AC03E8E134EB3E493E53AB371C71C4F,
    0x0C02C5BCCA0E6B7F0790BFB3506DEFB65941A3A4A97AA1B35A28279B1D1B42AE,
    0x17033D3C60C68173573B3D7F7D681310D976BBFABBC5661D4D90AB820B12320A,
    0x40000000000000000000000000000000224698FC094CF91B992D30ECFFFFFDE5,
]


def hash_to_field(msg: bytes, dst: bytes):
    dst_p = dst + bytes([len(dst)])
    z16 = bytes(16)
    b0 = blake2b_512(z16, bytes(128) + msg + bytes([0, 128]) + bytes([0]) + dst_p)
    b1 = blake2b_512(z16, b0 + bytes([1]) + dst_p)
    b2 = blake2b_512(z16, bytes(x ^ y for x, y in zip(b0, b1)) + bytes([2]) + dst_p)
    return int.from_bytes(b1, "big") % P, int.from_bytes(b2, "big") % P


def map_to_curve_sswu(u: int):
    """Simplified SWU на iso-Pallas (аффинно; эквивалентно проективной записи §5.4.9.8)."""
    zuu = Z_ISO * u * u % P
    ta = (zuu * zuu + zuu) % P
    x1num = B_ISO * (ta + 1) % P
    xdiv = A_ISO * (Z_ISO if ta == 0 else (-ta) % P) % P
    x1 = x1num * inv(xdiv, P) % P
    gx1 = (x1**3 + A_ISO * x1 + B_ISO) % P
    if is_square(gx1):
        x, y = x1, sqrt_mod(gx1)
    else:
        x = zuu * x1 % P
        y = sqrt_mod((x**3 + A_ISO * x + B_ISO) % P)
    if u % 2 != y % 2:
        y = P - y
    pt = (x, y)
    assert on_curve(pt, A_ISO, B_ISO)
    return pt


def iso_map(pt):
    if pt is O:
        return O
    x, y = pt
    c = C_ISO
    xn = (c[1] * x**3 + c[2] * x**2 + c[3] * x + c[4]) % P
    xd = (x**2 + c[5] * x + c[6]) % P
    yn = (c[7] * x**3 + c[8] * x**2 + c[9] * x + c[10]) * y % P
    yd = (x**3 + c[11] * x**2 + c[12] * x + c[13]) % P
    return (xn * inv(xd, P) % P, yn * inv(yd, P) % P)


def group_hash_p(d: bytes, m: bytes):
    dst = d + b"-" + b"pallas" + b"_XMD:BLAKE2b_SSWU_RO_"
    assert len(dst) <= 255
    u0, u1 = hash_to_field(m, dst)
    return iso_map(add(map_to_curve_sswu(u0), map_to_curve_sswu(u1), A_ISO))


G = group_hash_p(b"z.cash:Orchard", b"G")  # 𝒢^Orchard (§5.4.7.1)


def mul_g(k: int):
    return mul(k, G)


# ---------------------------------------------------------------- RedPallas (§5.4.7) и адаптор
def challenge(r_enc: bytes, vk_enc: bytes, msg: bytes) -> int:
    return hstar(PERS_H, r_enc, vk_enc, msg)


def redpallas_validate(vk, msg: bytes, sig: bytes) -> str:
    """§5.4.7 Validate (h_G = 1): R = abst_P(R̲) ≠ ⊥, S < r_P, [S]G = R + [c]vk."""
    r_enc, s_enc = sig[:32], sig[32:]
    r = abst_p(r_enc)
    s = int.from_bytes(s_enc, "little")
    if r is BOT or s >= Q:
        return "InvalidSignature"
    c = challenge(r_enc, repr_p(vk), msg)
    return "ok" if mul_g(s) == add(r, mul(c, vk)) else "InvalidSignature"


def pre_verify(rk, msg: bytes, t_pt, presig: bytes) -> str:
    """adaptor.rs: T ≠ O, R' канонична и ≠ O, [ŝ]G = (R' − T) + [c]rk."""
    if t_pt is O:
        return "IdentityPoint"
    rp = abst_p(presig[:32])
    if rp is BOT or repr_p(rp) != presig[:32]:
        return "InvalidPoint"
    if rp is O:
        return "IdentityPoint"
    s = int.from_bytes(presig[32:], "little")
    if s >= Q:
        return "InvalidScalar"
    c = challenge(presig[:32], repr_p(rk), msg)
    return (
        "ok"
        if mul_g(s) == add(add(rp, neg(t_pt)), mul(c, rk))
        else "InvalidPreSignature"
    )


def presig_from_bytes(b: bytes) -> str:
    rp = abst_p(b[:32])
    if rp is BOT or repr_p(rp) != b[:32]:
        return "InvalidPoint"
    if rp is O:
        return "IdentityPoint"
    return "ok" if int.from_bytes(b[32:], "little") < Q else "InvalidScalar"


# ---------------------------------------------------------------- учёт проверок
class Report:
    def __init__(self):
        self.ok = 0
        self.fail = []
        self.notes = []
        self.section = ""

    def eq(self, what, got, want):
        if got == want:
            self.ok += 1
        else:
            self.fail.append(
                f"[{self.section}] {what}: python={got!r} vectors={want!r}"
            )

    def true(self, what, cond):
        self.eq(what, bool(cond), True)

    def note(self, s):
        self.notes.append(f"[{self.section}] {s}")


R = Report()


def h2b(h: str) -> bytes:
    return bytes.fromhex(h)


# ---------------------------------------------------------------- curve.json
def check_curve(v):
    R.section = "curve"
    g = v["generator"]
    R.eq("GroupHash^P(z.cash:Orchard, G)", enc(G), g["encoding"])
    R.eq("G.x", G[0].to_bytes(32, "little").hex(), g["x_le"])
    R.eq("G.y", G[1].to_bytes(32, "little").hex(), g["y_le"])
    R.true("G on curve", on_curve(G))
    R.true("[r_P]G = O (prime order)", mul_noreduce(Q, G) is O)
    R.eq("H* personalization", v["hstar"]["personalization"], PERS_H.decode())
    for h in v["hstar"]["vectors"]:
        d = blake2b_512(PERS_H, h2b(h["input"]))
        R.eq(f"BLAKE2b-512 {h['name']}", d.hex(), h["blake2b_512"])
        R.eq(f"H* {h['name']}", sc_enc(int.from_bytes(d, "little") % Q), h["hstar"])
    for r in v["randomize"]:
        ask, alpha = sc_dec(r["ask"]), sc_dec(r["alpha"])
        ak = mul_g(ask)
        R.eq(f"ak #{r['id']}", enc(ak), r["ak"])
        R.eq(f"rk = ak + [α]G #{r['id']}", enc(add(ak, mul_g(alpha))), r["rk"])
        R.eq(f"rk = [ask + α]G #{r['id']}", enc(mul_g(ask + alpha)), r["rk"])
    for c in v["point_encoding"]:
        pt = dec_point(c["encoding"])
        R.eq(f"abst_P valid: {c['name']}", pt is not BOT, c["valid"])
        R.eq(f"abst_P identity: {c['name']}", pt is O, c["identity"])


# ---------------------------------------------------------------- adaptor-single.json
def check_adaptor(v):
    R.section = "adaptor-single"
    vecs = v["vectors"]
    R.eq("count", len(vecs), 10)
    for x in vecs:
        i = x["id"]
        ask, alpha, t = sc_dec(x["ask"]), sc_dec(x["alpha"]), sc_dec(x["t"])
        msg = h2b(x["msg"])
        ak = mul_g(ask)
        rk = add(ak, mul_g(alpha))
        tp = mul_g(t)
        R.eq(f"#{i} ak", enc(ak), x["ak"])
        R.eq(f"#{i} rk", enc(rk), x["rk"])
        R.eq(f"#{i} T", enc(tp), x["T"])
        rnd = h2b(x["randomness"])
        R.eq(f"#{i} randomness 80 bytes", len(rnd), 80)
        r = hstar(PERS_NONCE, rnd, repr_p(rk), repr_p(tp), msg)
        R.eq(f"#{i} r", sc_enc(r), x["r"])
        big_r = mul_g(r)
        R.eq(f"#{i} R", enc(big_r), x["R"])
        rp = add(big_r, tp)
        R.eq(f"#{i} R'", enc(rp), x["R_prime"])
        c = challenge(repr_p(rp), repr_p(rk), msg)
        R.eq(f"#{i} c", sc_enc(c), x["c"])
        s_hat = (r + c * (ask + alpha)) % Q
        R.eq(f"#{i} ŝ", sc_enc(s_hat), x["s_hat"])
        presig = repr_p(rp) + s_hat.to_bytes(32, "little")
        R.eq(f"#{i} presig", presig.hex(), x["presig"])
        R.eq(
            f"#{i} pre_verify",
            pre_verify(rk, msg, tp, presig),
            x["checks"]["pre_verify"],
        )
        R.eq(
            f"#{i} presig is not a signature",
            redpallas_validate(rk, msg, presig) != "ok",
            x["checks"]["presig_as_signature_rejected"],
        )
        sig = repr_p(rp) + ((s_hat + t) % Q).to_bytes(32, "little")
        R.eq(f"#{i} sig", sig.hex(), x["sig"])
        R.eq(
            f"#{i} RedPallas Validate",
            redpallas_validate(rk, msg, sig),
            x["checks"]["reddsa_verify"],
        )
        R.eq(
            f"#{i} sig not valid under ak",
            redpallas_validate(ak, msg, sig),
            "InvalidSignature",
        )
        ex = (
            int.from_bytes(h2b(x["sig"])[32:], "little")
            - int.from_bytes(h2b(x["presig"])[32:], "little")
        ) % Q
        R.eq(f"#{i} extract", sc_enc(ex), x["extract"])
        R.eq(f"#{i} extract = t", ex, t)
    for n in v["negative"]:
        b = vecs[n["base"]]
        rk, tp, msg = dec_point(b["rk"]), dec_point(b["T"]), h2b(b["msg"])
        presig, sig = h2b(b["presig"]), h2b(b["sig"])
        e = n["expected"]
        k = n["kind"]
        if k == "wrong_t":
            t2 = sc_dec(n["t"])
            R.eq(
                "wrong_t adapt_checked",
                "ok" if mul_g(t2) == tp else "AdaptorSecretMismatch",
                e["adapt_checked"],
            )
            bad = presig[:32] + (
                (int.from_bytes(presig[32:], "little") + t2) % Q
            ).to_bytes(32, "little")
            R.eq("wrong_t adapted sig", bad.hex(), n["adapted_sig"])
            R.eq("wrong_t verify", redpallas_validate(rk, msg, bad), e["verify"])
            R.eq("wrong_t reddsa", redpallas_validate(rk, msg, bad), e["reddsa_verify"])
        elif k == "msg_swap":
            m2 = h2b(n["msg"])
            R.true("msg_swap msg differs", m2 != msg)
            R.eq("msg_swap pre_verify", pre_verify(rk, m2, tp, presig), e["pre_verify"])
            R.eq("msg_swap verify", redpallas_validate(rk, m2, sig), e["verify"])
            R.eq("msg_swap reddsa", redpallas_validate(rk, m2, sig), e["reddsa_verify"])
        elif k == "rk_swap":
            rk2 = dec_point(n["rk"])
            R.eq("rk_swap rk' = rk + G", enc(add(rk, G)), n["rk"])
            R.eq(
                "rk_swap pre_verify", pre_verify(rk2, msg, tp, presig), e["pre_verify"]
            )
            R.eq("rk_swap verify", redpallas_validate(rk2, msg, sig), e["verify"])
            R.eq(
                "rk_swap reddsa", redpallas_validate(rk2, msg, sig), e["reddsa_verify"]
            )
        elif k == "T_swap":
            t2 = dec_point(n["T"])
            R.eq("T_swap T' = T + G", enc(add(tp, G)), n["T"])
            R.eq("T_swap pre_verify", pre_verify(rk, msg, t2, presig), e["pre_verify"])
        elif k == "noncanonical_R":
            pb, sb = h2b(n["presig"]), h2b(n["sig"])
            xa = int.from_bytes(pb[:32], "little") & ((1 << 255) - 1)
            xo = int.from_bytes(presig[:32], "little") & ((1 << 255) - 1)
            R.true(
                "noncanonical alias x' = x + p",
                xa == xo + P and pb[31] >> 7 == presig[31] >> 7,
            )
            R.eq(
                "noncanonical presig_from_bytes",
                presig_from_bytes(pb),
                e["presig_from_bytes"],
            )
            R.eq(
                "noncanonical pre_verify", pre_verify(rk, msg, tp, pb), e["pre_verify"]
            )
            R.eq("noncanonical verify", redpallas_validate(rk, msg, sb), e["verify"])
            R.eq(
                "noncanonical reddsa",
                redpallas_validate(rk, msg, sb),
                e["reddsa_verify"],
            )
            # Без проверки канонической кодировки уравнение бы сошлось — ровно то, от чего защищает ZIP-216.
            s = int.from_bytes(sb[32:], "little")
            c_alias = challenge(pb[:32], repr_p(rk), msg)
            R.true(
                "noncanonical: equation with c over alias bytes does not hold",
                mul_g(s) != add(abst_p(presig[:32]), mul(c_alias, rk)),
            )
        else:
            R.fail.append(f"[adaptor-single] unknown negative kind {k}")
    R.eq("negative count", len(v["negative"]), 5)


# ---------------------------------------------------------------- frost2-adaptor.json
def check_frost(v):
    R.section = "frost2-adaptor"
    k = v["key"]
    s1, s2 = sc_dec(k["s1"]), sc_dec(k["s2"])
    y1, y2 = mul_g(s1), mul_g(s2)
    R.eq("Y1", enc(y1), k["Y1"])
    R.eq("Y2", enc(y2), k["Y2"])
    ids = [1, 2]
    R.eq("identifiers", [i.to_bytes(32, "little").hex() for i in ids], k["identifiers"])
    lam = {
        1: 2 * inv(2 - 1, Q) % Q,
        2: 1 * inv(1 - 2, Q) % Q,
    }  # λ_i = Π_{j≠i} x_j/(x_j − x_i)
    R.eq("λ1", sc_enc(lam[1]), k["lambda1"])
    R.eq("λ2", sc_enc(lam[2]), k["lambda2"])
    ak = add(mul(lam[1], y1), mul(lam[2], y2))
    R.eq("ak = λ1·Y1 + λ2·Y2", enc(ak), k["ak"])
    a0, a1 = sc_dec(k["a0"]), sc_dec(k["a1"])
    R.eq("ak = [a0]G", enc(mul_g(a0)), k["ak"])
    R.true("s1 = f(1), s2 = f(2)", (a0 + a1) % Q == s1 and (a0 + 2 * a1) % Q == s2)
    R.eq("ỹ(ak) = 0 (Orchard ak, §4.2.3)", repr_p(ak)[31] >> 7, 0)
    share = {1: s1, 2: s2}
    yv = {1: y1, 2: y2}
    R.eq("session count", len(v["sessions"]), 5)
    for x in v["sessions"]:
        j = x["id"]
        msg, t = h2b(x["msg"]), sc_dec(x["t"])
        tp = mul_g(t)
        R.eq(f"#{j} T", enc(tp), x["T"])
        parties = {1: x["party1"], 2: x["party2"]}
        d, e, D, E, seed = {}, {}, {}, {}, {}
        for i, pj in parties.items():
            rnd = h2b(pj["randomness"])
            R.eq(f"#{j}.{i} randomness 160 bytes", len(rnd), 160)
            d[i], e[i], seed[i] = wide(rnd[:64]), wide(rnd[64:128]), rnd[128:]
            D[i], E[i] = mul_g(d[i]), mul_g(e[i])
            R.eq(f"#{j}.{i} d", sc_enc(d[i]), pj["d"])
            R.eq(f"#{j}.{i} e", sc_enc(e[i]), pj["e"])
            R.eq(f"#{j}.{i} D", enc(D[i]), pj["D"])
            R.eq(f"#{j}.{i} E", enc(E[i]), pj["E"])
            R.eq(f"#{j}.{i} seed", seed[i].hex(), pj["randomizer_seed"])
            R.eq(f"#{j}.{i} id", i.to_bytes(32, "little").hex(), pj["identifier"])
        idb = {i: i.to_bytes(32, "little") for i in ids}
        alpha = hstar(
            PERS_ALPHA,
            repr_p(ak),
            *[idb[i] + seed[i] + repr_p(D[i]) + repr_p(E[i]) for i in ids],
        )
        R.eq(f"#{j} α", sc_enc(alpha), x["alpha"])
        rk = add(ak, mul_g(alpha))
        R.eq(f"#{j} rk", enc(rk), x["rk"])
        lst = b"".join(idb[i] + repr_p(D[i]) + repr_p(E[i]) for i in ids)
        R.eq(f"#{j} L", lst.hex(), x["binding_list"])
        rho = {
            i: hstar(PERS_RHO, repr_p(rk), repr_p(tp), msg, lst, idb[i]) for i in ids
        }
        big_r = O
        for i in ids:
            R.eq(f"#{j}.{i} ρ", sc_enc(rho[i]), parties[i]["rho"])
            big_r = add(big_r, add(D[i], mul(rho[i], E[i])))
        R.eq(f"#{j} R", enc(big_r), x["R"])
        rp = add(big_r, tp)
        R.eq(f"#{j} R'", enc(rp), x["R_prime"])
        c = challenge(repr_p(rp), repr_p(rk), msg)
        R.eq(f"#{j} c", sc_enc(c), x["c"])
        z = {}
        for i in ids:
            z[i] = (d[i] + e[i] * rho[i] + lam[i] * share[i] * c) % Q
            R.eq(f"#{j}.{i} z", sc_enc(z[i]), parties[i]["z"])
            ok = mul_g(z[i]) == add(
                add(D[i], mul(rho[i], E[i])), mul(c * lam[i], yv[i])
            )
            R.eq(
                f"#{j}.{i} share check",
                "ok" if ok else "bad",
                x["checks"]["share_verify"],
            )
        s_hat = (z[1] + z[2] + c * alpha) % Q
        R.eq(f"#{j} ŝ", sc_enc(s_hat), x["s_hat"])
        presig = repr_p(rp) + s_hat.to_bytes(32, "little")
        R.eq(f"#{j} presig", presig.hex(), x["presig"])
        R.eq(
            f"#{j} pre_verify",
            pre_verify(rk, msg, tp, presig),
            x["checks"]["pre_verify"],
        )
        sig = repr_p(rp) + ((s_hat + t) % Q).to_bytes(32, "little")
        R.eq(f"#{j} sig", sig.hex(), x["sig"])
        R.eq(
            f"#{j} RedPallas Validate (= reddsa verify flag)",
            redpallas_validate(rk, msg, sig),
            x["checks"]["reddsa_verify"],
        )
        ex = (
            int.from_bytes(h2b(x["sig"])[32:], "little")
            - int.from_bytes(h2b(x["presig"])[32:], "little")
        ) % Q
        R.eq(f"#{j} extract = S − ŝ", sc_enc(ex), x["extract"])
        R.eq(f"#{j} extract = t", ex, t)


# ---------------------------------------------------------------- oracle.json
def ds_outcome(i: int, max_level: int):
    """DS §14.9: 55·L + 5·xi + di; release = 55·(max_level+1); default = +1."""
    n = 55 * (max_level + 1)
    if i == n:
        return {"kind": "release"}
    if i == n + 1:
        return {"kind": "default"}
    return {"kind": "ruling", "xi": (i % 55) // 5, "di": i % 5, "level": i // 55}


def oracle_c(deal_id: bytes, version: int, grid_v: int, i: int, r_o, p_o) -> int:
    return hstar(
        PERS_ORACLE,
        bytes([len(ORACLE_DOMAIN)]),
        ORACLE_DOMAIN,
        deal_id,
        version.to_bytes(4, "little"),
        grid_v.to_bytes(4, "little"),
        i.to_bytes(4, "little"),
        repr_p(r_o),
        repr_p(p_o),
    )


def check_oracle(v):
    R.section = "oracle"
    d = v["deal"]
    deal_id, ver, gv, n, ml = (
        h2b(d["deal_id"]),
        d["version"],
        d["grid_v"],
        d["n_outcomes"],
        d["max_level"],
    )
    R.eq("n_outcomes = 2 + 55·(max_level+1)", n, 2 + 55 * (ml + 1))
    a = v["announcement"]
    rnd = h2b(a["secret"]["randomness"])
    x, k = wide(rnd[:64]), wide(rnd[64:])
    R.eq("x", sc_enc(x), a["secret"]["x"])
    R.eq("k", sc_enc(k), a["secret"]["k"])
    p_o, r_o = mul_g(x), mul_g(k)
    R.eq("P", enc(p_o), a["P"])
    R.eq("R_o", enc(r_o), a["R_o"])
    R.eq("outcome count", len(a["outcomes"]), n)
    cs, ts = {}, {}
    for o in a["outcomes"]:
        i = o["i"]
        cs[i] = oracle_c(deal_id, ver, gv, i, r_o, p_o)
        ts[i] = add(r_o, mul(cs[i], p_o))
        R.eq(f"c_{i}", sc_enc(cs[i]), o["c"])
        R.eq(f"T_{i}", enc(ts[i]), o["T"])
        R.true(f"T_{i} ≠ O", ts[i] is not O)
        R.eq(f"outcome label {i} (DS §14.9)", ds_outcome(i, ml), o["outcome"])
    R.eq("T_i pairwise distinct", len({enc(t) for t in ts.values()}), n)
    atts = v["attestations"]
    R.eq("attestation count", len(atts), 3)
    for at in atts:
        i = at["outcome"]
        s = (k + cs[i] * x) % Q
        R.eq(f"s_{i} = k + c·x", sc_enc(s), at["s"])
        R.true(f"[s_{i}]G = T_{i}", mul_g(sc_dec(at["s"])) == ts[i])
    e = v["equivocation"]
    ia, ib = e["a"]["outcome"], e["b"]["outcome"]
    sa, sb = sc_dec(e["a"]["s"]), sc_dec(e["b"]["s"])
    xx = (sa - sb) * inv(cs[ia] - cs[ib], Q) % Q
    kk = (sa - cs[ia] * xx) % Q
    R.eq("equivocation x", sc_enc(xx), e["x"])
    R.eq("equivocation k", sc_enc(kk), e["k"])
    R.true("equivocation [x]G = P, [k]G = R_o", mul_g(xx) == p_o and mul_g(kk) == r_o)
    for ng in e["negative"]:
        if ng["kind"] == "same_outcome_twice":
            R.eq(
                "same outcome twice",
                "NotEquivocation" if ng["a"]["outcome"] == ng["b"]["outcome"] else "?",
                ng["expected"],
            )
        elif ng["kind"] == "forged_attestation":
            at = ng["attestation"]
            ok = mul_g(sc_dec(at["s"])) == ts[at["outcome"]]
            R.eq(
                "forged attestation",
                "ok" if ok else "InvalidAttestation",
                ng["expected"],
            )
    c = v["composite"]
    R.eq("composite committee P", c["committee"]["P"], a["P"])
    rv = h2b(c["validators"]["secret"]["randomness"])
    xv, kv = wide(rv[:64]), wide(rv[64:])
    R.eq("x_v", sc_enc(xv), c["validators"]["secret"]["x"])
    R.eq("k_v", sc_enc(kv), c["validators"]["secret"]["k"])
    p_v, r_v = mul_g(xv), mul_g(kv)
    R.eq("P_v", enc(p_v), c["validators"]["P"])
    R.eq("R_v", enc(r_v), c["validators"]["R"])
    mus, tcomp, cvs = {}, {}, {}
    for o in c["outcomes"]:
        i = o["i"]
        mus[i] = hstar(
            PERS_MU,
            deal_id,
            ver.to_bytes(4, "little"),
            gv.to_bytes(4, "little"),
            i.to_bytes(4, "little"),
            repr_p(r_o),
            repr_p(r_v),
            repr_p(p_o),
            repr_p(p_v),
        )
        cvs[i] = oracle_c(deal_id, ver, gv, i, r_v, p_v)
        tv = add(r_v, mul(cvs[i], p_v))
        tcomp[i] = add(ts[i], mul(mus[i], tv))
        R.eq(f"μ_{i}", sc_enc(mus[i]), o["mu"])
        R.eq(f"c_v,{i}", sc_enc(cvs[i]), o["c_v"])
        R.eq(f"T_v,{i}", enc(tv), o["T_v"])
        R.eq(f"T_{i} composite", enc(tcomp[i]), o["T"])
    R.eq("composite outcome count", len(c["outcomes"]), n)
    for at in c["attestations"]:
        i = at["outcome"]
        s_c, s_v = (k + cs[i] * x) % Q, (kv + cvs[i] * xv) % Q
        R.eq(f"composite s_c({i})", sc_enc(s_c), at["s_c"])
        R.eq(f"composite s_v({i})", sc_enc(s_v), at["s_v"])
        t = (s_c + mus[i] * s_v) % Q
        R.eq(f"composite t_{i}", sc_enc(t), at["t"])
        R.true(f"[t_{i}]G = T_{i}", mul_g(t) == tcomp[i])
        R.eq(
            f"plain sum s_c + s_v matches T_{i}",
            mul_g(s_c + s_v) == tcomp[i],
            at["plain_sum_matches_T"],
        )
        R.eq(
            f"committee alone matches T_{i}",
            mul_g(s_c) == tcomp[i],
            at["committee_alone_matches_T"],
        )


# ------------------------------------------------- v6-sighash.json: ZIP-244 + ZIP-229 (транскрипция)
def check_v6_sighash(v):
    import os
    import sys
    sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
    import v6_sighash as z

    R.section = "v6-sighash"
    tx = v["tx"]
    R.eq("branch = NU7 (ZIP-259)", tx["branch_id"], 0x77190AD9)
    R.eq("version group v6", tx["version_group_id"], 0xD884B698)
    R.eq("version 6 | overwintered", tx["version"], 0x80000006)
    R.eq("5 Actions (1 spend + 4 outputs, EP-1)", tx["n_actions_ironwood"], 5)
    R.eq(
        "valueBalance = V − Σoutputs",
        tx["value_balance_ironwood"],
        tx["escrow_value"] - sum(tx["outputs"]),
    )

    actions = [
        {
            k: bytes.fromhex(a[k])
            for k in (
                "nullifier",
                "rk",
                "cv",
                "cmx",
                "ephemeral_key",
                "enc_ciphertext",
                "out_ciphertext",
            )
        }
        for a in v["actions"]
    ]
    R.true(
        "enc_ciphertext 580 B ×5", all(len(a["enc_ciphertext"]) == 580 for a in actions)
    )
    R.true(
        "nullifier/rk/cv/cmx/epk 32 B ×5",
        all(
            len(a[k]) == 32
            for a in actions
            for k in ("nullifier", "rk", "cv", "cmx", "ephemeral_key")
        ),
    )
    # Детерминизм: сырые поля совпадают с потоком ПР-36
    for i, a in enumerate(actions):
        for key, lbl in (
            ("nullifier", f"nf{i}"),
            ("rk", f"rk{i}"),
            ("cv", f"cv{i}"),
            ("cmx", f"cmx{i}"),
            ("ephemeral_key", f"epk{i}"),
            ("enc_ciphertext", f"enc{i}"),
            ("out_ciphertext", f"out{i}"),
        ):
            R.eq(f"action {i} {key} = stream", a[key], z.stream(lbl, len(a[key])))

    auth = v["authorizing"]
    proofs = z.stream("proofs", auth["proofs_len"])
    sigs = z.stream("sigs", auth["sigs_len"])
    binding = z.stream("binding", auth["binding_len"])
    anchor = bytes.fromhex(auth["anchor"])
    R.eq("proofs_len = 2720 + 2272·5 (ZIP-229)", auth["proofs_len"], 2720 + 2272 * 5)
    R.eq("anchor 32 B", len(anchor), 32)

    d = v["digests"]
    hd = z.header_digest(
        tx["version"],
        tx["version_group_id"],
        tx["branch_id"],
        tx["lock_time"],
        tx["expiry_height"],
    )
    R.eq("header_digest", hd.hex(), d["header_digest"])
    td = z.transparent_digest_empty()
    R.eq("transparent_digest (пустой)", td.hex(), d["transparent_digest"])
    sd = z.sapling_digest_empty_v6()
    R.eq("sapling_digest_v6 (пустой)", sd.hex(), d["sapling_digest_v6"])
    od = z.orchard_digest_empty_v6()
    R.eq(
        "orchard_digest_v6 (пустой, персонализация v6)",
        od.hex(),
        d["orchard_digest_v6"],
    )
    R.eq(
        "actions_compact (nullifier‖cmx‖epk‖enc[0..52])",
        z.ironwood_actions_compact(actions).hex(),
        d["ironwood_actions_compact_digest"],
    )
    R.eq(
        "actions_memos (enc[52..564])",
        z.ironwood_actions_memos(actions).hex(),
        d["ironwood_actions_memos_digest"],
    )
    R.eq(
        "actions_noncompact (cv‖rk‖enc[564..580]‖out)",
        z.ironwood_actions_noncompact(actions).hex(),
        d["ironwood_actions_noncompact_digest"],
    )
    idig = z.ironwood_digest_v6(
        actions, tx["flags_ironwood"], tx["value_balance_ironwood"]
    )
    R.eq("ironwood_digest_v6", idig.hex(), d["ironwood_digest_v6"])
    txid = z.txid_digest_v6(tx["branch_id"], hd, td, sd, od, idig)
    R.eq("txid_digest_v6", txid.hex(), d["txid_digest_v6"])
    R.true("ironwood digest БЕЗ anchor (ZIP-229)", anchor not in idig)

    i_auth = z.ironwood_auth_digest_v6(proofs, sigs, binding, anchor)
    R.eq(
        "ironwood_auth_digest_v6 (proofs‖sigs‖binding‖anchor)",
        i_auth.hex(),
        d["ironwood_auth_digest_v6"],
    )
    ad = z.auth_digest_v6(
        tx["branch_id"],
        z.transparent_scripts_digest_empty(),
        z.sapling_auth_digest_empty_v6(),
        z.orchard_auth_digest_empty_v6(),
        i_auth,
    )
    R.eq("auth_digest_v6", ad.hex(), d["auth_digest_v6"])
    R.eq("sighash = txid (без transparent-входов, ZIP-244)", txid.hex(), d["sighash"])
    R.eq(
        "sighash пересчитан",
        z.sighash_v6_fully_shielded(
            branch=tx["branch_id"],
            header_d=hd,
            transparent_d=td,
            sapling_d=sd,
            orchard_d=od,
            ironwood_d=idig,
        ).hex(),
        d["sighash"],
    )


# ---------------------------------------------------------------- grid.json: FB §2.2–2.3 (по документу)
def ceil_div(a, b):
    return -(-a // b)


def ceil_bp(v, bp):
    return ceil_div(v * bp, 10_000)


def zip317_fee(actions, marginal=5_000, grace=2):
    return marginal * max(grace, actions)


class Terms:
    """FB §2.2: f0_parts, f_k, r_app, locks. fee_half = ⌈fee/2⌉ (FB: fee = ZIP317(4))."""

    def __init__(self, pr):
        self.v, self.c = pr["v"], pr["c"]
        self.phi0_bp, self.f_min, self.gamma_bp = (
            pr["phi0_bp"],
            pr["f_min"],
            pr["gamma_bp"],
        )
        self.max_level, self.default_to = pr["max_level"], pr["default_to"]
        self.fee_half = ceil_div(pr["payout_fee"], 2)

    def f0p(self):
        return max(self.f_min, ceil_bp(self.v, self.phi0_bp))

    def f_k(self, k):
        return max(self.f_min, ceil_bp(self.v, self.phi0_bp * (2 * k + 1)))

    def r_app(self):
        return sum(self.f_k(k) for k in range(1, self.max_level + 1))

    def locks(self):
        f0p, fh, ra = self.f0p(), self.fee_half, self.r_app()
        return self.v + f0p + fh + ra, self.c + f0p + fh + ra


def fb_payouts(o, t: Terms):
    """FB §2.3 `payouts` дословно."""
    f0p, ra = t.f0p(), t.r_app()
    fee = 2 * t.fee_half
    own = f0p + ra
    v, c = t.v, t.c
    if o["kind"] == "release" or (o["kind"] == "default" and t.default_to == "seller"):
        g = ceil_bp(v, t.gamma_bp)
        return dict(
            buyer=own, seller=v - g + c + own, treasury=g, court_pool=0, fee=fee
        )
    if o["kind"] == "default":
        return dict(buyer=v + own, seller=c + own, treasury=0, court_pool=0, fee=fee)
    xi, di, lv = o["xi"], o["di"], o["level"]
    to_buyer = ceil_div(v * xi, 10)
    damage = ceil_div(c * di, 4)
    court = f0p + sum(t.f_k(k) for k in range(1, lv + 1))
    court_b = court * (10 - xi) // 10
    court_s = court - court_b
    g = ceil_bp(v - to_buyer, t.gamma_bp)
    return dict(
        buyer=to_buyer + damage + own - court_b,
        seller=(v - to_buyer - g) + (c - damage) + own - court_s,
        treasury=g,
        court_pool=court,
        fee=fee,
    )


def fb_grid(max_level):
    """FB §2.3 `grid()`: [Release, Default, Ruling(level, xi, di)…]."""
    g = [{"kind": "release"}, {"kind": "default"}]
    for lv in range(max_level + 1):
        for xi in range(11):
            for di in range(5):
                g.append({"kind": "ruling", "xi": xi, "di": di, "level": lv})
    return g


def ds_index(o, max_level):
    if o["kind"] == "release":
        return 55 * (max_level + 1)
    if o["kind"] == "default":
        return 55 * (max_level + 1) + 1
    return 55 * o["level"] + 5 * o["xi"] + o["di"]


def dust_check(pr):
    """NOTES.md §7: первый (по outcome_idx DS, затем buyer, seller, treasury, court_pool) ненулевой выход < порога."""
    t = Terms(pr)
    thr = pr["dust_threshold"]
    outs = sorted(fb_grid(t.max_level), key=lambda o: ds_index(o, t.max_level))
    mins = []
    for o in outs:
        p = fb_payouts(o, t)
        for kk in ("buyer", "seller", "treasury", "court_pool"):
            a = p[kk]
            if a > 0:
                mins.append(a)
                if a < thr:
                    return {
                        "ok": False,
                        "error": "Dust",
                        "idx": ds_index(o, t.max_level),
                        "amount": a,
                        "threshold": thr,
                    }
    return {"ok": True, "n_outcomes": len(outs), "min_nonzero_output": min(mins)}


MAX_MONEY = 21_000_000 * 100_000_000


def check_grid(v):
    R.section = "grid"
    R.eq("set count", len(v["sets"]), 6)
    fb_order_mismatch = 0
    for st in v["sets"]:
        pr, dv, nm = st["params"], st["derived"], st["name"]
        t = Terms(pr)
        if pr["payout_fee"] != zip317_fee(4):
            R.note(
                f"{nm}: payout_fee {pr['payout_fee']} ≠ ZIP317(4); FB §2.2 fixes fee_half = ⌈ZIP317(4)/2⌉"
            )
        lb, ls = t.locks()
        R.eq(f"{nm}: fee_half", t.fee_half, dv["fee_half"])
        R.eq(f"{nm}: fee", 2 * t.fee_half, dv["fee"])
        R.eq(f"{nm}: F0'", t.f0p(), dv["f0_prime"])
        R.eq(f"{nm}: F0", t.f0p() + t.fee_half, dv["f0"])
        R.eq(f"{nm}: F_k", [t.f_k(k) for k in range(1, t.max_level + 1)], dv["f_k"])
        R.eq(f"{nm}: R_app", t.r_app(), dv["r_app"])
        R.eq(f"{nm}: own", t.f0p() + t.r_app(), dv["own"])
        R.eq(
            f"{nm}: Court(L)",
            [
                t.f0p() + sum(t.f_k(k) for k in range(1, lv + 1))
                for lv in range(t.max_level + 1)
            ],
            dv["court"],
        )
        R.eq(f"{nm}: locks", {"buyer": lb, "seller": ls, "total": lb + ls}, dv["locks"])
        R.true(f"{nm}: total ≤ MAX_MONEY", lb + ls <= MAX_MONEY)
        fbg = fb_grid(t.max_level)
        R.eq(f"{nm}: n_outcomes", len(fbg), st["n_outcomes"])
        rows = st["payouts"]
        seen = set()
        for row in rows:
            o = row["outcome"]
            idx = ds_index(o, t.max_level)
            R.eq(f"{nm}: DS idx of {o}", idx, row["idx"])
            R.eq(f"{nm}: label at idx {idx}", ds_outcome(idx, t.max_level), o)
            seen.add(idx)
            p = fb_payouts(o, t)
            for kk in ("buyer", "seller", "treasury", "court_pool", "fee"):
                R.eq(f"{nm} idx {idx} {kk}", p[kk], row[kk])
            R.true(f"{nm} idx {idx}: all outputs ≥ 0", all(p[kk] >= 0 for kk in p))
            R.eq(
                f"{nm} idx {idx}: Σ outputs + fee = L_b + L_s", sum(p.values()), lb + ls
            )
            g = p["treasury"]
            R.eq(
                f"{nm} idx {idx}: γ split (NOTES §5: ⌈γ/2⌉, ⌊γ/2⌋)",
                [ceil_div(g, 2), g // 2],
                row["gamma_split"],
            )
            if fbg.index(o) != idx:
                fb_order_mismatch += 1
        R.eq(f"{nm}: all indices present", seen, set(range(len(fbg))))
    R.note(
        f"FB §2.3 grid() order vs DS §14.9 outcome_idx: {fb_order_mismatch} of the grid rows sit at a different "
        "position (known, NOTES.md §1; vectors use DS)"
    )
    R.eq("dust case count", len(v["dust"]["cases"]) >= 6, True)
    for dc in v["dust"]["cases"]:
        R.eq(f"dust: {dc['name']}", dust_check(dc["params"]), dc["result"])


# ---------------------------------------------------------------- log2_q16.json (DS §14.14)
U64 = (1 << 64) - 1

DS_TABLE_LOG2 = {
    65_536: 0,
    65_537: 1,
    92_682: 32_768,
    98_304: 38_336,
    131_072: 65_536,
    196_608: 103_872,
    655_360: 217_705,
    720_896: 226_717,
    1_048_576: 262_144,
    1_114_112: 267_875,
    9_895_936: 474_375,
    4_294_967_295: 1_048_575,
}
DS_TABLE_W = {
    (0, 1): 0,
    (1_000_000, 1): 137,
    (10_000_000, 1): 1_000,
    (100_000_000, 1): 3_459,
    (100_000_000, 2): 1_729,
    (150_000_000, 1): 4_000,
    (10_000_000_000, 3): 1_333,
}


def leading_zeros64(x):
    return 64 - x.bit_length()


def log2_q16(x):
    """DS §14.14 дословно; все промежуточные значения проверяются на u64."""
    if x < (1 << 16):
        return None
    ip = 63 - leading_zeros64(x) - 16
    x >>= ip
    y = ip << 16
    b = 1 << 15
    for _ in range(16):
        assert x < (1 << 17)  # DS: x ∈ [2^16, 2^17) → x² < 2^34, u64 хватает
        x = (x * x) >> 16
        if x >= 2 << 16:
            x >>= 1
            y += b
        b >>= 1
    assert y <= U64
    return y


def deal_weight_milli(v, k):
    if k == 0:
        return None
    ratio = ((v + 10_000_000) << 16) // 10_000_000
    assert ratio <= U64
    return min(4_000, (log2_q16(ratio) * 1_000) >> 16) // k


def check_log2(v):
    R.section = "log2_q16"
    max_dev = 0
    n = 0
    for key in ("ds_log2", "boundary_log2"):
        for e in v[key]:
            x = int(e["x"])
            y = log2_q16(x)
            n += 1
            if y is None:
                R.true(
                    f"log2_q16({x}) domain error",
                    "error" in e and e["error"] == "Log2Domain",
                )
                continue
            R.eq(f"log2_q16({x})", str(y), e.get("y"))
            exact = math.floor(math.log2(x) * 65536) - 16 * 65536
            dev = exact - y
            R.true(
                f"log2_q16({x}) is a lower bound within 16 ulp (y={y}, float≈{exact})",
                0 <= dev <= 16,
            )
            max_dev = max(max_dev, dev)
            if x in DS_TABLE_LOG2:
                R.eq(f"DS table log2_q16({x})", y, DS_TABLE_LOG2[x])
    R.eq("DS vectors present", {int(e["x"]) for e in v["ds_log2"]}, set(DS_TABLE_LOG2))
    R.eq("boundary count", len(v["boundary_log2"]), 50)
    R.note(
        f"log2_q16: {n} arguments; max (floor(2^16·log2 x) − y) = {max_dev} ulp (truncation of the squaring loop)"
    )
    for key in ("ds_weight", "boundary_weight"):
        for e in v[key]:
            vv, k = int(e["v"]), int(e["k"])
            w = deal_weight_milli(vv, k)
            if w is None:
                R.true(f"w({vv}, {k}) error", "error" in e)
            else:
                R.eq(f"w({vv}, {k})", str(w), e.get("w"))
                if (vv, k) in DS_TABLE_W:
                    R.eq(f"DS table w({vv}, {k})", w, DS_TABLE_W[(vv, k)])
    R.eq(
        "DS weight vectors present",
        {(int(e["v"]), int(e["k"])) for e in v["ds_weight"]},
        set(DS_TABLE_W),
    )


# ---------------------------------------------------------------- main
CHECKS = [
    ("curve.json", check_curve),
    ("adaptor-single.json", check_adaptor),
    ("frost2-adaptor.json", check_frost),
    ("oracle.json", check_oracle),
    ("grid.json", check_grid),
    ("log2_q16.json", check_log2),
    ("v6-sighash.json", check_v6_sighash),
]


def main(argv):
    here = os.path.dirname(os.path.abspath(__file__))
    d = argv[1] if len(argv) > 1 else os.path.join(here, "..", "test-vectors")
    R.section = "constants"
    R.true("p prime-ish (Fermat 2,3,5)", all(pow(a, P - 1, P) == 1 for a in (2, 3, 5)))
    R.true("q prime-ish (Fermat 2,3,5)", all(pow(a, Q - 1, Q) == 1 for a in (2, 3, 5)))
    R.true("5 is a non-square in F_p (§5.4.9.6 note)", not is_square(5))
    for name, fn in CHECKS:
        path = os.path.join(d, name)
        with open(path, encoding="utf-8") as f:
            v = json.load(f)
        R.section = name
        R.eq("file", v["file"], name)
        R.eq("seed recorded", len(bytes.fromhex(v["seed"])), 32)
        before_ok, before_fail = R.ok, len(R.fail)
        fn(v)
        print(
            f"{name:22s} checks: {R.ok - before_ok:6d} ok, {len(R.fail) - before_fail} failed"
        )
    for s in R.notes:
        print("note:", s)
    if R.fail:
        print(f"\nFAILED: {len(R.fail)} mismatches")
        for s in R.fail[:200]:
            print("  ", s)
        return 1
    print(f"\nOK: {R.ok} checks passed, 0 mismatches")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
