# phase

[phase-rs/phase](https://github.com/phase-rs/phase), Rust, version `7b2e7baa` (2026-12-20). License: MIT or Apache-2.0. The files in this folder are Apache-2.0.

A rules engine and browser game that reads the printed card text. About 4,200 of 32,735 cards are partly read by its own count.

| Setting | What it is |
|---|---|
| `medium` | It searches ahead. |
| `easy` | It scores moves by written rules, without a search. |

## Its player

- At Medium and up it searches with hidden cards visible: its presets keep the setting that would deal them again at 0.
- It refuses 191 of the 10,000 most played cards, because its price list doesn't know what their cost buys.

## Run it

There is no `engine.sh` for this engine. This is how we ran it. We haven't run it again from the files in this repository.

The build takes about 22 minutes and 12 GB of memory, with the nightly Rust version its own repository names. The program and its card file must come from the same day.

1. Copy `loader/scenario.rs` beside its command line programs and build it as one more program.
2. To record games, copy `recorder/penalty.rs` beside `ai_commander.rs`. In that file open it before the first move (`penalty::Game::open(&state)`), hand it every batch of results (`observe(results)`) and close it after the last (`finish(&state)`). It is off unless `MAS_GAME=FILE` is set.

## What it gets wrong on the rules boards

- Of the 14 misses, 10 use cards its own file lists as not fully read.
- Blood Moon doesn't turn off Urborg, Tomb of Yawgmoth.
- Defense Grid taxes its controller on their own turn.
- Notion Thief doesn't take every card of the opponents' Windfall.
- It never becomes night, so werewolves never turn over.
- Necromancy (two boards), Goblin Welder, Duplicant, Nine-Lives Familiar, Call the Coppercoats, Drana and Linvala, Planar Nexus, Forge of Heroes, and ending the turn before the end step.

## Know before you compare

- A board about an opponent's move can't tell phase what the opponent does. A try counts only when the opponent really made the move.
- 13 of the 37 hard cases among the rules boards use cards that phase's own file lists as not fully read, so that part leans against phase.
