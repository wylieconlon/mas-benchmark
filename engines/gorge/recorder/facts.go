package main

import (
	"bufio"
	"encoding/json"
	"errors"
	"fmt"
	"os"
	"strconv"
	"syscall"

	"github.com/adams-shaun/gorge/engine/rules"
)

// Recording a game for the penalties: FACTS=FILE writes what happens to FILE, FACTS_TABLE names the table,
// FACTS_CPU is the limit in CPU seconds for the game.
var (
	facts        *rules.Facts
	factsErr     string
	factsStart   float64
	errFactsTime = errors.New("out of time")
)

func cpu() float64 {
	var r syscall.Rusage
	syscall.Getrusage(syscall.RUSAGE_SELF, &r)
	return float64(r.Utime.Sec+r.Stime.Sec) + float64(r.Utime.Usec+r.Stime.Usec)/1e6
}

func factsLimit() bool {
	max, _ := strconv.ParseFloat(os.Getenv("FACTS_CPU"), 64)
	return max > 0 && cpu()-factsStart > max
}

func startFacts(e *rules.Engine, names []string, seed uint64) (*rules.Facts, func(string)) {
	path := os.Getenv("FACTS")
	if path == "" {
		return nil, nil
	}
	out, err := os.Create(path + ".part")
	if err != nil {
		panic(err)
	}
	w := bufio.NewWriter(out)
	factsStart = cpu()
	f := rules.WatchFacts(e, w)
	var who [][]string
	json.Unmarshal([]byte(os.Getenv("FACTS_COMMANDERS")), &who)
	players := []any{}
	for i := range names {
		p := map[string]any{"seat": i}
		if i < len(who) {
			p["commanders"] = who[i]
		}
		players = append(players, p)
	}
	f.Say(map[string]any{"e": "game", "table": os.Getenv("FACTS_TABLE"), "seed": seed, "players": players})
	return f, func(status string) {
		end := map[string]any{"e": "end", "end": "crash", "winner": nil, "why": status + " " + factsErr, "turns": e.G.Turn, "cpu": cpu() - factsStart, "unpriced": f.Unpriced}
		if e.G.Over {
			end["end"] = "finished"
			if !e.G.Draw {
				end["winner"] = e.G.Winner
			}
		} else if factsErr == errFactsTime.Error() || status == "did_not_terminate" {
			end["end"] = "time"
		}
		end["again"] = f.Again
		f.Say(end)
		f.Done()
		w.Flush()
		out.Close()
		os.Rename(path+".part", path)
		fmt.Fprintln(os.Stderr, "recorded", path)
	}
}
