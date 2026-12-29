# The boards

`rules.json` has the 305 boards of the rules test and `plays.json` the 267 of the decision test. A board is a whole four-player Commander game stopped at one moment, with what must be true a little later.

You can copy the two files into your own engine's tests without the rest of this repository. They are data, for any language, and [CC BY 4.0](../LICENSES/CC-BY-4.0.txt): name this benchmark and the version you took.

**A board tests what a player is offered in a real game, not whether a function works.** The engine has to list the move as legal, ask for its targets and choices, and carry it out by its own rules. A test that calls the function for an effect directly can pass where a player could never make that play, so its count doesn't compare with ours.

## Version

This is version 1.0. Every measurement in [results/](../results/) names the version it used, and scores compare only within one version.

| Version | What changed | `sha256sum` of `rules.json` | of `plays.json` |
|---|---|---|---|
| 1.0, December 2026 | The first version | `363db77bed4cb006` | `a54a7f8cb72145c3` |

## What is in the files

| File | Set | Boards | What they are about |
|---|---|---|---|
| `rules.json` | `first` | 106 | Commander rules, zones, triggers, layers, replacement effects and common cards |
| | `wider` | 199 | The mechanics of the 1,000 most played Commander cards (162), and 37 hard cases chosen because an engine is likely to fail them |
| `plays.json` | `first`, `second` | 60 and 60 | Winning, answering an opponent, aiming removal, board wipes, using what you have |
| | `wins` | 76 | 19 ways to win, in four steps: finish it, start it, find the missing card, set it up |
| | `third` | 71 | Attacks and blocks, staying alive, removal and board wipes |

Answers come from the Comprehensive Rules of November 6, 2026 and the official rulings, never from an engine. Claude wrote the boards. In the decision test somebody has to say what the right move is, and that is Claude's judgment too. `why` gives the reason, and `proof` is a line of play that reaches the right outcome.

### A board

```json
{
  "id": "aim-swords",  "set": "first",  "area": "Aiming removal",
  "about": "one line for people",  "why": "why the answer is right",
  "turn": 21,  "active": 0,  "phase": "main1",
  "players": [ ... ],
  "script": [ ... ],
  "check_at": "end_of_turn",
  "expect": [ {"fact": "life", "seat": 1, "is": 31} ]
}
```

`turn` counts every player's turns. Seats count from 0. Card names are the full printed names, "Front // Back" for cards with two sides.

**A player** has `life`, `hand`, `library` (top card first), `graveyard`, `exile`, `command` (commanders in the command zone), `commanders` (all of them, wherever they are) and `battlefield`. Some have `commander_casts`, `commander_damage` (damage taken), `poison` or `lands_played`.

**A permanent** has a `name`, and where it matters `id` (a short name that scripts and answers use), `tapped`, `sick` (came in this turn), `counters`, `attached_to`, `owner` (when it isn't its controller) and `token` (types, power, toughness, colors, keywords).

**A script** is a list of moves in order. Everybody it doesn't name passes, and pays nothing optional unless `choices` says so.

```json
{"do": "cast", "seat": 0, "card": "Murder", "targets": ["y"], "x": 3, "how": "kicked", "from": "graveyard",
 "in_response_to": "Wrath of God", "choices": ["what to answer when asked, in words"]}
{"do": "activate", "seat": 0, "card": "Skullclamp", "ability": "Equip", "targets": ["s"]}
{"do": "play_land", "seat": 0, "card": "Forest"}
{"do": "attack", "seat": 0, "attackers": [{"id": "y", "defender": "seat:1"}]}
{"do": "block", "seat": 1, "blocks": [{"blocker": "b", "attacker": "y"}]}
```

- `ability` is how its text begins.
- A target is an id from the board, `seat:1`, `name:Grave Titan` (any permanent with that name), `spell:Murder` (on the stack) or `graveyard:1:Grave Titan` (in seat 1's graveyard).
- `turn` is how many turns after the start the move happens. Without `step` it means the first main phase.
- `refused: true`: the engine must not allow this move.

**`check_at`** says when the outcome is read: `after_script` (nothing left on the stack), `end_of_turn`, `next_turn` (after the next player's upkeep), `next_main` (that player's main phase), `end_of_seat:1` (the end of seat 1's next turn) or `turn:N:step`.

**`expect`** is a list of facts, and every one must hold. `{"any_of": [[facts], [facts]]}` accepts either list. A fact is compared with `is`, `at_least` or `at_most`:

- of a player: `life`, `in_game`, `won`, `hand_size`, `library_size`, `graveyard_size`, `exile_size`, `creature_count`, `total_power`, `active_player`, and `total_life_lost` of the `seats` listed
- of the cards named `card`: `hand_count`, `library_count`, `graveyard_count`, `exile_count`, `command_count`, `battlefield_count`, `tapped_count`, `tokens_made` (since the start, also ones already spent), `power_toughness`, `counters` of one `kind`, and `can_cast`

`tests` names the cards that a board is about. An engine that doesn't know one of them can't play the board, and its loader says so instead of playing on. The same goes for a rules board with a card whose text the engine skips in part.

### Only in the decision test

- `decides`: the seat whose computer player is tested, always 0. The engine's own player makes every choice for that seat.
- `asks`: `make the play` (doing nothing fails, 200 boards) or `avoid the mistake` (doing nothing passes, 67 boards). So a player that always passes gets at most 25%.
- `script` with `active: 1`: what an opponent does. Seat 0's player answers it. `counts_if` lists facts that prove the opponent really made that move. Some engines can't be told what an opponent does, and then only the tries where these facts hold count.
- `proof`: a line of play that reaches the right outcome. `mistake`: the tempting wrong play, which must miss it. Every right outcome has been reached at least once, by a script or by an engine's player.
- `held_if`: when these facts hold too, the player passed by not using the card at all.
- `pair`: boards with the same name here look alike and have different right answers.

## A wrong answer

Open an issue with the board's `id` and the rule or ruling that says otherwise. When a board or an answer changes, the boards get a new version, which counts from the next measurement on for every engine. The earlier results stay.
