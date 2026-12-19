#!/usr/bin/env bash
# End-to-end demo of the deal messenger: buyer, seller, juror and a relay directory.
set -euo pipefail
BIN=${BIN:-target/debug/zbond-chat}
D=${1:-$(mktemp -d)}
R=$D/relay
b() { $BIN --home $D/buyer  --relay $R "$@"; }
s() { $BIN --home $D/seller --relay $R "$@"; }
j() { $BIN --home $D/juror  --relay $R "$@"; }
step() { echo; echo "== $*"; }

step "identities (KEM address published signed: AddrCert)"
B=$(b init); S=$(s init); J=$(j init)
echo "buyer $B"; echo "seller $S"; echo "juror $J"
DEAL=$(b deal-new)
b deal-add --deal $DEAL --role buyer  --peer $S --title "laptop 1.5 ZEC"
s deal-add --deal $DEAL --role seller --peer $B --title "laptop 1.5 ZEC"

step "buyer opens the PQ session (ML-KEM-1024 + X25519)"
b open --deal $DEAL
s sync

step "conversation"
b send --deal $DEAL "Hi! Paying 1.5 ZEC for the laptop, terms as listed."
s sync
s send --deal $DEAL "OK. Shipping in 2 days."
b send --deal $DEAL "Please include the charger."      # concurrent with the seller's message
b sync; s sync
s send --deal $DEAL "Charger included. Tracking ZX-0001."
b sync

step "both parties sign a TranscriptAnchor"
b anchor --deal $DEAL
s sync          # seller co-signs and returns it
b sync          # buyer accepts

step "dispute"
b send --deal $DEAL "Box arrived damaged; screen cracked."
s sync
s send --deal $DEAL "It was fine when shipped."
b sync
b log --deal $DEAL

step "what the relay sees: opaque blobs only"
# UB-1 (doc 56): one folder, every record one size (a disclosure: a few units)
ls $R; ls $R/b | head -3; echo "... $(ls $R/b | wc -l) blobs; sizes: $(du -b $R/b/* | awk '{print $1}' | sort -u | tr '\n' ' ')"
if grep -rl "charger" $R >/dev/null; then echo "LEAK: plaintext in relay"; exit 1; else echo "no plaintext in the relay"; fi

step "disclosure before the dispute is refused"
b disclose --deal $DEAL --juror $J || true

step "MOCK chain finalizes DisputeOpen; both parties disclose to the juror"
b dispute-open --deal $DEAL --juror $J
b disclose --deal $DEAL --juror $J
s disclose --deal $DEAL --juror $J
# А-54.1: what the relay holds names neither the deal nor the juror
for f in $R/b/*.bin; do
  # only disclosures (UB-1 kind 5); a certificate carries its own ID by design
  python3 -c "import sys; b=open(sys.argv[1],'rb').read(); sys.exit(b[0] == 5 and any(bytes.fromhex(h) in b for h in sys.argv[2:]))" \
    "$f" "$DEAL" "$J" || { echo "LEAK: $f names the deal or the juror"; exit 1; }
done

step "juror verifies chains, signatures, acks, anchor and merges both copies"
j juror --deal $DEAL --buyer $B --seller $S
echo; echo "state in $D"
