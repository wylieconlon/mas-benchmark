package rules

import (
	"github.com/adams-shaun/gorge/engine/cards"
	"github.com/adams-shaun/gorge/engine/events"
	"github.com/adams-shaun/gorge/engine/state"
)

// OurRun is a loaded scenario handed to a caller that plays on from it.
type OurRun struct{ r *oracleRun }

func OurBuild(reg *cards.Registry, raw []byte) (*OurRun, error) {
	sc, err := decodeOracleScenario(raw)
	if err != nil {
		return nil, err
	}
	sc.xmageFixture = true
	r := &oracleRun{reg: reg, refs: map[string]state.ObjID{}, exactRefs: map[string]bool{}, step: -1, xmageFixture: true}
	r.dieRolls.begin(nil, -1)
	if err := r.build(sc); err != nil {
		return nil, err
	}
	return &OurRun{r}, nil
}
func (o *OurRun) Engine() *Engine                     { return o.r.e }
func (o *OurRun) Snapshot(name string) OracleSnapshot { return o.r.snapshot(name) }
func (o *OurRun) Ref(ref string) state.ObjID          { id, _ := o.r.resolve(ref); return id }

// Set applies placement events without letting them trigger anything.
func (o *OurRun) Set(evs ...events.Event) {
	e := o.r.e
	n := len(e.pendingTriggers)
	for _, ev := range evs {
		e.emit(ev)
	}
	e.pendingTriggers = e.pendingTriggers[:n]
	e.orderedTriggers = min(e.orderedTriggers, n)
}

// Again asks the current priority question anew after Set.
func (o *OurRun) Again() {
	before := o.r.e.Pending()
	o.r.e.priorityRound()
	regrantStalePriority(o.r.e, pendingSeq(before))
}

// OurPool is a seat's floating mana as WUBRGC letters.
func OurPool(e *Engine, p state.PlayerID) string { return poolString(e.G.Players[p].Pool) }
