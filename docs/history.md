# Open source Magic engines, 2003 to 2026

[![Timeline of 166 open source Magic engines. Each square is one engine, in the year it began. About half began in 2026. Forge, from 2007, and XMage are the oldest of the 18 we tested.](history/timeline.svg)](history/timeline.svg)

The blue squares are the 18 engines that took all three tests. There are 17 of them, because dirac is a folder in gorge's repository. 22 more have at least part of the rules for Commander with more than two players, and couldn't take all three tests. All of those started in 2026, apart from majik in December 2025.

- 166 engines found by December 26, 2026. 84 of them started in 2026, 12 in 2025 and 7 in 2024.
- 35 started before 2018. Forge, XMage and [Wagic](https://github.com/WagicProject/wagic) are the only ones of those that changed in the past six months.
- 49 of the 82 that started before 2026 stopped changing within a year.
- 35 of the 84 from 2026 haven't changed since November 24. 17 of those 35 lasted a week or less.
- The new ones are written in Rust (32), Python (17) and TypeScript (13) most often. The older ones were in Python (17), C# (15) and Java (10).

## How the list was made

An engine counts if it says it plays Magic with its own rules code and has at least 10 KB of code. Copies are left out, and so are programs that run on another engine, such as [Manabrew](https://github.com/witchesofthehill/manabrew), which runs on Forge. The first list had 181 entries. Reading their code on December 26 took out 15 that don't meet this rule: six have under 10 KB of code, one is a different card game, one has an empty code folder, and seven do something else, such as searching second-hand sites for valuable cards.

The start is the earliest of the first release, first commit and the day the repository was made. The end is the last commit or push. Forge starts at its first forum listing in April 2007. Its commit history only goes back to August 2011.

Sources: GitHub repository search ("mtg engine", "magic gathering engine", rules engine, implementation, clone, forge, and topics), SourceForge, [Slightly Magic's engine list](https://slightlymagic.net/wiki/List_of_MTG_Engines), mtgrares.blogspot.com and MTG Salvation's software list. [engines.csv](history/engines.csv) has every engine with the source of its dates.

## Engines we only read about

What the projects say about themselves, read between December 23 and 26, 2026. If we got your engine wrong, or it can do more now, [add it](../CONTRIBUTING.md).

| Engine | Four-player Commander | Cards (claimed unless marked) | License | Why it wasn't run |
|---|---|---|---|---|
| [Kiln](https://github.com/SeanMcKeen/kiln-mtg) (Rust) | Yes | Hand-written files for 315 of our cards (measured by file name) | MIT or Apache-2.0 | Too few cards |
| [council4](https://github.com/natefinch/council4) (Go) | Its goal | Not counted | None | No license |
| [MTG-Ichor](https://github.com/lcmaier/MTG-Ichor) (Rust) | Its goal | One set's decks in progress | GPL-3.0 | Too few cards |
| [Antikythera](https://github.com/Epistemic-Technology/Antikythera) (Rust) | No. Its known issues list has a section "Right with two players, wrong with three or more" | 29,126 | MIT | Two players |
| [arcana](https://github.com/levineuwirth/arcana) (Rust) | No, its Commander rules are "scaffolding only" | 20,590 | MIT | No Commander |
| [manabot](https://github.com/manabot-community/manabot), [mtg-kernel](https://github.com/mtg-kernel/mtg-kernel), [rustmage](https://github.com/altf4/rustmage) (Rust) | No, two players fixed in code | 1,569; 225 for Standard; 2,868 of 5,164 Standard cards | MIT | Two players |
| [Magarena](https://github.com/magarena/magarena) (Java), [Wagic](https://github.com/WagicProject/wagic) (C++) | No, two players | Not counted | GPL-3.0; not checked | Two players. Magarena's last change was in April 2023 |
| [foil-engine](https://github.com/universalpotato/foil-engine) (Rust) | No, two-player Standard | Forge's card files | GPL-3.0 | Two players |
| [magic-tcg](https://github.com/davidr99/magic-tcg) (TypeScript) | No, two players fixed in code | 24,930 | Not checked | Two players |
| [witchcraft](https://github.com/yevbar/witchcraft) (Python) | Games where a player leaves are unfinished (its notes) | 30,911 read | Not checked | It needs a changed copy of the Soufflé language that we couldn't get |
| [mtg-forge-ts](https://github.com/Baldugar/mtg-forge-ts) (TypeScript) | Rules copied from Forge | 32,300 | Not checked | Its computer player is only planned |
| [cedh-lab](https://github.com/PeteyMHN/cedh-lab) (TypeScript) | Yes, four computer players | 26, and about 40 in its code | Not checked | Too few cards |
| [Manabrew](https://github.com/witchesofthehill/manabrew) | Runs on Forge | Forge's | AGPL-3.0 | It is Forge |

## Limits

- The engines were sorted by their descriptions. The code of about 150 untested ones was read or searched on December 25 and 26. Only the eighteen in the [benchmark](../README.md) were run in full. Nine more took a part of the tests.
- Old engines are probably undercounted, because deleted projects can't be found. So "half of the engines I could find started in 2026" is fair, and "half of all engines ever" isn't.
- Many are small. The list says nothing about quality.
- Left out: closed source programs, Manalink (a mod of the 1997 game), MagicWars (built on Forge's code) and SourceForge projects that never got past planning.
- Smart Magic's last code change was not found, so it is drawn as one point.
