# How we measured, and what it can't tell you

## Which engines

We found [166 open source Magic engines](history.md). 127 have no rules for four-player Commander that we could find, or almost none. Of the other 39, 17 could take all three tests. The eighteenth is dirac, a folder inside gorge's repository. Nine more took only the rules test, because they have no computer player we could test or know too few of the cards.

Every engine ran at one fixed version, which its `engine.json` names, with the rules and the player its author released. What we added only sets up boards, answers the engine's questions from the script, and writes down what happens. Where an engine itself had to change so that a test could run, its README says what: gorge's deck check no longer refuses nine copies of Nazgûl, for example, and XMage's thinking time counts processor seconds instead of clock seconds.

## The three tests

**Rules test.** 305 boards, a script of moves, and facts that must hold afterwards. No computer player decides anything, so a miss is a mistake in the rules or in a card.

**Decision test.** 267 boards where the engine's own player decides, ten tries each. A board's score is its share of right tries, and the test's score is the average over all boards. A board the engine can't play counts as wrong: it lacks a card, or its rules can't make the right play even by script. So does a board where its player never makes a move. A board is left out of an engine's score only when our own loader is the reason. `engines/NAME/exceptions.json` lists all of these.

**Full games.** 160 tables of four decks, 40 tables for each of Commander's brackets 2 to 5. All four decks at a table are from the same bracket, and the engine's player takes all four seats. A game stops after 300 processor seconds (200 in Commander Clash). A game counts as finished when it ends in that time with fewer than 10 of the table's cards replaced. We report how many finish, how long the middle game takes (a stopped game counts at the time it had used), and 18 kinds of [clear mistakes](games.md) for every 100 turns of a player. From January 2, 2027 on, the score of this test is the average of two numbers: the percent of games finished, and the percent of knocked-out players who [couldn't have avoided it](games.md#avoidable-knock-outs).

## Limits

**Our loaders were corrected while looking at the misses.** This isn't a blind test for any engine. Nearly every miss of a first run was in our loader.

**The right move is a judgment.** The rules decide the rules test. For a decision a person or a model has to say what is right, and here that was Claude. We chose boards where one move is clearly better, and most of them reward a move whose value shows within a turn or two. They say nothing about long plans, bluffing or politics.

**267 boards aren't many.** In 95 of 100 cases all tries of a board agree, so the sample is the boards and not the 2,670 tries. Two players that are a few points apart may be equally good.

**Some engines are close to the test's makers.** The first 60 decision boards were written before any engine had played them. The other 207 were written after we had seen what some engines miss. Their answers were fixed before the first run, except that nine were corrected afterwards: holding an instant for an opponent's turn now counts as right on them too, as it did on the first boards.

**Two players see hidden cards** when they look ahead: XMage's and phase's. argentum's and Deck Blitz's know which cards are in an opponent's deck, but not where they are.

**Knowing a card isn't the same as playing it right.** The rules test covers a few hundred cards. The engines say they know thousands.

**Engines that refuse cards look cleaner.** gaussian, mtg-ecosystem and majik refuse every card they can't handle in full and got no rules board wrong. The harder a card is, the more likely it is refused, so compare the number right and not the share.

**Full games aren't the same work for every engine.** Some engines replace cards they don't know with basic lands or similar cards, and their READMEs say how many. The times come from different machines. Read them as sizes: minutes, tens of seconds, seconds, less than a second.

**The mistakes in full games don't rank the players.** A player that does little makes few of them. They show what goes wrong, and [games.md](games.md) says what they miss.

**You can't check everything.** Only 43 of the 160 full-game tables use decks we can publish. For the rules tests of eight smaller engines, and for Forge's desktop player on the first 60 decision boards, we kept only the scores and not the output (`older-scores.json`).

## How the output of December 26 was made

For ten engines we ran the rules test again from the files in this repository, and each README says what came out. The others were run with the same loaders in our own working folders, and their output is saved here. Some tries of players with a time limit change with the machine and how busy it is.
