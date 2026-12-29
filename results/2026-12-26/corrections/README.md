# Corrections to December 26, 2026

On December 28 we checked every rules board that an engine got wrong in the first measurement, and read the engine's own log and code to see whose mistake it was. Some were ours: the program that sets up the board didn't pass on a choice, or misread the result. Then we counted which cards turn up in each engine's full games, and Forge's games had blank cards in place of the two-sided ones. And phase's full games had run on a copy of phase that we had made faster. We corrected those programs and ran the same versions of the engines again. [The results of December 26](../README.md) stay as we published them.

phase goes from 5th to 7th, so Commander Clash and Aetherhub move up one. Every other engine keeps its place. The table shows the setting with the best score, which for Forge was `command-line` and is now `desktop`, by a tenth of a point.

<!-- corrections: written by score/all.py -->
| Engine | Rules | Decisions | Full games | Overall | Place |
|---|---|---|---|---|---|
| [Forge](../../../engines/forge/) | 99.3% to **100.0%** | 64.3% to **70.4%** | 95.0% to **87.6%** | 86 | 2 |
| [gorge](../../../engines/gorge/) | 98.4% to **98.7%** | 52.4% | 95.4% | 82 | 4 |
| [phase](../../../engines/phase/) | 95.4% | 56.7% | 90.2% to **84.0%** | 81 to **79** | 5 to **7** |
| [Commander Clash](../../../engines/commander-clash/) | 98.7% to **99.0%** | 46.8% | 94.0% | 80 | 6 to **5** |
| [Aetherhub](../../../engines/aetherhub/) | 98.0% | 48.6% | 91.2% | 79 | 7 to **6** |
| [Spellbook Table](../../../engines/spellbook-table/) | 66.2% to **66.9%** | 61.6% | 94.2% | 74 | 8 |
| [XMage](../../../engines/xmage/) | 99.5% to **100.0%** | 58.9% | 39.6% | 66 | 10 |
| [HexDek](../../../engines/hexdek/) | 38.4% to **43.0%** | 41.8% to **42.3%** | 95.0% | 58 to **60** | 11 |
<!-- end of corrections -->

## What our programs got wrong

**HexDek**, rules, 15 boards. We found the first nine. [Joshua Wiedeman](https://github.com/jwiedeman), who maintains HexDek, found the same nine and the other six, and wrote the program we now use:

- `fetch-shock`, `shock-tapped`: it never passed on whether to pay 2 life for Watery Grave and Steam Vents.
- `passage-untaps`: it never named the Island that Fabled Passage should find.
- `brainstorm`: it never named the two Craw Wurms that Brainstorm puts back.
- `voidwalker`: it looked at the board before the spell after Dauthi Voidwalker's ability was cast.
- `painful-mana`, `frantic-search`: HexDek taps all its lands first and settles up later. We looked in between, so Ancient Tomb and Shivan Reef hadn't hurt yet, and the lands that Frantic Search untaps were tapped again.
- `mdfc-land`, `transform`: it didn't recognize the land side of Malakir Rebirth and the back of Growing Rites of Itlimoc.
- `double-loyalty`, `copter-crewed`, `clue`, `necropotence`, `regenerate`: the script uses an ability of Elspeth, Smuggler's Copter, a Clue, Necropotence and Drudge Skeletons, and it never got used, because HexDek's player didn't ask for it at that moment.
- `breach-ends`: setting up the board deleted the trigger that sacrifices Underworld Breach.

One board was right by luck and is wrong now. In `meren` our program never used Ashnod's Altar. When it does, HexDek sacrifices two creatures for one use, Meren of Clan Nel Toth among them.

**HexDek**, decisions: we published the output of an older run, in which the opponent often didn't make its scripted move and tokens had the wrong names. Eight boards change. HexDek can also finish `basalt-1-finish`, `heliod-1-finish` and `drain-2-start` when a script tells it to, so they aren't boards it can't play. Its player never does. It now blocks Juggernaut and Grizzly Bears when that is free, and it no longer gets credit for Tormod's Crypt and Unsummon, which it never uses in time.

**Forge**: `krrik` never tried to pay for Dark Ritual with life, as K'rrik, Son of Yawgmoth allows. `bowmasters-army` didn't pass on whom Orcish Bowmasters shoots.

**Forge**, full games: our deck files named two-sided cards with both names, like "Fable of the Mirror-Breaker // Reflection of Kiki-Jiki". Forge knows them by the front name only, and dealt a blank card that can't be played. That happened in 154 of the 160 games. With the right decks, both settings do about the same as before. Other card names also shuffle the decks differently, so nearly every game went another way, and differences this small can be chance:

| Setting | Finished | Median time | Mistakes for 100 turns |
|---|---|---|---|
| command-line | 157 to **155** of 160 | 36 s to **36 s** | 3.1 to **3.4** |
| desktop | 145 to **144** of 160 | 171 s to **171 s** | 2.0 to **2.4** |

Our computer ran `command-line` faster this time: the six games without two-sided cards, which play out card for card as before, took 0.74 of the time in the middle case. As measured, 158 games finished with a median of 27 seconds. The table and `full-games.csv` have the times divided by 0.74, so three games that ended after 247, 276 and 286 seconds count as stopped at 300. The times of `desktop` are as measured: there the same six games took about as long as before. The recordings of the 43 open tables are in `forge/`, and `full-games.csv` has all 160.

**phase**, full games: while we were looking for the slow parts of phase we made a copy of it that plays faster, and the published games ran on that copy. The benchmark is about the engines as their authors released them. The copy makes the same moves, so what changes is the time, and which games the limit of 300 seconds stops. We played all 320 games again with the released code of the same version:

| Setting | Finished | Median time | Mistakes for 100 turns |
|---|---|---|---|
| medium | 153 to **143** of 160 | 38 s to **75 s** | 5.5 to **5.4** |
| easy | 152 to **150** of 160 | 12 s to **22 s** | 5.1 to **5.0** |

Our computer is faster now than on December 26. We ran the copy and the released code side by side: the released code takes 1.78 times as long. So this computer needs 0.79 of the time of December 26, and the times here are divided by that. Without that step `medium` finishes 147 games, and phase is 6th.

Move for move these are the published games, up to the limit, with 19 exceptions. Fourteen are at the seven tables with Clown Car or Luck Bobblehead: our earlier card file lacked both cards. Five others go another way in the middle, and we don't know why. The recordings of the 43 open tables are in `phase/`.

**Spellbook Table**: `purphoros` counted Purphoros, God of the Forge as a creature when the game didn't. In `shroud` the game lists Ephemerate as castable on a creature with Lightning Greaves, but refuses it when it is really cast.

**XMage**: `trinisphere-free` is the same. It lists Deadly Rollick under Trinisphere and refuses it when it is really cast.

**Commander Clash**: `multikicker` never tapped Everflowing Chalice for its two mana.

**gorge**: `forbidden-orchard` cast Ponder before the Spirit of Forbidden Orchard was made.

## What we checked

- **Rules test:** every wrong board of the 18 engines, and every board an engine couldn't run. Each of those names a card that the engine itself says it lacks.
- **Decision test:** whether the opponent's scripted move happened, and whether each "can't play" holds. We ran the test again for HexDek, Spellbook Table, gorge, Commander Clash and Kitchen Table. All but HexDek gave the published result.
- **Full games:** the starting life and hands, the turn order and every change of life in all 3,833 recorded games. We also counted which cards of the decks never turn up in an engine's games. Because of us, Forge's had cards missing, and so did phase's at seven tables. The recordings of Forge, gaussian and mtg-ecosystem leave out some life gains, which none of the 18 mistakes depends on. HexDek skips the next player's turn when a player loses on their own turn. Its own program does that too.
