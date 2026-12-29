# December 26, 2026

The first measurement, run from December 22 to 26, 2026. `score/all.py` made the tables from what the engines printed (`output/`). The programs that ran the engines have changed since: [the ones used here](https://github.com/wylieconlon/mas-benchmark/tree/a09bdecbe491442e3181e3597cc7a411872bb95f) are under the tag `2026-12-26`. [The blog post](https://www.manayard.com/blog/mtg-commander-engine-benchmark/) explains the results with examples.

Boards version: [1.0](../../boards/README.md#version).

| File | |
|---|---|
| `rules.csv`, `plays.csv`, `full-games.csv` | One row for each board or game |
| `summary.csv`, `full-games-summary.csv` | The scores by kind of decision and by bracket |

**Corrected on December 28:** some of these results were mistakes of our programs. [The old and new scores](corrections/).

## Overall

<!-- overall: written by score/all.py -->
| | Engine and setting | Overall | Rules | Decisions | Full games | Engine version |
|---|---|---|---|---|---|---|
| 1 | [Deck Blitz](../../engines/deck-blitz/), tenth | 92 | 100 | 84 | 92 | `61746091` |
| 2 | [Forge](../../engines/forge/), command-line | 86 | 99 | 64 | 95 | `16a4481b` |
| 3 | [RustyForge](../../engines/rustyforge/), one-step | 85 | 100 | 61 | 93 | `2ffd09a6` |
| 4 | [gorge](../../engines/gorge/), default | 82 | 98 | 52 | 95 | `55744c07` |
| 5 | [phase](../../engines/phase/), medium | 81 | 95 | 57 | 90 | `7b2e7baa` |
| 6 | [Commander Clash](../../engines/commander-clash/), default | 80 | 99 | 47 | 94 | `f8eb839d` |
| 7 | [Aetherhub](../../engines/aetherhub/), easy | 79 | 98 | 49 | 91 | `cccaad3b` |
| 8 | [Spellbook Table](../../engines/spellbook-table/), look-ahead | 74 | 66 | 62 | 94 | `bd1e42d5` |
| 9 | [argentum](../../engines/argentum/), one-step | 69 | 94 | 65 | 49 | `b9f54467` |
| 10 | [XMage](../../engines/xmage/), skill-2 | 66 | 99 | 59 | 40 | `ad21e25d` |
| 11 | [HexDek](../../engines/hexdek/), default | 58 | 38 | 42 | 95 | `96ab163b` |
| 12 | [ironsmith](../../engines/ironsmith/), written-rules | 54 | 100 | 55 | 8 | `1128f870` |
| 13 | [baylee](../../engines/baylee/), written-rules | 48 | 94 | 52 | 0 | `bb667ba5` |
| 14 | [dirac](../../engines/dirac/), look-ahead | 48 | 80 | 63 | 0 | `55744c07` |
| 15 | [gaussian](../../engines/gaussian/), look-ahead | 41 | 70 | 54 | 0 | `d49e9c36` |
| 16 | [mtg-ecosystem](../../engines/mtg-ecosystem/), default | 40 | 83 | 39 | 0 | `409fbc5c` |
| 17 | [commander-blitz](../../engines/commander-blitz/), default | 32 | 58 | 37 | 0 | `c3a1ffb8` |
| 18 | [Kitchen Table](../../engines/kitchen-table/), default | 15 | 12 | 32 | 0 | `954b1058` |
<!-- end of overall -->

The average of three numbers from 0 to 100: the share of rules boards right, the share of decisions right, and the percent of full games finished minus the mistakes for 100 turns. The last one is 0 when fewer than 5% of an engine's games finish. An engine with several settings gets the highest score of those that played the full games. The score favors engines that finish their games: a slow or incomplete engine loses more here than one that plays badly.

## Rules test and Decision test

One line for each setting of an engine's computer player.

<!-- boards: written by score/all.py -->
| Engine and setting | How it chooses | Rules, right of 305 | Card missing | Decisions right | Can't play |
|---|---|---|---|---|---|
| **Cards from the printed text** | | | | | |
| [Aetherhub](../../engines/aetherhub/), easy | tries moves | 299 |  | 49% | 5 |
| Aetherhub, hard | tries moves | | | 58% | 5 |
| [commander-blitz](../../engines/commander-blitz/), default | written rules | 178 | 115 | 37% | 100 |
| [Commander Clash](../../engines/commander-clash/), default | written rules | 301 |  | 47% | 1 |
| [Deck Blitz](../../engines/deck-blitz/), one-second | tries moves | 305 |  | 85% |  |
| Deck Blitz, tenth | tries moves | | | 84% |  |
| Deck Blitz, written-rules | written rules | | | 62% |  |
| [gaussian](../../engines/gaussian/), look-ahead | tries moves | 214 | 91 | 54% | 44 |
| gaussian, written-rules | written rules | | | 40% | 44 |
| [ironsmith](../../engines/ironsmith/), look-ahead | tries moves | 304 |  | 62% |  |
| ironsmith, written-rules | written rules | | | 55% |  |
| [Kitchen Table](../../engines/kitchen-table/), default | tries moves | 38 | 171 | 32% | 152 |
| [mtg-ecosystem](../../engines/mtg-ecosystem/), default | written rules | 252 | 53 | 39% | 33 |
| [phase](../../engines/phase/), easy | written rules | 291 |  | 46% |  |
| phase, medium | tries moves | | | 57% |  |
| [Spellbook Table](../../engines/spellbook-table/), look-ahead | tries moves | 202 | 54 | 62% |  |
| Spellbook Table, written-rules | written rules | | | 58% |  |
| **Cards from people** | | | | | |
| [argentum](../../engines/argentum/), default | tries moves | 286 | 15 | 66% | 5 |
| argentum, one-step | one step | | | 65% | 5 |
| [Forge](../../engines/forge/), command-line | written rules | 303 |  | 64% |  |
| Forge, desktop | tries moves | | | 70% |  |
| [XMage](../../engines/xmage/), skill-2 | tries moves | 198 |  | 59% |  |
| **Cards from Forge's card files** | | | | | |
| [baylee](../../engines/baylee/), look-ahead | tries moves | 286 | 18 | 53% | 1 |
| baylee, written-rules | written rules | | | 52% | 1 |
| [dirac](../../engines/dirac/), look-ahead | tries moves | 245 | 42 | 63% | 28 |
| dirac, written-rules | written rules | | | 49% | 29 |
| [gorge](../../engines/gorge/), default | written rules | 300 |  | 52% |  |
| gorge, forge-style | written rules | | | 51% |  |
| [RustyForge](../../engines/rustyforge/), look-ahead | tries moves | 304 |  | 62% |  |
| RustyForge, one-step | one step | | | 61% |  |
| **Cards from people and the printed text** | | | | | |
| [HexDek](../../engines/hexdek/), default | written rules | 117 |  | 42% | 68 |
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
| [Deck Blitz](../../engines/deck-blitz/), one-second | 130 of 160 | 119 s | 1.7 |  |
| Deck Blitz, tenth | 151 of 160 | 105 s | 2.2 |  |
| Deck Blitz, written-rules | 160 of 160 | 12 s | 2.1 |  |
| [gaussian](../../engines/gaussian/), look-ahead | 0 of 160 |  | 4.7 | 72 |
| [ironsmith](../../engines/ironsmith/), written-rules | 15 of 160 | over 300 s | 1.7 |  |
| [Kitchen Table](../../engines/kitchen-table/), default | 0 of 160 |  | 3.7 | 30 |
| [mtg-ecosystem](../../engines/mtg-ecosystem/), default | 0 of 160 |  | 11.2 | 46 |
| [phase](../../engines/phase/), easy | 152 of 160 | 12 s | 5.1 |  |
| phase, medium | 153 of 160 | 38 s | 5.5 |  |
| [Spellbook Table](../../engines/spellbook-table/), look-ahead | 156 of 160 | 8.8 s | 3.3 |  |
| **Cards from people** | | | | |
| [argentum](../../engines/argentum/), one-step | 85 of 160 | 103 s | 4.2 | 6 |
| [Forge](../../engines/forge/), command-line | 157 of 160 | 36 s | 3.1 |  |
| Forge, desktop | 145 of 160 | 171 s | 2.0 |  |
| [XMage](../../engines/xmage/), skill-2 | 75 of 160 | over 300 s | 7.2 |  |
| **Cards from Forge's card files** | | | | |
| [baylee](../../engines/baylee/), written-rules | 4 of 160 |  | 5.6 | 18 |
| [dirac](../../engines/dirac/), look-ahead | 0 of 160 |  | 19.2 | 42 |
| [gorge](../../engines/gorge/), default | 160 of 160 | 0.5 s | 4.6 |  |
| [RustyForge](../../engines/rustyforge/), look-ahead | 153 of 160 | 79 s | 3.4 |  |
| RustyForge, one-step | 156 of 160 | 7.2 s | 4.1 |  |
| **Cards from people and the printed text** | | | | |
| [HexDek](../../engines/hexdek/), default | 160 of 160 | 0.2 s | 5.0 |  |
<!-- end of games -->

- **Finished:** the game ended within 300 processor seconds (200 in Commander Clash), and fewer than 10 of the table's cards were replaced. So 0 means that the engine knows too few cards, not that its games never end. **Middle game:** half of the games take less, counting a stopped game at the time it had used. It is empty where the middle table has 10 or more cards replaced, since those games are simpler. The times come from different machines, so read them as sizes. ironsmith's times also hold the work of our recorder.
- **Mistakes for 100 turns:** 18 kinds of play that are wrong whatever the player had in mind, [listed here](../../docs/games.md), for every 100 turns of a player. They show what goes wrong. They don't rank the players: one that does little makes few, and games that stop early have fewer.
- **Cards replaced:** how many different cards at a table the engine didn't know, so that something simpler took their place. Its decks are easier to play then. Empty means none at most tables: Commander Clash lacks three cards of all the decks, and phase two.

### Mistakes by kind, for 100 turns

<!-- kinds: written by score/all.py -->
| Engine and setting | Not attacking for a kill | Bad attacks and blocks | Hurting itself | Not using its cards | Wasting a card | All |
|---|---|---|---|---|---|---|
| [Deck Blitz](../../engines/deck-blitz/), one-second | 0.4 | 0.5 | 0.2 | 0.5 | 0.0 | 1.7 |
| [ironsmith](../../engines/ironsmith/), written-rules | 0.3 | 0.2 | 0.9 | 0.1 | 0.1 | 1.7 |
| [Forge](../../engines/forge/), desktop | 0.8 | 0.6 | 0.2 | 0.4 | 0.1 | 2.0 |
| [Deck Blitz](../../engines/deck-blitz/), written-rules | 0.0 | 0.9 | 0.8 | 0.1 | 0.3 | 2.1 |
| [Deck Blitz](../../engines/deck-blitz/), tenth | 0.4 | 0.7 | 0.2 | 0.9 | 0.1 | 2.2 |
| [Commander Clash](../../engines/commander-clash/), default | 0.1 | 0.8 | 0.7 | 0.4 | 0.2 | 2.3 |
| [Forge](../../engines/forge/), command-line | 1.4 | 0.5 | 0.1 | 1.1 | 0.0 | 3.1 |
| [Spellbook Table](../../engines/spellbook-table/), look-ahead | 1.3 | 1.5 | 0.3 | 0.0 | 0.2 | 3.3 |
| [RustyForge](../../engines/rustyforge/), look-ahead | 0.1 | 0.6 | 0.5 | 2.2 | 0.0 | 3.4 |
| [RustyForge](../../engines/rustyforge/), one-step | 0.2 | 0.4 | 0.5 | 2.9 | 0.1 | 4.1 |
| [argentum](../../engines/argentum/), one-step | 0.6 | 0.7 | 0.4 | 2.5 | 0.0 | 4.2 |
| [gorge](../../engines/gorge/), default | 0.1 | 1.4 | 1.2 | 1.0 | 1.0 | 4.6 |
| [HexDek](../../engines/hexdek/), default | 0.4 | 1.3 | 0.8 | 1.9 | 0.6 | 5.0 |
| [phase](../../engines/phase/), easy | 1.2 | 0.6 | 1.4 | 1.2 | 0.6 | 5.1 |
| [phase](../../engines/phase/), medium | 0.9 | 0.6 | 1.0 | 2.5 | 0.5 | 5.5 |
| [XMage](../../engines/xmage/), skill-2 | 0.2 | 0.8 | 1.0 | 5.1 | 0.2 | 7.2 |
| [Aetherhub](../../engines/aetherhub/), easy | 2.3 | 3.2 | 1.7 | 0.3 | 0.7 | 8.2 |
| [Aetherhub](../../engines/aetherhub/), hard | 2.9 | 1.5 | 0.7 | 7.9 | 0.2 | 13.2 |
<!-- end of kinds -->

Settings with fewer than 5% of their games finished are left out. Each kind holds several of [the 18 mistakes](../../docs/games.md):

- **Not attacking for a kill:** `missed_kill`, `overkill`
- **Bad attacks and blocks:** `bad_attack`, `no_block`, `left_open`
- **Hurting itself:** `self_kill`, `own_target`, `own_wipe`
- **Not using its cards:** `no_land`, `idle`, `discard`, `never_equips`, `held_answer`
- **Wasting a card:** `x_zero`, `cannot_die`, `extra_combat`, `fog`, `loop`

