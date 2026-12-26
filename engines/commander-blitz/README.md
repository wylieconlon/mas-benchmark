# commander-blitz

[TylerGauntlett/commander-blitz](https://github.com/TylerGauntlett/commander-blitz), Python, version `c3a1ffb8` (2026-12-10). License: MIT. The files in this folder are Apache-2.0.

Its cards are made from the printed text by fixed sentence patterns first, and by Claude for the rest. It has 2,668 of the 4,983 cards of our decks.

| Setting | What it is |
|---|---|
| `default` | Its player `heuristic`: written rules. |

## Its player

- Told what to do, it carries out all the proven plays it can load, so its misses on the first 60 are choices.

## Run it

Needs Python 3.13. There is nothing to build.

```
./mas get commander-blitz
./mas build commander-blitz
./mas rules commander-blitz
./mas plays commander-blitz default
./mas games commander-blitz default same-000
./mas trace commander-blitz wheel        # one board with every question and answer
```

We ran the rules boards again with exactly these commands on December 26, 2026: every board gave the result we publish.

## What it gets wrong on the rules boards

- `commander-dies`, `beacon`: a commander always goes to the command zone, so nothing sees it die and it never reaches the hand. Its own docs name this shortcut.
- `everyone-sacrifices`: with Dictate of Erebos the opponents together give up one creature.
- `all-die-together`: creatures that die at the same time as Zulaport Cutthroat aren't seen by it.
- `exile-until`, `light-out`: the card under Banishing Light stays in exile.
- `fetch-shock`: a shock land found by a fetch land enters tapped without the question.
- `painful-mana`: Ancient Tomb deals no damage.
- `forbidden-orchard`: tapped in an automatic payment it gives no Spirit.
- `remora-paid`, `remora-unpaid`: cumulative upkeep isn't there yet.
- `scepter`: Isochron Scepter casts its copy without a target.

## Know before you compare

- **Full games:** cards it doesn't know are played as Wastes, about a third of each deck. Don't compare its games with those of engines that play whole decks.
- Games go the same way with and without the recorder.
