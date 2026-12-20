# Where ZBOND runs: four choices

Your keys stay with you in every choice below. What changes is who runs the parts around them.

| | 1. zbond.cc | 2. Your own web version | 3. The desktop app on your own server |
|---|---|---|---|
| What you install | nothing | the web package on your server (one script) | ZBOND on your server |
| Where your keys live | in your browser on your device | in each user's browser on their device | on your server |
| Who you trust for availability | the zbond.cc operator | yourself | yourself |
| Who can open it | anyone with a browser | anyone you give the address to | only you, through an SSH tunnel |
| Approvals | the secure window in the browser | the secure window in the browser | the ZBOND console on the server |
| Good for | trying it, most people | a community, a shop, a team | one person who wants their keys on a machine they control, reachable from any device |

## 1. zbond.cc

Open https://zbond.cc and press **Get started**. To check that the site serves exactly the code of a commit:

```bash
cd forum && web/build.sh && web/verify-release.sh https://zbond.cc     # prints RELEASE VERIFIED
```

## 2. Your own web version

The same web app under your own domain, with your own gateway, relay and forum chain node. The server never gets a
key: the app runs in each visitor's browser, as on zbond.cc.

Needs: Ubuntu 24.04 or Debian 13, a domain name pointing to the server, ports 80 and 443 open.

```bash
sudo apt-get install -y git && git clone https://github.com/c00lca75/zbond ~/zbond
sudo DOMAIN=example.org ~/zbond/forum/deploy/web-testnet/bootstrap.sh
```

`bootstrap.sh` builds everything, sets up HTTPS (Caddy) and the systemd services, and starts a forum chain. It asks
for one or more arbiter key files: create an account on your new site, then Profile → **Copy my arbiter keys**.
Update later with `cd ~/zbond && git pull && sudo forum/deploy/web-testnet/bootstrap.sh` (the chain is kept).
Details: [`BUILD-AND-RUN.md`](BUILD-AND-RUN.md) §5 and [`forum/deploy/web-testnet/README.md`](../forum/deploy/web-testnet/README.md).

Your own site is a separate network: its users, names and deals are not those of zbond.cc.

Two settings of the shipped `Caddyfile` matter for how fast the site feels, and both are in the file already: the
compressed types are listed one by one (`application/wasm` included — the Caddy 2.6 that Ubuntu 24.04 installs does
not have it in its default list, and the app's engine is the largest file a first visit downloads), and `reverse_proxy` uses `keepalive`, so the dozens of files of
one page load travel over one connection to the gateway instead of one connection each. The gateway itself answers
static files with `Cache-Control: no-cache` and an `ETag`: a repeat visit revalidates them and gets an empty `304`,
never the file again. Relay, node and lightwalletd answers stay `no-store` — they are the account's own state.

## 3. The desktop app on your own server

ZBOND is the same program the web version runs in the browser, as a native process (the `zbondd` binary). It listens on `127.0.0.1` only
and refuses any other host name, so it is never open to the internet. You reach it from your laptop or phone through
an SSH tunnel.

**Whoever controls the server controls these keys.** Use only a server that is yours alone, with SSH key login.

On the server (Rust needed, see [`BUILD-AND-RUN.md`](BUILD-AND-RUN.md) §1):

```bash
git clone https://github.com/c00lca75/zbond ~/zbond && cd ~/zbond/forum
cargo build --release -p zbondd --features zcash
tmux new -s zbondd            # the console must stay open: it is where you approve
target/release/zbondd --home ~/zbond-home --relay ~/zbond-relay \
  --zcash-lightwalletd https://testnet.zec.rocks:443 --zcash-network test
```

It prints a one-time link `http://127.0.0.1:8787/#pair=…`. On your laptop:

```bash
ssh -N -L 8787:127.0.0.1:8787 you@your-server
```

Then open the printed link on your laptop (`127.0.0.1` or `localhost`, both work through the tunnel):
`http://localhost:8787/#pair=…`. Approve each action in the server's console (`tmux attach -t zbondd`, then `y <id>`).
From a phone, use an SSH app that forwards ports the same way.

The desktop app talks only to a forum chain node on the same machine (`--node http://127.0.0.1:PORT`; it refuses
any other address). So it uses the forum chain of a site that runs on the same server (choice 2 there gives one, the node
on port 7691): add `--node http://127.0.0.1:7691`. Without `--node` it works without a forum chain: chats, deals and
the safe with an arbiter you both name, no lottery and no elections. To join the forum chain of zbond.cc
(or any public ZBOND site) instead, see "Mixed" below.

## Mixed: the desktop app on the network of zbond.cc

Desktop users and web users of zbond.cc deal with each other: same names, same chats, same forum chain (arbiters drawn
by lot, elections, appeals). A small gateway on your machine connects the desktop app to the site:

```bash
zbond-webgate --listen 127.0.0.1:8791 --relay ~/zbond-relay --upstream https://zbond.cc --node-upstream https://zbond.cc --tor
zbondd --home ~/zbond-home --relay ~/zbond-relay --node http://127.0.0.1:8791/node \
  --zcash-lightwalletd https://testnet.zec.rocks:443 --zcash-network test --tor
```

`--upstream` keeps your relay folder in step with the site's (both ways, only blobs that verify); `--node-upstream`
forwards the forum chain's read routes and `/submit` to the site. zbondd still talks only to `127.0.0.1` and replays
and checks every block itself, so the site is as untrusted as a local node. `--tor` (Tor on 127.0.0.1:9050) hides your
IP from the site and from lightwalletd.

## Passkey in the desktop app

Open the desktop app at `http://localhost:8787` (browsers refuse passkeys on `127.0.0.1`), go to Profile → Passkey →
**Set up a passkey**, and type `passkey yes` in the ZBOND window when it shows the same check words. From then on each
waiting approval has **Review and approve with passkey**: the page shows the full text and check words, and your
fingerprint, face or PIN signs exactly that confirmation. zbondd checks the signature itself (`zbondd/src/passkey.rs`).
`y <id>` in the ZBOND window keeps working; `passkey off` removes the passkey.
