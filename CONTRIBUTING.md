# Contributing

## Add your engine, or a new version of it

Send a pull request with one folder, `engines/NAME/`:

| File | What it is |
|---|---|
| `engine.json` | Name, link, full commit hash, language, license, where its cards come from, and the settings of its player you ran. Copy another engine's and change it. Add `"run by": "its author"` if that is you. |
| `README.md` | How to run it, what it gets wrong, and anything a reader should know before comparing it |
| `loader/` | Your code that sets up the boards and prints them, in the format of [docs/output.md](docs/output.md) |
| `output/rules.txt.gz` | What it printed for the 305 rules boards |
| `output/plays-SETTING.txt.gz` | What it printed for the 267 decision boards, one file for each setting |
| `output/games-SETTING/` | The 43 open tables, recorded in the format of [docs/games.md](docs/games.md). Optional. |
| `engine.sh` | The commands for `./mas`. Optional, but then anybody can check your result with one line. `engines/gorge/engine.sh` is a short one. |

With recorded games, run `python3 score/games.py --save NAME` first (it needs `./mas cards`). Then run `python3 score/all.py` and `python3 -m unittest discover tests`, and add the changed files in `results/`. The same checks run on your pull request.

- **One version, one player.** Test a commit that everybody can download, with the player you ship. If you change the engine for the test, say what and why in the README.
- **Trace every miss before you count it.** `./mas trace NAME BOARD` shows each question and answer. Most first misses are the loader's fault.
- **Don't name a board in your code.** A loader or a player that knows the boards isn't being tested.
- **Say when the player was tuned on these boards.** That is fine, and readers need to know.
- **Results you send in are marked** "sent in by the author" until we have run them too.

An engine without a computer player, or with few cards, can take the rules test alone.

## Correct an answer

Open an issue with the board's `id` and the rule or official ruling that says otherwise. For a decision board, say which play is better and why, or show a line that wins. If the answer changes, all saved output is scored again, and the benchmark gets a new version number and a line in [CHANGELOG.md](CHANGELOG.md).

## Correct something about your engine

If we ran it with the wrong setting or misread how it works, open an issue or change its README. If one of the results is our loader's fault, a trace of that board is the fastest way to show it.

## Add boards

Boards change every engine's score, so they come in sets and not one by one. Open an issue first.

## License

By sending a pull request you agree that your scripts are published under Apache-2.0, or under your engine's license when they are built on a GPL or AGPL engine, and that boards, results and text are published under CC BY 4.0. Only send decks, boards and output that are yours to publish, and no card texts or card images.
