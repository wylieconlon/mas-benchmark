# HexDek

[hexdek-labs/HexDek](https://github.com/hexdek-labs/HexDek), Go, version `c927f9f7` (2026-12-27). License: MIT. The files in this folder are Apache-2.0.

A Commander simulator built for speed. Its own reader turns the printed text into card data, and hand-written code replaces that reading for 1,549 cards. Of the 3,755 cards we checked, 23% to 37% have text it only logs and no hand-written code to make up for it.

| Setting | What it is |
|---|---|
| `default` | Its player `yggdrasil` with its default budget of 50 and noise 0.2. |

## Its player

- It scores moves without trying them out. It plays moves out only from a budget of 200.
- It is offered only main phases, combat and responses from the hand: crewing, convoke, adventures, channel and Clues never come up.

## Run it

Needs Go 1.25 or newer and Python 3. Building takes a minute.

```
./mas get hexdek
./mas build hexdek
./mas rules hexdek
./mas plays hexdek default
./mas games hexdek default same-000
./mas trace hexdek wheel        # one board with every question and answer
```

We ran everything with exactly these commands on December 27, 2026: it's where that day's output comes from. HexDek doesn't repeat itself exactly, so a few plays can differ for you.

## What it gets wrong on the rules boards

- It often plays a card without part of its text.
- On 49 boards the script couldn't be followed. Nearly always its games never offer that move, such as morph, cycling or evoke. Those boards count as wrong.
- 144 in all, listed in [rules.csv](../../results/2026-12-27/rules.csv).
- Our loader had faults up to December 26: [the corrections](../../results/2026-12-26/corrections/). HexDek's maintainer, Joshua Wiedeman, fixed them in [pull request 2](https://github.com/wylieconlon/mas-benchmark/pull/2).

## Know before you compare

- A board about an opponent's move can't tell HexDek what the opponent does. A try counts only when the opponent really made the move.
- On most of the 76 win boards the winning line couldn't be carried out even when it was told what to do. Those boards count as wrong.
- For full games every deck gets a plan from HexDek's own program `hexdek-freya`.
- `could_attack` leaves out players behind Propaganda, because the engine never lets its player tap lands for that.
- Chatterfang can sacrifice lands and other non-Squirrels. That is a rules error, so its player isn't blamed for it.
