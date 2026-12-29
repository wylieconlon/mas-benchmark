# SA-engine

[smallchao/SA-engine](https://github.com/smallchao/SA-engine), Rust, version `420728f2` (2026-12-26). License: MIT or Apache-2.0. The files in this folder are Apache-2.0.

A rules core made to be copied quickly, with card files in Forge's format. It loads all 4,983 cards of our decks. It has no computer player, so it only took the rules test.

## Run it

Needs Rust 1.97 or newer.

```
./mas get sa-engine
./mas build sa-engine
./mas rules sa-engine
./mas trace sa-engine wheel        # one board with every question and answer
```

`loader/trial.rs` also has a simple player we wrote to measure speed. It isn't part of the benchmark. We ran it with exactly these commands on December 27, 2026: it's where the published output comes from.

## What it gets wrong on the rules boards

- A creature that a player had taken should go back to its owner when that player leaves the game, and it is exiled. Both misses are this one.
