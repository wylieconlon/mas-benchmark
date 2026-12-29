# gaussian

[mtg-by-numbers/gaussian](https://github.com/mtg-by-numbers/gaussian), Rust, version `169db1a2` (2026-12-27). License: Apache-2.0. The files in this folder are Apache-2.0.

The next engine by gorge's author. It reads the printed text and refuses a card it can't read in full. It refuses about 1,400 of the 5,000 cards of our decks. Its own page calls it unfinished.

| Setting | What it is |
|---|---|
| `look-ahead` | Its search with the default 100 tries a decision (`SEARCH=100`). |
| `written-rules` | Its player `hbot`. |

## Its player

- The look-ahead deals hidden cards again before it tries a move.
- When it is asked for a number it takes the first one listed, which is 0, so X spells are cast for nothing.

## Run it

Needs rustup, which installs the Rust version it asks for. Building takes 7 minutes on 4 cores.

```
./mas get gaussian
./mas build gaussian
./mas rules gaussian
./mas plays gaussian look-ahead
./mas games gaussian look-ahead same-000
./mas trace gaussian wheel        # one board with every question and answer
```

`get` also downloads its card data, a release of its own. A game is played twice: `recorder/kitplay.rs` plays it and saves every answer, `recorder/kitrec.rs` plays the answers again and writes down what happens, and `recorder/wrap.py` checks that both ended the same. We ran everything with exactly these commands on December 27, 2026: it's where the published output comes from.

## Know before you compare

- On some decision boards the commander, which only waits in the command zone, is one it can't read. `stand_ins.json` lists those boards and the simple commander that takes its place.
- It got nothing wrong. 77 boards use a card it refuses, and the harder a card is, the more likely it is refused, so its 100% can't be compared with engines that ran everything.
- It can't start with tokens. Eager Cadet, Walking Corpse and Willow Elf stand in for a Soldier, a Zombie and a Saproling.
- **Full games:** cards it doesn't have were replaced by similar ones, 12 to 121 a table.
