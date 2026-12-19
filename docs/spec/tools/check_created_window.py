#!/usr/bin/env python3
"""Проверка тест-векторов окна `created` (А-3.5, ПР-4).

Правило — state-transition/00-common.md §3.6 (C-9):
    time − created_past_max ≤ created ≤ time + created_future_max   (границы включительно)
Отказ — E_CREATED_SKEW 0x0034. Единицы — unix-ms (GP §14 №73/74).

Хук суток (State.msg_seen): запись удаляется, когда created + created_past_max < time
(строгое неравенство; 00-fn-created-window-001-ok.json ↔ чистка — тот же порог).

Проверяющая реализация независима от генератора: значения пересчитываются из
констант и сравниваются с вердиктами в JSON. Запуск:
    python3 docs/spec/tools/check_created_window.py            # каталог docs/spec/test-vectors
    python3 docs/spec/tools/check_created_window.py <путь-к-каталогу>
"""

import hashlib
import json
import os
import sys

CREATED_PAST_MAX = 172_800_000  # 48 ч, мс (GP §14 №73)
CREATED_FUTURE_MAX = 600_000  # 10 мин, мс (GP §14 №74)
E_CREATED_SKEW = "rej-0x0034"

ok_count = 0
failures = []


def check(cond, label):
    global ok_count
    if cond:
        ok_count += 1
    else:
        failures.append(label)


def window_verdict(time: int, created: int) -> str:
    """Правило C-9 из first principles."""
    return (
        "ok"
        if (time - CREATED_PAST_MAX) <= created <= (time + CREATED_FUTURE_MAX)
        else E_CREATED_SKEW
    )


def cleanup_verdict(entry_created: int, hook_time: int) -> str:
    """Хук суток: created + past_max < time → удалить (строгое неравенство)."""
    return "delete" if entry_created + CREATED_PAST_MAX < hook_time else "keep"


def check_common_file(v):
    check(
        v["params"]["created_past_max"] == str(CREATED_PAST_MAX),
        f"{v['file']}: created_past_max",
    )
    check(
        v["params"]["created_future_max"] == str(CREATED_FUTURE_MAX),
        f"{v['file']}: created_future_max",
    )
    check(v["params"]["units"] == "unix-ms", f"{v['file']}: units")
    time = int(v["time"])
    is_window = "created-window" in v["file"]
    for c in v["cases"]:
        if is_window:
            expected = window_verdict(time, int(c["created"]))
        else:
            expected = cleanup_verdict(int(c["entry_created"]), int(c["hook_time"]))
        check(
            expected == c["verdict"],
            f"{v['file']} / «{c['name']}»: ожидалось {expected}, в векторе {c['verdict']}",
        )


# Векторные файлы, относящиеся к окну created (проверяются все найденные common/00-*).
def main(argv):
    here = os.path.dirname(os.path.abspath(__file__))
    base = argv[1] if len(argv) > 1 else os.path.join(here, "..", "test-vectors")
    common = os.path.join(base, "common")
    names = sorted(
        n
        for n in os.listdir(common)
        if n.startswith("00-fn-created-window") or n.startswith("00-hook-day-msgseen")
    )
    check(len(names) == 3, f"ожидаются 3 файла, найдено {len(names)}: {names}")

    hashes = {}
    for n in names:
        with open(os.path.join(common, n), "rb") as f:
            raw = f.read()
        hashes[n] = hashlib.blake2b(raw, digest_size=32).hexdigest()
        v = json.loads(raw)
        check(v["file"] == n, f"file: {v['file']} ≠ {n}")
        check_common_file(v)

    # Манифест: список файлов и BLAKE2b-256 (00-common §7.1).
    mpath = os.path.join(base, "manifest.json")
    with open(mpath, encoding="utf-8") as f:
        manifest = json.load(f)
    for n in names:
        entry = next((e for e in manifest["files"] if e["file"] == f"common/{n}"), None)
        check(entry is not None, f"manifest: нет common/{n}")
        if entry:
            check(
                entry["blake2b-256"] == hashes[n],
                f"manifest: хэш common/{n} не совпадает",
            )
            check(
                entry["group"] == "created-window (А-3.5)",
                f"manifest: group common/{n}",
            )

    print(f"created-window vectors: {len(names)} files, {ok_count} checks")
    if failures:
        print(f"\nFAILED: {len(failures)}")
        for s in failures:
            print("  ", s)
        return 1
    print("OK: all checks passed, 0 mismatches")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
