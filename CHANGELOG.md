# Changes

## December 28, 2026

- [Corrections to December 26](results/2026-12-26/corrections/README.md): our own programs got some rules boards wrong for HexDek, Forge, XMage, Spellbook Table, Commander Clash and gorge, and put blank cards into Forge's decks in the full games. phase's full games ran on a copy of phase that we had made faster. The published scores stay, and the correct ones are beside them. phase goes from 5th to 7th, and no other engine loses a place.
- HexDek's loader has [the fixes of its maintainer, Joshua Wiedeman](https://github.com/wylieconlon/mas-benchmark/pull/2). HexDek gets 131 rules boards right with it in the version of December 26, and 161 in the version of December 27.
- From the next measurement on, January 2, 2027, [avoidable knock-outs](docs/games.md#avoidable-knock-outs) are half of the full games score. The mistakes for 100 turns are still listed, but no longer count. Earlier scores stay.

## December 27, 2026

- Results are kept by date now. The ones of December 26 stay as they were measured, in `results/2026-12-26/`, and every new measurement gets a folder beside them. What the engines printed moved there from `engines/NAME/output/`.
- The boards have a [version number](boards/README.md#version), 1.0, and every measurement names the one it used. Their explanation moved from `docs/boards.md` into `boards/`, so the folder can be copied on its own.
- [The second measurement](results/2026-12-27/README.md), with every engine that has a new version.
- `./mas` can now build and run every engine that took the three tests, and cantrip-rs, majik and SA-engine.

## 1.0, December 2026

The first version: 305 rules boards, 267 decision boards, 160 tables for full games, 27 engines.
