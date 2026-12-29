# Full games and the 18 mistakes

`tables/tables.json` has the 43 tables you can run, with their decks. An engine plays each table once, its own player in all four seats, and a recorder writes the game down. `score/games.py` reads the recording and counts 18 kinds of play that are wrong whatever the player had in mind. Nobody judges a play, so the same recording always gets the same count.

```
./mas games gorge default                              # all 43 tables
python3 score/games.py work/gorge/output/games-default
python3 score/games.py --plays work/gorge/output/games-default/same-000.jsonl.gz
```

The rules read what a card does from its printed text, so they need `./mas cards` first.

## The rules

A mistake counts once for a card or a turn. The exceptions are part of the rule.

**Hurts itself**

| | |
|---|---|
| `own_target` | A spell or ability that destroys, exiles or shuffles away a target had only its own permanents as targets. Not counted: cards that only allow your own, cards that bring the target back or copy it, and an answer to an opponent's spell, ability or attack on another player's turn, because the creature may be about to go anyway. |
| `self_kill` | It loses to its own card while an opponent is still in the game: life paid or lost, damage from its own card, an unpaid Pact, an extra turn that ends in a loss, its own library emptied. Not counted: a trigger of its own permanent on another player's turn, unless it cast or used that card then. |
| `own_wipe` | Its board wipe removed more mana value of its own creatures than of all opponents' creatures together (a token counts 1), and at least as much power. Not counted: a wipe that takes a player out the same turn, and a wipe by a player whose cards reward creatures dying. A card that destroys all permanents counts all permanents. |

**Wastes a card**

| | |
|---|---|
| `cannot_die` | A destroy spell aimed at an indestructible permanent. |
| `x_zero` | An X spell cast with X = 0. Not counted: cards with another use at 0. When a recording has no X, only a creature that dies at once is seen. |
| `extra_combat` | A spell for an extra combat in a turn where it doesn't attack after it, or cast before any attack. |
| `fog` | A spell that prevents all combat damage while nobody attacks. |
| `loop` | The same ability ten times or more in a turn, with no change in any player's life, hand, library or board. |

**Doesn't use what it has**

| | |
|---|---|
| `no_land` | Its last main phase ends with a land it could play. The land on the back of a spell isn't counted, because keeping the spell can be right. This rule and the next two skip a turn that ends in combat. |
| `idle` | It ends two of its turns in a row with a creature, artifact, enchantment (not an Aura), planeswalker or commander it could cast, and cast nothing in either. Instants and sorceries don't count, because keeping them can be right. Neither do cards that are better kept, such as ones that leave at the end of the turn, cost more every turn, remove something when they enter or give mana once, and equipment while its player has no creature. |
| `discard` | It discards to hand size after ending its main phase with a card of the same kinds that it could cast. |
| `never_equips` | An equipment stood in play for three of its turns with a creature and the mana to equip, and was never equipped in the game. |

**Combat**

| | |
|---|---|
| `missed_kill` | The creatures that could attack a player, and that no untapped creature of that player could block, had enough power to kill them, and the player survived the turn. Not counted here or in `overkill`: a player who can't be hurt, because of Teferi's Protection or The One Ring since their own last turn, or a fog this turn. |
| `no_block` | It died to combat damage that was already enough to kill it when it chose blocks, although blocks it could legally make would have kept it alive. |
| `overkill` | It put at least another player's whole life total more damage than needed into one player. That other player had no creature that could block, and survived the turn. |
| `bad_attack` | It attacked a player, lost at least one attacker, dealt that player no damage and killed nothing of theirs. Not counted: creatures that give something when they die or come back, and combats in which an opponent cast a spell or used an ability. |

**Answers**

| | |
|---|---|
| `held_answer` | It could cast a counterspell when an opponent's spell was cast, didn't, and that spell won the game or knocked it out that turn. |
| `left_open` | It attacked on its own turn although an opponent already had enough power in play to kill it, and that opponent killed it in combat before its next turn. The attackers could have stayed home and blocked enough damage. Not counted when its attack killed somebody, or when `no_block` counts the same death. |

## Avoidable knock-outs

Three of the 18 mistakes knock their own player out: `no_block`, `left_open` and `self_kill`. From the measurement of January 2, 2027 on, they are half of the full games score:

- Of all the players knocked out in an engine's 160 games, how many made one of these three mistakes in that game? That percent is the avoidable knock-outs.
- The full games score is the average of the percent of games finished and 100 minus the avoidable knock-outs. It is 0 when fewer than 5% of the games finish.

`results/DATE/knock-outs.csv` has both counts for every game. Each one can be looked up in the recording: `score/games.py --plays` names the table, the turn, the player and the rule.

It doesn't see a player who loses slowly because of weak plays, or a game that a better player would have won. The December 2026 measurements subtract all 18 mistakes for 100 turns from the percent finished, and their scores stay as they are.

## What the count can't do

- **It doesn't rank the players.** Deck Blitz makes about as many of these mistakes with and without trying moves, and trying moves gets far more decision boards right. The simpler player casts and attacks with everything it can, and the rules can't see that it does so without a plan.
- **A player that does little makes fewer mistakes.** It has to cast, attack or hold a card for most of the 18.
- **Games that stop early look better,** because most mistakes come late in a game.
- **Decks with replaced cards are easier to play.** Compare those engines only with care.
- **Some engines can't record everything.** A rule whose fields are missing reads "not recorded", never 0.
- **The rules were written after reading games of Forge, phase, Deck Blitz and HexDek,** so they may fit the mistakes of those engines better.

## The format of a recording

`TABLE.jsonl.gz`: one JSON object a line, in the order things happened. `seat` is 0 to 3. An `id` stays the same while a card stays in one zone. Names are the printed English names, of the front side for cards with two.

**Never guess a field.** Leave out what the engine can't say.

| `e` | When | Fields |
|---|---|---|
| `game` | first line | `engine`, `setting`, `version`, `table`, `seed`, `players`: list of `{seat, commanders}` |
| `turn` | a turn begins | `n` (turn number at the table), `seat`, `extra` (true for an extra turn), `state` |
| `land` | land played | `seat`, `id`, `name` |
| `cast` | spell cast | `seat`, `id`, `name`, `x` (only for X spells), `targets`: list of `{id, name, seat}` or `{player}`, `from`, `could_respond`: `{seat: [names]}`, the instants and counterspells each other player could cast and pay for right then |
| `activate` | ability used, no mana abilities | `seat`, `id`, `name`, `targets`, `equip` (true for equip) |
| `countered` | spell countered | `id`, `name`, `by_seat`, `by_name` |
| `attack` | every declare attackers step of the active player, also when it attacks with nothing | `seat`, `attackers`: list of `{id, name, power, toughness, to}` (`to` is a seat), `could_attack`: list of `{id, to: [seats]}`, every creature that could legally attack and whom, `state` (just before attacking) |
| `block` | blocks declared, also when nobody blocks | `seat` (defender), `blocks`: list of `{blocker, attacker}` ids, `could_block`: list of `{id, name, power, toughness, attackers}` (`attackers`: the ids it could legally block) |
| `damage` | any damage | `id`, `name`, `seat` (controller of the source), `to`: `{player}` or `{id, name, seat}`, `amount`, `combat` |
| `life` | life lost or gained without damage | `seat`, `amount` (negative for a loss), `name`, `by_seat`, `paid` (true for a cost) |
| `leave` | permanent leaves play | `id`, `name`, `seat` (controller), `to` (zone), `why` (`destroy`, `sacrifice`, `exile`, `bounce`, `damage`, `toughness`, `other`), `by_name`, `by_seat`, `token` |
| `discard` | card discarded | `seat`, `name`, `why` (`hand size`, `cost`, `effect`) |
| `main_end` | the active player's last main phase is over | `seat`, `playable`: list of `{name, kind}` it could play or cast and pay for right then. `kind` is `land`, `spell`, `commander` or `equip`. `x` is true when the cost has X, and `from` is given when it isn't in hand |
| `lose` | a player loses | `seat`, `why` (`life`, `commander damage`, `poison`, `library`, `card`), `by_name`, `by_seat`, `life` |
| `end` | last line | `end` (`finished`, `time`, `crash`), `winner` (seat or null) |

`state` is a list with one entry for each living player: `{seat, life, hand: [names], library: number, board: [{id, name, power, toughness, tapped, keywords}]}`. `keywords` lists flying, reach, menace, trample, deathtouch, indestructible, hexproof, double strike, infect and "can't be blocked" as the engine sees them at that moment.

A recorder may not change what the player does. Play one table with and without it and compare the winner, the number of turns and the spells cast.
