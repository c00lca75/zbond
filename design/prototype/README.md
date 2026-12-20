# ZBOND — static design prototype

Plain HTML + CSS + one classic script. No build step, no dependencies, no network calls. Works from `file://` or any static server.

```
cd design/prototype
python3 -m http.server 8765 --bind 127.0.0.1
# http://127.0.0.1:8765/
```

## Screens

| Route | Screen | IA reference |
|---|---|---|
| `#/` | Landing: one offer, one primary action, the safe as a flat band | A1 |
| `#/create` | Create account: password, passkey only if the device has one | A2 |
| `#/recovery` | Recovery key: 16 groups, checkbox unlocks the only paper button | A4 |
| `#/home` | Home: Hi @anna, balance, three first steps, one next action | A5–A7 |
| `#/find` | Find people: name/ID, fingerprint words, New contact / 2 deals | B1–B2 |
| `#/deal` | Deal room: person, amount, state, Step 4 of 5, chat, the safe, sticky action | B5–B8 |
| `#/approval` | Approval sheet: recipient, amount, "cannot be undone", Details, Approve/Decline | B4, B8 |
| `#/wallet` | Wallet: network in words, balance 0.00 ZEC, Receive/Send, activity | C1 |
| `#/profile` | Profile: name, ID, recovery, who can judge, network, erase device | C5 |

## Design system

The only source of values is the `--zk-*` block at the top of `style.css`, copied from
`design/plan/brand-visual.md` §9: five type sizes (40/24/16/14/12), two weights (400/600),
three radii (6/10/16), one accent `#e0685f` reserved for the irreversible, paper `#f1f0ec`
on graphite `#0b0c0d`.

Banned in this prototype: gradients, glows, glass, purple/neon, pills, card trios, eyebrows,
uppercase mono labels, 3D tilt, fake charts, emoji, badge inflation.

## Known gaps (next pass)

- Wallet Receive/Send and the Safe sheet are represented by one card, not separate sheets.
- Dispute flow (D1–D3) is only a text link; the three dispute steps are not built yet.
- Mobile snapshot is 390×844; desktop 1280×900. No zoom hacks.
- Sample data is hard-coded; no live network.

The original product (`forum/`, `web/dist`) is not touched by this prototype.
