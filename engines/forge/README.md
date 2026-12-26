# Forge

[Card-Forge/forge](https://github.com/Card-Forge/forge), Java, version `16a4481b` (2026-12-24). License: GPL-3.0. The files in this folder are GPL-3.0-or-later.

A Magic game with computer opponents, started in 2007. People write one script per card. It knows all 4,983 cards of our decks.

| Setting | What it is |
|---|---|
| `desktop` | The setting of its desktop program: it tries its options on copies of the game. |
| `command-line` | As `forge sim` starts a game: written rules only. |

## Its player

- On the desktop it deals the cards it can't know again before it tries a move. Playing from the command line it follows written rules.

## Run it

There is no `engine.sh` for this engine. This is how we ran it. We haven't run it again from the files in this repository.

1. Build Forge with Maven, with tests and checkstyle off, and keep its `forge-gui/res` folder beside the jar.
2. Compile `loader/FgScenario.java` against the jar. `loader/FgScript.java` runs our boards through Forge's own puzzle files, and `loader/to_forge.py` writes those files.
3. `FgScenario` takes the boards file, `rules` or the number of tries, and prints the lines of [docs/output.md](../../docs/output.md).
4. Games: `recorder/mk.py TABLES.json DIR` writes the decks and a job list, and `recorder/MasGame.java` plays them with `Rec2.java` and the classes in `recorder/forge/` writing down what happens.

## What it gets wrong on the rules boards

- `krrik`: with no land that can make mana, its player doesn't see that it can pay with life alone.
- One board of the first set follows the rules but aims at another opponent than the script asked for. It counts as wrong, because the script wasn't followed.
