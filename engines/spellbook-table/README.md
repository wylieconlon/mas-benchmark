# Spellbook Table

[Donvenneas/spellbook-table](https://github.com/Donvenneas/spellbook-table), JavaScript, version `bd1e42d5` (2026-12-05). License: no license file. The files in this folder are Apache-2.0.

It reads each card's printed text when a deck is loaded, and says which text it couldn't read. It reads 3,404 of 5,051 cards in full.

| Setting | What it is |
|---|---|
| `look-ahead` | Its site's setting. |
| `written-rules` | With the look-ahead off. |

## Its player

- With look-ahead it holds back Counterspell and Pact of Negation from the Craterhoof Behemoth that would kill it. Without, it casts them.

## Run it

Needs Node 22. There is nothing to build.

```
./mas get spellbook-table
./mas build spellbook-table
./mas rules spellbook-table
./mas plays spellbook-table look-ahead
./mas games spellbook-table look-ahead same-000
./mas trace spellbook-table wheel        # one board with every question and answer
```

We ran the rules boards again with exactly these commands on December 26, 2026: every board gave the result we publish.

## What it gets wrong on the rules boards

- "One or more" triggers happen once for each creature.
- Spells with two targets take one.
- Lightning Greaves gives no shroud, and Juggernaut can't be blocked at all.
- A kicked Rite of Replication makes nothing.
- A returned card doesn't come back when its keeper leaves the game.
- 49 in all, listed in `results/rules.csv`.

## Know before you compare

- Its code has no license, so nothing of it is in this repository.
- On the decision boards it plays every card as far as it reads it. A rules board with a card it reads only in part isn't scored, because it can't come out right without the whole card.
- Combos it recognises are resolved by its own loop routine. `lose` then has `how: "combo: ..."`.
- About 15% of the cards at a table are read only in part and do less than they should.
- Games go the same way with and without the recorder.
