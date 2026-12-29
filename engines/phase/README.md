# phase

[phase-rs/phase](https://github.com/phase-rs/phase), Rust, version `d027dd9f` (2026-12-27). License: MIT or Apache-2.0. The files in this folder are Apache-2.0.

A rules engine and browser game that reads the printed card text. About 4,200 of 32,735 cards are partly read by its own count.

| Setting | What it is |
|---|---|
| `medium` | It searches ahead. |
| `easy` | It scores moves by written rules, without a search. |

## Its player

- At Medium and up it searches with hidden cards visible: its presets keep the setting that would deal them again at 0.
- It refuses 191 of the 10,000 most played cards, because its price list doesn't know what their cost buys.

## Run it

Needs rustup, which installs the nightly Rust it asks for. Building takes about half an hour and 12 GB of memory.

```
./mas get phase
./mas build phase
./mas rules phase
./mas plays phase medium
./mas games phase medium same-000
./mas trace phase wheel        # one board with every question and answer
```

The program and its card file have to come from the same version, so `build` makes both. We ran everything with exactly these commands on December 27, 2026: it's where the published output comes from.

## What it gets wrong on the rules boards

- It gets 12 of the 305 boards wrong. 10 of those use a card that its own card file marks as not fully read: Necromancy (two boards), Goblin Welder, Duplicant, Nine-Lives Familiar, Call the Coppercoats, Drana and Linvala, Planar Nexus, Forge of Heroes, and Obeka, Brute Chronologist, who should end the turn.
- Notion Thief takes the cards of only one opponent's Windfall, not of all three.
- It never becomes day when a daybound creature enters, so it never becomes night either and werewolves never turn over. Its code for that is written but nothing calls it.
- The version of December 26 also got Blood Moon with Urborg, Tomb of Yawgmoth wrong, and Defense Grid on its controller's own turn. Both are right since.

## Know before you compare

- A board about an opponent's move can't tell phase what the opponent does. A try counts only when the opponent really made the move.
- 13 of the 37 hard cases among the rules boards use cards that phase's own file lists as not fully read, so that part leans against phase.
