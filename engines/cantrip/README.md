# cantrip-rs

[cantrip-rs/cantrip-rs](https://github.com/cantrip-rs/cantrip-rs), Rust, version `1d1de4fb` (2026-12-27). License: public domain. The files in this folder are Apache-2.0.

**259 of the 259 boards it can load are right.** Its player is a trained network for two players that isn't published. It has 4,086 of the 6,028 cards of our decks.

It isn't in the main table, because it has no player we could test.

## Run it

Needs Rust 1.97 or newer.

```
./mas get cantrip
./mas build cantrip
./mas rules cantrip
./mas trace cantrip wheel        # one board with every question and answer
```

`loader/kitboard.rs` puts a position on the table inside the engine's own loop. Nothing else in the engine changes. We ran it with exactly these commands on December 27, 2026: it's where the published output comes from.

## What it gets wrong on the rules boards

- None.
