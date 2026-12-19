# Server package: the web version (this is what runs zbond.cc)

This deploys the browser build of ZBOND. One server runs the gateway and HTTPS; it holds no keys. Account, wallet,
deal chat, FROST escrow and Halo 2 proofs all run in the visitor's browser.

```
browser ── HTTPS ── Caddy (TLS, gzip) ── zbond-webgate 127.0.0.1:8790 ─┬─ static: web/dist (UI, engine.js, zbondd_web.wasm)
                                                                     ├─ /relay/*  blob folder b/ of the shared relay (ciphertext only; nothing else of the relay is reachable)
                                                                     ├─ /lwd/*    gRPC-web → public testnet lightwalletd (TLS)
                                                                     └─ /node/*   forum chain node (read routes + submit), when chain-init.sh ran
Caddy /main/lwd/* ── zbond-webgate-main 127.0.0.1:8791 ── gRPC-web → mainnet lightwalletd (accounts switched to mainnet)
```

## One command (fresh Ubuntu 24.04 / Debian 13 server)
```bash
sudo apt-get install -y git && git clone https://github.com/c00lca75/zbond ~/zbond && sudo ~/zbond/forum/deploy/web-testnet/bootstrap.sh
```
(or clone `git@github.com:c00lca75/zbond.git` with an SSH key.) `bootstrap.sh` installs the tools, builds
the package, installs it under `<public-ip-with-dashes>.sslip.io` (or `DOMAIN=…`), then asks for the keys of the
arbiter accounts (one is enough) you make in the browser and starts the forum chain (`CHAIN=0`: web only). Ports 80 and 443 must be
reachable from the internet. Update: `cd ~/zbond && git pull && sudo forum/deploy/web-testnet/bootstrap.sh`.
Checked on 18 Dec in a clean `ubuntu:24.04` container: tools and the package build pass from nothing; the install step
needs systemd. Install, `chain-init.sh`, an update (`install.sh` again) and a reboot were checked in an
`ubuntu:24.04` container with systemd as init: all four services come back and the chain keeps its height (audit А-88).

## Upgrade from a pre-rename deployment (`zkf-*`)

`install.sh` migrates an existing server automatically:

- stops and disables `zkf-webgate`, `zkf-webgate-main`, `zkf-node`, `zkf-validators`;
- moves `/var/lib/zkf-web` to `/var/lib/zbond-web` (the chain, relay, pack and Zcash keys stay);
- renames the `zkfweb` user/group to `zbondweb` when possible;
- keeps the old unit files as `*.pre-zbond`, then rewrites the node and validators units with the new paths,
  user and binary names, keeping the old Zcash anchor/treasury arguments;
- if both `/var/lib/zkf-web` and `/var/lib/zbond-web` exist, it refuses to merge them — move one aside first.

The old `ZKF_*` environment names are still accepted by the deploy/regtest scripts (with a warning); the new names
are `ZBOND_*`. The chain itself stays compatible because the cryptographic domains were not renamed.

## What you need
- A Linux VPS with Ubuntu 24.04 or Debian 13, x86_64. 1 vCPU, 1 GB RAM and 10 GB disk are enough: the gateway is
  stateless except for the relay directory.
- A domain name whose A/AAAA record points to the VPS, and ports 80 and 443 open. Caddy gets the certificate itself.
  HTTPS is required: browsers give WebCrypto and SharedWorker only to secure pages.
  No domain of your own: use `<ip-with-dashes>.sslip.io` (e.g. `203-0-113-7.sslip.io` for 203.0.113.7). It resolves
  to that IP, so Caddy gets a certificate for it and passkeys accept it.

## Build from scratch (fresh Ubuntu 24.04 / Debian 13, about 15 minutes)
The gateway binary needs glibc ≥ 2.39, so build on the same OS as the server, or on the server itself.
```bash
sudo apt update && sudo apt install -y build-essential git curl pkg-config python3 python3-pip ca-certificates
curl -fsSL https://deb.nodesource.com/setup_20.x | sudo -E bash - && sudo apt install -y nodejs   # Ubuntu 24.04 apt has Node 18
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y && . "$HOME/.cargo/env"
rustup target add wasm32-wasip1
pip install --user --break-system-packages ziglang   # web/build.sh finds it through `import ziglang`
node -v                                              # v20.x
git clone https://github.com/c00lca75/zbond   # or git@github.com:c00lca75/zbond.git
cd zbond/forum && deploy/web-testnet/package.sh "$PWD/../out"
scp ../out/zbond-web-testnet.tar.gz root@<server>:      # skip when building on the server
```
Then follow "Install" below.

## Build the package (on the build machine)
```bash
cd forum && deploy/web-testnet/package.sh            # → target/deploy/zbond-web-testnet.tar.gz + .sha256
```

## Install (on the server, as root)
```bash
tar xzf zbond-web-testnet.tar.gz && cd zbond-web
DOMAIN=zbond.example.org ./install.sh                  # LWD=… another testnet lightwalletd, LWD_MAIN=… another mainnet one
```
Then open `https://zbond.example.org/` and press **Get started**: the secure window pops up. Create an account there (the
network shows "testnet" by itself) and write down the seed.
Testnet ZEC (TAZ) for the wallet: the Valar faucet https://faucet.testnet.valargroup.dev/ (0.125 TAZ per address and IP
a day), paid to the `utest1…` address on the Escrow / wallet card. It is on the same chain as `testnet.zec.rocks` (its
payout `3724aa81…a964` is mined at 4,756,139 there). Coins from fauzec.com are on another branch and never arrive.

## Forum chain (optional: sealed arbiter seat, lottery, elections)
Without it the app works with an arbiter the two parties name. With it, the Network pages fill and a deal can leave the
arbiter seat sealed to the validators, with the arbiter drawn by lot from a testnet block after a dispute (audit А-88).
1. After `install.sh`, make one or more arbiter accounts (each in its own browser profile): in each, `https://<domain>/`,
   **Get started**, create the account in the secure window, then in the app My profile → **Copy my arbiter keys**, and save each into a file on the server.
2. On the server, as root, in `zbond-web/`:
   ```bash
   ./chain-init.sh arb1.json [arb2.json …]
   ```
   It writes the genesis (random seed; the three validator keys stay in `/var/lib/zbond-web/chain`, mode 0700, user
   `zbondweb`), starts `zbond-node` on 127.0.0.1:7691 and `zbond-validators` (`zbond escrow auto` for each validator, the
   chain's Zcash view following the public testnet tip), and connects the gateway (`--node-port 7691`). Browsers reach
   the node only through the gateway: read routes and `POST /node/submit`.
3. Logs: `journalctl -u zbond-node -u zbond-validators -f`. A new chain: `FORCE=1 ./chain-init.sh …` (deals with a sealed
   seat on the old chain are lost). `install.sh` run again for an update keeps the chain connected.

This is a demo network: the three validators run on one server, so whoever holds the server holds the seat keys, as in
the local walk ([docs/SECURITY.md](../../../docs/SECURITY.md) §1). The lottery seed is still a real testnet block hash.

## On your own computer, open to your network (`deploy/local-up.sh`)
`cd forum && deploy/local-up.sh` builds and runs the web app and the forum chain on this computer and listens on
`0.0.0.0:8790` (`LISTEN=127.0.0.1` keeps it to this computer). On this computer open `http://localhost:8790/`.
Other devices in your network reach it by name, `http://<ip-with-dashes>.sslip.io:8790/` (printed at start; sslip.io
resolves to that IP), but a browser gives passkeys and WebCrypto only to a secure page, so on each such device:
- Chrome / Edge: `chrome://flags/#unrestricted-insecure-origins-treated-as-secure` → add
  `http://<ip-with-dashes>.sslip.io:8790` → Relaunch. Use the name, not the bare IP: passkeys refuse an IP address.
- Or put it on a server with HTTPS (`bootstrap.sh` above): nothing to set on the devices.

## Several gateways (no single point of failure)

Each gateway can pull from others: `MIRRORS="https://gate-b.example.org https://gate-c.example.org" DOMAIN=… ./install.sh`.
It copies only what verifies on its own (blobs whose name is their BLAKE3 hash, address certificates whose signature
checks), never deletes, and counts copies against the relay quota. Configure it on every gateway, pointing at the
others, and users on different gateways can deal with each other. Audit А-47.

A native ZBOND (its relay is a local directory, often behind NAT) joins a public gateway through a local one:

```bash
zbond-webgate --listen 127.0.0.1:8791 --relay ~/zbond-relay --upstream https://zbond.example.org --tor
```

```bash
zbondd --home ~/zbond-home --relay ~/zbond-relay --zcash-lightwalletd https://testnet.zec.rocks:443 --zcash-network test --tor
```

`--tor` needs Tor listening on 127.0.0.1:9050 (Tor Browser: `--proxy socks5h://127.0.0.1:9150`); leave it out to connect
directly. With it, neither the public gateway nor lightwalletd sees your IP.

On testnet a gateway can hand out test coins, so a newcomer gets a working balance in one click ("Get free test
coins"). `PROG` gets the unified address and the amount in zatoshi as arguments and must pay it from the operator's
own wallet. Each address is paid once, at most `--faucet-max` payouts in all, and the gateway refuses to start a faucet on
mainnet. The gateway learns which IP asked for which address. Audit А-58.4.

```bash
zbond-webgate ... --faucet-cmd /usr/local/bin/pay-taz --faucet-zat 150000000 --faucet-max 200
```

## Onion address (users' IP hidden from the gateway)

A visitor's IP is the one thing a gateway operator still learns (audit А-76). Give the site an onion address as well;
people who open it in Tor Browser are invisible to you. Install Tor and add to `/etc/tor/torrc`:

```
HiddenServiceDir /var/lib/tor/zbond/
HiddenServicePort 80 127.0.0.1:8790
```

Then `systemctl restart tor` and publish the name from `/var/lib/tor/zbond/hostname`. The onion connection is encrypted
and authenticated by its name, so no TLS certificate is needed for it. Every onion visitor arrives from 127.0.0.1, so
they share one write and submit budget (`--write-per-min`, `--write-mb-per-min`, `--submit-per-min`): raise them if many people use it.
Not tried on a live server in this repository (no Tor here); the native client's proxy path is tested
(`forum/web/tests/proxy.sh`).

The gateway's own outgoing connections (lightwalletd, `--mirror`, `--upstream`) can go through Tor or a proxy too:
`--tor` (= `--proxy socks5h://127.0.0.1:9050`) or `--proxy http://HOST:PORT`. A home gateway next to a native ZBOND
should use it, or the public gateway sees the user's IP on every sync.

## Operate
- Logs: `journalctl -u zbond-webgate -u zbond-webgate-main -f`, `journalctl -u caddy -f`.
- Health: `curl https://zbond.example.org/gate.json` → `{"lightwalletd":true,"network":"test","node":false}`.
- Update: build a new package, run `install.sh` again. Browsers keep their encrypted accounts in IndexedDB.
- Relay quota: 2 GiB (`--relay-quota-mb` in the unit). Writes above it get `507`.
- Relay disk: the unit runs with `--pack /var/lib/zbond-web/pack` (А-77, doc 56 §3в): every relay record is one blob of
  whole 24 KiB units, and the gateway keeps them in one file a day, written in shuffled batches every 5 s
  (`--pack-batch-secs`), with no names, no index and no write times on disk; the index is rebuilt in memory at start.
  The pack directory is never served. The file system still keeps inode change times and a journal: put
  `/var/lib/zbond-web` on an encrypted volume (LUKS) or a RAM disk (`tmpfs`; it is emptied on reboot, and clients
  re-publish what they need) so that a copy of the powered-off disk shows nothing.
- Upgrading from a package before А-77: the old relay folders (`hs/`, `env/`, `dir/`, `certs/`, `disclosures/`) are no
  longer read. Empty `/var/lib/zbond-web/relay` and let people re-open the app (their address certificate is re-published).
- The relay over HTTP is the blob folder `b/` and nothing else (А-111). A file or folder elsewhere in
  `/var/lib/zbond-web/relay` (put there by hand, or left by a report against a gateway before 19 Dec 2026) is neither
  served nor removable through the gateway: delete it on the server. It counts towards the quota until then.
- A native ZBOND reads a folder, not the journal: it joins through a home gateway with `--upstream` (above).

## What is checked
Run in the build container on 2026-12-14 with `DOMAIN=localhost:8443` and the same Caddyfile and gateway flags; systemd
itself was not run there:
- `forum/web/tests/testnet-smoke.sh`: ZBOND in Chromium connects through the gateway to the public testnet lightwalletd
  (`testnet.zec.rocks`, branch NU8 `42e13092`), creates a wallet with a `utest1…` address, reads the balance and syncs.
- The trusted window preselects the testnet. The app pairs and shows "No node". There are no console or CSP errors.

## Limits (audit А-36, А-37)
- **Approvals in the browser.** Approvals, the seed backup and pairing need the account's passkey, which the Worker
  verifies (А-36.4, А-36.16). A script on the same origin can still read data through the app's token and can trigger a
  passkey prompt. Above 10 ZEC the trusted window recommends the native ZBOND (D-89).
- **Passkeys need a real domain.** WebAuthn does not accept an IP address as the site: open the site by its name, or by
  `localhost` for a local test.
- **Forum chain is optional and a demo.** Without `chain-init.sh` the Network pages are empty; the deal chat and the
  FROST escrow with a named arbiter do not need it. With it, the three validators live on this one server (А-88).
- **Anyone can write to the relay.** Only availability is at risk: the content is end-to-end encrypted and signed. Only
  the blob folder `b/` is reachable through the gateway: a name outside it is `404`, whether or not such a file is in the
  relay directory (А-111; before 19 Dec 2026 any name went to the directory as it was, and a rename replaced or removed
  what sat there). The quota caps the disk. The per-IP limits (`--write-per-min` files, `--write-mb-per-min` bytes,
  `--submit-per-min`; an IPv6 client counts by its /64) slow one address down; against many addresses add a limit in
  front (Caddy rate-limit plugin, a firewall) if it is abused.
- **The release hash in the banner is not yet tied to a chain record (W-4).** The hash of every file is in
  `release.json`, inside the package and its `.sha256`.

## Checking a deployed site
Anyone can check that a site serves exactly the build of a commit: check out the commit, run `forum/web/build.sh`, then
`forum/web/verify-release.sh https://<domain>`. The script downloads every file listed in the site's `release.json`, checks
each hash, and compares the release hash with the local build. It ends with `RELEASE VERIFIED` or names the files that differ.
The app shows the same release hash in its side panel («Web xxxxxxxx · compare»).
The build is reproducible: two checkouts of one commit in different directories give the same release hash (checked on
14 Dec 2026). `web/build.sh` builds through the fixed path `/tmp/zbond-web-build/repo` (a symlink) and remaps paths, so
do not run two web builds at the same time on one machine.

## Write limit

Each client address may write at most `--write-per-min` relay files a minute (default 120, `0` turns it off) and
`--write-mb-per-min` megabytes (default 32; an IPv6 client counts by its /64); more gets `429`. Envelopes to the node (`/node/submit`) and Zcash transactions (`SendTransaction`) have their own limit,
`--submit-per-min` (default 60), so a relay flood never blocks a payment. Behind a reverse proxy (Caddy, as in this kit) every request comes from 127.0.0.1, so the service file
passes `--trust-forwarded`: the gateway then counts the last `X-Forwarded-For` entry, which Caddy sets (it drops one a client sends). Do not pass
`--trust-forwarded` when the gateway faces the internet directly, or anyone could pick their own address.
