package main

import (
	"errors"
	"fmt"
	"sort"
	"strings"

	"github.com/adams-shaun/gorge/dirac"
	"github.com/adams-shaun/gorge/dirac/cardset"
	"github.com/adams-shaun/gorge/dirac/kgen"
	"github.com/adams-shaun/gorge/dirac/kop"
	"github.com/adams-shaun/gorge/engine/cards"
)

type tableDeck struct {
	Commanders []string
	Cards      [][2]any
}

// names is a deck's cards, one entry a copy.
func (d *tableDeck) names() (out []string) {
	for _, r := range d.Cards {
		for c := int(r[1].(float64)); c > 0; c-- {
			out = append(out, r[0].(string))
		}
	}
	return
}

func isBasic(n string) bool {
	return n == "Plains" || n == "Island" || n == "Swamp" || n == "Mountain" || n == "Forest" || n == "Wastes"
}

func basicFor(reg *cards.Registry, l []string) string {
	n, best, out := map[string]int{}, 0, "Wastes"
	for _, c := range l {
		if k, ok := reg.Lookup(front(c)); ok {
			for _, s := range k.Faces[0].ManaCost {
				if b := map[rune]string{'W': "Plains", 'U': "Island", 'B': "Swamp", 'R': "Mountain", 'G': "Forest"}[s]; b != "" {
					if n[b]++; n[b] > best {
						best, out = n[b], b
					}
				}
			}
		}
	}
	return out
}

func realName(reg *cards.Registry, n string) (string, *cards.Card) {
	k, ok := reg.Lookup(front(strings.Split(n, " // ")[0]))
	if !ok {
		if k, ok = reg.Lookup(strings.Split(n, " // ")[0]); !ok {
			return n, nil
		}
	}
	return k.Faces[0].Name, k
}

func game1(reg *cards.Registry, names, coms [][]string, policy string, seed uint64, limit float64, row map[string]any) {
	why := map[string]string{}
	var pool []*cards.Card
	in := map[string]bool{}
	take := func(n string) {
		if _, k := realName(reg, n); k != nil && !in[k.Faces[0].Name] {
			in[k.Faces[0].Name] = true
			pool = append(pool, k)
		} else if k == nil {
			why[n] = "not in its card files"
		}
	}
	basics := make([]string, len(names))
	total := 0
	for i, l := range names {
		basics[i] = basicFor(reg, l)
		take(basics[i])
		total += len(l)
		for _, n := range l {
			take(n)
		}
	}
	t0 := cpu()
	pd, err := kgen.TableFromCards(reg, pool, "bench")
	if err != nil {
		row["end"] = "table: " + err.Error()
		return
	}
	for i, st := range pd.Status {
		if i < pd.NumCards && st != cardset.StatusSupported && st != cardset.StatusUnverified {
			why[pd.Names[i]] = pd.Reason[i]
		}
	}
	set := cardset.AllowUnverified(cardset.NewDataSet(pd))
	var tbl *kop.Table
	var ids [][]kop.CardID
	listed := map[string]bool{}
	for _, n := range pd.Names {
		listed[n] = true
	}
	key := func(n string) string {
		if _, k := realName(reg, n); k != nil && len(k.Faces) > 1 { // a two-sided card may be listed by either name
			var all []string
			for _, f := range k.Faces {
				all = append(all, f.Name)
			}
			if j := strings.Join(all, " // "); listed[j] {
				return j
			}
		}
		if r, k := realName(reg, n); k != nil {
			return r
		}
		return n
	}
	for round := 0; ; round++ {
		var es [][]cardset.Entry
		for i, l := range names {
			var e []cardset.Entry
			for _, n := range l {
				if why[key(n)] != "" {
					n = basics[i]
				}
				e = append(e, cardset.Entry{Name: key(n), Count: 1})
			}
			es = append(es, e)
		}
		tbl, ids, err = set.MatchupN(es)
		grew := false
		drop := func() {
			var re *cardset.RefusedError
			var ir *cardset.InteractionRefusal
			switch {
			case errors.As(err, &re):
				why[re.Card], grew = err.Error(), true
			case errors.As(err, &ir):
				for _, c := range ir.Cards {
					if why[c] == "" {
						why[c], grew = "interaction "+ir.Reason, true
					}
				}
			}
			if err == nil || grew {
				return
			}
			// two cards it can't have in one game: the one it names first goes
			best, at := "", 1<<30
			for n := range in {
				if j := strings.Index(err.Error(), n); j >= 0 && (j < at || j == at && len(n) > len(best)) && why[key(n)] == "" && !isBasic(n) {
					best, at = n, j
				}
			}
			if best != "" {
				why[key(best)], grew = "in one game with another card: "+err.Error(), true
			}
		}
		drop()
		var ir *cardset.InteractionRefusal
		if errors.As(err, &ir) && !grew { // it names no card to leave out: the first one without which it no longer refuses
			var all []string
			for n := range in {
				if k := key(n); why[k] == "" && !isBasic(k) {
					all = append(all, k)
				}
			}
			sort.Strings(all)
			refuses := func(out map[string]bool) bool {
				var try [][]cardset.Entry
				for i, e := range es {
					e = append([]cardset.Entry{}, e...)
					for j := range e {
						if out[e[j].Name] {
							e[j].Name = key(basics[i])
						}
					}
					try = append(try, e)
				}
				_, _, err2 := set.MatchupN(try)
				var ir2 *cardset.InteractionRefusal
				return errors.As(err2, &ir2) && ir2.Reason == ir.Reason
			}
			out := map[string]bool{}
			for _, n := range all {
				if !refuses(map[string]bool{n: true}) {
					out = map[string]bool{n: true}
					break
				}
			}
			if len(out) == 0 { // more than one card: leave out all, then take back every card that can stay
				for _, n := range all {
					out[n] = true
				}
				for _, n := range all {
					delete(out, n)
					if refuses(out) {
						out[n] = true
					}
				}
			}
			for n := range out {
				why[n], grew = "interaction "+ir.Reason, true
			}
		}
		if err == nil && dirac.TwoSeatOnly(tbl) {
			for id, cs := range dirac.TwoSeatCauses(tbl) {
				if len(cs) > 0 {
					why[tbl.Cards[id].Name], grew = "two seats only", true
				}
			}
		}
		if !grew && err == nil {
			break
		}
		if round > 200 || !grew {
			row["end"] = fmt.Sprint("table: no settled card list: ", err)
			return
		}
	}
	missing := []string{}
	replaced := 0
	seen := map[string]bool{}
	for _, l := range names {
		for _, n := range l {
			if why[key(n)] != "" {
				replaced++
				if !seen[n] {
					seen[n] = true
					missing = append(missing, n)
				}
			}
		}
	}
	row["missing"], row["replaced"], row["cards"], row["setup_seconds"] = missing, replaced, total, cpu()-t0
	play(reg, set, tbl, ids, key, coms, why, policy, seed, limit, row)
}
