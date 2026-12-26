# radar/mtg

[radar/mtg](https://github.com/radar/mtg), Ruby, version `9ecace6b` (2026-12-17). License: no license file. The files in this folder are Apache-2.0.

**8 of the 10 boards it can load are right.** It has 680 of 4,970 cards and nothing that chooses a move. The ten boards were written by hand through the engine's own calls.

`loader/` has the program that set the boards up. It isn't in the main table, because it has no player we could test or because too few decision boards load.

## What it gets wrong on the rules boards

- Doubling Season doesn't double a planeswalker's loyalty. Sylvan Library never asks for the life or the cards back.
