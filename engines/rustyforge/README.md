# RustyForge

[rgthigpen/rustyforge](https://github.com/rgthigpen/rustyforge), Rust, version `e2dcc19d` (2026-12-27). License: GPL-3.0-or-later. The files in this folder are GPL-3.0-or-later.

Forge's rules and player written again in Rust, started in December 2026. It reads Forge's own card files, which `get` downloads at the version RustyForge was tested with.

| Setting | What it is |
|---|---|
| `look-ahead` | As released: it plays its best moves out on copies of the game. |
| `one-step` | Without the play-outs. It still tries each move one step on a copy. |

## Its player

- The play-outs have a time budget, so a busy machine can change a choice.

## Run it

Needs Rust 1.97 or newer. Building takes 2 minutes on 4 cores.

```
./mas get rustyforge
./mas build rustyforge
./mas rules rustyforge
./mas plays rustyforge look-ahead
./mas games rustyforge look-ahead same-000
./mas trace rustyforge wheel        # one board with every question and answer
```

We ran the rules boards again with exactly these commands on December 26, 2026: every board gave the result we publish.

## What it gets wrong on the rules boards

- `phase-out`: Exsanguinate gains life from a player who cast Teferi's Protection, though that player's life total can't change.

## Know before you compare

- Its player says yes to Dance with Calamity for as long as it is asked, even with an empty library, so such a game never ends.
- We stop a full game at 6 GB of memory. On December 27 that ended two games of `look-ahead`, `same-049` and `same-093`, within the first minute.
- `recorder/record.patch` adds one call per event to the engine. Games go the same way with and without it.
- `cast.could_respond` lists every spell a player could cast then, so also creatures with flash. `mana_left` isn't recorded.
