# Kitchen Table

[TomasGranda/kitchen-table-mtg](https://github.com/TomasGranda/kitchen-table-mtg), JavaScript, version `954b1058` (2026-12-06). License: AGPL-3.0-or-later. The files in this folder are AGPL-3.0-or-later.

It reads the printed text. It counts 4,501 cards as playable, and that includes cards whose main text it leaves out.

| Setting | What it is |
|---|---|
| `default` | Its own setting: it tries moves for 1.5 seconds a decision. |

## Run it

Needs Node 22. There is nothing to build.

```
./mas get kitchen-table
./mas build kitchen-table
./mas rules kitchen-table
./mas plays kitchen-table default
./mas games kitchen-table default same-000
./mas trace kitchen-table wheel        # one board with every question and answer
```

We ran the rules boards again with exactly these commands on December 26, 2026: every board gave the result we publish.

## What it gets wrong on the rules boards

- Auras, library searches, "dies" triggers and most static effects are left out without a word.
- With more than two players it refuses cards that say "opponent", "each player" or "controller".
- 96 in all, listed in [rules.csv](../../results/2026-12-26/rules.csv).

## Know before you compare

- 171 rules boards use a card it refuses.
- **Full games:** cards it can't play are replaced by the deck's basic lands, 18 to 54 a table.
- The recorder adds one line to the engine (`recorder/events.patch`).
- It has no maximum hand size and no extra turns.
