# jMagic

[jmagicdev/jmagic](https://github.com/jmagicdev/jmagic), Java, version `40e573f8` (2014-10-21). License: no license file. The files in this folder are Apache-2.0.

**106 of the 112 boards it can load are right.** No Commander rules and no computer player. Its last change was in 2014.

`loader/` has the program that set the boards up. It isn't in the main table, because it has no player we could test or because too few decision boards load.

## What it gets wrong on the rules boards

- Blood Moon with Urborg, Consecrated Sphinx triggers twice for each card, Propaganda asks nobody to pay (two boards), Banishing Light when its owner leaves the game, Duplicant crashes when it has exiled nothing.
