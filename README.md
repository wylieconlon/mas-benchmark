# MAS: a benchmark for MTG Commander game engines

MAS stands for playing **M**agic **a**ccurately and **s**martly. It runs open source Magic: The Gathering engines on the same four-player Commander games and asks three things:

- **Rules test:** does the engine follow the rules? 305 prepared boards with a script of moves and one right outcome.
- **Decision test:** does its computer player make the right move? 267 prepared boards, ten tries each.
- **Full games:** does it finish a game, how long does that take, and which clear mistakes does its player make?

The engines and their players are the ones their authors released. Nothing in them was improved.

## The boards

[boards/](boards/) holds the 572 boards of the first two tests, in two JSON files that work without the rest of this repository. Copy them into your own engine's tests: [boards/README.md](boards/README.md) explains the format and has the version number.

A board tests what a player is offered in a real game, not whether a function works. The engine has to list the move as legal, ask for its choices and carry it out.

## Results

**[Read the results on Wylie Conlon's blog](https://www.manayard.com/blog/mtg-commander-engine-benchmark/).** They are from December 26, 2026, and stay as they were measured. Our own programs got some of the results of seven engines wrong: [the corrections](results/2026-12-26/corrections/) list the right scores. We measure again every week, and every measurement is added to [results/](results/) with its date.

[results/](results/) shows every engine's score on every date, and each date has the scores of every engine, setting, board and game. A tag with the same date holds the programs that ran it. Read [what the numbers can't tell you](docs/method.md#limits) before you compare two engines.

[Eighteen engines](results/README.md#overall) took all three tests. Nine more have no player we could test, or know too few of the cards. They took the rules test: [SA-engine](engines/sa-engine/), [mtg-sim](engines/mtg-sim/), [cantrip-rs](engines/cantrip/), [majik](engines/majik/), [jMagic](engines/jmagic/), [MTG Simulacrum](engines/sereilly/), [scutemob](engines/scutemob/), [Commander Simulator](engines/commander-sim/) and [radar/mtg](engines/radar/). [docs/history.md](docs/history.md) lists the 166 open source engines we found.

## Run it

You need Python 3.10 or newer, git and Bash. Each engine's README says what else it needs. gorge is a good first one, with Go 1.25:

```
./mas cards              # card texts from Scryfall, once, about 25 MB
./mas get gorge          # the engine at the version we tested
./mas build gorge
./mas rules gorge        # the 305 rules boards, scored
./mas plays gorge default
./mas games gorge default same-000
```

Nothing of an engine's code is in this repository. `get` downloads it from its author. It is other people's code: `MAS_SANDBOX=1` builds and runs it as its own user without network (Linux, as root). `JOBS=4` runs four at a time.

This works for all eighteen engines that took the three tests, except that Commander Clash's games can't be recorded from here, and for the rules test of cantrip-rs, majik and SA-engine. The READMEs of the other six say which steps we took.

To score the saved output of the newest measurement again, without running an engine: `python3 score/all.py`.

## Add your engine

See [CONTRIBUTING.md](CONTRIBUTING.md). You add one folder, and your results are scored from what your engine printed. Corrections to an answer are just as welcome.

## What is here

| | |
|---|---|
| `boards/` | [The boards of both tests](boards/) |
| `decks/` | 27 Commander precons (bracket 2) and 55 tournament decks (bracket 5) |
| `tables/` | The 160 tables of the full games |
| `engines/` | For each engine: its version and license, how to run it, our loader and recorder, what it gets wrong |
| `score/` | The scorer |
| `results/` | [Every measurement by date](results/): what the engines printed, and the scores that `score/all.py` makes from it |
| `docs/` | [The method and its limits](docs/method.md), [what a loader prints](docs/output.md), [full games and the 18 mistakes](docs/games.md), [166 engines since 2003](docs/history.md) |

**Only 43 of the 160 full-game tables can be run by you.** The decks of brackets 3 and 4, and part of bracket 2, are lists that players keep on a deck site, and they aren't ours to publish. We ran those tables ourselves. `full-games.csv` in each measurement has the score of every game, without the decks. `tables/all-160.json` holds a checksum of the private decks, so we can't change them unnoticed.

## License

Our scripts are [Apache-2.0](LICENSE). The boards, the results and the docs are [CC BY 4.0](LICENSES/CC-BY-4.0.txt): use them and name this benchmark. The code in `engines/NAME/` that works inside a GPL or AGPL engine has that engine's license, and the folder's README says which. See [NOTICE](NOTICE).

MAS is unofficial Fan Content permitted under the [Fan Content Policy](https://company.wizards.com/en/legal/fancontentpolicy). Not approved or endorsed by Wizards. Portions of the materials used are property of Wizards of the Coast. ©Wizards of the Coast LLC.
