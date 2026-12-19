# Отчёт о проверке ветки после ребрендинга ZBOND

Дата: 2026-12-19. Ветка `test/coverage` (worktree `/home/cabbit/Projects/zbond-tests`), база — коммит
`ab82442` («web tests: accept legacy ZKF_* environment names»), поверх ребрендинга `e197eb2`.
Инструменты: rustc/cargo 1.100.1, Node 26.15.0, Python 3.14.10, bash 5. `zebrad`, `lightwalletd`, `zingo-cli`,
`zcashd` в системе отсутствуют.

Задача проверки: подтвердить, что ребрендинг не изменил поведение и форматы, прогнать всё, что можно прогнать
без Zcash-сети, добавить недостающие тесты на совместимость (старые имена переменных, миграция развёртывания).
Продуктовый код не менялся: только тесты, `check.sh` и этот отчёт.

## 1. Сводка прогонов

| Проверка | Команда | Результат |
|---|---|---|
| Форматирование | `cargo fmt --all --check` | PASS |
| Clippy (`-D warnings`, все фичи, тесты) | `cargo clippy -q --workspace --all-features --tests -- -D warnings` | PASS (0 предупреждений) |
| Целевые тесты | `cargo test -q -p zbond-gov-core -p zbond-chat -p zbond-webgate` | `zbond-chat`, `zbond-webgate` — PASS; `zbond-gov-core` — FAIL (устаревшие векторы, см. §3.3) |
| Весь workspace | `cargo test --workspace --all-features --no-fail-fast` | **334 passed, 13 failed** (68 тестовых целей) |
| Python-модели векторов | `check_created_window.py`, `check_dc_escrow.py`, `check_dc_typed.py`, `check_escrow_sealed.py`, `check_escrow_stake.py`, `check_escrow_epochs.py`, `check_arb_elect.py` | PASS 7/7 |
| UI (node) | `node --test crates/zbondd/ui-src/tests/util.test.mjs` | PASS 21/21 |
| Relay/шлюз (shell) | `web/tests/relay-quota.sh`, `relay-namespace.sh`, `submit-rate.sh`, `proxy.sh` | PASS 4/4 (`QUOTA OK`, `NAMESPACE OK`, `SUBMIT RATE OK`, `PROXY OK`) |
| Синтаксис скриптов | `bash -n` по всем 42 `*.sh` в дереве | PASS, 0 ошибок |
| **Новые** тесты развёртывания | `deploy/tests/legacy-env.sh`, `validators-beacon-env.sh`, `install-migration.sh` | PASS (см. §2) |
| **Новый** тест доменов | `cargo test -p zbond-gov-core --test hash_domains` | 1 PASS, 1 FAIL — FAIL намеренно фиксирует дефект §3.1 |

Живые проверки (Zcash regtest: `regtest/demo-escrow.sh`, `escrow-stake-e2e.sh`, `web/tests/mixed-escrow.sh`,
`testnet-smoke.sh`) **не запускались**: нет бинарников `zebrad`/`lightwalletd`/`zingo-cli`. Соответствующие
Rust-тесты помечены `#[ignore]` и в прогон не входят.

## 2. Что добавлено

### 2.1 `forum/deploy/tests/legacy-env.sh` — старые имена `ZKF_*` в переменных окружения

10 разделов, офлайн, без root. Проверяет `deploy/legacy-env.sh`:

- старое значение используется только когда новое не задано, и **экспортируется** (видно дочернему процессу);
- новое значение побеждает, предупреждения нет (и наоборот: предупреждение ровно одно, в stderr);
- ни одного из имён нет — ничего не появляется, тишина;
- несколько имён в одном вызове разрешаются независимо;
- срезается только префикс `ZBOND_` (`ZBOND_REGTEST_DATA` ↔ `ZKF_REGTEST_DATA`, не `ZKF_ZBOND_…`);
- **пустое** новое значение считается незаданным (задокументированное поведение `${!n:-}`, совпадает с
  `zbond-validators.sh`, см. 2.2);
- значение копируется дословно: `a|b&c\d $HOME \`id\` $(id)` не подвергается подстановке (проверяется, что в
  выводе нет `uid=`);
- старое имя и посторонние переменные не меняются; двойной `source` безопасен;
- все шесть скриптов (`deploy/local-up.sh`, `deploy/web-testnet/chain-init.sh`, `regtest/env.sh`,
  `web/tests/{mixed-escrow,testnet-smoke,walk}.sh`) действительно зовут helper; у исполняемых есть
  `set -euo pipefail`.

### 2.2 `forum/deploy/tests/validators-beacon-env.sh` — `ZKF_DEMO_BEACON_K` в `zbond-validators.sh`

Скрипт валидаторов работает вечно, поэтому запускается под `timeout 2` с `BIN_DIR`, указывающим на шимы
`zbond`/`zbond-testnet`: шим `zbond` записывает `ZBOND_DEMO_BEACON_K`, который получил цикл, шим `zbond-testnet`
не отдаёт tip (сеть не трогается). Кейсы: только legacy → значение и предупреждение; оба заданы → новое, тихо;
ни одного → тестовый дефолт 12 (А-70); новое `0` → `0` (не пустое, legacy не подхватывается); новое пустое → legacy;
значение экспортируется в дочерний процесс.

### 2.3 `forum/deploy/tests/install-migration.sh` + `install-migration-sandbox.sh` — миграция `zkf-*` → `zbond-*`

Два слоя.

*Статический* (всегда): набор legacy-юнитов (`zkf-webgate`, `-main`, `-node`, `-validators`), каталог
`/var/lib/zkf-web`, пользователь `zkfweb`; порядок `systemctl stop` → `disable` → `mv` → `*.pre-zbond` →
`daemon-reload`; все sed-замены (пути, имена бинарников, `User=`/`Group=`, `After=`/`Requires=`); установка
`zbond-validators.sh`; отказ при двух каталогах данных (`exit 3`); что `package.sh` кладёт в архив
`install.sh`, оба юнита, скрипт валидаторов и `legacy-env.sh`.

*Поведенческий*: настоящий `install.sh` выполняется в одноразовом mount+user namespace
(`unshare -m --map-auto --map-root-user`), где `/etc`, `/var/lib` и `/opt` — tmpfs, а `systemctl`, `caddy`,
`curl`, `ss`, `sleep` — шимы с журналом вызовов. Реальные `/var/lib`, `/etc`, systemd не затрагиваются;
если unprivileged userns недоступен, слой печатает `SKIP` с причиной. Сценарии:

| Сценарий | Что проверяется |
|---|---|
| `fresh` | чистая установка: пользователь/каталоги/владельцы, юнит webgate с LWD и `--mirror`, миграция не запускается, `*.pre-zbond` не появляются |
| `old-chain` | старый юнит **с** `--empty-ms` (как в выпущенном до ребрендинга шаблоне): каталог данных переехал с содержимым и владельцем, `zkfweb` → `zbondweb` (home, shell, группа), юниты переписаны (нет `zkf`-путей/имён), сохранены `--zc-start-tip 100 --anchor-every 200`, ровно один `--empty-ms`, webgate получил `--node-port 7691`, `zbond-validators.sh` установлен в `/opt`, порядок вызовов systemctl, второй запуск идемпотентен |
| `old-chain-noempty` | то же для ещё более старого юнита без `--empty-ms`: ровно одно добавление |
| `still-listening` | `ss` показывает занятый 8790 → `exit 4`, юнит webgate не пишется |
| `conflict` | есть и `/var/lib/zkf-web`, и `/var/lib/zbond-web` → `exit 3`, ничего не слито и не перезаписано |
| `bad-domain` | `DOMAIN='bad domain'` → `exit 2` до любых изменений, systemctl не вызывается |

Мутационная проверка (тест не «зелёный всегда»): удаление `--node-port 7691`, удаление `usermod -d`,
перестановка `stop` после `mv` — каждая правка роняет тест (статический слой и/или поведенческий).

Ограничения: настоящие systemd/apt/caddy, ветка «caddy отсутствует → `apt-get install`», несколько `MIRRORS`,
`LWD_MAIN` и сетевой `curl` не проверяются (шимы).

### 2.4 `forum/crates/zbond-gov-core/tests/hash_domains.rs` — инвариант «домены не переименовываются»

Статический аудит по исходникам всех крейтов (не тестовых модулей):

1. каждый литерал, переданный в `h`, `h_parts`, `h512_parts`, `hq`, `hq_parts`, `personal`, ≤ 16 байт
   (иначе `hash::personal` паникует, а хэш молча становится другим);
2. ни одна over-long константа-домен не передаётся в эти функции (у `escrow-seal` свои `h_esc`/`hq_esc`, где
   длинная метка — это вход хэша, а не personalization; такие теги допустимы);
3. набор доменов `ZKF_*` (62 имени) **запинен**: ребрендинг не должен их менять, потому что это формат на проводе;
4. домены Python-модели (`gov_ref.py`, `dc_ref.py`) — подмножество Rust-набора (модели не разъехались).

Сейчас п.1 красный — это дефект §3.1; пп.2–4 зелёные.

### 2.5 `forum/check.sh`

Добавлен шаг `deploy tests (legacy env names, validators beacon, zkf->zbond migration)`, который гоняет три
скрипта из 2.1–2.3 (миграция сама себя пропускает, если нет userns).

## 3. Найденные дефекты

### 3.1 НОВОЕ (ребрендинг): домены демо-ключей стали длиннее 16 байт

`crates/zbond-devnet/src/keys.rs:155,156,249`:

```
h_parts("zbonddemo_anon_ed", …)   // 17 байт
h_parts("zbonddemo_anon_ml", …)   // 17 байт
h_parts("zbonddemo_stk_secp", …)  // 18 байт
```

До ребрендинга было `zkfdemo_anon_ed` (15 байт) и `zkfdemo_stk_secp` (16 байт, ровно предел). BLAKE2b
personalization — 16 байт, `hash::personal` (`crates/zbond-gov-core/src/hash.rs:9`) паникует: `domain longer than
16 bytes is forbidden`.

Падают: `zbond-devnet --test escrow_sealed`: `stake_genesis_and_arb_register`, `sealed_escrow_lifecycle_on_devnet`
(любой путь, который выводит anon-ключи или secp-ключ стейка). Новый тест `hash_domains` ловит это же.

Правка (продуктовая, одна строка на домен): вернуть `zkfdemo_*` (тогда демо-кошельки и данные devnet остаются
совместимыми) или сократить до ≤16, например `zbondano_ed`, `zbondano_ml`, `zbondstk_secp`.

### 3.2 НОВОЕ (ребрендинг): 10-байтовая метка в 8-байтовый срез

`crates/zbond-gov-zcash/src/lib.rs:278`:

```rust
txid[8..16].copy_from_slice(b"zbondmock!");   // "zbondmock!" — 10 байт
```

Было `b"zkfmock!"` (8 байт). Паника `copy_from_slice: source slice length (10) does not match destination slice
length (8)`; падают `zbond-gov-zcash --test mock_flow`: `leader_and_validator_agree_and_stf_ingests`,
`validator_rejects_forged_omitted_and_fake_spent`.

Правка: 8-байтовая метка, например `b"zbondmk!"` (или `txid[8..18]` с изменением формы txid — хуже).

### 3.3 НОВОЕ (ребрендинг): демонстрационные метки в фикстурах переименованы, векторы не перегенерированы

В тестах и в `zbond-testnet` переименованы строки, которые попадают в **genesis** (и, значит, в `chain_id =
H(genesis)` → во все `block_hash`, `msg_id`, `state_root`):

| Коммит-вектор | Метка в векторе | Метка в коде сейчас | Файл |
|---|---|---|---|
| `stf-04-escrow.json` | `zkf-escrow-test` | `zbond-escrow-test` | `crates/zbond-gov-core/tests/escrow_stf.rs:69` |
| `stf-05`, `stf-06` | `zkf-escrow-stake-test` | `zbond-escrow-stake-test` | `crates/zbond-gov-core/tests/escrow_stake_stf.rs:114` |
| `stf-07-escrow-beacon-epochs.json` | `zkf-escrow-epoch-test` | `zbond-escrow-epoch-test` | `crates/zbond-gov-core/tests/escrow_epoch_stf.rs:90` |
| `es-stake.json` | `zkf-stake-arbiter`, `zkf-stake-seat-<v>` | `zbond-stake-…` | `crates/zbond-testnet/tests/stake_offline.rs:26,36,…` |

В ребрендинг-коммите перегенерированы только `es-crypto.json` и `manifest.json`, поэтому падают:
`zbond-gov-core`: `vector_stf_04`, `vector_stf_05`, `vector_stf_06`, `vector_stf_07`;
`zbond-testnet --test stake_offline`: `es_stake_vectors` («es-stake.json is stale»).

Для stf-04…07 Python-модель сходится с файлами (7/7), потому что реплеит от genesis **из файла**; расхождение —
только на стороне Rust-фикстуры. Для `es-stake` расхождение двустороннее: `docs/spec/tools/check_escrow_stake.py:427`
всё ещё выводит ключи из `zkf-stake-arbiter`, то есть после «перегенерации» вектора Python-проверка упадёт.
Поэтому «перегенерировать» и «поправить Python» — одно решение, а не два.

Рекомендация: **вернуть старые метки `zkf-…` в фикстурах** (это тестовые данные, ребрендинг им не нужен;
векторы и Python остаются как есть). Альтернатива — перегенерировать `stf-04..07` и `es-stake` **и** поправить
`check_escrow_stake.py` тем же коммитом. Решение за архитектором/оператором.

### 3.4 РАНЕЕ СУЩЕСТВОВАВШЕЕ: `localStorage` в UI против запрета в тесте безопасности

`zbondd --test security`: `ui_source_uses_no_forbidden_apis`, `ui_bundle_uses_no_forbidden_dom_apis`,
`real_socket_loopback_only_with_headers` (последний падает на той же проверке тела бандла).

Причина: `ui-src/src/views/HomeView.vue:6-8` и `ui-src/src/notify.js:10-18` используют `localStorage`
(настройка уведомлений), а `FORBIDDEN` в `security.rs:1024` запрещает `localStorage`. Код и ассерты в
`e197eb2^` те же (с ключом `zkf.notify.asked`) ⇒ **падало и до ребрендинга**, ребрендинг не виноват.

Это продуктовое решение: либо настройка уведомлений должна жить в хранилище (FE-1: только зашифрованное
хранилище/IndexedDB), либо для `notify.js`/`HomeView.vue` нужно документированное исключение в тесте (как
`VUE_INTERNAL` для бандла). Пока не решено — три теста красные.

### 3.5 Классификация 13 падений workspace

| Тест | Крейт | Причина | Статус |
|---|---|---|---|
| `stake_genesis_and_arb_register` | `zbond-devnet` | домен > 16 байт | НОВОЕ (§3.1) |
| `sealed_escrow_lifecycle_on_devnet` | `zbond-devnet` | домен > 16 байт | НОВОЕ (§3.1) |
| `leader_and_validator_agree_and_stf_ingests` | `zbond-gov-zcash` | 10 байт в 8 | НОВОЕ (§3.2) |
| `validator_rejects_forged_omitted_and_fake_spent` | `zbond-gov-zcash` | 10 байт в 8 | НОВОЕ (§3.2) |
| `vector_stf_04`, `05`, `06`, `07` | `zbond-gov-core` | устаревшие векторы | НОВОЕ (§3.3) |
| `es_stake_vectors` | `zbond-testnet` | устаревший вектор | НОВОЕ (§3.3) |
| `ui_source_uses_no_forbidden_apis` | `zbondd` | `localStorage` | РАНЕЕ (§3.4) |
| `ui_bundle_uses_no_forbidden_dom_apis` | `zbondd` | `localStorage` | РАНЕЕ (§3.4) |
| `real_socket_loopback_only_with_headers` | `zbondd` | `localStorage` в бандле | РАНЕЕ (§3.4) |
| `every_personalization_fits_16_bytes` | `zbond-gov-core` | новый тест-сторож | НОВОЕ, тот же §3.1 |

Итого: 10 новых (включая добавленный сторож) и 3 ранее существовавших.

## 4. Пробелы покрытия

- **Апелляция/суд.** Сценарный тест есть только в Rust: `escrow_elect_stf.rs:1111`
  (`upheld_appeal_slashes_removes_and_owes_the_victim`). В `docs/spec/test-vectors` нет вектора апелляции, в
  `docs/spec/tools` — нет модели: кросс-проверки Rust ↔ Python для `AppealOpen`/исхода апелляции нет.
  Коллегия/жребий покрыты `stf-08` + `check_arb_elect.py`.
- **Миграция развёртывания.** Покрыта новым сандбоксом (6 сценариев). Не покрыты: настоящие systemd/apt/caddy,
  установка Caddy при её отсутствии, несколько `MIRRORS`, `LWD_MAIN`, поведение при реально занятых портах
  (шим `ss`), SELinux/права вне tmpfs.
- **Relay/индекс.** Rust-тест только на зеркалирование (`zbond-webgate/tests/mirror.rs`); листинг/индекс relay
  проверяются shell-скриптами (`relay-namespace.sh`, `relay-quota.sh`), пагинация индекса и клиентский кэш —
  только косвенно через `zbond-chat` (25 тестов). Индексатор как таковой (`docs/architecture/33`) не покрыт.
- **UI.** Только `util.test.mjs` (21 тест, чистые функции). Компонентов (Vue), хранилища, IndexedDB-миграции
  после ребрендинга (`engine.js: keep the pre-rename IndexedDB name`) тестов нет; тест безопасности красный (§3.4).
- **Zcash.** Живые тесты (`live*.rs` — `#[ignore]`, `regtest/*`, `web/tests/mixed-escrow.sh`,
  `testnet-smoke.sh`) не запускались: нет бинарников.
- **WASM/браузер.** Замеры `research/wasm-bench/` и веб-клиент (D-88) не проверялись.

## 5. Порядок действий (предложение)

1. Починить §3.1 и §3.2 (продуктовый код, крипто/деньги — до коммита в основную линию, D-75).
2. Решить §3.3; рекомендую вернуть метки `zkf-…` в фикстурах (векторы и Python тогда согласованы без правок).
3. Решить §3.4 (настройка уведомлений: хранилище или исключение в тесте).
4. После этого `forum/check.sh` должен быть зелёным; новый тест `hash_domains` останется красным до §3.1 —
   это намеренный сторож, а не сломанный тест.
