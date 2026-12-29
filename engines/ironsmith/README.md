# ironsmith

[Chiplis/ironsmith](https://github.com/Chiplis/ironsmith), Rust, version `272a931c` (2026-12-27). License: AGPL-3.0; its player is a copy of Forge's, GPL-3.0. The files in this folder are AGPL-3.0-only.

It compiles the printed text into rules.

| Setting | What it is |
|---|---|
| `look-ahead` | Its player with look-ahead (`search`). |
| `written-rules` | The same without it (`ai`). |

## Run it

Needs Rust 1.97 or newer. Building takes half an hour and up to 12 GB of memory.

```
./mas get ironsmith
./mas build ironsmith
./mas rules ironsmith
./mas plays ironsmith look-ahead
./mas games ironsmith look-ahead same-000
./mas trace ironsmith wheel        # one board with every question and answer
```

For some cards Scryfall's entry is an online printing, and ironsmith leaves those out. `engine.sh` gives it a copy of the card file with `digital` set to false. We ran everything with exactly these commands on December 27, 2026: it's where the published output comes from.

## What it gets wrong on the rules boards

- `light-out`: the card under Banishing Light doesn't come back when its owner loses the game.
- `bloom` counts as right. It is right when the mana is made first, and the script casts the spell straight away.

## Know before you compare

- When a player declines a payment it can't make, the engine takes the spell back without telling the player. `recorder/player.rs` remembers that, as ironsmith's own two-player program does. Without it a player can try the same spell until time runs out.
- On a full board it takes minutes to list the plays a player may make, so most full games don't finish in 300 processor seconds.
- The loader links double-faced and adventure cards the way its web version does.
