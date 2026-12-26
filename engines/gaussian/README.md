# gaussian

[mtg-by-numbers/gaussian](https://github.com/mtg-by-numbers/gaussian), Rust, version `d49e9c36` (2026-12-25). License: Apache-2.0. The files in this folder are Apache-2.0.

The next engine by gorge's author. It reads the printed text and refuses a card it can't read in full. It accepts 3,494 of the 4,983 cards of our decks. Its own page calls it unfinished.

| Setting | What it is |
|---|---|
| `look-ahead` | Its search with the default 100 tries a decision (`SEARCH=100`). |
| `written-rules` | Its player `hbot`. |

## Its player

- The look-ahead deals hidden cards again before it tries a move.
- When it is asked for a number it takes the first one listed, which is 0, so X spells are cast for nothing.

## Run it

There is no `engine.sh` for this engine. This is how we ran it. We haven't run it again from the files in this repository.

Rust 1.98. Set `RUST_MIN_STACK=67108864`, or the compiler crashes.

1. Its card data is its own release `faces-oracle-20261219100206-s241-g0.25.5-r4`.
2. Apply `loader/changes.diff`. Put `loader/kit.rs` in `crates/gx-scenario/bin/`, `loader/raw.rs` in `crates/gx-scenario/src/run/engine/` and `loader/kitgames.rs` in `crates/gx-bench/examples/`.
3. `cargo build --profile fast -p gx-scenario --bin gx-kit` and `cargo build --profile fast -p gx-bench --example kitgames`
4. `python3 loader/kitcards.py work/cards.json > KITCARDS.tsv`
5. `gx-kit KITCARDS.tsv boards/rules.json rules 0 1 [id]`
6. `python3 tools/pick_boards.py gaussian PLAYS.json`, then `gx-kit KITCARDS.tsv PLAYS.json ai 10 0 1`, with `SEARCH=100` for the look-ahead
7. Games: put `recorder/kitplay.rs` and `recorder/kitrec.rs` in `crates/gx-bench/examples/` with an `[[example]]` entry each, and `recorder/rec.rs` beside them as `kitrec_rec.rs`. Apply `recorder/engine-changes.diff`. `kitplay` plays a game and saves every answer, `kitrec` plays the answers again and writes down what happened, and `recorder/wrap.py` checks that both ended the same.

## Know before you compare

- On some decision boards the commander, which only waits in the command zone, is one it can't read. `stand_ins.json` lists those boards and the simple commander that takes its place.
- It got nothing wrong. 91 boards use a card it refuses, and the harder a card is, the more likely it is refused, so its 100% can't be compared with engines that ran everything.
- It can't start with tokens. Eager Cadet, Walking Corpse and Willow Elf stand in for a Soldier, a Zombie and a Saproling.
- **Full games:** cards it doesn't have were replaced by similar ones, 47 to 122 a table.
