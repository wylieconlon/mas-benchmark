# MTG Simulacrum

[sereilly/mtg-engine](https://github.com/sereilly/mtg-engine), Python, version `bec1f26f` (2026-12-12). License: no license file. The files in this folder are Apache-2.0.

**102 of the 108 boards it can load are right,** when it is given the printed text of our cards. With only the 7,800 cards it ships it is 51 of 52. None of our decks is complete.

`loader/` has the program that set the boards up. It isn't in the main table, because it has no player we could test or because too few decision boards load.

## What it gets wrong on the rules boards

- Dismember, Shark Typhoon cycled for X, An Offer You Can't Refuse, Eiganjo's channel, Path to Exile's land search, a stolen creature when the thief leaves the game.
