# mtg-ecosystem

[joCaldwell/mtg-ecosystem](https://github.com/joCaldwell/mtg-ecosystem), Rust and TypeScript, version `95f77a6c` (2026-12-27). License: MIT. The files in this folder are Apache-2.0.

It reads the printed text and refuses a card it can't read in full. It accepts 5,502 of the 6,019 cards of our decks, and about 5 cards are missing from each deck.

| Setting | What it is |
|---|---|
| `default` | Its simulator's player `develop`: written rules. |

## Its player

- It never answered an opponent's spell or attack with an instant, though the card was offered.
- It always chooses the same.

## Run it

Needs rustup, which installs the Rust version it asks for, and Node 22 or newer. Building and reading the cards takes 15 minutes on 4 cores.

```
./mas get mtg-ecosystem
./mas build mtg-ecosystem
./mas rules mtg-ecosystem
./mas plays mtg-ecosystem default
./mas games mtg-ecosystem default same-000
./mas trace mtg-ecosystem wheel        # one board with every question and answer
```

`get` also downloads the two card files and the rules that it names in its `inputs.lock.json`. `loader/mkdecks.py` writes the decks with stand-ins for the cards it can't read. We ran everything with exactly these commands on December 27, 2026: it's where the published output comes from.

## Know before you compare

- On some decision boards the commander, which only waits in the command zone, is one it can't read. `stand_ins.json` lists those boards and the simple commander that takes its place.
- It got nothing wrong. 25 boards use a card it refuses, and the harder a card is, the more likely it is refused, so its 100% can't be compared with engines that ran everything.
- **Full games:** cards it doesn't have were replaced by similar ones, about 18 different cards a table, and the commanders of 54 of the 246 decks.
