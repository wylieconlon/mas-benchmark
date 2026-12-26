# dirac

[adams-shaun/gorge/tree/main/dirac](https://github.com/adams-shaun/gorge/tree/main/dirac), Go, version `55744c07` (2026-12-13). License: Apache-2.0. The files in this folder are Apache-2.0.

A second engine in gorge's repository, also replaced by gaussian. It compiles Forge's card files into its own instructions and refuses the cards it can't handle. It knows 3,830 of 4,970 cards.

| Setting | What it is |
|---|---|
| `look-ahead` | Its search, 100 tries a decision, with every opponent playing for itself (`MaxN`). That is the author's setting for four players. |
| `written-rules` | Its player `hbot`. |

## Its player

- With its plain defaults it expects all three opponents to play together against it. Then it stops casting spells in many games, so use `MaxN` for four players.
- With `MaxN` it still goes many turns without a spell in some games of brackets 4 and 5. It judges the board while its own spell is still waiting to resolve, so casting looks like losing a card. That is why its number of mistakes is so high.

## Run it

Needs Go 1.25 or newer. Building takes about a minute.

```
./mas get dirac
./mas build dirac
./mas rules dirac
./mas plays dirac look-ahead
./mas games dirac look-ahead same-000
./mas trace dirac wheel        # one board with every question and answer
```

We ran the rules boards again with exactly these commands on December 26, 2026: every board gave the result we publish.

## What it gets wrong on the rules boards

- Mana abilities can't be used by hand when a player has priority: Ashnod's Altar, Cabal Coffers, Simian Spirit Guide and others. This explains most of the 18 misses.
- Blood Moon doesn't stop Urborg, Tomb of Yawgmoth.
- Chromatic Lantern taps two lands for one mana.

## Know before you compare

- On some decision boards the commander, which only waits in the command zone, is one it can't read. `stand_ins.json` lists those boards and the simple commander that takes its place.
- Two files are added so that a game can start from a prepared board (`loader/door_*.go`). No rule and no player is changed.
- On the rules boards the six switches that make it copy gorge's own limits are off (`DRCFG=000000`).
- A token needs a card in the game that makes it. That card waits in exile and is left out of the result.
- **Full games:** cards it can't play become basic lands, 29 to 83 of the 400 cards at a table and sometimes a commander. The `end` line lists them.
- It keeps no list of what happened, so gorge plays every move along and the facts come from gorge's events. A game stops where the two no longer agree.
