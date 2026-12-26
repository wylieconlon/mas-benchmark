# majik

[Majik-Gaming/majik](https://github.com/Majik-Gaming/majik), C#, version `a3cc6712` (2026-12-25). License: Apache-2.0. The files in this folder are Apache-2.0.

Part of its cards are read from the printed text and part are written by hand. It refuses a card until its project has proved the card in a game, so 233 of the 305 rules boards can't be loaded. Too few plays load for a score, and none of the tables can start.

## Run it

There is no `engine.sh` for this engine. This is how we ran it. We haven't run it again from the files in this repository.

Build majik with .NET 10. Then build `loader/majload.csproj` with `-p:MajikFolder=FOLDER`. It carries the name of majik's own test project, because the engine opens its board-building functions only to that name.

## What it gets wrong on the rules boards

- None as shipped. With unproved cards allowed it gets 130 right and 32 wrong, all of them cards that aren't finished.
