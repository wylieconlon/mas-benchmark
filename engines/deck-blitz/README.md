# Deck Blitz

[shaggy806/deckblitz](https://github.com/shaggy806/deckblitz), TypeScript, version `61746091` (2026-12-24). License: ISC in its package file, no license file. The files in this folder are Apache-2.0.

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

There is no `engine.sh` for this engine. This is how we ran it. We haven't run it again from the files in this repository.

The build needs about 14 GB of memory (Node 22).

```
git clone https://github.com/shaggy806/deckblitz && cd deckblitz
git checkout 61746091866bb73f58cf4c80cf054d3e14669f01
npm ci --ignore-scripts
NODE_OPTIONS=--max-old-space-size=14000 npm run build -w engine
node loader/scen.mjs engine boards/rules.json rules 0 1              # part 0 of 1; add a board's id to see every question
BUDGET=100 node loader/scen.mjs engine boards/plays.json ai 10 0 4   # ten tries, part 0 of 4
PEN=OUT CLOCK=work BUDGET=100 node --max-old-space-size=2500 loader/scen.mjs engine tables/tables.json games 0 4 300
```

`PEN=OUT` writes the game record (`recorder/penlog.mjs`). `CLOCK=work` counts work instead of time, so a table and seed give the same game on any machine.

## Know before you compare

- Each try starts the card ids at another number. Its player deals the unseen cards by id, so without that all ten tries would be the same.
- The first run had 12 misses, all in our loader.
