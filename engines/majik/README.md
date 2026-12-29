# majik

[Majik-Gaming/majik](https://github.com/Majik-Gaming/majik), C#, version `42e7887e` (2026-12-27). License: Apache-2.0. The files in this folder are Apache-2.0.

Part of its cards are read from the printed text and part are written by hand. It refuses a card until its project has proved the card in a game, so 209 of the 305 rules boards can't be loaded. Too few plays load for a score, and none of the tables can start.

## Run it

Needs .NET 10, SDK 10.0.400 or newer: its own analyzers use the C# compiler that came with it.

```
./mas get majik
./mas build majik
./mas rules majik
./mas trace majik wheel        # one board with every question and answer
```

The loader carries the name of majik's own test project, because the engine opens its board-building functions only to that name. We ran it with exactly these commands on December 27, 2026: it's where the published output comes from.

## What it gets wrong on the rules boards

- None as shipped. With unproved cards allowed it gets 163 right and 29 wrong (`STRICT=1` in `engine.sh` turns them off).
