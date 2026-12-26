# ironsmith

[Chiplis/ironsmith](https://github.com/Chiplis/ironsmith), Rust, version `1128f870` (2026-12-25). License: AGPL-3.0; its player is a copy of Forge's, GPL-3.0. The files in this folder are AGPL-3.0-only.

It compiles the printed text into rules.

| Setting | What it is |
|---|---|
| `look-ahead` | Its player with look-ahead (`search`). |
| `written-rules` | The same without it (`ai`). |

## Run it

There is no `engine.sh` for this engine. This is how we ran it. We haven't run it again from the files in this repository.

1. Copy `loader/Cargo.toml` to `crates/ironsmith-scen/` and `loader/main.rs`, `recorder/player.rs`, `recorder/rec.rs` to its `src/`. Put `recorder/facts.rs` in `crates/ironsmith-engine/src/` and apply `recorder/engine.patch` (`git apply`). Add the crate to the workspace.
2. `cargo build --release -p ironsmith-scen`
3. `ironsmith-scen CARDS.json boards/rules.json rules [id]`
4. `ironsmith-scen CARDS.json boards/plays.json ai|search TRIES PART OF [id]`
5. Games: `ironsmith-scen CARDS.json TABLES.json games ai|search PART OF SECONDS`, then `recorder/iconvert.py`.

`CARDS.json` is `work/cards.json`. Set `digital` to false in it: for some cards Scryfall's entry is an online printing, and ironsmith leaves those out.

## What it gets wrong on the rules boards

- `light-out`: the card under Banishing Light doesn't come back when its owner loses the game.
- `bloom` counts as right. It is right when the mana is made first, and the script casts the spell straight away.

## Know before you compare

- When a player declines a payment it can't make, the engine takes the spell back without telling the player. `recorder/player.rs` remembers that, as ironsmith's own two-player program does. Without it a player can try the same spell until time runs out.
- On a full board it takes minutes to list the plays a player may make, so most full games don't finish in 300 processor seconds.
- The loader links double-faced and adventure cards the way its web version does.
