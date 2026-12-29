# Deck Blitz

[shaggy806/deckblitz](https://github.com/shaggy806/deckblitz), TypeScript, version `861bac25` (2026-12-25). License: ISC in its package file, no license file. The files in this folder are Apache-2.0.

One file per card, written from the printed text by Claude. It has 4,981 of the 4,983 cards of our decks.

| Setting | What it is |
|---|---|
| `one-second` | Its site's own setting: it tries moves for up to 1 second a decision (`BUDGET=1000`). |
| `tenth` | The same with a tenth of a second (`BUDGET=100`). |
| `written-rules` | Its older, simple player (`BOT=v1`). |

## Its player

- It deals the cards it can't see again before it thinks. We swapped hidden cards in every play of the first 60, and none of its 496 moves changed. It does know which cards are in each opponent's deck.
- A list of known combos is built in.
- At full thinking time most decisions take a few milliseconds.

## Run it

Needs Node 22 and about 14 GB of memory for the build.

```
./mas get deck-blitz
./mas build deck-blitz
./mas rules deck-blitz
./mas plays deck-blitz tenth
./mas games deck-blitz tenth same-000
./mas trace deck-blitz wheel        # one board with every question and answer
```

The plays and games count work instead of time (`CLOCK=work`), so a board and seed give the same result on any machine. We ran everything with exactly these commands on December 27, 2026: it's where the published output comes from.

## Know before you compare

- Each try starts the card ids at another number. Its player deals the unseen cards by id, so without that all ten tries would be the same.
- The first run had 12 misses, all in our loader.
