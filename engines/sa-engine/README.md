# SA-engine

[smallchao/SA-engine](https://github.com/smallchao/SA-engine), Rust, version `9166086a` (2026-12-24). License: MIT or Apache-2.0. The files in this folder are Apache-2.0.

A rules core made to be copied quickly, with card files in Forge's format. It loads all 4,983 cards of our decks. It has no computer player, so it only took the rules test.

## Run it

There is no `engine.sh` for this engine. This is how we ran it. We haven't run it again from the files in this repository.

Build `loader/trial.rs` as an example of its main crate. `trial BOARDS.json [id]` prints the results. `trial.rs` also has a simple player we wrote to measure speed. It isn't part of the benchmark.

## What it gets wrong on the rules boards

- A creature that a player had taken should go back to its owner when that player leaves the game, and it is exiled. Both misses are this one.
