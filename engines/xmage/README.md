# XMage

[magefree/mage](https://github.com/magefree/mage), Java, version `3be7f624`. License: MIT. The files in this folder are Apache-2.0.

An online Magic program with computer opponents, started in 2010. One Java class per card.

| Setting | What it is |
|---|---|
| `skill-2` | Its own computer player (`ComputerPlayer7`) at skill 2, the default. |

## Its player

- It sees hidden cards: it copies the whole game and lists each opponent's plays from their real hand.
- Its search has skill x 3 seconds for a decision, 6 here. When it has found nothing by then, it passes. `loader/Thinker.java` counts those seconds in processor time instead of clock time, so other programs on the machine matter less. That is our only change. `-Dthink=wall` gives the original back.

## Run it

Needs Java 17 or newer and Maven. Building takes 7 minutes.

```
./mas get xmage
./mas build xmage
./mas rules xmage
./mas plays xmage skill-2
./mas games xmage skill-2 same-000
./mas trace xmage wheel        # one board with every question and answer
```

Give each program one free core and 3 GB. With more programs than cores its search gets less done in the same time. Two programs can't share one card database, so `engine.sh` gives each its own copy. We ran everything with exactly these commands on December 27, 2026: it's where the published output comes from.

## What it gets wrong on the rules boards

None of the boards it is scored on.

## Know before you compare

- XMage was used to find mistakes in the setups of the first 106 rules boards, so its agreement with those says nothing and isn't scored.
