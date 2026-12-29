# Forge

[Card-Forge/forge](https://github.com/Card-Forge/forge), Java, version `3b6f7dec` (2026-12-27). License: GPL-3.0. The files in this folder are GPL-3.0-or-later.

A Magic game with computer opponents, started in 2007. People write one script per card. It knows all 4,983 cards of our decks.

| Setting | What it is |
|---|---|
| `desktop` | The setting of its desktop program: it tries its options on copies of the game. |
| `command-line` | As `forge sim` starts a game: written rules only. |

## Its player

- On the desktop it deals the cards it can't know again before it tries a move. Playing from the command line it follows written rules.

## Run it

Needs Java 17 or newer and Maven.

```
./mas get forge
./mas build forge
./mas rules forge
./mas plays forge desktop
./mas games forge desktop same-000
./mas trace forge wheel        # one board with every question and answer
```

`loader/to_forge.py` writes our boards as Forge's own puzzle files. We ran everything with exactly these commands on December 27, 2026: it's where the published output comes from.

## Its full games of December 26

Our deck files named two-sided cards with both names, and Forge put a blank card in the deck for those, in 154 of the 160 games. The decks are right since December 28, and a deck with a blank card now stops the game with an error. [The corrected results](../../results/2026-12-26/corrections/README.md) are about the same.

## What it gets wrong on the rules boards

It gets all 305 right.
