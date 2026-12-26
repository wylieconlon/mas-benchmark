# gorge

[adams-shaun/gorge](https://github.com/adams-shaun/gorge), Go, version `55744c07` (2026-12-13). License: Apache-2.0. The files in this folder are Apache-2.0.

It translates Forge's card files into its own instructions. Its author has retired it in favor of [gaussian](../gaussian/), and its own page says it is "not at rules parity with mature engines and is not ready for production use". It says it can play 4,980 of the 4,983 cards of our decks.

| Setting | What it is |
|---|---|
| `default` | Its default player `bot`: written rules. |
| `forge-style` | Its player `forge-heuristic`: written rules after Forge's. |

## Run it

Needs Go 1.25 or newer. Building takes about a minute.

```
./mas get gorge
./mas build gorge
./mas rules gorge
./mas plays gorge default
./mas games gorge default same-000
./mas trace gorge wheel        # one board with every question and answer
```

We ran the rules boards again with exactly these commands on December 26, 2026: every board gave the result we publish.

## What it gets wrong on the rules boards

- `forbidden-orchard`: Forbidden Orchard in a sorcery's cost.
- `mana-drain`: the mana comes in the wrong main phase.
- `nexus-tower`: Planar Nexus doesn't count as the other two Urza lands.
- `phase-out`: Exsanguinate against Teferi's Protection.
- `welder`: Goblin Welder.

## Know before you compare

- The Forge card files that `get` downloads are GPL-3.0. They stay in `work/`.
- Its loader wants the active player in seat 0. `loader/turn_seats.py` turns the board and turns the result back.
- Its deck check calls nine copies of Nazgûl illegal, although the card allows them. The recorder allows it, so those tables can be played.
- gorge keeps a hash of every event of a game. The hashes with and without the recorder are the same.
- It can't judge what some spells would cost at that moment. Those are left out of `playable` and `could_respond` and listed as `unpriced` in the `end` line.
