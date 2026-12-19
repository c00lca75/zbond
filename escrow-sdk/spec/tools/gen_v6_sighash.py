#!/usr/bin/env python3
"""Генератор spec/test-vectors/v6-sighash.json — sighash v6 (Ironwood) для CET эскроу.

Вектор строится ДО кода (правило HANDOFF §4): значения считаются Python-транскрипцией
ZIP-229/ZIP-244 (v6_sighash.py). Будущая Rust-реализация в `zbond-escrow-cet` обязана
совпасть побайтно. Все «случайные» байты — детерминированный поток BLAKE2b с ключом
`"ZKF test vector key"` (ПР-36, DS §14.13: только тесты, в сети запрещён).

Запуск:  python3 spec/tools/gen_v6_sighash.py [путь-к-каталогу-векторов]
"""

import json
import os
import sys

from v6_sighash import (
    header_digest,
    transparent_digest_empty,
    sapling_digest_empty_v6,
    orchard_digest_empty_v6,
    ironwood_digest_v6,
    ironwood_auth_digest_v6,
    orchard_auth_digest_empty_v6,
    sapling_auth_digest_empty_v6,
    transparent_scripts_digest_empty,
    txid_digest_v6,
    auth_digest_v6,
    sighash_v6_fully_shielded,
    ironwood_actions_compact,
    ironwood_actions_memos,
    ironwood_actions_noncompact,
    stream,
)

# --- параметры CET-подобной транзакции (EP-1: 1 escrow-трата + 4 выхода = 5 Actions) ------
N_ACTIONS = 5
BRANCH_ID = 0x77190AD9  # NU7 (ZIP-259) — НЕ 0x37A5165B (это NU6.3; поправка к HANDOFF)
VERSION = 0x80000006  # бит 31 (fOverwintered) | 6
VERSION_GROUP_ID = 0xD884B698  # v6 (ZIP-229)
LOCK_TIME = 0
EXPIRY_HEIGHT = 3_650_000  # дедлайн сделки → nExpiryHeight CET (ZIP-203)
FLAGS_IRONWOOD = 0x03  # enableSpends | enableOutputs
ESCROW_VALUE = 100_000_000  # 1 ZEC
OUTPUTS = [
    60_000_000,
    39_850_000,
    100_000,
    50_000,
]  # покупатель, продавец, казна (γ), пул суда
VALUE_BALANCE = ESCROW_VALUE - sum(OUTPUTS)  # 25 000 зат — комиссия (fee_cet)
PROOF_LEN = 2720 + 2272 * N_ACTIONS  # sizeProofsIronwood (ZIP-229)
SIG_LEN = 64 * N_ACTIONS
BINDING_LEN = 64
ANCHOR_LEN = 32


def build_actions() -> list:
    actions = []
    for i in range(N_ACTIONS):
        actions.append(
            {
                "nullifier": stream(f"nf{i}", 32),
                "rk": stream(f"rk{i}", 32),
                "cv": stream(f"cv{i}", 32),
                "cmx": stream(f"cmx{i}", 32),
                "ephemeral_key": stream(f"epk{i}", 32),
                "enc_ciphertext": stream(f"enc{i}", 580),
                "out_ciphertext": stream(f"out{i}", 80),
            }
        )
    return actions


def generate() -> dict:
    actions = build_actions()
    proofs = stream("proofs", PROOF_LEN)
    sigs = stream("sigs", SIG_LEN)
    binding = stream("binding", BINDING_LEN)
    anchor = stream(
        "anchor", ANCHOR_LEN
    )  # placeholder: при предподписи anchor ещё не выбран (ZIP-229)

    header_d = header_digest(
        VERSION, VERSION_GROUP_ID, BRANCH_ID, LOCK_TIME, EXPIRY_HEIGHT
    )
    transparent_d = transparent_digest_empty()
    sapling_d = sapling_digest_empty_v6()
    orchard_d = orchard_digest_empty_v6()
    ironwood_d = ironwood_digest_v6(actions, FLAGS_IRONWOOD, VALUE_BALANCE)
    txid_d = txid_digest_v6(
        BRANCH_ID, header_d, transparent_d, sapling_d, orchard_d, ironwood_d
    )

    t_auth = transparent_scripts_digest_empty()
    s_auth = sapling_auth_digest_empty_v6()
    o_auth = orchard_auth_digest_empty_v6()
    i_auth = ironwood_auth_digest_v6(proofs, sigs, binding, anchor)
    auth_d = auth_digest_v6(BRANCH_ID, t_auth, s_auth, o_auth, i_auth)

    return {
        "file": "v6-sighash.json",
        "format_version": 1,
        "seed": ("ZBOND-EP1-TV/v6-sighash".ljust(32, "\0")).encode("utf-8")[:32].hex(),
        "rng": 'детерминированный поток BLAKE2b(b"ZKF test vector key", label[i]) (ПР-36), не ChaCha',
        "status": "vector до кода (п.3 HANDOFF, D-79); Rust-реализация в zbond-escrow-cet обязана совпасть побайтно",
        "spec": [
            "ZIP-229 (v6, Final): digest-дерево, anchor → authorizing data",
            "ZIP-244",
            "спец. v2026.9.1-NU7 §7.1",
        ],
        "description": (
            "Sighash v6 полностью shielded транзакции (CET EP-1: 1 escrow-трата + 4 выхода, Ironwood). "
            'txid_digest_v6 = BLAKE2b-256("ZcashTxHash_"‖branch, header ‖ transparent ‖ sapling_v6 ‖ '
            "orchard_v6 ‖ ironwood_v6); orchard/ironwood digest_v6 БЕЗ anchor; anchor — в auth digest "
            "после proofs/signatures/binding. Без transparent-входов sighash = txid. "
            'Поля действий — детерминированный поток BLAKE2b("ZKF test vector key", label) (ПР-36).'
        ),
        "tx": {
            "version": VERSION,
            "version_group_id": VERSION_GROUP_ID,
            "branch_id": BRANCH_ID,
            "branch_id_note": "NU7 = 0x77190AD9 (ZIP-259); 0x37A5165B — это NU6.3",
            "lock_time": LOCK_TIME,
            "expiry_height": EXPIRY_HEIGHT,
            "n_actions_orchard": 0,
            "n_actions_ironwood": N_ACTIONS,
            "flags_ironwood": FLAGS_IRONWOOD,
            "value_balance_ironwood": VALUE_BALANCE,
            "escrow_value": ESCROW_VALUE,
            "outputs": OUTPUTS,
        },
        "actions": [
            {
                "nullifier": a["nullifier"].hex(),
                "rk": a["rk"].hex(),
                "cv": a["cv"].hex(),
                "cmx": a["cmx"].hex(),
                "ephemeral_key": a["ephemeral_key"].hex(),
                "enc_ciphertext": a["enc_ciphertext"].hex(),
                "out_ciphertext": a["out_ciphertext"].hex(),
            }
            for a in actions
        ],
        "authorizing": {
            "proofs_len": PROOF_LEN,
            "sigs_len": SIG_LEN,
            "binding_len": BINDING_LEN,
            "anchor": anchor.hex(),
            "stream_note": "proofs/sigs/binding — тот же детерминированный поток (labels proofs/sigs/binding); "
            "проверяющая сторона пересчитывает их сама",
        },
        "digests": {
            "header_digest": header_d.hex(),
            "transparent_digest": transparent_d.hex(),
            "sapling_digest_v6": sapling_d.hex(),
            "orchard_digest_v6": orchard_d.hex(),
            "ironwood_actions_compact_digest": __import__("v6_sighash")
            .ironwood_actions_compact(actions)
            .hex(),
            "ironwood_actions_memos_digest": __import__("v6_sighash")
            .ironwood_actions_memos(actions)
            .hex(),
            "ironwood_actions_noncompact_digest": __import__("v6_sighash")
            .ironwood_actions_noncompact(actions)
            .hex(),
            "ironwood_digest_v6": ironwood_d.hex(),
            "txid_digest_v6": txid_d.hex(),
            "transparent_scripts_digest": t_auth.hex(),
            "sapling_auth_digest_v6": s_auth.hex(),
            "orchard_auth_digest_v6": o_auth.hex(),
            "ironwood_auth_digest_v6": i_auth.hex(),
            "auth_digest_v6": auth_d.hex(),
            "sighash": sighash_v6_fully_shielded(
                branch=BRANCH_ID,
                header_d=header_d,
                transparent_d=transparent_d,
                sapling_d=sapling_d,
                orchard_d=orchard_d,
                ironwood_d=ironwood_d,
            ).hex(),
        },
        "notes": [
            "anchor в векторе — placeholder: при предподписи он ещё не выбран (ZIP-229 выносит anchor в авторизующие данные); "
            "в авторизующих данных он появляется при финализации, не меняя txid и подписи",
            "empty-компоненты (transparent/sapling/orchard) — хэш пустого входа под персонализацией узла",
            "вторая реализация — Rust в zbond-escrow-cet; Python-функции v6_sighash.py — транскрипция текста ZIP",
        ],
    }


def main(argv):
    here = os.path.dirname(os.path.abspath(__file__))
    base = argv[1] if len(argv) > 1 else os.path.join(here, "..", "test-vectors")
    v = generate()
    path = os.path.join(base, "v6-sighash.json")
    with open(path, "w", encoding="utf-8") as f:
        json.dump(v, f, ensure_ascii=False, indent=2)
        f.write("\n")
    print(f"wrote {path} ({os.path.getsize(path)} bytes)")
    print("sighash:", v["digests"]["sighash"])
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
