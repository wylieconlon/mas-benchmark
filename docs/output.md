# What a loader prints

A loader is a small program inside the engine. It sets a board up, lets the script or the engine's player act, and prints what is on the table at the moment the board names. `score/boards.py` does the rest, so a loader never decides what is right.

One line for each try, with tabs between the parts:

```
BOARD   {"id": "wheel", "seed": 1, "active": 0, "seconds": 0.2, "seats": [ ... ]}
TOKENS  wheel   1   0:Soldier,0:Soldier
NOTE    wheel   1   anything you want to remember about this try
ERROR   wheel   not loadable: Windfall: partly read
```

- **BOARD**: the whole table. Each of the four seats has `in_game`, `life`, `hand`, `library`, `graveyard`, `exile`, `command` (lists of names), `castable` (the names the player could cast right now) and `battlefield`, a list of `{"name", "counters": "[P1P1 x 2, LOYALTY x 3]", "token", "tapped", "creature", "power", "toughness"}`. `seconds` is processor time.
- **TOKENS**: every token made since the start, as `seat:name`.
- **NOTE**: not scored, with one exception. On a rules board, `not driven: ...` says that the engine never took a step of the script. Such a board is wrong, even if the table looks right by accident.
- **ERROR**: the board couldn't be played. When the engine doesn't know a card, begin with `not loadable:` and name the card.

Rules boards run once. Decision boards run ten times with ten seeds. An engine whose player always chooses the same can run fewer: only the share of right tries counts.

## Answering the engine's questions

Most of the work in a loader is here. The engine asks which target, which mode, how to pay, whether to use an optional trigger. The answer comes from the script: first its `targets`, `x` and `how`, then the words in `choices`. If nothing there fits, pass, pay nothing optional and take the first legal choice.

Print every question with its answer when you trace a board (`./mas trace`). Nearly every miss of a first run was our loader's fault and not the engine's: mana paid from the wrong land, a question nobody answered, a player seated in the wrong turn order. So trace each miss before you count it.

`tools/words.mjs` reads a script's words for engines in JavaScript. For other languages `engines/rustyforge/loader/main.rs` (Rust, GPL-3.0) and `engines/gorge/loader/loader.go` (Go) are good ones to start from.

## Recorded games

A recorded game is one file, `TABLE.jsonl.gz`, in the format of [games.md](games.md).
