# XMage

[magefree/mage](https://github.com/magefree/mage), Java, version `ad21e25d`. License: MIT. The files in this folder are Apache-2.0.

An online Magic program with computer opponents, started in 2010. One Java class per card.

| Setting | What it is |
|---|---|
| `skill-2` | Its own computer player (`ComputerPlayer7`) at skill 2, the default. |

## Its player

- It sees hidden cards: it copies the whole game and lists each opponent's plays from their real hand.
- Its search has skill x 3 seconds for a decision, 6 here. When it has found nothing by then, it passes. `loader/Thinker.java` counts those seconds in processor time instead of clock time, so other programs on the machine matter less. That is our only change. `-Dthink=wall` gives the original back.

## Run it

There is no `engine.sh` for this engine. This is how we ran it. We haven't run it again from the files in this repository.

1. Build XMage with Maven (Java 17) and let it make its card database.
2. Compile `loader/*.java` and `recorder/XmRec.java` against its jars. `XmScenario` sets a board up and follows the script, `XmBoards BOARDS.json OUT.txt TRIES SECONDS 0/1 SKILL [id]` runs a file of boards, `XmPods` plays tables.
3. Its card database talks to itself over the network interface `lo`, so a sandbox without network has to keep that one up. Two programs can't share one database file: give each its own copy.
4. Give each program one free core and 3 GB. With more programs than cores its search gets less done in the same time.

## What it gets wrong on the rules boards

- `trinisphere-free`: it offers a free spell under Trinisphere and then refuses to cast it.

## Know before you compare

- XMage was used to find mistakes in the setups of the first 106 rules boards, so its agreement with those says nothing and isn't scored.
