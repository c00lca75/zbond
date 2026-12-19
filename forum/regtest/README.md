# Локальная сеть Zcash (Regtest) для демо казны ZBOND

## Что это

Своя одноузловая сеть Zcash на локальной машине: настоящий `zebrad`, настоящий `lightwalletd`
и кошелёк `zingo-cli`. Монеты добываются бесплатно и мгновенно, без тестнета и крана.
Активны все обновления до NU7 включительно, в том числе пул **Ironwood**.

| Компонент | Версия | Откуда |
|---|---|---|
| `zebrad` | 8.0.0-rc.1 (та же версия, что на публичном тестнет-сервере) | crates.io |
| `lightwalletd` | v0.6.3 (gRPC-протокол v0.6.0; поддерживает Ironwood и tx v6) | github.com/zcash/lightwalletd, тег `v0.6.3` |
| `zingo-cli` | 0.5.0 (zingolib 8.0.0, pepper-sync 0.7.0), **с патчем** (см. ниже) | crates.io |

## Зачем

- Проверять реальные транзакции Ironwood: shielded-coinbase, отправку с memo, обработку
  в `lightwalletd` и кошельке. Так платят залоги и сборы с хэшем в memo.
- Не зависеть от тестнет-монет и чужих серверов. Цепочку можно стереть и начать заново за минуту.

## Важно про номера обновлений

**Ironwood — это NU6.3 (ZIP-326), а не NU7.** NU7 (ZIP-259: блок 25 с, только tx v5/v6)
идёт следом. В этой сети обе активны с высоты 1, как на Mainnet после 2026-11-06
(NU6.3 на h=3 428 143, NU7 на h=3 543 405). С NU6.3 платёж на Orchard-получатель UA
попадает в пул Ironwood. Транзакции здесь имеют версию v6 и бандл `ironwood`.

## Как

### Сборка (один раз)

```sh
./build.sh /path/to/prefix          # zebrad ~10 мин, zingo-cli ~4 мин, lightwalletd ~40 с (4 CPU)
export ZBOND_REGTEST_BIN=/path/to/prefix/bin
```

Во время сборки нужно около 4 ГБ (`target-*`, кэш Go). После сборки рабочий каталог можно удалить,
останутся три бинарника (~230 МБ).

### Запуск, добыча, оплата, остановка

```sh
export ZBOND_REGTEST_BIN=...            # каталог с zebrad, lightwalletd, zingo-cli
./up.sh /path/to/data [110]           # запуск; добывает блоки до высоты 110; печатает ENDPOINTS
./mine.sh 10                          # 10 блоков, coinbase -> miner_address (UA кошелька), memo из конфига
./mine.sh 5 tmBsTi2x...               # generatetoaddress на любой адрес
./pay.sh <uregtest1...> 100000 <hex>  # shielded-платёж Ironwood с memo, затем добывает 1 блок
./down.sh /path/to/data [--wipe]      # остановка (--wipe стирает данные)
python3 lwd-info.py 127.0.0.1:9067    # GetLightdInfo в JSON
```

`up.sh` идемпотентен: запущенные сервисы не трогает, данные и кошелёк сохраняет. При первом запуске он:
1. запускает `zebrad`;
2. запускает `lightwalletd`;
3. создаёт кошелёк из тестовой фразы (`abandon … art`, только для regtest);
4. перезапускает `zebrad` с `miner_address` = UA кошелька;
5. добывает блоки.

UA этого кошелька содержит только Orchard-получатель, поэтому coinbase сразу попадает в Ironwood.
Порты задаются через переменные в `env.sh`: RPC `18232`, P2P `18344`, gRPC `9067`, HTTP `9068`.
Всё слушает только `127.0.0.1`.

### Файлы

| Файл | Назначение |
|---|---|
| `zebrad-regtest.toml` | шаблон конфига zebrad: `Regtest`, все NU с высоты 1, RPC без аутентификации на 127.0.0.1, `miner_address`, `miner_memo` |
| `env.sh` | общие настройки (порты, пути, тестовая фраза, `ZINGO_REGTEST_NU7=1`), функции `rpc`, `zingo` |
| `up.sh` / `down.sh` | запуск и остановка; флаги `lightwalletd` — массив `LWD_FLAGS` в `up.sh` |
| `mine.sh`, `mine-gbt.py` | добыча: через `getblocktemplate` + `submitblock` (memo из конфига) или через `generatetoaddress` |
| `pay.sh` | `zingo-cli quicksend` с memo + 1 блок |
| `lwd-info.py` | `GetLightdInfo` по plaintext gRPC без сгенерированных стабов |
| `build.sh`, `zingo-nu7-env.patch` | сборка всех трёх программ и патч zingo |
| `e2e.sh` | сквозной прогон форума с настоящей выплатой казны (D-82, шаг 2), см. ниже |
| `escrow-e2e.sh` | эскроу сделки FROST 2 из 3 (покупатель, продавец, арбитр): три сценария с настоящими транзакциями, см. ниже |
| `escrow-sealed-e2e.sh` | эскроу с запечатанным местом арбитра (D-84): DKG двух сторон, печати в цепочке форума, спор → жребий → выдача → арбитр + покупатель, см. ниже |
| `escrow-stake-e2e.sh` | комиссия и залог арбитра (D-86, D-87): `ArbRegister`, залог на P2SH (арбитр ∧ комитет, CLTV), проверки мест, жребий только среди арбитров с залогом, выход комиссии, двойное решение → `StakeSlash` → штраф 100 % в пул суда, возврат после `refund_after`; сделка (g): арбитр по выбору сторон (§15.12) — обе печати называют одного, `arb-accept`, депозит только после согласия, назначение без жребия, `release` с комиссией выбранному |
| `demo-escrow.sh` | демо одной командой: запуск regtest при необходимости, сборка, `escrow-sealed-e2e.sh`, итог для зрителей, видео (`VIDEO=1`) |

Флаги `lightwalletd`:
`--no-tls-very-insecure --grpc-bind-addr 127.0.0.1:9067 --http-bind-addr 127.0.0.1:9068
--rpchost 127.0.0.1 --rpcport 18232 --rpcuser zbond --rpcpassword zbond --data-dir $D/lwd --log-file $D/logs/lightwalletd.log`.

### Сквозной прогон: голосование → настоящая выплата казны

```sh
export ZBOND_REGTEST_BIN=... ZBOND_REGTEST_DATA=...
./e2e.sh /path/to/fresh-dir
```

Шаги: ключ казны FROST 2 из 3 → пополнение казны, кошельков участников и кошелька якорей (`pay.sh`) → genesis devnet
с UFVK казны и UFVK кошелька якорей →
ID и ники → предложение (залог из кошелька alice, двоичный memo `FeePay`) → зашифрованные голоса → подсчёт →
`ValidatorConfirm` 2 из 3 → `zbond execute`: PCZT, Halo2, `policy_check` каждого места, FROST 2 из 3, рассылка → блок →
`SpendExecuted` → `getrawtransaction … 1` → баланс получателя по его IVK → ожидание, пока добыты якоря до блока
`SpendExecuted` и ещё `zc_conf` блоков → `zbond-verify` (VERIFIED, по строке OK на каждый якорь, без WARN `anchors`).
Якоря (`50-governance.md` §10 п. 4): лидер (`zbond-node --anchor-wallet`) шлёт из кошелька якорей выход 0 zat самому себе с memo
`H("ZKF_Anchor_v1", …)` каждые `ANCHOR_EVERY` (30) блоков devnet и на каждом блоке с событием §9 (итог подсчёта, одобрение,
`SpendExecuted`); `zbond-verify` находит их своим сканом UFVK кошелька якорей из genesis. Пока работает devnet,
скрипт добывает блок каждые `MINE_EVERY` секунд через `mine.sh` (не `generate`). Каталог должен быть новым.
Не запускать `cargo` в этом же `forum/target` во время прогона: пересборка без фичи `testnet` подменит бинарники.

### Эскроу сделки: три сценария

```sh
export ZBOND_REGTEST_BIN=... ZBOND_REGTEST_DATA=...     # regtest уже запущен (up.sh); скрипт его не трогает
./escrow-e2e.sh /path/to/fresh-dir
```

Кошельки покупателя и продавца (`wallet new`), ключ арбитра, пополнение покупателя из zingo (`pay.sh`). Для каждой
сделки — своя группа FROST 2 из 3 и свой адрес, проверка записи и долей всеми тремя, депозит из кошелька покупателя
(memo депозита), `escrow status` = FUNDED, затем:
(a) покупатель (подтвердил получение) + продавец → `release`;
(b) арбитр выносит `release` → арбитр + продавец; перед этим живые отказы: покупатель без подтверждения, арбитр на
`refund` при решении `release`; после — `refund` уже невозможен (эскроу потрачен);
(c) арбитр выносит `refund` → арбитр + покупатель; перед этим отказ продавца, не согласного на возврат.
Каждая выплата: PCZT + Halo2, политика каждой стороны на своей копии, FROST, извлечение с полной проверкой, рассылка,
блок (`mine.sh`), `escrow verify` (выход по OVK эскроу) и рост баланса получателя по его собственному скану ровно на
`amount − 10 000`. В конце — `ESCROW E2E OK`. Ключи создаются в рабочем каталоге (umask 077); его не коммитить.

### Эскроу с запечатанным местом арбитра (D-84)

```sh
export ZBOND_REGTEST_BIN=... ZBOND_REGTEST_DATA=...     # regtest уже запущен; BIN_DIR — бинарники с фичей testnet
RELEASE=1 ./escrow-sealed-e2e.sh /path/to/fresh-dir
```

`RELEASE=1` — оптимизированные бинарники (`target/release`). Каждый шаг CLI заново воспроизводит цепочку форума и проверяет
ML-DSA-сертификат каждого блока; в debug-сборке это ~17 мс на блок, и сделка (f) с ожиданием эпох идёт часы.

Поднимает devnet форума (`zbond genesis --escrow-sealed`, лидер `zbond-node` на `PORT`, по умолчанию 7681; казна — мок, эскроу
её не касается). Для каждой сделки: DKG двух дилеров (`zbond-testnet escrow sealed-dkg start|reveal|share|finish`) в двух
РАЗНЫХ каталогах с обменом только файлами commit/reveal и долей для партнёра, повтор при нечётном ỹ; обе стороны получают
один `setup_hash`; `EscrowSeal` обеих сторон → `SealAck` трёх валидаторов (каждый открывает свои кусочки и сверяет с
коммитментами по своему воспроизведению) → `check-opened` (шлюз депозита) → депозит. Затем:
(a) покупатель + продавец → `release`, `EscrowDone`; спора, назначения и выдачи нет — место 3 не распечатывалось;
(b) живые отказы (c): выдача до спора — своя проверка валидатора и STF (`E_ESC_NO_ARBITER`), `collect` до назначения,
продавец + арбитр без доли арбитра, спор не стороны (`E_ESC_NOT_PARTY`); `DisputeOpen` покупателя → `ArbiterAssigned`
жребием на следующем блоке → одна выдача (ниже порога, `collect` отказывает) → вторая → `collect` назначенного арбитра
(не назначенный — отказ) → решение v2 → отказ решения чужого арбитра и чужого исхода → арбитр + покупатель → `refund`,
`EscrowDone`;
каждый жребий ждёт маяк (D-94): хэш блока Zcash `z = tip + beacon_k`, голоса `BeaconVote` двух валидаторов (отказ
`NOT_YET`, пока блока `z` нет, и проверка, что жребия нет после одного голоса);
(f) эпохи ключей мест (D-93): `seat-key` трёх валидаторов → сделка под ключами новой эпохи → отказ `forget`, пока
открытая сделка на старом ключе → ключи следующей эпохи → `rotate` (перепечатывание) и `forget` у каждого →
`open-check --from-seals` отказывает (старые ключи уничтожены), перепечатанные кусочки открываются → спор продавца →
маяк → выдача из перепечатанных кусочков → `refund`;
`zbond-verify` пересчитывает цепочку и жизненный цикл эскроу. В конце — `SEALED ESCROW E2E OK`.

**Демо одной командой (для показа):** `./demo-escrow.sh /path/to/fresh-dir`. Поднимает regtest через `up.sh`, только если он не
отвечает, всегда собирает бинарники с фичей `testnet` (инкрементально), запускает `escrow-sealed-e2e.sh` (сделки a, b, d, e, f) на release-сборке
и печатает итог простыми словами: кто сколько получил, номера блоков и txid, список отказанных попыток, число проверок
`zbond-verify`. Полный вывод — в `run.log`, итог — в `summary.txt`. С `VIDEO=1` (и `VIDEO_LANG=en|ru`) из того же `run.log`
рендерится запасное видео (`crates/zbondd/video/record-sealed.js`, см. README там).

## Что проверено (2026-12-13)

- `getblockchaininfo` возвращает все upgrades `active` с высоты 1, `consensus.chaintip = 77190ad9` (NU7).
- **Shielded coinbase работает.** `mining.miner_address` = UA с Orchard-получателем, coinbase — tx v6:
  `vout = 0`, 1–2 действия `ironwood`. Zebra выбирает пул сама: Ironwood от NU6.3, Orchard между NU5 и NU6.3.
  Так можно добывать прямо в казну форума: `miner_address` = UA казны.
  Ограничения:
  - coinbase созревает через 100 блоков;
  - один `miner_address` на запуск zebrad; для другого адреса без перезапуска есть `generatetoaddress`,
    но про memo см. ниже.
- `lightwalletd` идёт за добычей: `blockHeight` в `GetLightdInfo` равен tip. `consensusBranchId` = `77190ad9`.
- Кошелёк делает следующее:
  - видит shielded coinbase в Ironwood (`memos: ["zbond-regtest coinbase"]`) и тратит созревший;
  - получает transparent coinbase и переводит его в Ironwood через `quickshield` (tx v6, 12 входов → 2 действия Ironwood);
  - **отправляет shielded-платёж Ironwood с memo на произвольный UA.** Платёж — tx v6, без transparent-частей,
    2 действия Ironwood, комиссия 10 000 зат. Второй кошелёк получил его как `pools_received: ["Ironwood"]`
    с тем же memo.

## Ограничения и известные проблемы

1. **`generate` и `generatetoaddress` пишут в memo shielded-coinbase 512 случайных байт**
   (`randomize_coinbase_data` в zebra-rpc 24.0.0: так coinbase уникален в форках). Если такой выход
   принадлежит кошельку zingo, синхронизация падает навсегда:
   `Sync error. caused by: scan error caused by: invalid memo bytes caused by: Invalid UTF-8: invalid utf-8 sequence of 1 bytes from index 0`.
   Поэтому `mine.sh N` без адреса добывает через `getblocktemplate` (`mine-gbt.py`): там memo = `miner_memo`.
   `generatetoaddress` безопасен для transparent-адресов и для адресов, которыми zingo не владеет.
   Сканер казны форума тоже должен терпеть произвольный (не UTF-8) memo в coinbase.
2. **zingo-cli 0.5.0 без патча не работает с NU7 на regtest.** В `zingo_common_components` 0.4.0
   `ActivationHeights::default()` для regtest задаёт NU5…NU6.3 = 1, а NU7 = `None`, и флага, чтобы это изменить,
   нет. Тогда кошелёк подписывает транзакцию под ветку NU6.3, и zebrad отвечает:
   `transaction did not pass consensus validation: transaction uses an incorrect consensus branch id`.
   Патч `zingo-nu7-env.patch` берёт высоту NU7 из `ZINGO_REGTEST_NU7` (`env.sh` ставит `1`).
   Без переменной поведение как у upstream.
3. **Сборка zingo-cli с `--no-default-features --features nakednet-test-mode`.** Сборка по умолчанию (`nym`)
   выходит в сеть только через микс-сеть Nym. Без `nym` и без этого флага она работает только офлайн:
   `this build has no mixnet capability, so Offline Mode is its only mode`. Для localhost это допустимо;
   при каждом запуске zingo печатает предупреждение `WARNING: this build carries nakednet-test-mode`.
4. **`--waitsync` возвращается, только если кошелёк создан с `--waitsync`.** Флаг «остановить синхронизацию
   по завершении» сохраняется в файле кошелька при создании. Если кошелёк создан с `--nosync`,
   любой `--waitsync` висит бесконечно. `up.sh` создаёт кошелёк правильно.
5. **`chainName` = `"test"`, а не `"regtest"`.** Zebra отдаёт `bip70_network_name()` = `test` для всех
   сетей, кроме Mainnet. `lightwalletd` передаёт это как есть. Отличать regtest по `chainName` нельзя;
   смотрите `saplingActivationHeight = 1` или префикс адресов `uregtest`/`tm`.
   `estimatedHeight` тоже бессмысленный (~20 млн).
6. **Время блоков — 2011 год.** Zebra на regtest сдвигает время минимально от genesis. В `datetime` транзакций — 2011 год.
7. **Награда мала и падает.** На regtest халвинг частый: сейчас 2.0833 ZEC за блок. Демо хватит,
   но тысячи блоков подряд добывать бессмысленно.
8. **Memo в `pay.sh` — текст.** CLI zingo принимает memo строкой UTF-8, поэтому в memo кладётся ASCII-текст
   hex-строки, а не сырые байты. Обратно: `bytes.fromhex(memo_text)`.
9. **Порядок `getblocktemplate`.** Zebra готовит шаблоны заранее. `mine-gbt.py` ждёт (до 30 с), пока
   шаблон включит все транзакции из mempool, иначе блок может выйти пустым.
10. **Только для локальной отладки.** RPC без аутентификации, gRPC без TLS, тестовая фраза общеизвестна.
