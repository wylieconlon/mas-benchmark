# mtg-sim

[morvor/mtg-sim](https://github.com/morvor/mtg-sim), Rust, version `eeb81695` (2026-12-24). License: MIT in Cargo.toml, no license file. The files in this folder are Apache-2.0.

**All 305 rules boards are right.** Its own players move at random, so there is no player to score. With those, 48 of 48 full games finished. It knows 4,950 of 4,970 cards.

`loader/` has the program that set the boards up. It isn't in the main table, because it has no player we could test or because too few decision boards load.

## What it gets wrong on the rules boards

- None. The first run had 11 misses, all in our loader.
