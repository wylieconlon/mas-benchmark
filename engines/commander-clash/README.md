# Commander Clash

[zenith505/commander_clash](https://github.com/zenith505/commander_clash), TypeScript, version `f8eb839d` (2026-11-25). License: no license file. The files in this folder are Apache-2.0.

It reads the printed text when a card is loaded and has no card files. It reads 5,007 of 5,051 cards in full.

| Setting | What it is |
|---|---|
| `default` | Its own player: written rules, and a few choices tried on a copy. |

## Its player

- It makes the same choice every time.
- It doesn't look at hidden cards: we dealt them again before 1,200 decisions of one game, and none changed.

## Run it

Needs Node 22. Building takes less than a minute.

```
./mas get commander-clash
./mas build commander-clash
./mas rules commander-clash
./mas plays commander-clash default
./mas trace commander-clash wheel        # one board with every question and answer
```

We ran the rules boards again with exactly these commands on December 26, 2026: every board gave the result we publish.

## What it gets wrong on the rules boards

- `multikicker`: Everflowing Chalice's mana can't be used after kicking it more than once.
- `fetch-shock`, `crop-rotation`: a shock land found by a search enters tapped, with no choice to pay 2 life.
- `light-out`: the card under Banishing Light doesn't come back when its owner leaves the game.

## Know before you compare

- Its code has no license, so nothing of it is in this repository. **That includes the recorder we used for the full games, because it quotes the lines it is added to.** `recorder/` has the two files that are ours. The recorded games can't be made again from here.
- When its player gives an answer that its own rules refuse, our loader does nothing for that decision.
