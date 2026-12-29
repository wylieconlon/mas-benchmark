# December 27, 2026

`python3 score/all.py` writes the tables from what the engines printed (`output/`). Only engines with a new version were run again. The others are listed with their last result and the date it is from. The scoring is that of December 26.

Before you compare with [December 26](../2026-12-26/):

- **Time:** our computer was faster this time. Games that Forge played move for move as on December 26 took about a quarter less time. So an engine can finish more games within the limit without being any faster: that is most of Deck Blitz's step from 92 to 93.
- **HexDek:** our program that plays the boards had faults, and it is fixed. December 26's version gets 131 rules boards right with it, not 117. The rest of the way to 161 is HexDek's.
- **Two rules boards got worse:** HexDek now lets Command Tower make blue mana when Blood Moon comes after Dryad of the Ilysian Grove (`moon-after-dryad`), and Spellbook Table returns Oblivion Ring's card when its owner leaves the game (`ring-out`). No other engine lost one.
- **argentum:** its author fixed the four rules boards it got wrong, from our reports.
- **mtg-ecosystem:** its full games score is below 0. Ten games now count as finished, and it makes more mistakes for 100 turns than the percent it finished. On December 26 no game counted, which gives 0.
- **XMage:** the 5 points come from 20 more finished games. Its games go differently every time: 64 of the 160 tables ended the other way, 42 for the better and 22 for the worse. A turn takes as long as before, so part of the gain can be luck.
- **phase:** read its full games against the [corrected ones](../2026-12-26/corrections/) of December 26, not the published ones. Those ran on a copy of phase that we had made faster.
  phase also stops for good in games with Dargo, the Shipwrecker as a commander: its player chooses to cast Dargo without enough mana, and the game can't go on. That ended eight games, all at the five tables that have Dargo.
- **ironsmith:** it still runs out of time in most games. Five more finished than on December 26, on a faster computer.
- **RustyForge:** two games stopped because they wanted more than 6 GB of memory, a limit we set on December 27.

Boards version: [1.0](../../boards/README.md#version).

| File | |
|---|---|
| `rules.csv`, `plays.csv`, `full-games.csv` | One row for each board or game |
| `summary.csv`, `full-games-summary.csv` | The scores by kind of decision and by bracket |

## Overall

<!-- overall: written by score/all.py -->
| | Engine and setting | Overall | Rules | Decisions | Full games | Engine version |
|---|---|---|---|---|---|---|
| 1 | [Deck Blitz](../../engines/deck-blitz/), tenth | 93 | 100 | 85 | 96 | `861bac25` |
| 2 | [Forge](../../engines/forge/), desktop | 87 | 100 | 71 | 89 | `3b6f7dec` |
| 3 | [RustyForge](../../engines/rustyforge/), one-step | 85 | 100 | 61 | 93 | `e2dcc19d` |
| 4 | [gorge](../../engines/gorge/), default | 82 | 99 | 52 | 95 | `55744c07`, measured on 2026-12-26 |
| 5 | [Commander Clash](../../engines/commander-clash/), default | 80 | 99 | 47 | 94 | `f8eb839d`, measured on 2026-12-26 |
| 6 | [Aetherhub](../../engines/aetherhub/), easy | 79 | 98 | 49 | 91 | `cccaad3b`, measured on 2026-12-26 |
| 7 | [phase](../../engines/phase/), medium | 79 | 96 | 57 | 83 | `d027dd9f` |
| 8 | [argentum](../../engines/argentum/), one-step | 78 | 100 | 66 | 68 | `9043cd10` |
| 9 | [Spellbook Table](../../engines/spellbook-table/), look-ahead | 77 | 72 | 62 | 95 | `08f8827f` |
| 10 | [XMage](../../engines/xmage/), skill-2 | 71 | 100 | 60 | 53 | `3be7f624` |
| 11 | [HexDek](../../engines/hexdek/), default | 64 | 53 | 45 | 94 | `c927f9f7` |
| 12 | [ironsmith](../../engines/ironsmith/), written-rules | 55 | 100 | 55 | 11 | `272a931c` |
| 13 | [baylee](../../engines/baylee/), written-rules | 48 | 94 | 52 | 0 | `3c93ac40` |
| 14 | [dirac](../../engines/dirac/), look-ahead | 48 | 80 | 63 | 0 | `55744c07`, measured on 2026-12-26 |
| 15 | [gaussian](../../engines/gaussian/), look-ahead | 43 | 75 | 55 | 0 | `169db1a2` |
| 16 | [mtg-ecosystem](../../engines/mtg-ecosystem/), default | 43 | 92 | 40 | -3 | `95f77a6c` |
| 17 | [commander-blitz](../../engines/commander-blitz/), default | 32 | 58 | 37 | 0 | `c3a1ffb8`, measured on 2026-12-26 |
| 18 | [Kitchen Table](../../engines/kitchen-table/), default | 15 | 12 | 32 | 0 | `954b1058`, measured on 2026-12-26 |
<!-- end of overall -->

The average of three numbers: the share of rules boards right, the share of decisions right, and the percent of full games finished minus the mistakes for 100 turns. The last one is 0 when fewer than 5% of an engine's games finish. An engine with several settings gets the highest score of those that played the full games. The score favors engines that finish their games: a slow or incomplete engine loses more here than one that plays badly.

## Rules test and Decision test

One line for each setting of an engine's computer player.

<!-- boards: written by score/all.py -->
| Engine and setting | How it chooses | Rules, right of 305 | Card missing | Decisions right | Can't play |
|---|---|---|---|---|---|
| **Cards from the printed text** | | | | | |
| [Aetherhub](../../engines/aetherhub/), easy | tries moves | 299 |  | 49% | 5 |
| Aetherhub, hard | tries moves | | | 58% | 5 |
| [commander-blitz](../../engines/commander-blitz/), default | written rules | 178 | 115 | 37% | 100 |
| [Commander Clash](../../engines/commander-clash/), default | written rules | 302 |  | 47% | 1 |
| [Deck Blitz](../../engines/deck-blitz/), one-second | tries moves | 305 |  | 85% |  |
| Deck Blitz, tenth | tries moves | | | 85% |  |
| Deck Blitz, written-rules | written rules | | | 62% |  |
| [gaussian](../../engines/gaussian/), look-ahead | tries moves | 228 | 77 | 55% | 39 |
| gaussian, written-rules | written rules | | | 40% | 39 |
| [ironsmith](../../engines/ironsmith/), look-ahead | tries moves | 304 |  | 62% |  |
| ironsmith, written-rules | written rules | | | 55% |  |
| [Kitchen Table](../../engines/kitchen-table/), default | tries moves | 38 | 171 | 32% | 152 |
| [mtg-ecosystem](../../engines/mtg-ecosystem/), default | written rules | 280 | 25 | 40% | 10 |
| [phase](../../engines/phase/), easy | written rules | 293 |  | 47% |  |
| phase, medium | tries moves | | | 57% | 1 |
| [Spellbook Table](../../engines/spellbook-table/), look-ahead | tries moves | 221 | 54 | 62% |  |
| Spellbook Table, written-rules | written rules | | | 61% |  |
| **Cards from people** | | | | | |
| [argentum](../../engines/argentum/), default | tries moves | 305 |  | 67% |  |
| argentum, one-step | one step | | | 66% |  |
| [Forge](../../engines/forge/), command-line | written rules | 305 |  | 65% |  |
| Forge, desktop | tries moves | | | 71% |  |
| [XMage](../../engines/xmage/), skill-2 | tries moves | 199 |  | 60% |  |
| **Cards from Forge's card files** | | | | | |
| [baylee](../../engines/baylee/), look-ahead | tries moves | 286 | 18 | 53% | 1 |
| baylee, written-rules | written rules | | | 52% | 1 |
| [dirac](../../engines/dirac/), look-ahead | tries moves | 245 | 42 | 63% | 28 |
| dirac, written-rules | written rules | | | 49% | 29 |
| [gorge](../../engines/gorge/), default | written rules | 301 |  | 52% |  |
| gorge, forge-style | written rules | | | 51% |  |
| [RustyForge](../../engines/rustyforge/), look-ahead | tries moves | 304 |  | 62% |  |
| RustyForge, one-step | one step | | | 61% |  |
| **Cards from people and the printed text** | | | | | |
| [HexDek](../../engines/hexdek/), default | written rules | 161 |  | 45% | 56 |
<!-- end of boards -->

- **How it chooses:** "tries moves" plays its options out on a copy of the game first. "One step" tries each move once and compares the boards right after it. "Written rules" never tries anything out.
- **Card missing:** boards with a card the engine doesn't know. That is a gap and not a wrong answer.
- **Decisions right:** the share of right tries, every board weighing the same. **Can't play:** decision boards with a card the engine doesn't know, or where the right play doesn't work in it. They count as wrong.
- `†`: sent in by the author, and not run by us yet. `*`: not all boards, or only the 43 tables everybody can run. Nearly all of those are bracket 5, so compare them with the bracket 5 rows of `full-games-summary.csv`.
- XMage was used to find mistakes in the setups of the first 106 rules boards, so only the other 199 are scored for it. One of Forge's two misses follows the rules, but aims at another opponent than the script asked for.

## Full games

160 tables of four Commander decks, 40 for each of brackets 2 to 5, and all four decks at a table are from the same bracket. The engine's player takes all four seats.

<!-- games: written by score/all.py -->
| Engine and setting | Finished | Middle game | Mistakes for 100 turns | Cards replaced |
|---|---|---|---|---|
| **Cards from the printed text** | | | | |
| [Aetherhub](../../engines/aetherhub/), easy | 159 of 160 | 10 s | 8.2 |  |
| Aetherhub, hard | 141 of 160 | 128 s | 13.2 |  |
| [commander-blitz](../../engines/commander-blitz/), default | 0 of 160 |  | 2.2 | 108 |
| [Commander Clash](../../engines/commander-clash/), default | 154 of 160 | 29 s | 2.3 |  |
| [Deck Blitz](../../engines/deck-blitz/), one-second | 139 of 160 | 94 s | 1.7 |  |
| Deck Blitz, tenth | 157 of 160 | 64 s | 2.3 |  |
| Deck Blitz, written-rules | 160 of 160 | 9.8 s | 2.1 |  |
| [gaussian](../../engines/gaussian/), look-ahead | 0 of 160 |  | 4.8 | 54 |
| [ironsmith](../../engines/ironsmith/), written-rules | 20 of 160 | over 300 s | 1.9 |  |
| [Kitchen Table](../../engines/kitchen-table/), default | 0 of 160 |  | 3.7 | 30 |
| [mtg-ecosystem](../../engines/mtg-ecosystem/), default | 10 of 160 |  | 9.2 | 18 |
| [phase](../../engines/phase/), easy | 154 of 160 | 17 s | 4.2 |  |
| phase, medium | 139 of 160 | 64 s | 4.0 |  |
| [Spellbook Table](../../engines/spellbook-table/), look-ahead | 156 of 160 | 7.7 s | 2.7 |  |
| **Cards from people** | | | | |
| [argentum](../../engines/argentum/), one-step | 114 of 160 | 99 s | 3.6 | 1 |
| [Forge](../../engines/forge/), command-line | 155 of 160 | 31 s | 3.3 |  |
| Forge, desktop | 146 of 160 | 188 s | 2.5 |  |
| [XMage](../../engines/xmage/), skill-2 | 95 of 160 | 254 s | 6.6 |  |
| **Cards from Forge's card files** | | | | |
| [baylee](../../engines/baylee/), written-rules | 4 of 160 |  | 5.6 | 18 |
| [dirac](../../engines/dirac/), look-ahead | 0 of 160 |  | 19.2 | 42 |
| [gorge](../../engines/gorge/), default | 160 of 160 | 0.5 s | 4.6 |  |
| [RustyForge](../../engines/rustyforge/), look-ahead | 153 of 160 | 64 s | 3.5 |  |
| RustyForge, one-step | 156 of 160 | 5.7 s | 4.1 |  |
| **Cards from people and the printed text** | | | | |
| [HexDek](../../engines/hexdek/), default | 159 of 160 | 0.2 s | 5.2 |  |
<!-- end of games -->

- **Finished:** the game ended within 300 processor seconds (200 in Commander Clash), and fewer than 10 of the table's cards were replaced. So 0 means that the engine knows too few cards, not that its games never end. **Middle game:** half of the games take less, counting a stopped game at the time it had used. It is empty where the middle table has 10 or more cards replaced, since those games are simpler. The times come from different machines, so read them as sizes. ironsmith's times also hold the work of our recorder.
- **Mistakes for 100 turns:** 18 kinds of play that are wrong whatever the player had in mind, [listed here](../../docs/games.md), for every 100 turns of a player. They show what goes wrong. They don't rank the players: one that does little makes few, and games that stop early have fewer.
- **Cards replaced:** how many different cards at a table the engine didn't know, so that something simpler took their place. Its decks are easier to play then. Empty means none at most tables: Commander Clash lacks three cards of all the decks.

### Mistakes by kind, for 100 turns

<!-- kinds: written by score/all.py -->
| Engine and setting | Not attacking for a kill | Bad attacks and blocks | Hurting itself | Not using its cards | Wasting a card | All |
|---|---|---|---|---|---|---|
| [Deck Blitz](../../engines/deck-blitz/), one-second | 0.4 | 0.5 | 0.3 | 0.5 | 0.0 | 1.7 |
| [ironsmith](../../engines/ironsmith/), written-rules | 0.4 | 0.3 | 0.9 | 0.1 | 0.1 | 1.9 |
| [Deck Blitz](../../engines/deck-blitz/), written-rules | 0.0 | 0.9 | 0.8 | 0.1 | 0.3 | 2.1 |
| [Commander Clash](../../engines/commander-clash/), default | 0.1 | 0.8 | 0.7 | 0.4 | 0.2 | 2.3 |
| [Deck Blitz](../../engines/deck-blitz/), tenth | 0.4 | 0.7 | 0.2 | 0.9 | 0.1 | 2.3 |
| [Forge](../../engines/forge/), desktop | 0.9 | 0.7 | 0.2 | 0.6 | 0.1 | 2.5 |
| [Spellbook Table](../../engines/spellbook-table/), look-ahead | 1.0 | 1.1 | 0.4 | 0.1 | 0.2 | 2.7 |
| [Forge](../../engines/forge/), command-line | 1.2 | 0.5 | 0.1 | 1.4 | 0.1 | 3.3 |
| [RustyForge](../../engines/rustyforge/), look-ahead | 0.3 | 0.6 | 0.4 | 2.1 | 0.1 | 3.5 |
| [argentum](../../engines/argentum/), one-step | 0.1 | 0.5 | 0.6 | 2.2 | 0.1 | 3.6 |
| [phase](../../engines/phase/), medium | 0.9 | 0.5 | 0.6 | 1.4 | 0.6 | 4.0 |
| [RustyForge](../../engines/rustyforge/), one-step | 0.2 | 0.4 | 0.5 | 2.9 | 0.1 | 4.1 |
| [phase](../../engines/phase/), easy | 1.0 | 0.6 | 1.0 | 1.1 | 0.6 | 4.2 |
| [gorge](../../engines/gorge/), default | 0.1 | 1.4 | 1.2 | 1.0 | 1.0 | 4.6 |
| [HexDek](../../engines/hexdek/), default | 0.3 | 1.6 | 0.8 | 1.9 | 0.6 | 5.2 |
| [XMage](../../engines/xmage/), skill-2 | 0.3 | 1.3 | 0.8 | 3.8 | 0.3 | 6.6 |
| [Aetherhub](../../engines/aetherhub/), easy | 2.3 | 3.2 | 1.7 | 0.3 | 0.7 | 8.2 |
| [mtg-ecosystem](../../engines/mtg-ecosystem/), default | 1.3 | 3.8 | 0.6 | 3.3 | 0.1 | 9.2 |
| [Aetherhub](../../engines/aetherhub/), hard | 2.9 | 1.5 | 0.7 | 7.9 | 0.2 | 13.2 |
<!-- end of kinds -->

Settings with fewer than 5% of their games finished are left out. Each kind holds several of [the 18 mistakes](../../docs/games.md):

- **Not attacking for a kill:** `missed_kill`, `overkill`
- **Bad attacks and blocks:** `bad_attack`, `no_block`, `left_open`
- **Hurting itself:** `self_kill`, `own_target`, `own_wipe`
- **Not using its cards:** `no_land`, `idle`, `discard`, `never_equips`, `held_answer`
- **Wasting a card:** `x_zero`, `cannot_die`, `extra_combat`, `fog`, `loop`

