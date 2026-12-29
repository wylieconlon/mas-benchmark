# baylee

[AceVik/baylee](https://github.com/AceVik/baylee), Rust, version `3c93ac40` (2026-12-27). License: AGPL-3.0-only. The files in this folder are AGPL-3.0-only.

A generator turns Forge's card files into Rust, about nine cards in ten, and the rest are written by hand. It has 4,378 of the 4,983 cards of our decks.

| Setting | What it is |
|---|---|
| `look-ahead` | Its Expert player as released. |
| `written-rules` | The Expert player without its look-ahead. |

## Its player

- At a table of four most of its searches reach a fixed limit on work, so looking ahead rarely changes its choice.

## Run it

Needs Rust 1.101 and the package `libsecret-1-dev`. Building takes about 15 minutes on 4 cores, and the downloads and build need about 8 GB.

```
./mas get baylee
./mas build baylee
./mas rules baylee
./mas plays baylee look-ahead
./mas games baylee written-rules same-000
./mas trace baylee wheel        # one board with every question and answer
```

We ran the rules boards again with exactly these commands on December 26, 2026: every board gave the result we publish.

## What it gets wrong on the rules boards

- `valakut`: Valakut Exploration never puts its exiled cards into the graveyard.
- 18 more boards use a card it doesn't have.

## Know before you compare

- `loader/doors.patch` adds four small doors: change the state of a new table before the first question, make a named token, reach the engine behind a table, and read what its own player answered. No rule and no choice changes.
- It is built without link-time optimisation, so its real speed is a little better.
- Games repeat exactly, with and without the recorder.
- With look-ahead half of the games didn't finish in 300 processor seconds, so the full games use `written-rules`.
- Cards it doesn't have are left out of the decks and listed in `cards_missing`.
