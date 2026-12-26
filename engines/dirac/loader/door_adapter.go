package adapter

import (
	"fmt"
	"os"
	"github.com/adams-shaun/gorge/dirac"
	"github.com/adams-shaun/gorge/dirac/cardset"
	"github.com/adams-shaun/gorge/dirac/kop"
	"github.com/adams-shaun/gorge/engine/cards"
	"github.com/adams-shaun/gorge/engine/effects"
	"github.com/adams-shaun/gorge/engine/game"
	"github.com/adams-shaun/gorge/engine/state"
)

// NewOur is New for a card set of our own and a prepared position (benchmark loader).
func NewOur(set cardset.Set, reg *cards.Registry, surface dirac.Surface, c game.Config, st *dirac.Start, active uint8, place func(*dirac.State), taps func(*dirac.State)) (*Game, error) {
	e := &Engine{sets: []cardset.Set{set}, reg: reg, surface: surface}
	s, tbl, err := e.table(c)
	if err != nil {
		return nil, err
	}
	var decks [dirac.MaxSeats][]dirac.CardID
	for i := range c.Decks {
		if decks[i], err = deckIDs(tbl, c.Decks[i]); err != nil {
			return nil, err
		}
	}
	g := &Game{eng: e, set: s, tbl: tbl, hold: holdTable(tbl), cfg: c, log: newLog(c.Seed)}
	g.tr.BindSet(s, tbl, e.reg)
	g.bind()
	cfg := e.config(c)
	if v := os.Getenv("DRCFG"); len(v) == 6 {
		for i, b := range []*bool{&cfg.GorgeAltAdd, &cfg.GorgeUnpriced, &cfg.GorgeMustAttack, &cfg.GorgeAutopaySurface, &cfg.GorgeLowering, &cfg.PriorityManaAsk} {
			*b = v[i] == '1'
		}
	}
	for seed := c.Seed * 1000; ; seed++ { // the die roll is random: take a roll the active seat wins
		g.s.InitNStart(tbl, decks, uint8(len(c.Decks)), seed, cfg, st)
		if st == nil || g.s.ActivePlayer() == active {
			break
		}
	}
	if place != nil {
		place(&g.s)
		// a land that asks for life as it enters asks now: say yes, then put life and taps back
		var life [dirac.MaxSeats]int
		for i := range c.Decks {
			life[i] = g.s.Life(i)
		}
		for n := 0; n < 100; n++ {
			if g.s.StepInto(&g.d); g.d.Kind != dirac.DkChoose && g.d.Kind != dirac.DkModes {
				break
			}
			g.s.Apply(g.d.Options[0])
		}
		for i := range c.Decks {
			g.s.OurLife(i, life[i])
		}
		taps(&g.s)
	}
	g.s.Project(&g.kp)
	g.ids.sync(&g.kp)
	g.settle()
	return g, nil
}

// OurID is the board's id of kernel object o.
func (g *Game) OurID(o dirac.Obj) state.ObjID { return g.ids.objs[o] }

// OurState is the kernel's own position, for its own player.
func (g *Game) OurState() *dirac.State { return &g.s }

// OurApply answers with the kernel's own action, as its own player gives it.
func (g *Game) OurApply(a dirac.Action) { g.s.Apply(a); g.settle() }

// OurTypes is a permanent's card types as they are now.
func (g *Game) OurTypes(id state.ObjID) []string {
	if t, ok := g.board.ViewTypes(id); ok {
		return t
	}
	return g.board.g.Obj(id).Face().Types
}

// OurNative lists the kernel's own options, for tracing.
func (g *Game) OurNative() (o []string) {
	for _, a := range g.d.Options[:g.d.N] {
		o = append(o, fmt.Sprintf("k%d s%d t%d m%d", a.Kind(), a.Source(), a.Target(), a.Mode()))
	}
	return
}

// OurTypeWord is the creature type that option i of a "choose a type" question means.
func (g *Game) OurTypeWord(i int) string {
	if i < 0 || i >= int(g.d.N) {
		return ""
	}
	a := g.d.Options[i]
	v := int(a.Target())<<8 | int(a.Mode())
	if l := effects.CreatureTypeWordList(); a.Kind() == dirac.AkChoose && v < len(l) {
		return l[v]
	}
	return ""
}

// OurDo lets the kernel's own player answer on the position.
func (g *Game) OurDo(f func(*dirac.State)) { f(&g.s); g.settle() }

// OurSet is what its rule-based player's card facts are read from.
func (g *Game) OurSet() (cardset.Set, *kop.Table) { return g.set, g.tbl }
