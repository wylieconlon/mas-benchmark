# Aetherhub

[DorkSoul/Aetherhub](https://github.com/DorkSoul/Aetherhub), Rust, version `cccaad3b` (2026-12-06). License: GPL-3.0-or-later. The files in this folder are GPL-3.0-or-later.

One file per card in the engine's own words, each with small tests, written from the printed text with Claude. It loads 5,053 of 5,056 cards.

| Setting | What it is |
|---|---|
| `hard` | Its Hard level: 600 milliseconds a decision. |
| `easy` | Its Easy level: 40 milliseconds. It also slips on purpose: in 3 of 10 choices it takes one of its three best moves at random. |

## Its player

- It plays random futures out on copies of the game, with guesses in place of the cards it can't see. We read that in its code and didn't test it.
- The clock decides how much it tries, so another machine can give other choices.

## Run it

Needs Rust 1.98 or newer. Building takes 6 minutes on 4 cores.

```
./mas get aetherhub
./mas build aetherhub
./mas rules aetherhub
./mas plays aetherhub hard
./mas games aetherhub hard same-000
./mas trace aetherhub wheel        # one board with every question and answer
```

We ran the rules boards again with exactly these commands on December 26, 2026: every board gave the result we publish.

## What it gets wrong on the rules boards

- `blood-moon-urborg`: Dark Ritual can be cast under Blood Moon with Urborg in play.
- `narset-wheel`: one draw is counted for all opponents together.
- `chaos-warp`: the new permanent enters under the caster's control.
- `phase-out`: Exsanguinate counts life from a player whose life can't change.
- `light-out`: the card under Banishing Light doesn't come back when its owner leaves the game.
- `leyline-token`: Zulaport Cutthroat doesn't see a token die under Leyline of the Void.

## Know before you compare

- Heliod with Walking Ballista and untapping lands with Garruk couldn't be driven from our script, so those two misses aren't confirmed.
- When one side is far ahead its score rounds to a won game. Attacking and not attacking then tie, and it takes the first option, no attack. `recorder/why-scores-tie.txt` has the numbers.
- After each game its answers are played again without the recorder, and the final state has to be the same.
