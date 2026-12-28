// Command hexdek-boards plays benchmark boards and prints each board at its check point (engine-benchmark/kit/README.md).
//
//	hexdek-boards BOARDS.json TRIES [id]     scripted lines (kind "rules") or HexDek's own player (kind "choice")
//	hexdek-boards hands HANDS.json TRIES     keep or mulligan
package main

import (
	"encoding/json"
	"fmt"
	"log"
	"os"
	"slices"
	"strconv"
	"strings"
	"time"

	"github.com/hexdek/hexdek/internal/astload"
	"github.com/hexdek/hexdek/internal/deckparser"
	"github.com/hexdek/hexdek/internal/gameengine"
	_ "github.com/hexdek/hexdek/internal/gameengine/per_card"
	"github.com/hexdek/hexdek/internal/hat"
	"github.com/hexdek/hexdek/internal/tournament"
)

func main() {
	const ast = "data/rules/ast_dataset.jsonl"
	corpus, err := astload.Load(ast)
	if err != nil {
		log.Fatal(err)
	}
	meta, err := deckparser.LoadMetaFromJSONL(ast)
	if err != nil {
		log.Fatal(err)
	}
	if err := meta.SupplementWithOracleJSON("data/rules/oracle-cards.json"); err != nil {
		log.Fatal(err)
	}
	args := os.Args[1:]
	hands := args[0] == "hands"
	if hands {
		args = args[1:]
	}
	b, err := os.ReadFile(args[0])
	if err != nil {
		log.Fatal(err)
	}
	var all []json.RawMessage
	if err := json.Unmarshal(b, &all); err != nil {
		log.Fatal(err)
	}
	tries, _ := strconv.Atoi(args[1])
	for _, raw := range all {
		for seed := int64(1); seed <= int64(tries); seed++ {
			sc, err := tournament.ParseScenario(raw)
			if err != nil {
				log.Fatal(err)
			}
			if len(args) > 2 && args[2] != sc.ID {
				break
			}
			gs, err := tournament.LoadScenario(sc, seed, corpus, meta)
			if err != nil {
				fmt.Printf("ERROR\t%s\t%s\n", sc.ID, err)
				break
			}
			for _, s := range gs.Seats {
				s.Hat = hat.NewYggdrasilHatWithNoise(nil, 50, 0.2)
			}
			if hands {
				word := "keep"
				if gs.Seats[0].Hat.ChooseMulligan(gs, 0, gs.Seats[0].Hand) {
					word = "mulligan"
				}
				fmt.Printf("HAND\t%s\t%d\t%s\n", sc.ID, seed, word)
				continue
			}
			if len(args) > 2 {
				gs.EventTap = trace
			}
			// Trying a cast for real spends mana that the next question would need, so with more than one
			// can_cast each is asked on its own run of the board.
			ask := func(gs *gameengine.GameState, seat int) []string { return tournament.CanCastNow(gs, sc, seat) }
			if len(tournament.CanCastFacts(sc)) > 1 {
				ask = func(_ *gameengine.GameState, seat int) []string {
					out := []string{}
					for _, k := range tournament.CanCastFacts(sc) {
						if f := sc.Expect[k]; f.Seat == seat && askAlone(raw, seed, k, corpus, meta) {
							out = append(out, f.Card)
						}
					}
					return out
				}
			}
			t := time.Now()
			sc.AtCheck = func(gs *gameengine.GameState) { board(gs, sc, seed, time.Since(t).Seconds(), ask) }
			done := make(chan bool)
			go func() {
				defer func() {
					if r := recover(); r != nil {
						fmt.Printf("NOTE\t%s\t%d\tcrash: %v\n", sc.ID, seed, r)
					}
					done <- true
				}()
				wrong, _ := tournament.CheckScenario(gs, sc)
				for _, w := range wrong {
					fmt.Printf("NOTE\t%s\t%d\t%s\n", sc.ID, seed, w)
				}
			}()
			select {
			case <-done:
			case <-time.After(60 * time.Second):
				fmt.Printf("NOTE\t%s\t%d\tno answer in 60 seconds\n", sc.ID, seed)
			}
		}
	}
}

// askAlone plays the board again up to its check point and asks only its k-th expected fact, a can_cast.
func askAlone(raw json.RawMessage, seed int64, k int, corpus *astload.Corpus, meta *deckparser.MetaDB) (yes bool) {
	sc, err := tournament.ParseScenario(raw)
	if err != nil {
		return false
	}
	gs, err := tournament.LoadScenario(sc, seed, corpus, meta)
	if err != nil {
		return false
	}
	for _, s := range gs.Seats {
		s.Hat = hat.NewYggdrasilHatWithNoise(nil, 50, 0.2)
	}
	sc.AtCheck = func(gs *gameengine.GameState) { yes = tournament.CanCastFact(gs, sc, k) }
	tournament.CheckScenario(gs, sc)
	return yes
}

func names(cards []*gameengine.Card) []string {
	out := []string{}
	for _, c := range cards {
		if c != nil {
			out = append(out, c.DisplayName())
		}
	}
	return out
}

// tokenName is a token's name as it is printed. HexDek calls some of them "creature token zombie" or "2/2 black zombie token".
func tokenName(n string) string {
	if n != strings.ToLower(n) {
		return n
	}
	words := strings.Fields(strings.TrimSuffix(n, " token"))
	last := words[len(words)-1]
	return strings.ToUpper(last[:1]) + last[1:]
}

func board(gs *gameengine.GameState, sc *tournament.Scenario, seed int64, seconds float64, ask func(*gameengine.GameState, int) []string) {
	id := sc.ID
	var seats []map[string]any
	var tokens []string
	for i, s := range gs.Seats {
		field := []map[string]any{}
		for _, p := range s.Battlefield {
			ch := gameengine.GetEffectiveCharacteristics(gs, p)
			var counters []string
			for k, n := range p.Counters {
				if n != 0 {
					k = map[string]string{"+1/+1": "P1P1", "-1/-1": "M1M1"}[k] + strings.ToUpper(strings.Trim(k, "+-1/"))
					counters = append(counters, fmt.Sprintf("%s x %d", k, n))
				}
			}
			slices.Sort(counters)
			// The name the layers give it: a copy's or a transformed face's. A face-down permanent has none.
			name := p.Card.DisplayName()
			if ch.Name != "" {
				name = ch.Name
			}
			// HexDek names a transforming card "Front // Back" on either face; Transformed says which is up.
			if front, back, ok := strings.Cut(name, " // "); ok {
				name = front
				if p.Transformed {
					name = back
				}
			}
			if ch.FaceDown {
				name = ""
			}
			name = strings.TrimSuffix(name, " Token")
			if p.IsToken() && name != "" {
				name = tokenName(name)
			}
			field = append(field, map[string]any{"name": name, "counters": "[" + strings.Join(counters, ", ") + "]", "token": p.IsToken(), "tapped": p.Tapped,
				"creature": slices.Contains(ch.Types, "creature"), "power": ch.Power, "toughness": ch.Toughness})
			if p.IsToken() {
				tokens = append(tokens, fmt.Sprintf("%d:%s", i, name))
			}
		}
		seats = append(seats, map[string]any{"in_game": !s.Lost && !s.LeftGame, "life": s.Life, "castable": []string{}, "hand": names(s.Hand), "library": names(s.Library),
			"graveyard": names(s.Graveyard), "exile": names(s.Exile), "command": names(s.CommandZone), "battlefield": field})
	}
	for k, n := range gs.Flags { // sacrificed tokens and cards, counted by CheckScenario
		if rest, ok := strings.CutPrefix(k, "sacrificed:"); ok {
			for range n {
				tokens = append(tokens, rest)
			}
		}
	}
	slices.Sort(tokens)
	if sc.Kind == "rules" { // last, because asking changes the game
		for i := range seats {
			seats[i]["castable"] = ask(gs, i)
		}
	}
	b, _ := json.Marshal(map[string]any{"id": id, "seed": seed, "active": gs.Active, "seconds": seconds, "seats": seats})
	fmt.Printf("TOKENS\t%s\t%d\t%s\nBOARD\t%s\n", id, seed, strings.Join(tokens, ","), b)
}

func trace(gs *gameengine.GameState, ev *gameengine.Event) {
	switch ev.Kind {
	case "priority_pass", "phase_step", "state", "untap_done", "conviction_diagnostic", "sba_cycle_complete", "pool_drain", "trigger_evaluated", "unspent_mana_untapped":
		return
	}
	fmt.Fprintf(os.Stderr, "%s/%s seat %d %s %s %d\n", gs.Phase, gs.Step, ev.Seat, ev.Kind, ev.Source, ev.Amount)
}
