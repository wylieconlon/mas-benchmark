# Commander Simulator

[inlandempire-hub/commander-sim](https://github.com/inlandempire-hub/commander-sim), TypeScript, version `de2e5ea1` (2026-08-30). License: no license file. The files in this folder are Apache-2.0.

**40 of the 42 boards it can load are right.** It has 475 of 4,970 cards, and its player only attacks the first opponent.

`loader/` has the program that set the boards up. It isn't in the main table, because it has no player we could test or because too few decision boards load.

## What it gets wrong on the rules boards

- Mother of Runes: a spell whose target gained protection still resolves. Professional Face-Breaker makes one Treasure for two players hit.
