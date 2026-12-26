# scutemob

[cyngerian/scutemob](https://github.com/cyngerian/scutemob), Rust, version `7078355d` (2026-10-12). License: MIT in Cargo.toml, no license file. The files in this folder are Apache-2.0.

**60 of the 72 boards it can load are right.** Made for four-player Commander. It has 698 of 4,970 cards, and none of the decision boards load.

`loader/` has the program that set the boards up. It isn't in the main table, because it has no player we could test or because too few decision boards load.

## What it gets wrong on the rules boards

- Creatures put onto the battlefield by Reanimate, Victimize or Chaos Warp don't trigger (4 boards), creatures dying with Zulaport Cutthroat (2), Heroic Intervention, Doubling Season with a planeswalker, Rest in Peace, Blood Moon with Urborg, Spell Pierce, a suspended Rift Bolt.
