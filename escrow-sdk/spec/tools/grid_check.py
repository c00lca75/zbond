#!/usr/bin/env python3
"""EP-1: перебор сетки исходов и проверка сумм выплат (logic-review §(а)).

Только целые числа (без float). Формулы — функциональный документ B §2.2–§2.3
(`docs/functional/b-deals-escrow.md`), индексы исходов — оба варианта (B §2.3 и DS §14.9).

Запуск:  python3 -I grid_check.py            # полный перебор, сводка
         python3 -I grid_check.py --verbose  # + примеры нарушений
Код возврата 0, если нарушений инвариантов нет (предупреждения не считаются).
"""
from __future__ import annotations

import itertools
import sys

MAX_MONEY = 21_000_000 * 100_000_000          # зат
I64_MAX = 2**63 - 1                           # Zat/Amount в librustzcash — i64
U64_MAX = 2**64 - 1

# ---------- целочисленные помощники (как в B §2.2) ----------
_max_inter = 0                                # наибольшее промежуточное значение (контроль переполнения)


def _track(x: int) -> int:
    global _max_inter
    if x > _max_inter:
        _max_inter = x
    return x


def ceil_div(a: int, b: int) -> int:
    _track(a)
    return -(-a // b)


def floor_div(a: int, b: int) -> int:
    _track(a)
    return a // b


def ceil_bp(v: int, bp: int) -> int:          # ⌈v·bp/10 000⌉
    return ceil_div(_track(v * bp), 10_000)


def zip317_fee(actions: int, marginal: int) -> int:
    return marginal * max(2, actions)         # ZIP-317: marginal_fee · max(grace_actions, logical_actions)


# ---------- параметры и формулы B §2.2–§2.3 ----------
class Terms:
    def __init__(self, v, c, phi0_bp, f_min, gamma_bp, max_level, default_to, fee_total_for_4):
        self.v, self.c = v, c
        self.phi0_bp, self.f_min, self.gamma_bp = phi0_bp, f_min, gamma_bp
        self.max_level, self.default_to = max_level, default_to
        self.fee_half = ceil_div(fee_total_for_4, 2)           # fee_half = ⌈ZIP317(4)/2⌉

    def f0p(self):                                             # F0' = max(f_min, ⌈φ0·V⌉)
        return max(self.f_min, ceil_bp(self.v, self.phi0_bp)) if (self.f_min or self.phi0_bp) else 0

    def f_k(self, k):                                          # F_k = max(f_min, ⌈φ0·(2k+1)·V⌉)
        return max(self.f_min, ceil_bp(self.v, self.phi0_bp * (2 * k + 1))) if (self.f_min or self.phi0_bp) else 0

    def r_app(self):
        return sum(self.f_k(k) for k in range(1, self.max_level + 1))

    def deposits(self):
        own = self.f0p() + self.r_app()
        return (self.v + own + self.fee_half,                  # вклад покупателя
                self.c + own + self.fee_half)                  # вклад продавца


def grid_fb(max_level):
    """Порядок B §2.3: [Release, Default, Ruling(L, xi, di)...] → индекс = позиция."""
    g = [("release",), ("default",)]
    for L in range(max_level + 1):
        for xi in range(11):
            for di in range(5):
                g.append(("ruling", xi, di, L))
    return g


def idx_ds(o, max_level):
    """Индекс DS §14.9: ruling = 55·L + 5·xi + di; release = 55·(max_level+1); default = +1."""
    if o[0] == "release":
        return 55 * (max_level + 1)
    if o[0] == "default":
        return 55 * (max_level + 1) + 1
    _, xi, di, L = o
    return 55 * L + 5 * xi + di


def payouts(o, t: Terms):
    """Возвращает dict выходов (buyer, seller, treasury, court) и fee. B §2.3."""
    f0p, ra = t.f0p(), t.r_app()
    own = f0p + ra
    fee = 2 * t.fee_half
    v, c = t.v, t.c
    if o[0] == "release" or (o[0] == "default" and t.default_to == 0):
        g = ceil_bp(v, t.gamma_bp)
        return dict(buyer=own, seller=v - g + c + own, treasury=g, court=0), fee
    if o[0] == "default":                                      # default_to = 1 (покупателю)
        return dict(buyer=v + own, seller=c + own, treasury=0, court=0), fee
    _, xi, di, L = o
    to_buyer = ceil_div(_track(v * xi), 10)
    damage = ceil_div(_track(c * di), 4)
    court = f0p + sum(t.f_k(k) for k in range(1, L + 1))
    court_b = floor_div(_track(court * (10 - xi)), 10)
    court_s = court - court_b
    g = ceil_bp(v - to_buyer, t.gamma_bp)
    return dict(buyer=to_buyer + damage + own - court_b,
                seller=(v - to_buyer - g) + (c - damage) + own - court_s,
                treasury=g, court=court), fee


# ---------- перебор ----------
V_SET = [1, 9, 10, 199, 200, 1_000, 99_999, 100_000, 1_000_000, 4_999_999, 10_000_000,
         100_000_000, 1_000_000_000, 10 * 100_000_000 + 7, 1_000 * 100_000_000, MAX_MONEY // 4, MAX_MONEY // 2, MAX_MONEY]
PHI0_SET = [0, 50, 200, 1_000]                 # bp; границы genesis 0,5–10 %
FMIN_SET = [0, 10_000, 100_000, 10_000_000]    # границы genesis 10 000 – 10 000 000 (0 — режим «свой оракул», без суда)
GAMMA_SET = [0, 50]
FEE4_SET = [20_000, 4_000]                     # ZIP-317 rev.1 (5 000·4) и rev.2 (1 000·4)
LEVELS = [0, 1, 2]


def c_set(v):                                  # залог продавца: 0 (SDK вне форума), r_min=10 %, 100 %, r_cap=150 %, нечётные
    return sorted({0, 1, ceil_div(v, 10), v, ceil_div(v * 3, 2), v + 1})


def main(verbose=False):
    viol, warn = [], {}
    n_cases = n_outcomes = 0

    def w(key, example):
        warn.setdefault(key, [0, example])
        warn[key][0] += 1

    for v, phi, fmin, gam, fee4, ml, dto in itertools.product(V_SET, PHI0_SET, FMIN_SET, GAMMA_SET, FEE4_SET, LEVELS, (0, 1)):
        if (phi == 0) != (fmin == 0):
            continue                           # без суда — оба нуля; с судом — оба > 0
        for c in c_set(v):
            t = Terms(v, c, phi, fmin, gam, ml, dto, fee4)
            dep_b, dep_s = t.deposits()
            total = dep_b + dep_s
            n_cases += 1
            if total > MAX_MONEY:
                w("total > MAX_MONEY (сделку надо отвергать при создании)", (v, c, phi, fmin, ml))
                continue
            grid = grid_fb(ml)
            assert len(grid) == 2 + 55 * (ml + 1)
            vecs = {}
            for o in grid:
                n_outcomes += 1
                p, fee = payouts(o, t)
                ctx = dict(v=v, c=c, phi0_bp=phi, f_min=fmin, gamma_bp=gam, fee4=fee4, max_level=ml, default_to=dto, o=o, p=p)
                if any(x < 0 for x in p.values()):
                    viol.append(("выход < 0", ctx))
                if sum(p.values()) + fee != total:
                    viol.append(("Σ выходов + fee ≠ вход", ctx))
                nz = [k for k, x in p.items() if x > 0]
                if len(nz) > 4:
                    viol.append(("> 4 ненулевых выходов (не влезает в 4 Actions)", ctx))
                if fee < zip317_fee(4, 5_000):
                    w(f"fee {fee} < ZIP-317 rev.1 для 4 Actions (20 000)", (fee4, o))
                if fee < zip317_fee(5, 5_000) and fee >= zip317_fee(4, 5_000):
                    w("fee хватает на 4 Actions, но не на 5 (γ двумя выходами казна/фонд не влезет)", (fee4,))
                for k in nz:
                    if p[k] < 5_000:
                        w(f"ненулевой выход < 5 000 зат (дешевле его будущей траты): {k}", (v, c, phi, fmin, o, p[k]))
                if o[0] == "ruling":
                    _, xi, di, L = o
                    # GammaProof: V_proven = γ_out·10 000/γ_bp против реальной доли продавца
                    if gam:
                        real = v - ceil_div(v * xi, 10)
                        proven = p["treasury"] * 10_000 // gam
                        if proven < real:
                            viol.append(("GammaProof занижает V (не должно)", ctx))
                        if proven - real > 10_000 // gam:
                            viol.append(("GammaProof завышает V больше чем на 10 000/γ_bp", ctx))
                        if real > 0 and proven > 2 * real:
                            w("GammaProof: V_proven > 2·реальной доли (малые суммы)", (v, xi, real, proven))
                key = tuple(sorted(p.items()))
                if key in vecs and o[0] == "ruling" and vecs[key][0] == "ruling":
                    w("разные исходы дают одинаковые выходы (одинаковые CET)", (v, c, o, vecs[key]))
                vecs.setdefault(key, o)
            # монотонность по xi и di внутри уровня
            for L in range(ml + 1):
                for di in range(5):
                    bs = [payouts(("ruling", xi, di, L), t)[0]["buyer"] for xi in range(11)]
                    if any(bs[i] > bs[i + 1] for i in range(10)):
                        viol.append(("покупателю не монотонно по xi", dict(v=v, c=c, di=di, L=L, bs=bs)))
                for xi in range(11):
                    bs = [payouts(("ruling", xi, di, L), t)[0]["buyer"] for di in range(5)]
                    if any(bs[i] > bs[i + 1] for i in range(4)):
                        viol.append(("покупателю не монотонно по di", dict(v=v, c=c, xi=xi, L=L)))
            # release не хуже для продавца, чем любой ruling (иначе стимул уводить в спор)
            rel = payouts(("release",), t)[0]["seller"]
            for o in grid[2:]:
                if payouts(o, t)[0]["seller"] > rel:
                    viol.append(("продавцу ruling выгоднее release", dict(v=v, c=c, o=o)))
                    break

    # --- расхождение индексов B §2.3 и DS §14.9 ---
    mism = []
    for ml in LEVELS:
        g = grid_fb(ml)
        for i, o in enumerate(g):
            j = idx_ds(o, ml)
            if i != j:
                mism.append((ml, o, i, j, g[j]))
    print(f"Проверено наборов параметров: {n_cases}, исходов: {n_outcomes}")
    print(f"Нарушений инвариантов: {len(viol)}")
    seen = set()
    for kind, ctx in viol:
        if kind in seen and not verbose:
            continue
        seen.add(kind)
        print(f"  НАРУШЕНИЕ: {kind}: {ctx}")
    print("Предупреждения (не нарушения консенсуса, но влияют на дизайн):")
    for k, (n, ex) in sorted(warn.items()):
        print(f"  [{n}] {k}; пример: {ex}")
    print(f"Наибольшее промежуточное значение: {_max_inter} "
          f"({'> i64::MAX — нужен u128' if _max_inter > I64_MAX else 'влезает в i64'}"
          f"{', > u64::MAX' if _max_inter > U64_MAX else ''})")
    print(f"Индексы исходов: B §2.3 и DS §14.9 расходятся в {len(mism)} позициях; примеры:")
    for ml, o, i, j, oj in mism[:3]:
        print(f"  max_level={ml}: {o}: B-индекс {i}, DS-индекс {j}; под B-индексом {j} лежит {oj}")
    for ml in LEVELS:
        g = grid_fb(ml)
        print(f"  max_level={ml}: DS-индекс release = {idx_ds(('release',), ml)} → в порядке B это {g[idx_ds(('release',), ml)]}")
    return 1 if viol else 0


if __name__ == "__main__":
    sys.exit(main("--verbose" in sys.argv))
