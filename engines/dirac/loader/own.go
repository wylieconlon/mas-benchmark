package main

import (
	"fmt"

	"github.com/adams-shaun/gorge/dirac"
	"github.com/adams-shaun/gorge/dirac/oracle"
	"github.com/adams-shaun/gorge/dirac/search"
	"github.com/adams-shaun/gorge/dirac/search/hbot"
	"github.com/adams-shaun/gorge/engine/cards"
	"github.com/adams-shaun/gorge/engine/state"
)

var surface = dirac.SurfaceFull

// own is dirac's own player: "hbot" follows written rules; "search" tries moves
// ahead with its default options and hbot as the player it imagines.
type own struct {
	b    *hbot.Bot
	sr   *search.Searcher
	st   [dirac.MaxSeats]search.SeatState
	seed uint64
	d    dirac.Decision
	said string
}

func newOwn(reg *cards.Registry, e *eng, policy string, seed uint64) *own {
	set, tbl := e.g.OurSet()
	o := &own{b: hbot.New(oracle.HBotFactsSet(reg, tbl, nil, set)), seed: seed}
	if policy == "search" {
		o.sr = search.NewSearcher(searchOptions(), search.HeuristicLeaf{}, o.b)
	}
	return o
}

func (o *own) answer(e *eng, p state.PlayerID) error {
	e.g.OurDo(func(s *dirac.State) {
		s.StepInto(&o.d)
		if o.sr == nil {
			a := o.d.Options[o.b.Pick(s, &o.d)]
			o.said = fmt.Sprintf("k%d s%d t%d m%d", a.Kind(), a.Source(), a.Target(), a.Mode())
			s.Apply(a)
			return
		}
		r := o.sr.SeatSearch(s, &o.d, o.seed*10+uint64(p), &o.st[p])
		o.said = ""
		for i := 0; i < r.NActs; i++ {
			a := r.Acts[i]
			o.said += fmt.Sprintf("k%d s%d t%d m%d; ", a.Kind(), a.Source(), a.Target(), a.Mode())
		}
		r.Play(s)
	})
	return nil
}

// searchOptions is the look-ahead player: its defaults with every opponent playing for itself (max^n),
// the author's setting for four players (docs/site/bots/catalogue.md, az-redeal-maxn). With the plain
// defaults all opponents play together against it, and it stops casting spells.
func searchOptions() search.Options {
	o := search.DefaultOptions()
	o.MaxN = true
	return o
}
