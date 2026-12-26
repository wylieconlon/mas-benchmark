# argentum

[wingedsheep/argentum-engine](https://github.com/wingedsheep/argentum-engine), Kotlin, version `b9f54467` (2026-12-25). License: MIT. The files in this folder are Apache-2.0.

One definition per card, and a card written by a person with a passing test is its reference. It has 4,849 of the 4,983 cards of our decks.

| Setting | What it is |
|---|---|
| `default` | The setting its own server uses (`AiProfile.LIVE`): it tries moves on a copy and plays on from there. |
| `one-step` | The playing on is off (`QUICK=1`). It still tries each move one step. |

## Its player

- It shuffles the cards it can't see before it tries a move, and knows which cards are in each opponent's deck.
- Its thinking about combat stops at a clock limit, so a busy machine can change its choice.

## Run it

There is no `engine.sh` for this engine. This is how we ran it. We haven't run it again from the files in this repository.

We compiled it with the Kotlin compiler directly, without Gradle, and only with the card files the boards and decks use.

1. `loader/kc.sh OUT HEAP CLASSPATH FOLDER...` compiles every Kotlin file in the folders, and `loader/kcl.sh` does it from a list of files. Set `LIBS` to a folder with the jars the engine needs, `KOTLINC` to the compiler and `JAVA_HOME` to a JDK 25. Compile the engine, then the cards, then `loader/Load.kt`.
2. `java ... bench.LoadKt rules BOARDS PART OF [id]`
3. `java ... bench.LoadKt choices BOARDS PART OF TRIES [id]`, with `QUICK=1` for the second setting and `LIMIT` for the processor seconds of a try (100 unless set).
4. Games: compile `recorder/Record.kt` with `-Xfriend-paths` on the engine. `java ... bench.RecordKt TABLES.json OUT SECONDS SETTING VERSION TABLE...`. The engine hands back a list of events for every move, so nothing in it is changed.

## What it gets wrong on the rules boards

- `nexus-tower`: Urza's Tower looks for the other lands by name, so Planar Nexus doesn't count.
- `light-out`: the card under Banishing Light never returns when its controller leaves the game.
- `saga-moon`: Urza's Saga under Blood Moon keeps its chapter ability and is sacrificed.
- `leyline-token`: Leyline of the Void also exiles tokens, so a token never dies.

## Know before you compare

- Cards it lacks that our boards use: Sword of Fire and Ice, Ephemerate, Defense Grid, Solitude, Tainted Pact, Trinisphere, Dress Down, Gilded Drake.
- With its server's setting no four-player game finished within 300 processor seconds, so the full games use `one-step`.
- `bloom` and `crop-rotation` are right only when the mana is made before the spell is cast.
