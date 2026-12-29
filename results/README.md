# Results

Every measurement has a folder named by its date, and stays as it was measured. An engine that hasn't changed since its last measurement isn't run again. The tag with the same date holds our programs as they were then.

Compare two dates only when they have the same [boards version](../boards/README.md#version). From January 2, 2027 on, the [full games are scored in another way](../docs/games.md#avoidable-knock-outs) too.

## Overall

<!-- overall: written by score/all.py -->
| Engine | [2026-12-26](2026-12-26/), boards 1.0 | [2026-12-27](2026-12-27/), boards 1.0 |
|---|---|---|
| [Deck Blitz](../engines/deck-blitz/) | 92 | 93 |
| [Forge](../engines/forge/) | 86 | 87 |
| [RustyForge](../engines/rustyforge/) | 85 | 85 |
| [gorge](../engines/gorge/) | 82 |  |
| [Commander Clash](../engines/commander-clash/) | 80 |  |
| [Aetherhub](../engines/aetherhub/) | 79 |  |
| [phase](../engines/phase/) | 81 ([corrected](2026-12-26/corrections/) 79) | 79 |
| [argentum](../engines/argentum/) | 69 | 78 |
| [Spellbook Table](../engines/spellbook-table/) | 74 | 77 |
| [XMage](../engines/xmage/) | 66 | 71 |
| [HexDek](../engines/hexdek/) | 58 ([corrected](2026-12-26/corrections/) 60) | 64 |
| [ironsmith](../engines/ironsmith/) | 54 | 55 |
| [baylee](../engines/baylee/) | 48 | 48 |
| [dirac](../engines/dirac/) | 48 |  |
| [gaussian](../engines/gaussian/) | 41 | 43 |
| [mtg-ecosystem](../engines/mtg-ecosystem/) | 40 | 43 |
| [commander-blitz](../engines/commander-blitz/) | 32 |  |
| [Kitchen Table](../engines/kitchen-table/) | 15 |  |
<!-- end of overall -->

The overall score of each engine's best setting, highest first on the newest date. An empty cell means that the engine wasn't run on that date. [How the score is made](2026-12-26/README.md#overall), and [what it can't tell you](../docs/method.md#limits). Some engines went up because their authors fixed boards we published.

## What is in a folder

| | |
|---|---|
| `README.md` | The scores of that date. An engine that wasn't run again is listed with its last result and the date it is from. |
| `rules.csv`, `plays.csv`, `full-games.csv` | One row for each board or game, only for the engines run on that date |
| `knock-outs.csv` | How many players were knocked out in each full game, and how many of them [could have avoided it](../docs/games.md#avoidable-knock-outs). It counts from January 2, 2027 on. |
| `summary.csv`, `full-games-summary.csv` | The scores by kind of decision and by bracket, for every engine |
| `corrections/` | Where our own programs turned out to be wrong afterwards: the old and new scores, the causes, and the new output. The scores above stay as published. |
| `replayed/ENGINE/` | New tries on decision boards that changed, for an engine that wasn't run on that date |
| `output/ENGINE/` | What the engine printed, with its version (`engine.json`) and the boards that need an explanation (`exceptions.json`) |
