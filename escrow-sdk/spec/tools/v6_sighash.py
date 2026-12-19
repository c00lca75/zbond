#!/usr/bin/env python3
"""Нормативная Python-транскрипция sighash v6 (ZIP-244 + ZIP-229) для тест-векторов EP-1.

Единственный источник — текст ZIP. Используется двумя способами:
  1) gen_v6_sighash.py строит spec/test-vectors/v6-sighash.json (до кода, правило HANDOFF §4);
  2) check_vectors.py (check_v6_sighash) пересчитывает дайджесты из сырых полей и сверяет.
Когда появится крейт `zbond-escrow-cet`, Rust-реализация станет второй независимой стороной:
вектор проверяется «Python-транскрипция ↔ Rust» побайтно.
"""

import hashlib
import struct


def bl(person: bytes, data: bytes) -> bytes:
    assert len(person) <= 16
    return hashlib.blake2b(
        data, digest_size=32, person=person.ljust(16, b"\0")
    ).digest()


def branch_bytes(branch: int) -> bytes:
    return struct.pack("<I", branch)


def stream(label: str, n: int) -> bytes:
    """Детерминированный поток байтов для тест-векторов.

    Ключ потока — 16-байтовая персонализация `ZBONDTestVecKey_1`, соответствующая домену
    «ZKF test vector key» (ПР-36, DS §14.13: только тесты, в сети запрещён) — сам домен
    19 байт и персонализацией BLAKE2b быть не может.
    """
    out = b""
    i = 0
    while len(out) < n:
        out += bl(b"ZBONDTestVecKey_1", label.encode() + b"[" + str(i).encode() + b"]")
        i += 1
    return out[:n]


# --- компоненты дайджест-дерева (ZIP-244; v6-правки ZIP-229) -----------------------------


def header_digest(
    version: int, vgid: int, branch: int, lock_time: int, expiry_height: int
) -> bytes:
    data = struct.pack("<IIIII", version, vgid, branch, lock_time, expiry_height)
    return bl(b"ZTxIdHeadersHash", data)


def transparent_digest_empty() -> bytes:
    return bl(b"ZTxIdTranspaHash", b"")


def sapling_digest_empty_v6() -> bytes:
    # узел sapling_digest не менялся (ZIP-229: «not changed directly»); у CET компонента пустая
    return bl(b"ZTxIdSaplingHash", b"")


def orchard_digest_empty_v6() -> bytes:
    # v6: узел изменён (без anchorOrchard) → своя персонализация даже для пустой компоненты
    return bl(b"ZTxIdOrchardH_v6", b"")


def ironwood_actions_compact(actions) -> bytes:
    data = b"".join(
        a["nullifier"] + a["cmx"] + a["ephemeral_key"] + a["enc_ciphertext"][0:52]
        for a in actions
    )
    return bl(b"ZTxIdIrnActCH_v6", data)


def ironwood_actions_memos(actions) -> bytes:
    data = b"".join(a["enc_ciphertext"][52:564] for a in actions)
    return bl(b"ZTxIdIrnActMH_v6", data)


def ironwood_actions_noncompact(actions) -> bytes:
    data = b"".join(
        a["cv"] + a["rk"] + a["enc_ciphertext"][564:580] + a["out_ciphertext"]
        for a in actions
    )
    return bl(b"ZTxIdIrnActNH_v6", data)


def ironwood_digest_v6(actions, flags: int, value_balance: int) -> bytes:
    d = bl(
        b"ZTxIdIronwd_H_v6",
        ironwood_actions_compact(actions)
        + ironwood_actions_memos(actions)
        + ironwood_actions_noncompact(actions)
        + struct.pack("<B", flags)
        + struct.pack("<q", value_balance),
    )
    return d


def ironwood_auth_digest_v6(
    proofs: bytes, sigs: bytes, binding: bytes, anchor: bytes
) -> bytes:
    # v6: anchorIronwood — авторизующие данные, идёт последним (ZIP-229 «Anchor commitment (version 6)»)
    return bl(b"ZTxAuthIrnwdH_v6", proofs + sigs + binding + anchor)


def orchard_auth_digest_empty_v6() -> bytes:
    return bl(b"ZTxAuthOrchaH_v6", b"")


def sapling_auth_digest_empty_v6() -> bytes:
    return bl(b"ZTxAuthSapliH_v6", b"")


def transparent_scripts_digest_empty() -> bytes:
    return bl(b"ZTxAuthTransHash", b"")


def txid_digest_v6(
    branch: int,
    header_d: bytes,
    transparent_d: bytes,
    sapling_d: bytes,
    orchard_d: bytes,
    ironwood_d: bytes,
) -> bytes:
    return bl(
        b"ZcashTxHash_" + branch_bytes(branch),
        header_d + transparent_d + sapling_d + orchard_d + ironwood_d,
    )


def auth_digest_v6(
    branch: int,
    transparent_auth: bytes,
    sapling_auth: bytes,
    orchard_auth: bytes,
    ironwood_auth: bytes,
) -> bytes:
    return bl(
        b"ZTxAuthHash_" + branch_bytes(branch),
        transparent_auth + sapling_auth + orchard_auth + ironwood_auth,
    )


def sighash_v6_fully_shielded(**kw) -> bytes:
    """Для транзакции без transparent-входов sighash = txid (ZIP-244: «the txid may be signed directly»)."""
    return txid_digest_v6(
        kw["branch"],
        kw["header_d"],
        kw["transparent_d"],
        kw["sapling_d"],
        kw["orchard_d"],
        kw["ironwood_d"],
    )
