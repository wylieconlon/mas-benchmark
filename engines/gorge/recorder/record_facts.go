package rules

// What happens in a game as data, for scoring recorded games (docs/games.md). It only watches: it submits no
// answer, emits no event and draws no random number, so a recorded game has the same event chain as one that is not.

import (
	"encoding/json"
	"io"
	"strconv"
	"strings"

	"github.com/adams-shaun/gorge/engine/cards"
	"github.com/adams-shaun/gorge/engine/decision"
	"github.com/adams-shaun/gorge/engine/events"
	"github.com/adams-shaun/gorge/engine/rules/combat"
	"github.com/adams-shaun/gorge/engine/state"
)

type Facts struct {
	e         *Engine
	w         io.Writer
	lines     []line
	seq       int                    // the event a line belongs to
	Again     int                    // lines dropped because the engine took a resolution back to ask something and ran it again
	mana      hit                    // the mana ability that is being paid for
	extra     bool                   // the next turn is an extra turn
	resolving state.ObjID            // the stack object that is resolving
	seen      map[state.ObjID]bool   // stack objects already written
	made      map[state.ObjID]bool   // stack objects that are activated abilities
	attack    map[string]any         // the attack that is being declared
	could     []map[string]any       // who could attack whom, from the attack decision
	before    any                    // the board just before attacking
	blocks    map[state.PlayerID]any // who could block what, from the block decisions
	hits      map[state.ObjID][]hit  // damage each creature took this turn
	shrink    map[state.ObjID]hit    // who put -1/-1 counters on a creature this turn
	empty     map[state.PlayerID]hit // what made a player draw from an empty library
	landIn    state.ObjID            // the last land that came into play
	last      map[state.PlayerID]hit // what brought each player's life to 0
	cmdr      map[state.PlayerID]hit // the last combat damage a player took
	Unpriced  map[string]int         // plays whose cost the engine's planner could not judge
}

type line struct {
	seq  int
	text []byte
}

type hit struct {
	id   state.ObjID
	name string
	seat state.PlayerID
}

func WatchFacts(e *Engine, w io.Writer) *Facts {
	f := &Facts{e: e, w: w, seen: map[state.ObjID]bool{}, made: map[state.ObjID]bool{}, blocks: map[state.PlayerID]any{},
		hits: map[state.ObjID][]hit{}, last: map[state.PlayerID]hit{}, cmdr: map[state.PlayerID]hit{}, Unpriced: map[string]int{},
		shrink: map[state.ObjID]hit{}, empty: map[state.PlayerID]hit{}}
	e.ManaAbilityHook = func(p state.PlayerID, source state.ObjID, _ *cards.SA) { f.mana = hit{source, f.name(source), p} }
	events.Before = func(l *events.Log, ev *events.Event) {
		if l == f.e.L {
			n := len(l.Events)
			for len(f.lines) > 0 && f.lines[len(f.lines)-1].seq >= n {
				f.lines = f.lines[:len(f.lines)-1]
				f.Again++
			}
			f.seq = n - 1
			if ev.Kind != events.DeclareAttackers {
				f.flush()
			}
			if ev.Kind == events.Resolve || ev.Kind == events.MoveZone && ev.From == state.ZStack {
				f.stack(false)
			}
			f.seq = n
			f.prior(ev)
		}
	}
	events.After = func(l *events.Log, ev *events.Event) {
		if l == f.e.L {
			f.after(ev)
		}
	}
	return f
}

func (f *Facts) say(v map[string]any) {
	b, err := json.Marshal(v)
	if err != nil {
		panic(err)
	}
	f.lines = append(f.lines, line{f.seq, append(b, '\n')})
}

// Done writes the game.
func (f *Facts) Done() {
	for _, l := range f.lines {
		f.w.Write(l.text)
	}
}

// Watches says whether e is the game being recorded, not a copy.
func (f *Facts) Watches(e *Engine) bool { return f.e == e }

func (f *Facts) Say(v map[string]any) { f.say(v) }

func (f *Facts) name(id state.ObjID) string {
	o := f.e.G.Obj(id)
	for o != nil && o.Ability != nil && o.Source != 0 && o.Source != id {
		id = o.Source
		o = f.e.G.Obj(id)
	}
	if o == nil {
		return ""
	}
	if o.CopyFace != nil {
		return o.CopyFace.Name
	}
	if o.Card != nil && len(o.Card.Faces) > 0 && o.Card.Faces[0] != nil {
		return strings.TrimSuffix(o.Card.Faces[0].Name, " Token")
	}
	if fc := o.Face(); fc != nil {
		return strings.TrimSuffix(fc.Name, " Token")
	}
	return ""
}

// by is the card that is being paid for or that is resolving, and whose it is.
func (f *Facts) by() (hit, bool) {
	g := f.e.G
	if f.mana.id != 0 {
		return f.mana, true
	}
	if pc := f.e.cast; pc != nil && f.resolving == 0 {
		return hit{pc.card, f.name(pc.card), pc.player}, true
	}
	if o := g.Obj(f.resolving); f.resolving != 0 && o != nil {
		return hit{f.resolving, f.name(f.resolving), o.Controller}, true
	}
	if f.e.etbLandPlay {
		return hit{f.e.etbLandObj, f.name(f.e.etbLandObj), f.e.etbLandPlayer}, true
	}
	return hit{}, false
}

func (f *Facts) sayBy(v map[string]any) {
	if h, ok := f.by(); ok && h.name != "" {
		v["by_name"], v["by_seat"] = h.name, h.seat
	}
}

func (f *Facts) isType(o *state.Object, t string) bool {
	fc := o.Face()
	if fc == nil {
		return false
	}
	for _, x := range fc.Types {
		if x == t {
			return true
		}
	}
	return false
}

func mv(g *state.Game, o *state.Object) int32 {
	if o.IsToken {
		return 0
	}
	return state.ManaValue(g, o)
}

func (f *Facts) types(id state.ObjID, o *state.Object) []string {
	out := []string{}
	for _, t := range []string{"Artifact", "Battle", "Creature", "Enchantment", "Land", "Planeswalker"} {
		if t == "Creature" && f.e.IsCreature(id) || t != "Creature" && f.isType(o, t) {
			out = append(out, strings.ToLower(t))
		}
	}
	return out
}

var factWords = [][2]string{{"Flying", "flying"}, {"Reach", "reach"}, {"Menace", "menace"}, {"Trample", "trample"},
	{"Deathtouch", "deathtouch"}, {"Indestructible", "indestructible"}, {"Hexproof", "hexproof"}, {"Double Strike", "double strike"}}

func (f *Facts) board() any {
	g := f.e.G
	out := []any{}
	for i := range g.Players {
		p := &g.Players[i]
		if p.Lost {
			continue
		}
		hand := []string{}
		for _, id := range g.Zone(state.ZHand, p.ID) {
			hand = append(hand, f.name(id))
		}
		board := []any{}
		for _, id := range g.Zone(state.ZBattlefield, p.ID) {
			o := g.Obj(id)
			if o == nil || o.PhasedOut {
				continue
			}
			v := map[string]any{"id": id, "name": f.name(id), "tapped": o.Tapped, "types": f.types(id, o), "token": o.IsToken}
			kw := []string{}
			for _, w := range factWords {
				if f.e.HasKeyword(id, w[0]) {
					kw = append(kw, w[1])
				}
			}
			if f.e.IsCreature(id) {
				if f.unblockable(id) {
					kw = append(kw, "can't be blocked")
				}
				v["power"], v["toughness"], v["damage"] = f.e.Power(id), f.e.Toughness(id), o.Damage
				v["sick"] = o.SummonSick && !f.e.HasKeyword(id, "Haste")
			}
			v["keywords"] = kw
			if o.AttachedTo != 0 {
				v["attached_to"] = o.AttachedTo
			}
			board = append(board, v)
		}
		out = append(out, map[string]any{"seat": p.ID, "life": p.Life, "hand": hand, "library": len(g.Zone(state.ZLibrary, p.ID)), "board": board})
	}
	return out
}

func (f *Facts) targets(ts []state.Target) []any {
	out := []any{}
	for _, t := range ts {
		if t.IsPlayer {
			out = append(out, map[string]any{"player": t.Player})
		} else if o := f.e.G.Obj(t.Obj); o != nil {
			v := map[string]any{"id": t.Obj, "name": f.name(t.Obj), "seat": o.Controller, "zone": strings.ToLower(o.Zone.String())}
			if o.Ability != nil {
				v["ability"] = true
			}
			out = append(out, v)
		}
	}
	return out
}

func hasX(o *state.Object) bool {
	fc := o.Face()
	return fc != nil && strings.Contains(fc.ManaCost, "X")
}

// plays lists what p could legally do and pay for if it had priority now.
func (f *Facts) plays(p state.PlayerID) []decision.PotentialAction {
	out := []decision.PotentialAction{}
	free := map[string]bool{} // what the mana already in the pool, or no mana, pays for
	for _, o := range f.e.legalActions(p) {
		if o.Kind == "cast" {
			free[strconv.Itoa(int(o.Obj))+o.Mode] = true
		}
	}
	for _, pp := range f.e.PotentialPaymentPlans(p) {
		if pp.Action.Kind != "play_land" && pp.Reason != "" && !free[strconv.Itoa(int(pp.Action.Obj))+pp.Action.Mode] {
			if pp.Reason != "insufficient" {
				f.Unpriced[pp.Reason+" "+pp.Detail+": "+f.name(pp.Action.Obj)+" "+pp.Action.Mode]++
			}
			continue
		}
		out = append(out, pp.Action)
	}
	return out
}

// stack writes the spells and activated abilities that were put on the stack since the last decision. The cost is paid by
// then, so a cast that was taken back is never written.
func (f *Facts) stack(ask bool) {
	g := f.e.G
	for _, id := range g.Stack {
		if f.seen[id] {
			continue
		}
		f.seen[id] = true
		o := g.Obj(id)
		if o == nil {
			continue
		}
		if o.Ability != nil {
			if !f.made[id] {
				continue
			}
			v := map[string]any{"e": "activate", "seat": o.Controller, "id": o.Source, "name": f.name(id), "targets": f.targets(o.Targets),
				"equip": o.Ability.API == "Attach" && f.e.G.Obj(o.Source) != nil && f.isType(f.e.G.Obj(o.Source), "Equipment"), "phase": g.Step.String()}
			f.say(v)
			continue
		}
		v := map[string]any{"e": "cast", "seat": o.Controller, "id": id, "name": f.name(id), "targets": f.targets(o.Targets), "mv": mv(g, o), "phase": g.Step.String()}
		if o.HasLatestCast {
			v["from"] = strings.ToLower(o.LatestCastFrom.String())
		}
		if hasX(o) {
			v["x"] = o.X
		}
		if o.IsCopy {
			v["copy"] = true
		}
		if ask {
			could := map[string][]string{}
			for i := range g.Players {
				q := &g.Players[i]
				if q.Lost || q.ID == o.Controller {
					continue
				}
				names := []string{}
				for _, a := range f.plays(q.ID) {
					if a.Kind != "cast" {
						continue
					}
					n := f.name(a.Obj)
					dup := false
					for _, m := range names {
						dup = dup || m == n
					}
					if !dup {
						names = append(names, n)
					}
				}
				could[strconv.Itoa(int(q.ID))] = names
			}
			v["could_respond"] = could
		}
		if o.IsCopy {
			continue // a copy is not cast
		}
		f.say(v)
	}
}

// Decision is called before each decision is answered.
func (f *Facts) Decision(d *decision.Decision) {
	f.seq = len(f.e.L.Events) - 1
	if d.Kind == decision.KPriority {
		f.resolving, f.mana = 0, hit{}
		f.flush()
		f.stack(true)
	}
	switch d.Kind {
	case decision.KAttackers:
		f.could = nil
		f.before = f.board()
		at := map[state.ObjID]map[string]any{}
		for _, o := range d.Options {
			if o.Battle != 0 || o.Obj == 0 {
				continue
			}
			v := at[o.Obj]
			if v == nil {
				v = map[string]any{"id": o.Obj, "to": []int{}}
				at[o.Obj] = v
				f.could = append(f.could, v)
			}
			v["to"] = append(v["to"].([]int), int(o.Player))
		}
	case decision.KBlockers:
		list := []map[string]any{}
		at := map[state.ObjID]map[string]any{}
		for _, o := range d.Options {
			if o.Obj == 0 || o.Attacker == 0 {
				continue
			}
			v := at[o.Obj]
			if v == nil {
				v = map[string]any{"id": o.Obj, "name": f.name(o.Obj), "power": f.e.Power(o.Obj), "toughness": f.e.Toughness(o.Obj), "attackers": []state.ObjID{}}
				at[o.Obj] = v
				list = append(list, v)
			}
			v["attackers"] = append(v["attackers"].([]state.ObjID), o.Attacker)
		}
		f.blocks[d.Player] = list
	}
}

// Answer is called with the answer before it is submitted.
func (f *Facts) Answer(d *decision.Decision, in decision.Intent) {
	g := f.e.G
	if d.Kind != decision.KPriority || !g.Step.IsMain() || d.Acting() != g.Active || len(g.Stack) != 0 || in.Payment != nil {
		return
	}
	if len(in.Choices) != 1 {
		return
	}
	for i := range d.Options {
		if d.Options[i].Index == in.Choices[0] && d.Options[i].Kind != "pass" {
			return
		}
	}
	f.mainEnd()
}

func (f *Facts) mainEnd() {
	g := f.e.G
	p := g.Active
	can := []map[string]any{}
	dup := map[string]bool{}
	for _, a := range f.plays(p) {
		o := g.Obj(a.Obj)
		if o == nil {
			continue
		}
		kind := ""
		switch {
		case a.Kind == "play_land":
			kind = "land"
		case a.Kind == "cast" && o.Zone == state.ZCommand:
			kind = "commander"
		case a.Kind == "cast" && a.Mode != "foretell" && a.Mode != "suspend" && a.Mode != "plot":
			kind = "spell"
		case a.Kind == "ability" && strings.Contains(a.Label, "Equip") && f.isType(o, "Equipment"):
			kind = "equip"
		default:
			continue
		}
		k := kind + strconv.Itoa(int(a.Obj))
		if dup[k] {
			continue
		}
		dup[k] = true
		v := map[string]any{"id": a.Obj, "name": f.name(a.Obj), "kind": kind}
		if o.Zone != state.ZHand {
			v["from"] = strings.ToLower(o.Zone.String())
		}
		if a.Mode != "" {
			v["mode"] = a.Mode
		}
		if (kind == "spell" || kind == "commander") && hasX(o) {
			v["x"] = true
		}
		if o.AttachedTo != 0 {
			v["attached_to"] = o.AttachedTo
		}
		can = append(can, v)
	}
	f.say(map[string]any{"e": "main_end", "seat": p, "playable": can, "lands_played": g.Players[p].LandsPlayed, "phase": g.Step.String()})
}

// flush writes the attack once every defender's share of it is known.
func (f *Facts) flush() {
	if f.attack != nil {
		f.say(f.attack)
		f.attack = nil
	}
}

func (f *Facts) prior(ev *events.Event) {
	g := f.e.G
	switch ev.Kind {
	case events.DeclareAttackers:
		if f.attack == nil {
			if f.before == nil {
				f.before = f.board()
			}
			if f.could == nil {
				f.could = []map[string]any{}
			}
			f.attack = map[string]any{"e": "attack", "seat": g.Active, "attackers": []any{}, "could_attack": f.could, "state": f.before}
			f.could, f.before = nil, nil
		}
	case events.MoveZone:
		o := g.Obj(ev.Obj)
		if o == nil {
			return
		}
		if o.Zone == state.ZStack && ev.Text == "countered" {
			if o.Ability == nil {
				v := map[string]any{"e": "countered", "id": ev.Obj, "name": f.name(ev.Obj)}
				f.sayBy(v)
				f.say(v)
			}
		}
		if events.IsDiscard(*ev) {
			v := map[string]any{"e": "discard", "seat": events.Discarder(g, *ev), "id": ev.Obj, "name": f.name(ev.Obj), "why": "effect"}
			if events.IsDiscardCost(*ev) {
				v["why"] = "cost"
			} else if f.resolving == 0 && g.Step == state.StepCleanup {
				v["why"] = "hand size"
			}
			f.sayBy(v)
			f.say(v)
		}
		if o.Zone == state.ZBattlefield && ev.To != state.ZBattlefield {
			f.leave(ev, o)
		}
	case events.PlayerLost:
		f.lose(ev)
	}
}

func (f *Facts) leave(ev *events.Event, o *state.Object) {
	g := f.e.G
	why := "other"
	switch {
	case ev.Text == "destroyed":
		why = "destroy"
	case events.IsSacrifice(*ev):
		why = "sacrifice"
	case ev.Text == "lethal damage":
		why = "damage"
	case ev.Text == "toughness <= 0":
		why = "toughness"
	case ev.To == state.ZExile:
		why = "exile"
	case ev.To == state.ZHand:
		why = "bounce"
	}
	v := map[string]any{"e": "leave", "id": ev.Obj, "name": f.name(ev.Obj), "seat": o.Controller, "to": strings.ToLower(ev.To.String()), "why": why,
		"token": o.IsToken, "mv": mv(g, o), "types": f.types(ev.Obj, o)}
	switch {
	case g.Players[o.Owner].Lost || g.Players[o.Controller].Lost:
		v["why"], v["player_lost"] = "other", true
	case why == "damage":
		if hs := f.hits[ev.Obj]; len(hs) > 0 {
			ids := []state.ObjID{}
			for _, h := range hs {
				ids = append(ids, h.id)
			}
			v["by_name"], v["by_seat"], v["by_ids"] = hs[len(hs)-1].name, hs[len(hs)-1].seat, ids
		}
	case why == "toughness":
		if h, ok := f.shrunk(ev.Obj); ok {
			v["by_name"], v["by_seat"] = h.name, h.seat
		}
	default:
		f.sayBy(v)
	}
	delete(f.hits, ev.Obj)
	f.say(v)
}

func (f *Facts) after(ev *events.Event) {
	g := f.e.G
	switch ev.Kind {
	case events.ManaAdd, events.StepChange:
		f.mana = hit{}
	case events.ExtraTurn:
		if ev.Amount < 0 && ev.Text != events.ExtraTurnSkippedText {
			f.extra = true
		}
	case events.TurnChange:
		f.hits = map[state.ObjID][]hit{}
		f.shrink = map[state.ObjID]hit{}
		f.resolving = 0
		f.say(map[string]any{"e": "turn", "n": g.Turn, "seat": g.Active, "extra": f.extra, "state": f.board()})
		f.extra = false
	case events.LandPlayed:
		id := ev.Obj
		if id == 0 {
			id = f.landIn
		}
		f.say(map[string]any{"e": "land", "seat": ev.Player, "id": id, "name": f.name(id)})
	case events.AbilityPush, events.KeywordAbilityPush, events.GrantAbilityPush, events.GainedAbilityPush:
		f.made[g.Stack[len(g.Stack)-1]] = true
	case events.DelayedPush:
		// also a delayed trigger: only an activation in progress makes it an activated ability
		if f.e.cast != nil {
			f.made[g.Stack[len(g.Stack)-1]] = true
		}
	case events.Resolve:
		f.resolving = ev.Obj
	case events.DrawEmpty:
		if h, ok := f.by(); ok && ev.Amount == 0 {
			f.empty[ev.Player] = h
		}
	case events.MoveZone:
		if ev.To == state.ZBattlefield {
			if o := g.Obj(ev.Obj); o != nil && o.Face() != nil && o.Face().IsLand() {
				f.landIn = ev.Obj
			}
		}
		if ev.From == state.ZStack || ev.Obj == f.resolving {
			if ev.Obj == f.resolving {
				f.resolving = 0
			}
			if o := g.Obj(ev.Obj); o == nil || o.Zone != state.ZStack {
				delete(f.seen, ev.Obj)
			}
		}
	case events.DeclareAttackers:
		list := f.attack["attackers"].([]any)
		for _, id := range ev.IDs {
			v := map[string]any{"id": id, "name": f.name(id), "power": f.e.Power(id), "toughness": f.e.Toughness(id), "to": ev.Player}
			if ev.Obj != 0 {
				v["at"] = map[string]any{"id": ev.Obj, "name": f.name(ev.Obj)}
			}
			list = append(list, v)
		}
		f.attack["attackers"] = list
	case events.DeclareBlockers:
		could := f.blocks[ev.Player]
		if could == nil {
			attacked := false
			for _, id := range g.Zone(state.ZBattlefield, g.Active) {
				if o := g.Obj(id); o != nil && o.IsAttacking && o.Attacking == ev.Player {
					attacked = true
				}
			}
			if !attacked {
				return
			}
			could = []any{}
		}
		delete(f.blocks, ev.Player)
		pairs := []any{}
		for _, p := range ev.Pairs {
			pairs = append(pairs, map[string]any{"blocker": p[1], "attacker": p[0]})
		}
		f.say(map[string]any{"e": "block", "seat": ev.Player, "blocks": pairs, "could_block": could})
	case events.DamageProvenance:
		if len(ev.IDs) != 1 || ev.Amount <= 0 {
			return
		}
		src := g.Obj(ev.Obj)
		if src == nil {
			return
		}
		h := hit{ev.Obj, f.name(ev.Obj), src.Controller}
		combat := strings.HasPrefix(ev.Text, events.DamageProvenanceCombat)
		v := map[string]any{"e": "damage", "id": h.id, "name": h.name, "seat": h.seat, "amount": ev.Amount, "combat": combat}
		if p, ok := ev.IDs[0].PlayerRef(); ok {
			v["to"], v["left"] = map[string]any{"player": p}, g.Players[p].Life
			if g.Players[p].Life <= 0 {
				if _, had := f.last[p]; !had {
					f.last[p] = h
				}
			}
			if combat {
				f.cmdr[p] = h
			}
		} else {
			o := g.Obj(ev.IDs[0])
			if o == nil {
				return
			}
			v["to"] = map[string]any{"id": ev.IDs[0], "name": f.name(ev.IDs[0]), "seat": o.Controller}
			f.hits[ev.IDs[0]] = append(f.hits[ev.IDs[0]], h)
		}
		f.say(v)
	case events.LifeChange:
		if ev.Amount == 0 {
			return
		}
		v := map[string]any{"e": "life", "seat": ev.Player, "amount": ev.Amount, "left": g.Players[ev.Player].Life}
		h, ok := f.by()
		if ok {
			v["name"], v["by_seat"] = h.name, h.seat
		}
		if ev.Text == "paylife proposal" {
			v["paid"] = true
		}
		if l := g.Players[ev.Player].Life; l <= 0 && l-ev.Amount > 0 && ok {
			f.last[ev.Player] = h
		} else if l > 0 {
			delete(f.last, ev.Player)
		}
		f.say(v)
	case events.CounterChange:
		if ev.Amount > 0 && ev.Counter == "M1M1" {
			if h, ok := f.by(); ok {
				f.shrink[ev.Obj] = h
			}
		}
	}
}

func (f *Facts) lose(ev *events.Event) {
	p := ev.Player
	v := map[string]any{"e": "lose", "seat": p, "life": f.e.G.Players[p].Life}
	var h hit
	ok := false
	switch {
	case strings.HasPrefix(ev.Text, "life total"):
		v["why"] = "life"
		h, ok = f.last[p]
	case strings.HasPrefix(ev.Text, "drew from"):
		v["why"] = "library"
		h, ok = f.empty[p]
	case strings.HasPrefix(ev.Text, "ten or more"):
		v["why"] = "poison"
	case strings.HasPrefix(ev.Text, "commander damage"):
		v["why"] = "commander damage"
		h, ok = f.cmdr[p]
	default:
		v["why"], v["text"] = "card", ev.Text
		h, ok = f.by()
		if i := strings.Index(ev.Text, " via "); i >= 0 && (!ok || h.name == "") {
			h.name = ev.Text[i+5:]
			v["by_name"] = h.name
		}
	}
	if ok && h.name != "" {
		v["by_name"], v["by_seat"] = h.name, h.seat
	}
	f.say(v)
}

func (f *Facts) unblockable(id state.ObjID) bool { return combat.CantBeBlocked(asBoard(f.e), id) }

// shrunk is what made a creature's toughness 0: a -1/-1 counter, or the newest effect that makes it smaller.
func (f *Facts) shrunk(id state.ObjID) (hit, bool) {
	if h, ok := f.shrink[id]; ok {
		return h, true
	}
	best, found := hit{}, false
	var ts uint32
	for _, ce := range f.e.active() {
		if ce.AddToughness >= 0 || found && ce.Timestamp < ts {
			continue
		}
		if ce.Affects != "" && !asBoard(f.e).MatchesSpec(ce.Affects, id, ce.Source, ce.Controller, ce.Remembered, ce.RememberedPlayers, true) {
			continue
		}
		best, found, ts = hit{ce.Source, f.name(ce.Source), ce.Controller}, true, ce.Timestamp
	}
	return best, found
}
