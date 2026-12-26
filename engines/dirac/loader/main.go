// drscen BOARDS.json rules [id] | ai search|hbot TRIES PART OF [id]: loads the benchmark's prepared positions,
// follows their scripts (or lets a bot decide for seat 0) and prints the board.
package main

import (
	"encoding/json"
	"fmt"
	"os"
	"runtime/debug"
	"sort"
	"strconv"
	"strings"
	"syscall"
	"time"

	_ "github.com/adams-shaun/gorge/bots/all"
	"github.com/adams-shaun/gorge/engine/cards"
	"github.com/adams-shaun/gorge/engine/decision"
	"github.com/adams-shaun/gorge/engine/events"
	"github.com/adams-shaun/gorge/engine/game"
	"github.com/adams-shaun/gorge/dirac"
	"github.com/adams-shaun/gorge/dirac/adapter"
	"github.com/adams-shaun/gorge/dirac/canon"
	"github.com/adams-shaun/gorge/dirac/cardset"
	"github.com/adams-shaun/gorge/dirac/kgen"
	"github.com/adams-shaun/gorge/dirac/kop"
	"github.com/adams-shaun/gorge/engine/state"
	"github.com/adams-shaun/gorge/testkit/testutil"
)

type perm struct {
	Name     string
	ID       string
	Token    json.RawMessage
	Tapped   bool
	Sick     bool
	Owner    *int
	Attached string `json:"attached_to"`
	Counters map[string]int32
}
type player struct {
	Life                                                int32
	Hand, Library, Graveyard, Exile, Command, Commanders []string
	Battlefield                                         []perm
	Lands                                               int32            `json:"lands_played"`
	Casts                                               map[string]int32 `json:"commander_casts"`
	Damage                                              []struct {
		From   int
		Card   string
		Damage int32
	} `json:"commander_damage"`
	Poison int32
}
type step struct {
	Turn                                    int
	Step, Do, Card, How, Ability, From, Resp string
	Response                                string `json:"in_response_to"`
	Refused                                 bool
	Seat                                    int
	X                                       int
	Targets, Choices                        []string
	Attackers                               []struct{ ID, Defender string }
	Blocks                                  []struct{ Blocker, Attacker string }
}
type position struct {
	Turn int
	ID      string
	Active  int
	Me      int
	Players []player
	Script  []step
	Choices []string
	Check   string `json:"check_at"`
}

var stems = map[string]string{"Soldier": "w_1_1_soldier", "Zombie": "b_2_2_zombie", "Saproling": "g_1_1_saproling"}
var trace bool

func front(s string) string {
	return strings.ToLower(strings.TrimSuffix(strings.Split(s, " // ")[0], " Token"))
}
func same(a, b string) bool { return front(a) == front(b) }
func seatRef(i int) string   { return fmt.Sprintf("p%d", i) }
func cpu() float64 {
	var r syscall.Rusage
	syscall.Getrusage(syscall.RUSAGE_SELF, &r)
	return float64(r.Utime.Sec+r.Stime.Sec) + float64(r.Utime.Usec+r.Stime.Usec)/1e6
}

// eng is a dirac game behind the few calls the script needs.
type eng struct {
	g *adapter.Game
	G *state.Game
	L *events.Log
}

func wrap(g *adapter.Game) *eng             { return &eng{g, g.Board(), g.Log()} }
func (e *eng) Pending() *decision.Decision  { return e.g.Pending() }
func (e *eng) Clone() *eng                  { return wrap(e.g.Fork().(*adapter.Game)) }
func (e *eng) Submit(in decision.Intent) error {
	err := e.g.Submit(in)
	e.G, e.L = e.g.Board(), e.g.Log()
	return err
}
func (e *eng) EnsurePaymentActions() []decision.PaymentAction {
	if d := e.g.Pending(); d != nil {
		return d.PaymentActions
	}
	return nil
}
func (e *eng) EnsureTargetHints() {}
func (e *eng) Power(id state.ObjID) int32     { return e.g.Chars().Power(id) }
func (e *eng) Toughness(id state.ObjID) int32 { return e.g.Chars().Toughness(id) }

func ourPool(e *eng, p state.PlayerID) string {
	o := ""
	for i, n := range e.G.Players[p].Pool {
		for ; n > 0; n-- {
			o += string("WUBRGC"[min(i, 5)])
		}
	}
	return o
}

var maker = map[string]string{"Soldier": "Raise the Alarm", "Saproling": "Tukatongue Thallid", "Zombie": "Moan of the Unhallowed"} // a card whose token the table needs
var sets = map[string]cardset.Set{}

func ctrKind(name string) (kop.CounterKind, bool) {
	name = strings.ToUpper(name)
	if k := map[string]string{"+1/+1": "P1P1", "-1/-1": "M1M1"}[name]; k != "" {
		name = k
	}
	for c, n := range canon.CounterNames {
		if n != "" && n == name && kop.CounterKind(c) != kop.CtrOther {
			return kop.CounterKind(c), true
		}
	}
	for x, n := range kop.CtrXNames {
		if n == name {
			return kop.CtrCharge + kop.CounterKind(x), true
		}
	}
	return 0, false
}

func load(reg *cards.Registry, s *position, seed uint64) (e *eng, ids map[string]state.ObjID, err error) {
	name := func(n string) string { return strings.Split(n, " // ")[0] }
	for i := range s.Players { // a creature taken by an Aura starts with its owner; the Aura takes it
		var keep []perm
		for _, b := range s.Players[i].Battlefield {
			if b.Owner != nil && *b.Owner != i {
				o := *b.Owner
				b.Owner = nil
				s.Players[o].Battlefield = append(s.Players[o].Battlefield, b)
			} else {
				keep = append(keep, b)
			}
		}
		s.Players[i].Battlefield = keep
	}
	var bad []string
	c := game.Config{Seed: seed, Format: game.FormatCommander, StartingLife: 40}
	st := &dirac.Start{}
	seats := make([]dirac.OurSeat, len(s.Players))
	var perms []dirac.OurPerm
	type at struct{ seat, card int }
	where := map[string]at{}
	base := 0
	bases := []int{}
	var hosts []func()
	tokIDs := map[string]int{}
	for i, p := range s.Players {
		var deck []*cards.Card
		add := func(n string) int {
			k, ok := reg.Lookup(name(n))
			if !ok {
				bad = append(bad, name(n)+" is not in its card files")
				k, _ = reg.Lookup("Wastes")
			}
			deck = append(deck, k)
			return len(deck) - 1
		}
		var ss dirac.StartSeat
		var com []int
		isCom := func(n string) bool {
			for _, c := range p.Commanders {
				if same(c, n) {
					return true
				}
			}
			return false
		}
		for _, n := range p.Hand {
			ss.Hand = append(ss.Hand, add(n))
		}
		for _, n := range p.Library {
			ss.Library = append(ss.Library, add(n))
		}
		for _, n := range p.Graveyard {
			ss.Graveyard = append(ss.Graveyard, add(n))
		}
		for _, n := range p.Exile {
			ss.Exile = append(ss.Exile, add(n))
		}
		for _, n := range p.Command {
			com = append(com, add(n))
		}
		for _, b := range p.Battlefield {
			if len(b.Token) > 0 {
				m, ok := reg.Lookup(maker[b.Name])
				if !ok || b.Attached != "" {
					bad = append(bad, "no "+b.Name+" token")
					continue
				}
				deck = append(deck, m) // kept out of the board as a spare exile card
				ss.Exile = append(ss.Exile, len(deck)-1)
				if b.ID != "" {
					tokIDs[b.ID] = len(perms)
				}
				t := dirac.OurPerm{IsTok: true, Token: "_" + strings.ToLower(b.Name), Seat: uint8(i), Sick: b.Sick, Tapped: b.Tapped, Host: dirac.NoObj}
				for kind, n := range b.Counters {
					ck, ok := ctrKind(kind)
					if !ok {
						bad = append(bad, "no "+kind+" counters")
					}
					t.Counters = append(t.Counters, dirac.StartCounter{Kind: ck, N: n})
				}
				perms = append(perms, t)
				continue
			}
			k := add(b.Name)
			if isCom(b.Name) {
				com = append(com, k)
			}
			o := dirac.OurPerm{Obj: dirac.Obj(base + k), Sick: b.Sick, Tapped: b.Tapped, Host: dirac.NoObj}
			for kind, n := range b.Counters {
				ck, ok := ctrKind(kind)
				if !ok {
					bad = append(bad, "no "+kind+" counters")
				}
				o.Counters = append(o.Counters, dirac.StartCounter{Card: k, Kind: ck, N: n})
			}
			if b.Tapped {
				ss.Tapped = append(ss.Tapped, k)
			}
			if b.ID != "" {
				where[b.ID] = at{i, k}
			}
			aura := false
			if b.Attached != "" {
				for _, t := range deck[k].Faces[0].Types {
					aura = aura || t == "Aura"
				}
			}
			if aura {
				i, j, to := i, len(ss.Attach), b.Attached
				ss.Attach = append(ss.Attach, dirac.StartAttach{Card: k})
				hosts = append(hosts, func() { h := where[to]; a := &st.Seats[i].Attach[j]; a.HostSeat, a.HostCard = h.seat, h.card })
			} else {
				ss.Battlefield = append(ss.Battlefield, k)
				if b.Attached != "" {
					q, to := len(perms), b.Attached
					hosts = append(hosts, func() { h := where[to]; perms[q].Host = dirac.Obj(bases[h.seat] + h.card) })
				}
			}
			perms = append(perms, o)
		}
		life := p.Life
		ss.Life = &life
		seats[i] = dirac.OurSeat{Life: p.Life, Lands: uint8(p.Lands), Poison: uint8(p.Poison)}
		for n, v := range p.Casts {
			for j, k := range com {
				if j < 2 && same(deck[k].Faces[0].Name, n) {
					seats[i].Casts[j] = uint8(v)
				}
			}
		}
		for _, h := range p.Damage {
			seats[i].Damage[h.From] = uint8(h.Damage)
		}
		st.Seats = append(st.Seats, ss)
		c.Names = append(c.Names, seatRef(i))
		c.Decks = append(c.Decks, deck)
		c.Commanders = append(c.Commanders, com)
		bases = append(bases, base)
		base += len(deck)
	}
	for _, f := range hosts {
		f()
	}
	if len(bad) > 0 {
		return nil, nil, fmt.Errorf("not loadable: %s", strings.Join(uniqs(bad), " | "))
	}
	set, err := setOf(reg, s.ID, c.Decks)
	if err != nil {
		return nil, nil, err
	}
	turn := uint16(max(s.Turn, 1))
	g, err := adapter.NewOur(set, reg, surface, c, st, uint8(s.Active), func(k *dirac.State) { k.OurPlace(uint8(s.Active), turn, kop.StepMain1, seats, perms) }, func(k *dirac.State) { k.OurTap(perms) })
	if err != nil {
		return nil, nil, fmt.Errorf("not loadable: %v", err)
	}
	if w := g.StallReason(); w != "" {
		return nil, nil, fmt.Errorf("not loadable: %s", w)
	}
	ids = map[string]state.ObjID{}
	for k, w := range where {
		ids[k] = g.OurID(dirac.Obj(bases[w.seat] + w.card))
	}
	for k, q := range tokIDs {
		ids[k] = g.OurID(perms[q].Obj)
	}
	return wrap(g), ids, nil
}

func uniqs(l []string) (o []string) {
	m := map[string]bool{}
	for _, x := range l {
		if !m[x] {
			m[x] = true
			o = append(o, x)
		}
	}
	return
}

// setOf lowers a position's cards; a card dirac can't play makes the position not loadable.
func setOf(reg *cards.Registry, id string, decks [][]*cards.Card) (cardset.Set, error) {
	if s := sets[id]; s != nil {
		return s, nil
	}
	var pool []*cards.Card
	for _, d := range decks {
		pool = append(pool, d...)
	}
	pd, err := kgen.TableFromCards(reg, pool, "bench")
	if err != nil {
		return nil, fmt.Errorf("not loadable: %v", err)
	}
	var bad []string
	for i, st := range pd.Status {
		if i < pd.NumCards && st != cardset.StatusSupported && st != cardset.StatusUnverified {
			bad = append(bad, pd.Names[i]+": "+st.String()+" "+pd.Reason[i])
		}
	}
	if len(bad) > 0 {
		return nil, fmt.Errorf("not loadable: %s", strings.ReplaceAll(strings.Join(bad, " | "), "\n", " "))
	}
	s := cardset.AllowUnverified(cardset.NewDataSet(pd))
	sets[id] = s
	return s, nil
}

type script struct {
	e                *eng
	s                *position
	ids              map[string]state.ObjID
	todo             []step
	now              step
	used             map[string]int
	targets          []string
	notes            []string
	start            int32
	last             int
	attacks          bool
	bot              *own
	played           map[string]bool
	seen             map[state.ObjID]bool
	made             []string
	end              *eng
	ending           bool
	busy             bool
	logged           int
	spare            map[state.ObjID]bool
	pay              *decision.PaymentSelection
}

func (s *script) nm(id state.ObjID) string {
	o := s.e.G.Obj(id)
	if o == nil {
		return "?"
	}
	if o.Ability != nil {
		return s.nm(o.Source)
	}
	if f := o.Face(); f != nil {
		return f.Name
	}
	return "?"
}
func (s *script) words() []string { return append(append([]string{}, s.now.Choices...), s.s.Choices...) }
func (s *script) says(t string) bool {
	for _, w := range s.words() {
		if strings.Contains(strings.ToLower(w), strings.ToLower(t)) {
			return true
		}
	}
	return false
}
func letter(c byte) bool { return c >= 'a' && c <= 'z' || c >= 'A' && c <= 'Z' }
func (s *script) ranked(names []string, max int) (out []int) {
	w := s.words()
	sort.SliceStable(w, func(i, j int) bool { return s.used[w[i]] < s.used[w[j]] })
	has := func(i int) bool {
		for _, o := range out {
			if o == i {
				return true
			}
		}
		return false
	}
	for _, c := range w {
		l := strings.ToLower(c)
		many := strings.Contains(l, "both") || strings.Contains(l, "three") || strings.Contains(l, "two") || strings.Contains(l, "seven")
		type hit struct{ at, i int }
		var hits []hit
		for i, n := range names {
			n = front(n)
			if n == "" || has(i) {
				continue
			}
			at := -1
			for k := 0; k+len(n) <= len(l); k++ {
				if l[k:k+len(n)] == n && (k == 0 || !letter(l[k-1])) {
					at = k
					break
				}
			}
			if at < 0 && strings.Contains(n, ",") {
				at = strings.Index(l, strings.Split(n, ",")[0])
			}
			dup := false
			for _, h := range hits {
				dup = dup || h.at == at
			}
			if at >= 0 && (many || !dup) {
				hits = append(hits, hit{at, i})
			}
		}
		sort.SliceStable(hits, func(a, b int) bool { return hits[a].at < hits[b].at })
		before := len(out)
		for _, h := range hits {
			if len(out) < max {
				out = append(out, h.i)
			}
		}
		if len(out) > before {
			s.used[c]++
			if before == 0 {
				break
			}
		}
	}
	return
}
func (s *script) begin() {
	s.now, s.todo = s.todo[0], s.todo[1:]
	s.used = map[string]int{}
	s.targets = append([]string{}, s.now.Targets...)
	s.played[front(s.now.Card)] = true
}

type ref struct {
	obj    state.ObjID
	player int
}

func (s *script) find(w string) (ref, bool) {
	g := s.e.G
	k, v, ok := strings.Cut(w, ":")
	field := func(mine bool, n string) (ref, bool) {
		for i := range g.Players {
			if mine && i != s.now.Seat {
				continue
			}
			for _, id := range g.Zone(state.ZBattlefield, state.PlayerID(i)) {
				if same(s.nm(id), n) {
					return ref{id, -1}, true
				}
			}
		}
		return ref{}, false
	}
	switch {
	case ok && k == "seat":
		n, _ := strconv.Atoi(v)
		return ref{0, n}, true
	case ok && k == "name":
		if r, ok := field(true, v); ok {
			return r, ok
		}
		return field(false, v)
	case ok && k == "spell":
		for i := len(g.Stack) - 1; i >= 0; i-- {
			if o := g.Obj(g.Stack[i]); o.Ability == nil && same(s.nm(o.ID), v) {
				return ref{o.ID, -1}, true
			}
		}
		return ref{}, false
	case ok && k == "graveyard":
		p, n, _ := strings.Cut(v, ":")
		i, _ := strconv.Atoi(p)
		for _, id := range g.Zone(state.ZGraveyard, state.PlayerID(i)) {
			if same(s.nm(id), n) {
				return ref{id, -1}, true
			}
		}
		return ref{}, false
	}
	id, ok := s.ids[strings.TrimPrefix(w, "id:")]
	return ref{id, -1}, ok
}

var steps = map[string]state.Step{"upkeep": state.StepUpkeep, "draw": state.StepDraw, "main1": state.StepMain1, "combat_begin": state.StepBeginCombat, "attackers": state.StepDeclareAttackers, "blockers": state.StepDeclareBlockers, "damage": state.StepCombatDamage, "main2": state.StepMain2, "end": state.StepEnd}

func (s *script) due(n step) bool {
	st := n.Step
	if st == "" && n.Turn > 0 && n.Do != "attack" && n.Do != "block" {
		st = "main1"
	}
	if n.Do == "block" && s.e.Pending().Kind == decision.KBlockers {
		return s.e.G.Turn == s.start+int32(n.Turn)
	}
	return s.e.G.Turn == s.start+int32(n.Turn) && (st == "" || s.e.G.Step == steps[st])
}
func (s *script) atCheck() bool {
	g := s.e.G
	quiet, later := len(g.Stack) == 0, g.Turn > s.start+int32(s.last)
	c := s.s.Check
	switch {
	case strings.HasPrefix(c, "turn:"):
		q := strings.Split(c, ":")
		n, _ := strconv.Atoi(q[1])
		at, st := s.start+int32(n), state.StepMain1
		if len(q) > 2 {
			st = steps[q[2]]
		}
		return g.Turn > at || g.Turn == at && g.Step >= st && quiet
	case c == "after_script":
		return later || len(s.todo) == 0 && quiet && g.Turn == s.start+int32(s.last) && (!s.attacks || g.Step > state.StepEndCombat)
	case c == "end_of_turn":
		return later || quiet && g.Step == state.StepEnd
	case c == "next_turn":
		return g.Turn > s.start && (quiet && g.Step >= state.StepUpkeep || g.Step > state.StepUpkeep)
	case c == "next_main":
		return g.Turn > s.start && quiet && g.Step == state.StepMain1
	}
	n, _ := strconv.Atoi(strings.TrimPrefix(c, "end_of_seat:"))
	return later && quiet && int(g.Active) == n && g.Step == state.StepEnd || g.Turn > s.start+5
}
func (s *script) look(d *decision.Decision) {
	for i := range s.e.G.Players {
		for _, id := range s.e.G.Zone(state.ZBattlefield, state.PlayerID(i)) {
			if o := s.e.G.Obj(id); o.IsToken && !s.seen[id] {
				s.made = append(s.made, fmt.Sprintf("%d:%s", o.Controller, strings.TrimSuffix(s.nm(id), " Token")))
				s.seen[id] = true
			}
		}
	}
	for len(s.todo) > 0 && s.todo[0].Do == "block" && (s.e.G.Turn > s.start+int32(s.todo[0].Turn) || s.due(s.todo[0]) && s.e.G.Step >= state.StepCombatDamage) {
		s.begin()
	}
	if d != nil && d.Kind == decision.KPriority && s.atCheck() {
		s.ending = true
	}
}

// offer looks for the wanted option, and taps mana for it on a copy until it is there.
func (s *script) wanted(e *eng, n step) (best int, plan *decision.PaymentAction, score int) {
	d := e.Pending()
	best, score = -1, -1000
	put := func(i, sc int, p *decision.PaymentAction) {
		if sc > score {
			best, score, plan = i, sc, p
		}
	}
	zones := map[string]state.Zone{"graveyard": state.ZGraveyard, "exile": state.ZExile, "command": state.ZCommand, "library": state.ZLibrary, "hand": state.ZHand}
	called := func(id state.ObjID) (int, bool) {
		o := e.G.Obj(id)
		if o == nil || o.Card == nil {
			return 0, false
		}
		if z, ok := zones[n.From]; ok && z != o.Zone {
			return 0, false
		}
		for i, f := range o.Card.Faces {
			if same(f.Name, n.Card) || same(o.Card.Faces[0].Name, n.Card) && i == 0 {
				return i, true
			}
		}
		return 0, o.Face() != nil && same(o.Face().Name, n.Card)
	}
	how := strings.ToLower(n.How)
	key := strings.FieldsFunc(how+" ", func(r rune) bool { return r == ',' || r == ' ' })
	ab := strings.ToLower(strings.ReplaceAll(n.Ability, "\u2212", "-"))
	for i, o := range d.Options {
		if !isAct(o.Kind) {
			continue
		}
		face, ok := called(o.Obj)
		if !ok {
			continue
		}
		l := strings.ToLower(strings.Join([]string{o.Label, o.Mode, o.Keyword, o.Kind}, " "))
		sc := 0
		switch n.Do {
		case "play_land":
			if o.Kind != "play_land" {
				continue
			}
			if face > 0 {
				if strings.Contains(l, front(n.Card)) || o.Mode != "" {
					sc += 50
				}
			} else if o.Mode != "" {
				sc -= 100
			}
		case "cast":
			if !strings.HasPrefix(o.Kind, "cast") && o.Kind != "aftermath" {
				continue
			}
			obj := e.G.Obj(o.Obj)
			if face > 0 {
				if strings.Contains(l, front(n.Card)) || o.Mode != "" {
					sc += 50
				} else {
					sc -= 200
				}
			}
			k := ""
			if len(key) > 0 {
				k = key[0]
			}
			switch k {
			case "", "delve", "convoke", "both", "adventure":
				if o.Mode != "" && face == 0 && obj.Zone == state.ZHand {
					sc -= 150
				}
			case "kicked":
				if strings.Contains(l, "kick") {
					sc += 50
				}
			case "face":
				if strings.Contains(l, "morph") || strings.Contains(l, "face") || strings.Contains(l, "disguise") {
					sc += 50
				} else {
					sc -= 150
				}
			default:
				if strings.Contains(l, k) || (k == "without" || k == "exile") && strings.Contains(l, "alternative") {
					sc += 80
				} else if o.Mode != "" {
					sc += 10
				} else {
					sc -= 150
				}
			}
		case "activate":
			if o.Kind != "ability" && o.Kind != "activate" && o.Kind != "suspend" && o.Kind != "foretell" && o.Kind != "plot" && o.Kind != "loyalty" {
				if o.Mode == "offspring" && strings.Contains(ab, "suspend") { // its adapter's word for the suspend action
					o.Mode, o.Kind = "suspend", "suspend"
				}
				if strings.HasPrefix(o.Kind, "cast") && (o.Mode == "" || !strings.Contains(ab, o.Mode)) || o.Kind == "play_land" {
					continue
				}
			}
			t := strings.ReplaceAll(strings.ToLower(o.Label+" "+o.Cost+" "+o.Keyword), "\u2212", "-")
			if ab != "" {
				if strings.Contains(t, ab) {
					sc += 100
				}
				for _, w := range strings.FieldsFunc(ab, func(r rune) bool { return !(r >= 'a' && r <= 'z' || r >= '0' && r <= '9') }) {
					if len(w) > 3 && strings.Contains(t, w) {
						sc += 6
					}
				}
				if c, _, ok := strings.Cut(ab, ":"); ok && len(c) < 5 && o.Loyalty != nil && fmt.Sprintf("%+d", o.Loyalty.Delta) == c {
					sc += 60
				}
			}
			if strings.HasPrefix(ab, "remove") && strings.HasPrefix(o.Cost, "SubCounter") || strings.HasPrefix(ab, "sacrifice") && strings.HasPrefix(o.Cost, "Sac<") {
				sc += 60
			}
			if strings.Contains(t, "for mana") {
				sc -= 30
			}
			sc -= i / 8
		case "turn_up":
			if !strings.Contains(l, "face up") && !strings.Contains(l, "unmorph") && !strings.Contains(l, "turn") {
				continue
			}
		}
		put(i, sc, nil)
	}
	return
}
func isAct(k string) bool { return k != "pass" && k != "concede" }

func (s *script) submit(e *eng, picks []int) error {
	d := e.Pending()
	return e.Submit(decision.Intent{Seq: d.Seq, Player: d.Player, Choices: picks})
}

// tap activates one more mana source; colour by what the cost still misses.
func (s *script) tap(e *eng, cost string, not state.ObjID, creatures bool) bool {
	d := e.Pending()
	if d.Kind != decision.KPriority {
		return false
	}
	p := d.Player
	pool := fmt.Sprint(e.G.Players[p].Pool)
	_ = pool
	need := ""
	have := poolOf(e, p)
	for _, c := range "WUBRG" {
		if strings.Count(cost, string(c)) > have[string(c)] {
			need += string(c)
		}
	}
	pick, bs := -1, -1000
	for _, o := range d.Options {
		if o.Kind != "activate" || !strings.Contains(o.Label, "for mana") || o.Obj == not {
			continue
		}
		ty := strings.Join(e.G.Obj(o.Obj).Face().Types, " ")
		if !creatures && !strings.Contains(ty, "Land") {
			continue
		}
		sc := 0
		if strings.Contains(ty, "Land") {
			sc += 10
		}
		for i, b := range []string{"Plains", "Island", "Swamp", "Mountain", "Forest"} {
			if strings.Contains(ty, b) && strings.ContainsRune(need, rune("WUBRG"[i])) {
				sc += 20
			}
		}
		if sc > bs {
			pick, bs = o.Index, sc
		}
	}
	if pick < 0 || s.submit(e, []int{pick}) != nil {
		return false
	}
	dbg := os.Getenv("TAPS") != ""
	if dbg {
		fmt.Fprintf(os.Stderr, "   tap %s need %q pool %q\n", d.Options[pick].Label, need, ourPool(e, p))
	}
	for k := 0; k < 8 && e.Pending() != nil && e.Pending().Kind != decision.KPriority; k++ {
		q := e.Pending()
		var c []int
		for _, o := range q.Options {
			sym := o.ManaSymbol + o.Counter + strings.TrimPrefix(o.Label, "Add ")
			if len(c) < q.Min && need != "" && strings.ContainsAny(sym, need) {
				c = append(c, o.Index)
			}
		}
		for _, o := range q.Options {
			if len(c) < q.Min && need != "" && strings.Contains(strings.ToLower(o.Label), "any color") {
				c = append(c, o.Index)
			}
		}
		for i := 0; len(c) < q.Min && i < len(q.Options); i++ {
			if len(c) == 0 || c[0] != i {
				c = append(c, i)
			}
		}
		if dbg {
			for _, o := range q.Options {
				fmt.Fprintf(os.Stderr, "       %q | %s | sym %s ctr %s %v\n", o.Label, o.Kind, o.ManaSymbol, o.Counter, c)
			}
		}
		if s.submit(e, c) != nil {
			return false
		}
	}
	if dbg && e.Pending() != nil {
		for _, o := range e.Pending().Options {
			fmt.Fprintf(os.Stderr, "       now %s/%s/%s", o.Kind, o.Mode, o.Label)
		}
		fmt.Fprintln(os.Stderr, "")
	}
	return e.Pending() != nil
}
func poolOf(e *eng, p state.PlayerID) map[string]int {
	m := map[string]int{}
	for _, c := range ourPool(e, p) {
		m[string(c)]++
	}
	return m
}

func (s *script) act() []int {
	e := s.e
	d := e.Pending()
	g := e.G
	pass := func() []int {
		for _, o := range d.Options {
			if o.Kind == "pass" {
				return []int{o.Index}
			}
		}
		return nil
	}
	if k := len(g.Stack); k > 0 && s.now.Seat == int(d.Player) && s.says("pay") && s.says(": yes") { // mana for a trigger that asks to be paid
		if o := g.Obj(g.Stack[k-1]); o.Ability != nil && o.Controller == d.Player && ourPool(e, d.Player) == "" {
			c := e.Clone()
			if s.tap(c, "", 0, false) {
				s.e = c
				return s.act()
			}
		}
	}
	for len(s.todo) > 0 {
		n := s.todo[0]
		timely := len(g.Stack) == 0
		if n.Response != "" {
			timely = false
			if k := len(g.Stack); k > 0 {
				o := g.Obj(g.Stack[k-1])
				timely = same(s.nm(o.ID), strings.TrimPrefix(n.Response, "trigger:")) && strings.HasPrefix(n.Response, "trigger:") == (o.Ability != nil)
			}
		}
		if n.Seat != int(d.Player) || !timely || !s.due(n) || n.Do == "attack" || n.Do == "block" {
			return pass()
		}
		s.now = n
		cost := ""
		for i := range g.Objs {
			if o := &g.Objs[i]; o.Card != nil {
				for _, f := range o.Card.Faces {
					if same(f.Name, n.Card) {
						cost = f.ManaCost
					}
				}
			}
		}
		if n.Do == "activate" {
			cost = strings.ToUpper(strings.Split(n.Ability, ":")[0])
		}
		var bestE *eng
		best, score := -1, -1000
		try := func(creatures bool) {
			c := e.Clone()
			var skip state.ObjID
			for k := 0; k < 60; k++ {
				i, _, sc := s.wanted(c, n)
				if i >= 0 && n.Do == "activate" && strings.Contains(c.Pending().Options[i].Label, "for mana") {
					skip = c.Pending().Options[i].Obj
					g := 0
					fmt.Sscanf(n.Ability, "{%d}", &g)
					if len(ourPool(c, c.Pending().Player)) < g {
						i = -1
					}
				}
				all := n.X > 0 || strings.Contains(n.How, "kicked")
				if i >= 0 && (sc > score || all && sc >= score) {
					best, score, bestE = i, sc, c.Clone()
				}
				if n.Do == "play_land" || score >= 0 && !all && (n.Ability == "" || score > 0) {
					break
				}
				if !s.tap(c, cost, skip, creatures) {
					break
				}
			}
		}
		try(false)
		if score < 0 || n.X > 0 || n.Ability != "" && score < 6 {
			try(true)
		}
		if score > -120 && best >= 0 {
			if n.Refused {
				s.notes = append(s.notes, "allowed: "+n.Card)
			}
			s.e = bestE
			if trace {
				fmt.Fprintf(os.Stderr, "[t%d %s] %s -> %s (%d) of %d options\n", g.Turn, g.Step, n.Card, s.e.Pending().Options[best].Label, score, len(s.e.Pending().Options))
				for _, o := range s.e.Pending().Options {
					if strings.Contains(strings.ToLower(o.Label), strings.ToLower(strings.Split(n.Card, ",")[0])) {
						fmt.Fprintf(os.Stderr, "      offered %s | kind %s mode %s cost %s\n", o.Label, o.Kind, o.Mode, o.Cost)
					}
				}
			}
			s.begin()
			return []int{best}
		}
		if n.Do == "cast" { // paid while casting: some mana makes a trigger
			if trace {
				fmt.Fprintf(os.Stderr, "payment actions %d, potential casts %v known %v\n", len(e.EnsurePaymentActions()), d.PotentialCasts, d.PotentialCastsKnown)
			}
			for _, a := range e.EnsurePaymentActions() {
				if o := e.G.Obj(a.Cast.Object); o != nil && same(s.nm(o.ID), n.Card) && len(a.Plans) > 0 && !n.Refused {
					s.begin()
					s.pay = &decision.PaymentSelection{ActionID: a.ID, Plan: a.Plans[0]}
					return nil
				}
			}
		}
		if n.Refused {
			s.todo = s.todo[1:]
			continue
		}
		t := fmt.Sprintf("not offered: %s %s (score %d)", n.Do, n.Card, score)
		if len(s.notes) == 0 || s.notes[len(s.notes)-1] != t {
			s.notes = append(s.notes, t)
			if trace {
				fmt.Fprintln(os.Stderr, t)
				for _, o := range d.Options {
					fmt.Fprintf(os.Stderr, "      %s | kind %s mode %s\n", o.Label, o.Kind, o.Mode)
				}
			}
		}
		return pass()
	}
	return pass()
}

func uniq(a []int, i int) bool {
	for _, x := range a {
		if x == i {
			return false
		}
	}
	return true
}

func (s *script) answer(d *decision.Decision) []int {
	names := make([]string, len(d.Options))
	kinds := map[string][]int{}
	for i, o := range d.Options {
		if o.Obj != 0 {
			names[i] = s.nm(o.Obj)
		} else if o.Kind == "player" || o.Kind == "opp_pick" {
			for _, w := range []string{"at", "to", "targets", "chooses", "choose", "pays"} {
				if s.says(fmt.Sprintf("%s seat %d", w, o.Player)) {
					names[i] = fmt.Sprintf("seat %d", o.Player)
				}
			}
		} else {
			names[i] = o.Label
			if o.Kind == "type" {
				names[i] = s.e.g.OurTypeWord(i)
			}
		}
		kinds[o.Kind] = append(kinds[o.Kind], i)
	}
	prompt := strings.ToLower(d.Prompt)
	max := d.Max
	if max > len(d.Options) && !d.Repeatable {
		max = len(d.Options)
	}
	fill := func(p []int) []int {
		for i := range d.Options {
			if len(p) < d.Min && uniq(p, i) {
				p = append(p, i)
			}
		}
		return p
	}
	if x := kinds["x"]; len(x) > 0 {
		for _, i := range x {
			if d.Options[i].Amount == s.now.X || strings.TrimSpace(strings.TrimPrefix(d.Options[i].Label, "X=")) == strconv.Itoa(s.now.X) || strings.HasSuffix(d.Options[i].Label, " "+strconv.Itoa(s.now.X)) || d.Options[i].Label == strconv.Itoa(s.now.X) {
				return []int{i}
			}
		}
	}
	first := func(ks ...string) (int, bool) {
		for _, k := range ks {
			if l := kinds[k]; len(l) > 0 {
				return l[0], true
			}
		}
		return 0, false
	}
	yes, hasYes := first("yes", "suspend_cast_yes", "trigger_cost_pay", "unless_pay", "ward_mana", "pay_generic", "pay_life", "echo_pay", "cumulative_pay", "apply")
	no, hasNo := first("no", "suspend_cast_no", "trigger_cost_decline", "decline", "unless_decline", "keep", "done", "cumulative_sac")
	if len(d.Options) == 2 && !(hasYes && hasNo) {
		if l := strings.ToLower(d.Options[1].Label); strings.HasPrefix(l, "don't") || strings.HasPrefix(l, "decline") || strings.HasPrefix(l, "no") && len(l) < 4 {
			yes, no, hasYes, hasNo = 0, 1, true, true
		}
	}
	if len(d.Options) > 0 && d.Options[0].Kind == "convoke" { // two options a creature
		if !strings.Contains(strings.ToLower(s.now.How), "convoke") {
			return nil
		}
		cost, got := s.e.G.Obj(d.Source).Face().ManaCost, map[state.ObjID]bool{}
		coloured := strings.Count(cost, "W") + strings.Count(cost, "U") + strings.Count(cost, "B") + strings.Count(cost, "R") + strings.Count(cost, "G")
		var out []int
		for i, o := range d.Options { // its colour comes first, then generic
			if coloured > 0 && !got[o.Obj] && len(out) < max {
				out, got[o.Obj] = append(out, i), true
				coloured--
			}
		}
		for i, o := range d.Options {
			if !got[o.Obj] && len(out) < max && (i+1 == len(d.Options) || d.Options[i+1].Obj != o.Obj) {
				out, got[o.Obj] = append(out, i), true
			}
		}
		return out
	}
	if len(d.Options) > 0 && strings.HasPrefix(d.Options[0].Kind, "convoke") { // one way per creature, colours first
		if !strings.Contains(strings.ToLower(s.now.How), "convoke") {
			return nil
		}
		cost := s.e.G.Obj(d.Source).Face().ManaCost
		need := map[string]int{}
		for _, c := range "WUBRG" {
			need[string(c)] = strings.Count(cost, string(c))
		}
		got := map[state.ObjID]bool{}
		var out []int
		for i, o := range d.Options {
			c := strings.TrimPrefix(o.Kind, "convoke_")
			if !got[o.Obj] && need[c] > 0 {
				need[c]--
				got[o.Obj] = true
				out = append(out, i)
			}
		}
		for i, o := range d.Options {
			if !got[o.Obj] && o.Kind == "convoke_generic" && len(out) < max {
				got[o.Obj] = true
				out = append(out, i)
			}
		}
		return out
	}
	if len(kinds["multikick"]) > 0 {
		n := 0
		if h := strings.ToLower(s.now.How); strings.Contains(h, "twice") {
			n = 2
		} else if strings.Contains(h, "kick") {
			n = 1
		}
		return []int{min(n, len(d.Options)-1)}
	}
	if (strings.Contains(prompt, "delve") || len(d.Options) > 0 && (strings.Contains(d.Options[0].Kind, "delve") || d.Options[0].Kind == "exile" && d.Min == 0)) && (strings.Contains(strings.ToLower(s.now.How), "delve") || s.says("exile seven")) {
		var out []int
		for i := 0; i < max; i++ {
			out = append(out, i)
		}
		return out
	}
	if d.Kind == decision.KArrange && d.Min == 0 { // picks stay on top
		var out []int
		for i, n := range names {
			away := false
			for _, w := range s.words() {
				w = strings.ToLower(w)
				away = away || strings.Contains(w, front(n)) && (strings.Contains(w, "graveyard") || strings.Contains(w, "bottom"))
			}
			if !away && len(out) < max {
				out = append(out, i)
			}
		}
		return out
	}
	if d.Kind == decision.KCommanderZone && len(d.Options) == 2 {
		if s.says("keep it in hand") {
			return []int{len(d.Options) - 1}
		}
		return []int{0}
	}
	if hasYes && hasNo && len(d.Options) <= 3 {
		l := prompt + " " + strings.ToLower(d.Options[yes].Label)
		pay := strings.Contains(l, "pay") || strings.Contains(l, "unless") || d.Options[yes].Kind == "unless_pay"
		how := strings.ToLower(s.now.How)
		ok := true
		switch {
		case strings.Contains(l, "kick"):
			ok = strings.Contains(how, "kick")
		case s.says("never"):
			ok = false
		case pay:
			ok = s.says(": yes") && !(s.says("pay") && s.says(": no"))
		case s.says(": yes"):
		default:
			ok = !(s.says(": no") && !s.says("pay"))
		}
		if ok {
			return []int{yes}
		}
		return []int{no}
	}
	var pick []int
	if len(s.targets) == 0 && s.says("same target") {
		s.targets = append([]string{}, s.now.Targets...)
	}
	var left []string
	for _, t := range s.targets {
		r, ok := s.find(t)
		hit := false
		if ok && len(pick) < max {
			for i, o := range d.Options {
				if uniq(pick, i) && !hit && (r.obj != 0 && o.Obj == r.obj || r.obj == 0 && o.Obj == 0 && int(o.Player) == r.player && (o.Kind == "player" || o.Kind == "opp_pick" || d.Kind == decision.KTarget)) {
					pick, hit = append(pick, i), true
				}
			}
		}
		if !hit {
			left = append(left, t)
		}
	}
	s.targets = left
	if len(pick) < max {
		if len(pick) == 0 || d.Kind == decision.KTarget {
			for _, i := range s.ranked(names, max) {
				if len(pick) < max && uniq(pick, i) {
					pick = append(pick, i)
				}
			}
		}
	}
	if len(pick) == 0 { // colours, modes and other words
		best, bs := []int{}, 0
		ws := []string{}
		for _, w := range append(append([]string{}, s.now.Choices...), s.now.How) {
			for _, x := range strings.FieldsFunc(strings.ToLower(w), func(r rune) bool { return !(r >= 'a' && r <= 'z' || r >= '0' && r <= '9') }) {
				if len(x) > 2 {
					ws = append(ws, x)
				}
			}
		}
		for i, o := range d.Options {
			if o.Kind == "type" {
				o.Label = names[i]
			}
			l, n := strings.ToLower(o.Label+" "+o.Mode+" "+map[string]string{"W": "white", "U": "blue", "B": "black", "R": "red", "G": "green"}[o.ManaSymbol+o.Counter]), 0
			for _, w := range ws {
				if strings.Contains(l, w) {
					n++
				}
			}
			if n > bs {
				best, bs = []int{i}, n
			}
		}
		if strings.ToLower(s.now.How) == "both modes" && d.Kind == decision.KModes {
			for i := range d.Options {
				if len(pick) < max {
					pick = append(pick, i)
				}
			}
		} else if max > 0 {
			pick = best
		}
	}
	if len(pick) == 0 && d.Min == 0 && max > 0 && !s.says(": no") {
		if strings.HasPrefix(prompt, "draw up to") || strings.HasPrefix(prompt, "draw ") {
			for i := 0; i < max; i++ {
				pick = append(pick, i)
			}
			return pick
		}
		if len(d.Options) == 1 && (strings.HasPrefix(prompt, "play a card") || strings.HasPrefix(d.Options[0].Label, "Play ")) {
			return []int{0}
		}
		if len(d.Options) == max && d.Options[0].Kind == "card" && s.says("draw") {
			for i := 0; i < max; i++ {
				pick = append(pick, i)
			}
			return pick
		}
	}
	if _, ok := kinds["search"]; len(pick) == 0 && (d.Min == 0 || ok) && max > 0 {
		if len(s.now.Targets) == 0 && d.Kind == decision.KTarget && !s.says(": no") {
			pick = []int{0}
		}
		if _, ok := kinds["search"]; (ok || strings.Contains(prompt, "search") || strings.Contains(prompt, "library") || strings.Contains(prompt, "look")) && !s.says(": no") {
			pick = []int{0}
			for i, n := range names {
				for _, t := range s.todo {
					if same(t.Card, n) && n != "" {
						pick = []int{i}
					}
				}
			}
		}
	}
	if d.Kind == decision.KTriggerOrder || d.Kind == decision.KArrange && d.Min == len(d.Options) {
		for i := range d.Options {
			if uniq(pick, i) {
				pick = append(pick, i)
			}
		}
	}
	return fill(pick)
}

func (s *script) attack(d *decision.Decision) []int {
	if len(s.todo) > 0 && s.todo[0].Do == "attack" && s.todo[0].Seat == int(d.Player) && s.due(s.todo[0]) {
		s.begin()
		var out []int
		used := map[state.ObjID]bool{}
		for _, a := range s.now.Attackers {
			to, _ := s.find(a.Defender)
			hit := false
			for i, o := range d.Options {
				if hit || used[o.Obj] {
					continue
				}
				if n, ok := strings.CutPrefix(a.ID, "name:"); ok {
					if !same(s.nm(o.Obj), n) {
						continue
					}
				} else if r, ok := s.find(a.ID); !ok || r.obj != o.Obj {
					continue
				}
				if to.obj != 0 {
					if o.Battle != to.obj && !strings.Contains(o.Label, s.nm(to.obj)) {
						continue
					}
				} else if int(o.Player) != to.player || o.Battle != 0 {
					continue
				}
				out, hit, used[o.Obj] = append(out, i), true, true
			}
			if !hit {
				s.notes = append(s.notes, "no attacker "+a.ID)
			}
		}
		return out
	}
	var out []int
	used := map[state.ObjID]bool{}
	for i, o := range d.Options {
		if (o.AttackMust || o.Required) && !used[o.Obj] {
			used[o.Obj] = true
			out = append(out, i)
		}
	}
	return out
}
func (s *script) block(d *decision.Decision) []int {
	var out []int
	for at, n := range s.todo {
		if n.Do == "block" && n.Seat == int(d.Player) && s.due(n) {
			for _, b := range n.Blocks {
				w, _ := s.find(b.Blocker)
				a, _ := s.find(b.Attacker)
				hit := false
				for i, o := range d.Options {
					if o.Obj == w.obj && o.Attacker == a.obj {
						out, hit = append(out, i), true
					}
				}
				if !hit && !n.Refused {
					s.notes = append(s.notes, "block not offered")
				}
			}
			s.todo = append(append([]step{}, s.todo[:at]...), s.todo[at+1:]...)
			break
		}
	}
	return out
}

func (s *script) own(d *decision.Decision) bool {
	if s.bot == nil {
		return false
	}
	if len(s.s.Script) == 0 || int(d.Player) == s.s.Me || d.Kind == decision.KBlockers {
		return true
	}
	return d.Kind != decision.KPriority && d.Kind != decision.KAttackers && !(d.Source != 0 && s.played[front(s.nm(d.Source))]) && !s.busy
}

func (s *script) play(limit time.Time) string {
	for n := 0; n < 20000; n++ {
		e := s.e
		d := e.Pending()
		if w := e.g.StallReason(); w != "" {
			return "stopped by itself: " + w
		}
		if e.G.Over || d == nil {
			return "over"
		}
		s.look(d)
		if trace && n < 3 {
			var l []string
			for _, o := range d.Options {
				l = append(l, o.Kind+"/"+o.Label)
			}
			fmt.Fprintf(os.Stderr, "Q%d turn %d %v seat %d %s %v %v\n", n, e.G.Turn, e.G.Step, d.Player, d.Kind, l, e.g.OurNative())
		}
		if os.Getenv("LOG") != "" {
			for ; s.logged < len(e.L.Events); s.logged++ {
				x := e.L.Events[s.logged]; fmt.Fprintf(os.Stderr, "    EV %v p%d %s %v>%v n%d %s %s\n", x.Kind, x.Player, s.nm(x.Obj), x.From, x.To, x.Amount, x.Counter, x.Text)
			}
		}
		if s.ending {
			s.end = e
			return ""
		}
		if time.Now().After(limit) {
			return "time limit"
		}
		if e.G.Turn > s.start+24 {
			return "too late"
		}
		var err error
		if s.own(d) {
			err = s.bot.answer(e, d.Player)
			if trace && e.L != nil {
				fmt.Fprintf(os.Stderr, "  BOT %d %s %q: %s\n", d.Player, d.Kind, d.Prompt, s.bot.said)
			}
		} else {
			var c []int
			switch d.Kind {
			case decision.KPriority:
				s.busy = false
				c = s.act()
				e = s.e
				if len(c) > 0 && e.Pending().Options[c[0]].Kind != "pass" {
					s.busy = true
				}
			case decision.KAttackers:
				c = s.attack(d)
			case decision.KBlockers:
				c = s.block(d)
			default:
				c = s.answer(d)
				if trace {
					var l []string
					for i, o := range d.Options {
						if i < 14 {
							l = append(l, fmt.Sprintf("%s/%s/%v", o.Kind, o.Label, s.nm(o.Obj)))
						}
					}
					fmt.Fprintf(os.Stderr, "     seat %d %s src %s %q %d..%d %v\n        -> %v\n", d.Player, d.Kind, s.nm(d.Source), d.Prompt, d.Min, d.Max, l, c)
				}
			}
			if s.pay != nil {
				err = e.Submit(decision.Intent{Seq: d.Seq, Player: d.Player, Payment: s.pay})
				s.pay = nil
			} else {
				err = s.submit(e, c)
			}
			if err != nil {
				s.notes = append(s.notes, fmt.Sprintf("refused answer %v to %s %q: %v", c, d.Kind, d.Prompt, err))
				var f []int
				for i := 0; i < d.Min && i < len(d.Options); i++ {
					f = append(f, i)
				}
				err = s.submit(e, f)
			}
		}
		if err != nil {
			return "error " + err.Error()
		}
	}
	return "too many questions"
}

func (s *script) board(seed int, secs float64) map[string]any {
	e := s.e
	snap := func(z state.Zone, p int) []string {
		o := []string{}
		for _, id := range e.G.Zone(z, state.PlayerID(p)) {
			o = append(o, s.nm(id))
		}
		return o
	}
	var seats []map[string]any
	for i := range e.G.Players {
		p := &e.G.Players[i]
		field := []map[string]any{}
		for _, id := range e.G.Zone(state.ZBattlefield, state.PlayerID(i)) {
			o := e.G.Obj(id)
			if o.PhasedOut {
				continue
			}
			creature := false
			for _, t := range e.g.OurTypes(id) {
				creature = creature || t == "Creature"
			}
			var cs []string
			for _, c := range o.Counters {
				if c.N != 0 {
					cs = append(cs, fmt.Sprintf("%s x %d", c.Kind, c.N))
				}
			}
			m := map[string]any{"name": s.nm(id), "counters": "[" + strings.Join(cs, ", ") + "]", "token": o.IsToken, "tapped": o.Tapped, "creature": creature, "power": 0, "toughness": 0}
			if creature {
				m["power"], m["toughness"] = e.Power(id), e.Toughness(id)
			}
			field = append(field, m)
		}
		ex := []string{}
		for q := range e.G.Players {
			for _, id := range e.G.Zone(state.ZExile, state.PlayerID(q)) {
				if o := e.G.Obj(id); int(o.Owner) == i && !s.spare[id] {
					ex = append(ex, s.nm(id))
				}
			}
		}
		seats = append(seats, map[string]any{"in_game": !p.Lost && !(e.G.Over && int(e.G.Winner) != i), "life": p.Life, "castable": s.castable(i), "hand": snap(state.ZHand, i), "library": snap(state.ZLibrary, i), "graveyard": snap(state.ZGraveyard, i), "exile": ex, "command": snap(state.ZCommand, i), "battlefield": field})
	}
	return map[string]any{"id": s.s.ID, "seed": seed, "active": e.G.Active, "seconds": secs, "seats": seats}
}

// castable: what the seat could cast now, tapping whatever it has.
func (s *script) castable(p int) []string {
	out := []string{}
	if s.e.G.Over || s.e.G.Players[p].Lost {
		return out
	}
	c := s.e.Clone()
	for k := 0; k < 4 && c.Pending() != nil && int(c.Pending().Player) != p; k++ {
		if c.Pending().Kind != decision.KPriority || s.submit(c, []int{passOf(c.Pending())}) != nil {
			return out
		}
	}
	if trace && p == 0 { // DBGC
		if d := c.Pending(); d == nil {
			fmt.Fprintln(os.Stderr, "castable: no question", c.g.StallReason())
		} else {
			var l []string
			for _, o := range d.Options {
				l = append(l, o.Kind+"/"+o.Label)
			}
			fmt.Fprintf(os.Stderr, "castable: seat %d %s step %v %v\n", d.Player, d.Kind, c.G.Step, l)
		}
	}
	if d := c.Pending(); d == nil || d.Kind != decision.KPriority || int(d.Player) != p {
		return out
	}
	seen := map[string]bool{}
	note := func(x *eng) {
		for _, o := range x.Pending().Options {
			if strings.HasPrefix(o.Kind, "cast") {
				seen[s.nm(o.Obj)] = true
			}
		}
		for _, a := range x.EnsurePaymentActions() {
			if len(a.Plans) > 0 {
				seen[s.nm(a.Cast.Object)] = true
			}
		}
	}
	costs := map[string]bool{"": true}
	for _, z := range []state.Zone{state.ZHand, state.ZCommand, state.ZGraveyard, state.ZExile} {
		for q := range c.G.Players {
			for _, id := range c.G.Zone(z, state.PlayerID(q)) {
				if f := c.G.Obj(id).Face(); f != nil {
					costs[f.ManaCost] = true
				}
			}
		}
	}
	for m := range costs {
		x := c.Clone()
		note(x)
		for k := 0; k < 60 && s.tap(x, m, 0, true) && x.Pending().Kind == decision.KPriority; k++ {
			note(x)
		}
	}
	for n := range seen {
		out = append(out, n)
	}
	sort.Strings(out)
	return out
}
func passOf(d *decision.Decision) int {
	for _, o := range d.Options {
		if o.Kind == "pass" {
			return o.Index
		}
	}
	return 0
}

func main() {
	reg, err := testutil.OpenCorpusRegistry(".cards")
	if err != nil {
		panic(err)
	}
	if os.Getenv("AUTOPAY") != "" {
		surface = dirac.SurfaceAutopay
	}
	raw, _ := os.ReadFile(os.Args[1])
	var all []position
	if err := json.Unmarshal(raw, &all); err != nil {
		panic(err)
	}
	policy, seeds, part, of, only := "", 1, 0, 1, ""
	if os.Args[2] == "ai" {
		if os.Getenv("AUTOPAY") != "" { // what its own four-seat runner gives this player
			surface = dirac.SurfaceAutopay
		}
		policy = os.Args[3]
		seeds, _ = strconv.Atoi(os.Args[4])
		part, _ = strconv.Atoi(os.Args[5])
		of, _ = strconv.Atoi(os.Args[6])
		if len(os.Args) > 7 {
			only = os.Args[7]
		}
	} else if len(os.Args) > 3 {
		only = os.Args[3]
	}
	trace = only != ""
	for i := range all {
		s := &all[i]
		if i%of != part || only != "" && s.ID != only {
			continue
		}
		for seed := 1; seed <= seeds; seed++ {
			done := make(chan string, 1)
			go func() {
				defer func() {
					if r := recover(); r != nil {
						if os.Getenv("STACK") != "" {
							debug.PrintStack()
						}
						done <- fmt.Sprintf("ERROR\t%s\tpanic %v", s.ID, r)
					}
				}()
				e, ids, err := load(reg, s, uint64(seed))
				if err != nil {
					done <- fmt.Sprintf("ERROR\t%s\t%v", s.ID, err)
					return
				}
				k := &script{e: e, s: s, ids: ids, todo: append([]step{}, s.Script...), used: map[string]int{}, start: e.G.Turn, played: map[string]bool{}, seen: map[state.ObjID]bool{}}
				for _, t := range s.Script {
					k.last = max(k.last, t.Turn)
					k.attacks = k.attacks || t.Do == "attack"
				}
				k.spare = map[state.ObjID]bool{}
				for q := range e.G.Players {
					real := append([]string{}, s.Players[q].Exile...)
				next:
					for _, id := range e.G.Zone(state.ZExile, state.PlayerID(q)) {
						for j, n := range real {
							if same(n, k.nm(id)) {
								real[j] = ""
								continue next
							}
						}
						k.spare[id] = true
					}
				}
				for q := range e.G.Players {
					for _, id := range e.G.Zone(state.ZBattlefield, state.PlayerID(q)) {
						k.seen[id] = true
					}
				}
				if policy != "" {
					k.bot = newOwn(reg, e, policy, uint64(seed))
				}
				t0 := cpu()
				why := k.play(time.Now().Add(60 * time.Second))
				secs := cpu() - t0
				if strings.HasPrefix(why, "stopped by itself") {
					done <- fmt.Sprintf("ERROR\t%s\tnot loadable: its rules %s", s.ID, why)
					return
				}
				if why != "" {
					k.notes = append(k.notes, "ended before the check: "+why)
				}
				for _, t := range k.todo {
					k.notes = append(k.notes, "not played: "+t.Do+" "+t.Card)
				}
				b, _ := json.Marshal(k.board(seed, secs))
				out := fmt.Sprintf("TOKENS\t%s\t%d\t%s\nBOARD\t%s", s.ID, seed, strings.Join(k.made, ","), b)
				for _, n := range k.notes {
					out += fmt.Sprintf("\nNOTE\t%s\t%d\t%s", s.ID, seed, strings.ReplaceAll(n, "\n", " "))
				}
				done <- out
			}()
			select {
			case o := <-done:
				fmt.Println(o)
			case <-time.After(90 * time.Second):
				fmt.Printf("ERROR\t%s\tno answer in 90 s\n", s.ID)
			}
		}
	}
}
