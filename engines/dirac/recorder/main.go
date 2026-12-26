package main

import (
	"bufio"
	"encoding/json"
	"fmt"
	"os"
	"strconv"
	"strings"

	"github.com/adams-shaun/gorge/testkit/testutil"
	"github.com/adams-shaun/gorge/dirac/cardset"
	"github.com/adams-shaun/gorge/dirac/kop"
	"github.com/adams-shaun/gorge/dirac/oracle"
	"github.com/adams-shaun/gorge/engine/cards"
	"github.com/adams-shaun/gorge/engine/decision"
	"github.com/adams-shaun/gorge/engine/rules"
)

// drrec TABLES.json TABLE search|hbot SECONDS OUT: plays one table with dirac's own player in all seats and records it.
// dirac has no list of what happened, so the game is played as its authors check it: gorge holds the same game, gets every
// move dirac's player makes, and the two are compared after every step. The facts come from gorge's events. The game stops
// where the two first differ.
var outDir, tableName string

func main() {
	reg, err := testutil.OpenCorpusRegistry(".cards")
	if err != nil {
		panic(err)
	}
	raw, _ := os.ReadFile(os.Args[1])
	var all struct {
		Decks  map[string]*tableDeck
		Tables []struct {
			Table string
			Index int
			Seats []string
		}
	}
	if err := json.Unmarshal(raw, &all); err != nil {
		panic(err)
	}
	limit, _ := strconv.ParseFloat(os.Args[4], 64)
	outDir = os.Args[5]
	t := all.Tables[0]
	for _, x := range all.Tables {
		if x.Table == os.Args[2] {
			t = x
		}
	}
	i := t.Index
	tableName = t.Table
	var decks, coms [][]string
	for _, id := range t.Seats {
		d := all.Decks[id]
		l := d.names()
		for _, c := range d.Commanders {
			found := false
			for _, n := range l {
				found = found || same(n, c)
			}
			if !found {
				l = append(l, c)
			}
		}
		decks, coms = append(decks, l), append(coms, d.Commanders)
	}
	row := map[string]any{"table": t.Table}
	game1(reg, decks, coms, os.Args[3], uint64(1000+i), limit, row)
	b, _ := json.Marshal(row)
	fmt.Println(string(b))
	if _, err := os.Stat(outDir + "/" + tableName + ".jsonl"); err != nil && os.Getenv("NOREC") == "" {
		var players []any
		for s := range coms {
			players = append(players, map[string]any{"seat": s, "commanders": coms[s]})
		}
		a, _ := json.Marshal(map[string]any{"e": "game", "table": tableName, "seed": 1000 + i, "players": players})
		z, _ := json.Marshal(map[string]any{"e": "end", "end": "crash", "winner": nil, "why": row["end"]})
		os.WriteFile(outDir+"/"+tableName+".jsonl", []byte(string(a)+"\n"+string(z)+"\n"), 0o644)
	}
}

type outOfTime struct{}

func play(reg *cards.Registry, set cardset.Set, tbl *kop.Table, ids [][]kop.CardID, key func(string) string, coms [][]string, why map[string]string, policy string, seed uint64, limit float64, row map[string]any) {
	var labels []string
	for i := range ids {
		labels = append(labels, fmt.Sprintf("seat%d", i))
	}
	m, err := oracle.KernelMatchupN(reg, tbl, labels, ids, nil, 0)
	if err != nil {
		row["end"] = "crash: " + err.Error()
		return
	}
	m.Commander = true
	var players []any
	lost := []string{}
	for s := range ids {
		at := []int{-1, -1}
		k := 0
		for _, c := range coms[s] {
			if why[key(c)] != "" {
				lost = append(lost, c)
				continue
			}
			for j, id := range ids[s] {
				if tbl.Cards[id].Name == key(c) && k < 2 {
					at[k] = j
					k++
					break
				}
			}
		}
		if s < 2 {
			m.Commanders[s], m.Partners[s] = at[0], at[1]
		} else {
			m.More[s-2].Commander, m.More[s-2].Partner = at[0], at[1]
		}
		players = append(players, map[string]any{"seat": s, "commanders": coms[s]})
	}
	row["commanders_missing"] = lost
	extra := 0.0 // the recorder's own computing doesn't count against the limit
	path := outDir + "/" + tableName + ".jsonl"
	var out *os.File
	var w *bufio.Writer
	var f *rules.Facts
	if os.Getenv("NOREC") == "" {
		out, err = os.Create(path + ".part")
		if err != nil {
			panic(err)
		}
		w = bufio.NewWriter(out)
		oracle.OnGorge = func(e *rules.Engine) {
			if f != nil {
				return
			}
			f = rules.WatchFacts(e, w)
			f.Say(map[string]any{"e": "game", "table": tableName, "seed": seed, "players": players})
		}
	}
	if f == nil && w != nil {
		oracle.OnAnswer = func(e *rules.Engine, d *decision.Decision, in decision.Intent) {
			if f != nil && f.Watches(e) {
				t := cpu()
				f.Decision(d)
				f.Answer(d, in)
				extra += cpu() - t
			}
		}
	}
	rc := oracle.RunConfig{MaxDecisions: 1 << 30, MaxTurns: 400}
	t0 := cpu()
	g, err := oracle.NewGorgeSide(m, seed, rc.Config, nil)
	if err != nil {
		row["end"] = "crash: gorge " + err.Error()
		return
	}
	mk := oracle.SetSide(set, tbl, rc.Config)
	mk, pol := oracle.WithSearchSeats(mk, oracle.FirstPolicy(), oracle.SearchSeatConfig{Seats: 15, MaxN: true, Sims: oracle.SearchSeatDefaultSims}, reg, set)
	k, err := mk(m, seed)
	if err != nil {
		row["end"] = "crash: dirac " + err.Error()
		return
	}
	late := false
	res := oracle.LockstepLed(m, seed, g, k, oracle.PolicyFunc(func(c *oracle.PickCtx) oracle.Canon {
		if cpu()-t0-extra > limit {
			late = true
			panic(outOfTime{})
		}
		return pol.Pick(c)
	}), rc)
	end, reason := "finished", ""
	switch {
	case late:
		end, reason = "time", fmt.Sprintf("%v s of computing", limit)
	case res.Div != nil && res.Div.What == "terminal":
	case res.Div != nil:
		end, reason = "crash", "dirac and gorge no longer hold the same game: "+strings.SplitN(res.Div.String(), "\n", 2)[0]
	case res.Stall == "turns":
		end, reason = "time", "400 turns"
	case res.Stall != "":
		end, reason = "crash", "stopped by itself: "+res.Stall
	}
	if res.Div != nil && os.Getenv("SHOW") != "" {
		fmt.Fprintln(os.Stderr, res.Div.String(), "\nREF", res.Div.RefOptions, "\nKER", res.Div.KerOptions, res.Div.Diff, res.Div.Enablers, res.RecentSources(m, 6))
	}
	over, win := g.Decided()
	var winner any
	if over && win >= 0 {
		winner = win
		if end != "finished" {
			end, reason = "finished", ""
		}
	}
	if len(reason) > 400 {
		reason = reason[:400]
	}
	row["end"], row["why"], row["seconds"], row["decisions"], row["turns"], row["winner"], row["fallbacks"] = end, reason, cpu()-t0, res.Decisions, g.E.G.Turn, winner, oracle.PolicyFallbacks(pol)
	h := uint64(7)
	for _, a := range res.Actions {
		h = h*1099511628211 ^ uint64(a)
	}
	row["moves"], row["recording"] = h, extra
	if f != nil {
		e := map[string]any{"e": "end", "again": f.Again, "unpriced": f.Unpriced}
		for k, v := range row {
			if k != "end" {
				e[k] = v
			}
		}
		e["end"] = end
		f.Say(e)
		f.Done()
		w.Flush()
		out.Close()
		os.Rename(path+".part", path)
	}
}
