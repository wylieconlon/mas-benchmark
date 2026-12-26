# mtg-ecosystem

[joCaldwell/mtg-ecosystem](https://github.com/joCaldwell/mtg-ecosystem), Rust and TypeScript, version `409fbc5c` (2026-12-25). License: MIT. The files in this folder are Apache-2.0.

It reads the printed text and refuses a card it can't read in full. It accepts 3,912 of the 4,983 cards of our decks, and about 14 cards are missing from each deck.

| Setting | What it is |
|---|---|
| `default` | Its simulator's player `develop`: written rules. |

## Its player

- It never answered an opponent's spell or attack with an instant, though the card was offered.
- It always chooses the same.

## Run it

There is no `engine.sh` for this engine. This is how we ran it. We haven't run it again from the files in this repository.

Rust 1.99 and Node 26.

1. Apply `loader/changes.diff` and put `loader/Cargo.toml`, `loader/main.rs` and `recorder/rec.rs` in a new crate `packages/game-engine/crates/kit` (the two `.rs` files in its `src/`).
2. Read the cards: `node scripts/archive-parser.ts` with the hashes the project pins, then `mtg-sim catalog build-ir generated/archive-cuts/oracle-ast-candidate.jsonl --out BULK`. About 10 minutes with the build.
3. `cargo build --profile kitfast -p mtg-kit`
4. Keep the cards the boards use: `mtg-kit subset BULK/catalog.json IDS.txt SUB.json`, then `python3 loader/put-source-text-back.py SUB.json BULK/provenance.json CATALOG.json`.
5. `python3 loader/kitcards.py work/cards.json > KITCARDS.tsv`
6. `mtg-kit KITCARDS.tsv CATALOG.json boards/rules.json rules 0 1 [id]`
7. `python3 tools/pick_boards.py mtg-ecosystem PLAYS.json`, then `mtg-kit KITCARDS.tsv CATALOG.json PLAYS.json ai 10 0 1`
8. Games: `loader/index-to-status.py` lists the cards it reads, `loader/mkdecks.py` writes the decks with stand-ins, `mtg-kit` has a mode `record`, and `recorder/wrap.py` adds the first and last line.

## Know before you compare

- On some decision boards the commander, which only waits in the command zone, is one it can't read. `stand_ins.json` lists those boards and the simple commander that takes its place.
- It got nothing wrong. 53 boards use a card it refuses, and the harder a card is, the more likely it is refused, so its 100% can't be compared with engines that ran everything.
- **Full games:** cards it doesn't have were replaced by similar ones, about 49 different cards a table, some commanders among them.
