# argentum

[wingedsheep/argentum-engine](https://github.com/wingedsheep/argentum-engine), Kotlin, version `9043cd10` (2026-12-27). License: MIT. The files in this folder are Apache-2.0.

One definition per card, and a card written by a person with a passing test is its reference. It has 4,946 of the 4,983 cards of our decks.

| Setting | What it is |
|---|---|
| `default` | The setting its own server uses (`AiProfile.LIVE`): it tries moves on a copy and plays on from there. |
| `one-step` | The playing on is off (`QUICK=1`). It still tries each move one step. |

## Its player

- It shuffles the cards it can't see before it tries a move, and knows which cards are in each opponent's deck.
- Its thinking about combat stops at a clock limit, so a busy machine can change its choice.

## Run it

Needs a JDK 25 (set `JAVA_HOME`) and about 10 GB of memory to compile all its cards. `get` compiles the engine, which takes 8 minutes on 4 cores.

```
./mas get argentum
./mas build argentum
JOBS=4 ./mas rules argentum
JOBS=4 ./mas plays argentum one-step
JOBS=4 ./mas games argentum one-step
./mas trace argentum wheel        # one board with every question and answer
```

Our loader and recorder are built as one more module of argentum's own Gradle build. Reading the card list takes each program half a minute. If Maven Central refuses you, set `GRADLE_INIT` to a Gradle init script that names a mirror.

The engine hands back a list of events for every move, so nothing in it is changed.

## What it gets wrong on the rules boards

Nothing. The version of December 25 got four boards wrong (`nexus-tower`, `light-out`, `saga-moon` and `leyline-token`) and lacked a card of 15 others. Its author has since fixed the four and added the cards.

## Know before you compare

- With its server's setting no four-player game of the December 25 version finished within 300 processor seconds, so the full games use `one-step`.
- `bloom` and `crop-rotation` are right only when the mana is made before the spell is cast.
