// Command hexdek-record plays benchmark tables and writes one record a game.
//
//	hexdek-record TABLES.json DECKS OUT SECONDS [table...]    (REC=0 plays without recording)
package main

import (
	"compress/gzip"
	"encoding/json"
	"fmt"
	"log"
	"os"
	"strconv"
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
	var in struct {
		Decks map[string]struct {
			Commanders []string `json:"commanders"`
		} `json:"decks"`
		Tables []struct {
			Table string   `json:"table"`
			Seats []string `json:"seats"`
		} `json:"tables"`
	}
	b, err := os.ReadFile(os.Args[1])
	if err != nil {
		log.Fatal(err)
	}
	if err := json.Unmarshal(b, &in); err != nil {
		log.Fatal(err)
	}
	limit, err := strconv.Atoi(os.Args[4])
	if err != nil {
		log.Fatal(err)
	}
	want := map[string]bool{}
	for _, t := range os.Args[5:] {
		want[t] = true
	}
	cache := map[string]*deckparser.TournamentDeck{}
	for _, t := range in.Tables {
		if len(want) > 0 && !want[t.Table] {
			continue
		}
		var decks []*deckparser.TournamentDeck
		var hats []func() gameengine.Hat
		var players []gameengine.J
		missing := []string{}
		for i, k := range t.Seats {
			p := os.Args[2] + "/" + k + ".txt"
			d := cache[p]
			if d == nil {
				if d, err = deckparser.ParseDeckFile(p, corpus, meta); err != nil {
					log.Fatal(p, " ", err)
				}
				cache[p] = d
			}
			missing = append(missing, d.Unresolved...)
			decks = append(decks, d)
			sp := hat.LoadStrategyFromFreya(p)
			if sp == nil {
				log.Print("no plan ", p)
			}
			hats = append(hats, func() gameengine.Hat { // as cmd/hexdek-tournament does
				bu := 50
				if sp != nil && sp.PowerPercentile > 0 {
					bu = hat.BudgetForPower(bu, sp.PowerPercentile)
				}
				return hat.NewYggdrasilHatWithNoise(sp, bu, 0.2)
			})
			players = append(players, gameengine.J{"seat": i, "commanders": in.Decks[k].Commanders})
		}
		r, rows := tournament.PenPlay(decks, hats, 1, 400, time.Duration(limit)*time.Second, os.Getenv("REC") != "0")
		o, _ := json.Marshal(map[string]any{"table": t.Table, "end": r.End, "winner_seat": r.Winner, "seconds": r.Seconds, "turns": r.Turns, "events": r.Events, "cards_missing": missing})
		fmt.Println(string(o))
		if rows == nil {
			continue
		}
		f, err := os.Create(os.Args[3] + "/" + t.Table + ".jsonl.gz")
		if err != nil {
			log.Fatal(err)
		}
		z := gzip.NewWriter(f)
		e := json.NewEncoder(z)
		e.SetEscapeHTML(false)
		e.Encode(gameengine.J{"e": "game", "engine": "HexDek", "setting": "yggdrasil 50", "version": "c927f9f7", "table": t.Table, "seed": 1, "players": players, "cards_missing": missing})
		for _, j := range rows {
			e.Encode(j)
		}
		var w any
		if r.Winner >= 0 {
			w = r.Winner
		}
		e.Encode(gameengine.J{"e": "end", "end": r.End, "winner": w, "seconds": r.Seconds})
		z.Close()
		f.Close()
	}
}
