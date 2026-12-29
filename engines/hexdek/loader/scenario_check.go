package tournament

import (
	"cmp"
	"fmt"
	"os"
	"slices"
	"strconv"
	"strings"

	"github.com/hexdek/hexdek/internal/gameast"
	"github.com/hexdek/hexdek/internal/gameengine"
)

// ScenarioAction is one step of a rules scenario's script.
type ScenarioAction struct {
	Do           string   `json:"do"`
	Seat         int      `json:"seat"`
	Card         string   `json:"card"`
	Targets      []string `json:"targets"`
	X            int      `json:"x"`
	How          string   `json:"how"`
	InResponseTo string   `json:"in_response_to"`
	Ability      string   `json:"ability"`
	Choices      []string `json:"choices"`
	Turn         int      `json:"turn"` // turns after the one the position starts in
	Step         string   `json:"step"`
	Attackers    []struct {
		ID       string `json:"id"`
		Defender string `json:"defender"`
	} `json:"attackers"`
	Blocks []struct {
		Blocker  string `json:"blocker"`
		Attacker string `json:"attacker"`
	} `json:"blocks"`
}

// ScenarioFact is one statement about the board that has to hold.
type ScenarioFact struct {
	Fact    string           `json:"fact"`
	Seat    int              `json:"seat"`
	Seats   []int            `json:"seats"`
	Card    string           `json:"card"`
	Kind    string           `json:"kind"`
	Is      any              `json:"is"`
	AtLeast *float64         `json:"at_least"`
	AtMost  *float64         `json:"at_most"`
	AnyOf   [][]ScenarioFact `json:"any_of"`
}

// scriptHat follows a scenario's script and otherwise does nothing it can
// decline. Choices the script does not name go to the hat it wraps.
type scriptHat struct {
	gameengine.Hat
	sc   *Scenario
	todo *[]ScenarioAction // shared by the four seats
	now  *ScenarioAction   // the action being taken
	gs   *gameengine.GameState
}

func (h *scriptHat) next(seat int, do string) *ScenarioAction {
	if len(*h.todo) == 0 || (*h.todo)[0].Do != do || (*h.todo)[0].Seat != seat || h.gs.Turn != h.sc.Turn+(*h.todo)[0].Turn {
		return nil
	}
	return &(*h.todo)[0]
}

func (h *scriptHat) take(a *ScenarioAction) {
	act := *a
	h.now, *h.todo = &act, (*h.todo)[1:]
}

// do takes a cast or activate step itself, through the engine's own CastSpell and ActivateAbility, with the
// script's targets. It is used when HexDek's player wasn't offered the step: its lists of castable spells and
// of abilities are the player's own choice, not the rules'.
// The step counts as taken only if the engine accepted it.
func (h *scriptHat) do(a *ScenarioAction) bool {
	gs, seat := h.gs, a.Seat
	s := gs.Seats[seat]
	act := *a
	h.now = &act
	defer func() { h.now = nil }()
	targets := h.targets(a.Targets)
	// Untap what HexDek's player tapped for mana it hasn't spent, so a cost that taps a creature (crew) sees it untapped.
	gameengine.ReleaseSpeculativeMana(gs)
	ok := false
	switch a.Do {
	case "cast":
		for _, c := range s.Hand {
			if sameCard(c.DisplayName(), a.Card) {
				tapAllManaSources(gs, s)
				ok = gameengine.CastSpell(gs, seat, c, targets) == nil && !slices.Contains(s.Hand, c)
				break
			}
		}
		for _, c := range s.CommandZone {
			if !ok && sameCard(c.DisplayName(), a.Card) {
				tapAllManaSources(gs, s)
				ok = gameengine.CastCommanderFromCommandZone(gs, seat, engineName(s.CommanderNames, a.Card), gameengine.ManaCostOf(c)) == nil
				break
			}
		}
	case "activate":
		perm, idx := h.ability(seat, a)
		if strings.HasPrefix(strings.ToLower(a.Ability), "crew") { // crew is a keyword, not an activated ability in the card data
			perm = nil
			for _, p := range s.Battlefield {
				if perm == nil && p != nil && p.Card != nil && named(p, a.Card) {
					perm = p
				}
			}
		}
		if perm != nil && strings.HasPrefix(strings.ToLower(a.Ability), "crew") {
			var crew []*gameengine.Permanent // the creatures the choices name ("tap Llanowar Elves")
			for _, p := range s.Battlefield {
				for _, c := range a.Choices {
					if p != perm && !p.Tapped && p.IsCreature() && strings.Contains(strings.ToLower(c), strings.ToLower(p.Card.DisplayName())) && !slices.Contains(crew, p) {
						crew = append(crew, p)
					}
				}
			}
			ok = len(crew) > 0 && gameengine.CrewVehicle(gs, seat, perm, crew) == nil
		} else if perm != nil {
			tapAllManaSources(gs, s)
			ok = gameengine.ActivateAbility(gs, seat, perm, idx, targets) == nil
		}
	}
	if ok && len(*h.todo) > 0 && &(*h.todo)[0] == a {
		*h.todo = (*h.todo)[1:]
	}
	return ok
}

// ability finds the seat's permanent the step names and, of its activated abilities, the one whose text shares
// most words with the step's.
func (h *scriptHat) ability(seat int, a *ScenarioAction) (*gameengine.Permanent, int) {
	var best *gameengine.Permanent
	idx, most := -1, 0
	for _, p := range h.gs.Seats[seat].Battlefield {
		if p == nil || p.Card == nil || p.Card.AST == nil || !named(p, a.Card) {
			continue
		}
		for i, ab := range p.Card.AST.Abilities {
			if act, ok := ab.(*gameast.Activated); ok {
				if n := sharedWords(a.Ability, act.Raw); n > most || best == nil {
					best, idx, most = p, i, n
				}
			}
		}
	}
	if best == nil {
		// A per-card handler, or a predefined token (Clue, Food), owns an ability the card's text doesn't give.
		for _, p := range h.gs.Seats[seat].Battlefield {
			if p != nil && p.Card != nil && named(p, a.Card) &&
				(p.IsToken() || gameengine.HasActivatedHook != nil && gameengine.HasActivatedHook(p.Card.DisplayName())) {
				return p, 0
			}
		}
	}
	return best, idx
}

// named: the permanent is the card a step names. HexDek calls a predefined token "Clue Token".
func named(p *gameengine.Permanent, name string) bool {
	return sameCard(strings.TrimSuffix(p.Card.DisplayName(), " Token"), name)
}

// targets turns the script's targets into the engine's; nil when one of them isn't there to be named.
func (h *scriptHat) targets(wants []string) []gameengine.Target {
	var out []gameengine.Target
	for _, want := range wants {
		found := false
		if name, ok := strings.CutPrefix(want, "spell:"); ok {
			for i := len(h.gs.Stack) - 1; i >= 0 && !found; i-- {
				if it := h.gs.Stack[i]; it != nil && it.Card != nil && sameCard(it.Card.DisplayName(), name) {
					out, found = append(out, gameengine.Target{Kind: gameengine.TargetKindStackItem, Stack: it, Seat: -1}), true
				}
			}
		} else if n, err := strconv.Atoi(strings.TrimPrefix(want, "seat:")); err == nil && strings.HasPrefix(want, "seat:") {
			out, found = append(out, gameengine.Target{Kind: gameengine.TargetKindSeat, Seat: n}), true
		} else {
			for _, s := range h.gs.Seats {
				for _, p := range s.Battlefield {
					if t := (gameengine.Target{Kind: gameengine.TargetKindPermanent, Permanent: p, Seat: -1}); !found && h.matches(t, want) {
						out, found = append(out, t), true
					}
				}
			}
		}
		if !found {
			return nil
		}
	}
	return out
}

// driveRest takes, through do, the steps the active seat's player left untaken in the main phase just played.
func driveRest(gs *gameengine.GameState, sc *Scenario, todo *[]ScenarioAction, main2 bool) {
	for len(*todo) > 0 {
		a := &(*todo)[0]
		if a.Seat != gs.Active || a.InResponseTo != "" || gs.Turn != sc.Turn+a.Turn ||
			!(a.Step == "" || a.Step == "main1" || main2 && a.Step == "main2") || a.Do != "cast" && a.Do != "activate" {
			return
		}
		h, ok := gs.Seats[a.Seat].Hat.(*scriptHat)
		if !ok || !h.do(a) {
			return
		}
		drainStack(gs)
		gameengine.StateBasedActions(gs)
		if gs.CheckEnd() {
			return
		}
	}
}

func (h *scriptHat) ChooseLandToPlay(gs *gameengine.GameState, seat int, lands []*gameengine.Card) *gameengine.Card {
	return h.pick(seat, lands, "play_land")
}

func (h *scriptHat) ChooseCastFromHand(gs *gameengine.GameState, seat int, castable []*gameengine.Card) *gameengine.Card {
	return h.pick(seat, castable, "cast")
}

func (h *scriptHat) pick(seat int, cards []*gameengine.Card, do string) *gameengine.Card {
	a := h.next(seat, do)
	if a != nil && os.Getenv("OFFERS") != "" {
		for _, c := range cards {
			fmt.Fprintln(os.Stderr, "OFFER", do, c.DisplayName())
		}
	}
	if a == nil || a.InResponseTo != "" {
		return nil
	}
	for _, c := range cards {
		if sameCard(c.DisplayName(), a.Card) {
			h.take(a)
			return c
		}
	}
	return nil
}

func (h *scriptHat) ShouldCastCommander(gs *gameengine.GameState, seat int, name string, tax int) bool {
	if a := h.next(seat, "cast"); a != nil && sameCard(name, a.Card) {
		h.take(a)
		return true
	}
	return false
}

func (h *scriptHat) ChooseActivation(gs *gameengine.GameState, seat int, options []gameengine.Activation) *gameengine.Activation {
	a := h.next(seat, "activate")
	if a == nil {
		return nil
	}
	if os.Getenv("OFFERS") != "" {
		for _, o := range options {
			fmt.Fprintln(os.Stderr, "OFFER activate", o.Permanent.Card.DisplayName(), o.Ability)
		}
	}
	// Of a card's abilities, the one whose text shares most words with the script's.
	best, most := -1, -1
	for i, o := range options {
		if !sameCard(o.Permanent.Card.DisplayName(), a.Card) {
			continue
		}
		if n := sharedWords(a.Ability, o.Permanent.Card.AST.Abilities[o.Ability].(*gameast.Activated).Raw); n > most {
			best, most = i, n
		}
	}
	if best < 0 {
		return nil
	}
	h.take(a)
	return &options[best]
}

// isManaStep: the script taps or sacrifices the card for mana, by the words of the step or the ability they begin.
func isManaStep(gs *gameengine.GameState, a ScenarioAction) bool {
	if strings.HasPrefix(a.Ability, "{T}: Add") {
		return true
	}
	seat := gs.Seats[a.Seat]
	cards := slices.Concat(seat.Hand, seat.Library, seat.Graveyard)
	for _, p := range seat.Battlefield {
		cards = append(cards, p.Card)
	}
	for _, c := range cards {
		if c == nil || c.AST == nil || a.Ability == "" || !sameCard(c.DisplayName(), a.Card) {
			continue
		}
		for _, ab := range c.AST.Abilities {
			if act, ok := ab.(*gameast.Activated); ok && strings.HasPrefix(strings.ToLower(act.Raw), strings.ToLower(a.Ability)) {
				// HexDek's player taps for mana by itself; a mana ability with another cost (Ashnod's Altar) it never uses.
				cost, effect, _ := strings.Cut(strings.ToLower(act.Raw), ":")
				return strings.TrimSpace(cost) == "{t}" && strings.HasPrefix(strings.TrimSpace(effect), "add")
			}
		}
	}
	return false
}

func sharedWords(a, b string) (n int) {
	words := func(s string) []string {
		return strings.FieldsFunc(strings.ToLower(s), func(r rune) bool { return strings.ContainsRune(" :,.", r) })
	}
	for _, w := range words(a) {
		if slices.Contains(words(b), w) {
			n++
		}
	}
	return
}

// ChooseResponse casts the script's next spell when it answers what is on top
// of the stack. HexDek asks only the other seats, so nobody answers their own spell.
func (h *scriptHat) ChooseResponse(gs *gameengine.GameState, seat int, top *gameengine.StackItem) *gameengine.StackItem {
	if top == nil {
		return nil
	}
	name := ""
	if top.Card != nil {
		name = top.Card.DisplayName()
	} else if top.Source != nil && top.Source.Card != nil {
		name = top.Source.Card.DisplayName()
	}
	// HexDek's responses are spells only: an ability activated in response is taken here, on top of what it answers.
	if a := h.next(seat, "activate"); a != nil && a.InResponseTo != "" && sameCard(name, strings.TrimPrefix(a.InResponseTo, "trigger:")) {
		h.do(a)
		return nil
	}
	a := h.next(seat, "cast")
	if a == nil || a.InResponseTo == "" {
		return nil
	}
	if !sameCard(name, strings.TrimPrefix(a.InResponseTo, "trigger:")) {
		return nil
	}
	for _, c := range gs.Seats[seat].Hand {
		if !sameCard(c.DisplayName(), a.Card) {
			continue
		}
		resp := &gameengine.StackItem{Controller: seat, Card: c, Effect: gameengine.CounterSpellEffectOf(c)}
		if resp.Effect == nil {
			resp.Effect = gameengine.CollectSpellEffectOf(c)
			for _, want := range a.Targets {
				if n, err := strconv.Atoi(strings.TrimPrefix(want, "seat:")); err == nil {
					resp.Targets = append(resp.Targets, gameengine.Target{Kind: gameengine.TargetKindSeat, Seat: n})
				}
				for _, s := range gs.Seats {
					for _, p := range s.Battlefield {
						if t := (gameengine.Target{Kind: gameengine.TargetKindPermanent, Permanent: p}); h.matches(t, want) {
							resp.Targets = append(resp.Targets, t)
						}
					}
				}
			}
		}
		h.take(a)
		return resp
	}
	return nil
}

// ChooseTutorTargets finds the card the script names.
func (h *scriptHat) ChooseTutorTargets(gs *gameengine.GameState, seat int, candidates []*gameengine.Card, count int, query gameast.Filter, destination string) []*gameengine.Card {
	if h.now != nil && h.now.Seat == seat {
		for _, want := range h.now.Choices {
			for _, c := range candidates {
				if sameCard(c.DisplayName(), want) {
					return []*gameengine.Card{c}
				}
			}
		}
	}
	if t, ok := h.Hat.(gameengine.TutorTargetChooser); ok {
		return t.ChooseTutorTargets(gs, seat, candidates, count, query, destination)
	}
	return nil
}

// ChooseDiscard discards the cards the script names ("Archon of Cruelty and Swamp").
func (h *scriptHat) ChooseDiscard(gs *gameengine.GameState, seat int, hand []*gameengine.Card, n int) []*gameengine.Card {
	var out []*gameengine.Card
	if h.now != nil && h.now.Seat == seat {
		for _, choice := range h.now.Choices {
			for _, name := range strings.Split(choice, " and ") {
				for _, c := range hand {
					if len(out) < n && sameCard(c.DisplayName(), name) && !slices.Contains(out, c) {
						out = append(out, c)
						break
					}
				}
			}
		}
	}
	if len(out) == n {
		return out
	}
	return h.Hat.ChooseDiscard(gs, seat, hand, n)
}

// ChooseEntryLifePayment answers a shock land's "pay 2 life" from the script's choices ("pay 2 life: yes").
// Without one, nothing optional is paid. HexDek asks this only of a player that can answer it; otherwise it pays.
func (h *scriptHat) ChooseEntryLifePayment(_ *gameengine.GameState, seat int, _ *gameengine.Permanent, cost int) bool {
	if h.now != nil && h.now.Seat == seat {
		for _, c := range h.now.Choices {
			if answer, ok := strings.CutPrefix(strings.ToLower(c), fmt.Sprintf("pay %d life:", cost)); ok {
				return strings.TrimSpace(answer) == "yes"
			}
		}
	}
	return false
}

// ChoosePutBack puts back the cards the script names ("put both Craw Wurms on top").
func (h *scriptHat) ChoosePutBack(gs *gameengine.GameState, seat int, hand []*gameengine.Card, n int) []*gameengine.Card {
	var out []*gameengine.Card
	if h.now != nil && h.now.Seat == seat {
		for _, choice := range h.now.Choices {
			for _, c := range hand {
				if len(out) < n && strings.Contains(strings.ToLower(choice), strings.ToLower(c.DisplayName())) && !slices.Contains(out, c) {
					out = append(out, c)
				}
			}
		}
	}
	if len(out) == n {
		return out
	}
	return h.Hat.ChoosePutBack(gs, seat, hand, n)
}

func (h *scriptHat) ChooseX(_ *gameengine.GameState, _ int, _ *gameengine.Card, most int) int {
	if h.now != nil {
		return min(h.now.X, most)
	}
	return 0
}

func (h *scriptHat) ChooseKickCount(_ *gameengine.GameState, _ int, _ *gameengine.Card, _, most int) int {
	if h.now != nil && strings.Contains(h.now.How, "kick") {
		if strings.Contains(h.now.How, "twice") {
			return min(2, most)
		}
		return min(1, most)
	}
	return 0
}

func (h *scriptHat) ChooseOptionalCost(_ *gameengine.GameState, _ int, _ *gameengine.Card, kind string, _, most int) int {
	if h.now != nil && strings.Contains(h.now.How, kind) {
		return most
	}
	return 0
}

func (h *scriptHat) ChooseTarget(gs *gameengine.GameState, seat int, f gameast.Filter, legal []gameengine.Target) gameengine.Target {
	if h.now != nil && h.now.Seat == seat {
		for i, want := range h.now.Targets {
			for _, t := range legal {
				if h.matches(t, want) {
					h.now.Targets = slices.Delete(slices.Clone(h.now.Targets), i, i+1)
					return t
				}
			}
		}
	}
	return h.Hat.ChooseTarget(gs, seat, f, legal)
}

func (h *scriptHat) matches(t gameengine.Target, want string) bool {
	if n, ok := strings.CutPrefix(want, "seat:"); ok {
		s, isSeat := t.SeatTarget()
		return isSeat && strconv.Itoa(s) == n
	}
	if name, ok := strings.CutPrefix(want, "name:"); ok {
		return t.Permanent != nil && sameCard(t.Permanent.Card.DisplayName(), name)
	}
	if rest, ok := strings.CutPrefix(want, "graveyard:"); ok {
		_, name, _ := strings.Cut(rest, ":")
		return t.Card != nil && t.Permanent == nil && sameCard(t.Card.DisplayName(), name)
	}
	return t.Permanent != nil && t.Permanent == h.sc.perms[want]
}

// isPerm: the script calls a permanent by its id in the position or as "name:...".
func (h *scriptHat) isPerm(p *gameengine.Permanent, ref string) bool {
	if name, ok := strings.CutPrefix(ref, "name:"); ok {
		return sameCard(p.Card.DisplayName(), name)
	}
	return p != nil && h.sc.perms[ref] == p
}

func (h *scriptHat) ChooseAttackers(_ *gameengine.GameState, seat int, legal []*gameengine.Permanent) []*gameengine.Permanent {
	a := h.next(seat, "attack")
	if a == nil {
		return nil
	}
	var out []*gameengine.Permanent
	for _, p := range legal {
		for _, x := range a.Attackers {
			if h.isPerm(p, x.ID) {
				out = append(out, p)
			}
		}
	}
	h.take(a)
	return out
}

func (h *scriptHat) ChooseAttackTarget(gs *gameengine.GameState, seat int, p *gameengine.Permanent, legal []int) int {
	if h.now != nil {
		for _, x := range h.now.Attackers {
			if n, err := strconv.Atoi(strings.TrimPrefix(x.Defender, "seat:")); err == nil && h.isPerm(p, x.ID) {
				return n
			}
		}
	}
	return h.Hat.ChooseAttackTarget(gs, seat, p, legal)
}

func (h *scriptHat) AssignBlockers(_ *gameengine.GameState, seat int, attackers []*gameengine.Permanent) map[*gameengine.Permanent][]*gameengine.Permanent {
	out := map[*gameengine.Permanent][]*gameengine.Permanent{}
	a := h.next(seat, "block")
	if a == nil {
		return out
	}
	for _, b := range a.Blocks {
		for _, at := range attackers {
			if !h.isPerm(at, b.Attacker) {
				continue
			}
			for _, p := range h.gs.Seats[seat].Battlefield {
				if h.isPerm(p, b.Blocker) {
					out[at] = append(out[at], p)
					break
				}
			}
			break
		}
	}
	h.take(a)
	return out
}

// beforeTapping is called when HexDek's player is about to tap everything it has for mana.
var beforeTapping func(*gameengine.GameState)

// CheckScenario plays a loaded position up to its check point and compares the
// board with the answer. In a rules scenario the script is followed. In a
// choice scenario the hats already on the seats decide.
//
// It returns the facts that do not hold, and whether the player passed by
// keeping the card. "not driven: ..." means the script could not be followed,
// so the facts say nothing.
func CheckScenario(gs *gameengine.GameState, sc *Scenario) (wrong []string, held bool) {
	// HexDek taps for mana by itself, so a script's mana abilities are not steps of their own.
	todo := slices.DeleteFunc(slices.Clone(sc.Script), func(a ScenarioAction) bool { return a.Do == "activate" && isManaStep(gs, a) })
	start := make([]int, len(gs.Seats))
	for i, s := range gs.Seats {
		start[i] = s.Life
		// In a choice the script holds only what the other seats do (an attack to answer).
		if sc.Kind == "rules" || i != sc.Decides && slices.ContainsFunc(sc.Script, func(a ScenarioAction) bool { return a.Seat == i }) {
			s.Hat = &scriptHat{Hat: s.Hat, sc: sc, todo: &todo, gs: gs}
		}
	}
	if gs.Flags == nil {
		gs.Flags = map[string]int{}
	}
	tap := gs.EventTap
	gs.EventTap = func(gs *gameengine.GameState, ev *gameengine.Event) {
		// HexDek equips and suspends by itself, without asking the player: such a step is done.
		if len(todo) > 0 && todo[0].Seat == ev.Seat && sameCard(ev.Source, todo[0].Card) &&
			(ev.Kind == "equip" && strings.HasPrefix(todo[0].Ability, "Equip") || ev.Kind == "suspend" && strings.Contains(strings.ToLower(todo[0].How+todo[0].Ability), "suspend")) {
			todo = todo[1:]
		}
		if ev.Kind == "sacrifice" {
			gs.Flags["sacrificed:"+strconv.Itoa(ev.Seat)+":"+strings.ToLower(strings.TrimSuffix(ev.Source, " Token"))]++
		}
		if tap != nil {
			tap(gs, ev)
		}
	}
	done := false
	check := func() {
		if !done {
			done = true
			// HexDek's player taps every mana source up front and gets back what it doesn't spend,
			// with the pain of a painful land, when the step ends. Do that now, before reading the board.
			gameengine.ReleaseSpeculativeMana(gs)
			if sc.AtCheck != nil {
				sc.AtCheck(gs)
			}
			wrong = failing(gs, sc.Expect, start)
			sc.Counted = len(failing(gs, sc.CountsIf, start)) == 0
			held = len(sc.HeldIf) > 0 && len(failing(gs, sc.HeldIf, start)) == 0
			if len(todo) > 0 {
				wrong = append([]string{"not driven: " + todo[0].Do + " " + todo[0].Card}, wrong...)
			}
		}
	}
	combat := slices.ContainsFunc(sc.Script, func(a ScenarioAction) bool { return a.Do == "attack" || a.Do == "block" })
	if sc.CheckAt == "after_script" && len(sc.Script) == 0 && sc.Kind == "rules" {
		check()
		return
	}
	lastTurn := 0
	for _, a := range sc.Script {
		lastTurn = max(lastTurn, a.Turn)
	}
	// HexDek casts before it activates abilities, so a spell after an ability waits for the second main phase.
	phases := 0
	// With the script done, the board is read before HexDek's player looks for its next spell: it sacrifices
	// a Treasure for mana first, and that can't be taken back. A script's own mana ability needs this tapping.
	ownMana := len(todo) < len(sc.Script)
	beforeTapping = func(tapping *gameengine.GameState) {
		if tapping == gs && phases == 0 && sc.CheckAt == "after_script" && lastTurn == 0 && !combat && !ownMana && len(todo) == 0 && len(gs.Stack) == 0 {
			gameengine.StateBasedActions(gs)
			check()
		}
	}
	defer func() { beforeTapping = nil }()
	takeTurnFrom(gs, func(gs *gameengine.GameState) {
		if phases++; phases == 1 || phases == 3 {
			driveRest(gs, sc, &todo, phases == 3) // what the player left untaken in main 1 or main 2
		}
		// After main 1, after combat, or after main 2 when a step is still left for it.
		if sc.CheckAt == "after_script" && lastTurn == 0 && (phases == 1 && !combat && len(todo) == 0 || phases == 2 && len(todo) == 0 || phases == 3) {
			check()
		}
	}, true)
	gameengine.StateBasedActions(gs)
	checkTurn, checkStep := -1, ""
	if rest, ok := strings.CutPrefix(sc.CheckAt, "turn:"); ok {
		n, step, _ := strings.Cut(rest, ":")
		checkTurn, _ = strconv.Atoi(n)
		checkStep = step
	} else if sc.CheckAt == "after_script" && lastTurn > 0 {
		checkTurn, checkStep = lastTurn, "main2"
	}
	if checkTurn < 0 && (sc.CheckAt == "after_script" || sc.CheckAt == "end_of_turn") || checkTurn == 0 || gs.CheckEnd() {
		check()
		return
	}
	last, _ := strings.CutPrefix(sc.CheckAt, "end_of_seat:")
	for k := 0; k < 3*len(gs.Seats) && !done; k++ {
		gameengine.AdvanceActiveSeat(gs)
		gs.Turn++
		phases := 0
		takeTurnFrom(gs, func(gs *gameengine.GameState) {
			if phases++; phases == 4 || phases == 6 {
				driveRest(gs, sc, &todo, phases == 6) // what the player left untaken in main 1 or main 2
			}
			if sc.CheckAt == "next_turn" && phases == 2 || sc.CheckAt == "next_main" && phases == 3 ||
				gs.Turn == sc.Turn+checkTurn && phases == map[string]int{"upkeep": 2, "draw": 3, "main1": 3, "main2": 5}[checkStep] {
				check()
			}
		}, false)
		gameengine.StateBasedActions(gs)
		if gs.CheckEnd() || strconv.Itoa(gs.Active) == last || gs.Turn == sc.Turn+checkTurn {
			check()
		}
	}
	return
}

func failing(gs *gameengine.GameState, facts []ScenarioFact, start []int) []string {
	var out []string
	facts = slices.Clone(facts)
	slices.SortStableFunc(facts, func(a, b ScenarioFact) int {
		return cmp.Compare(btoi(a.Fact == "can_cast"), btoi(b.Fact == "can_cast"))
	})
	for _, f := range facts {
		if len(f.AnyOf) > 0 {
			if !slices.ContainsFunc(f.AnyOf, func(list []ScenarioFact) bool { return len(failing(gs, list, start)) == 0 }) {
				out = append(out, "none of the accepted answers")
			}
			continue
		}
		got := f.value(gs, start)
		n, isNumber := got.(int)
		ok := f.Is == nil || fmt.Sprint(f.Is) == fmt.Sprint(got)
		if isNumber {
			ok = ok && (f.AtLeast == nil || float64(n) >= *f.AtLeast) && (f.AtMost == nil || float64(n) <= *f.AtMost)
		}
		if !ok {
			out = append(out, fmt.Sprintf("%s %s seat %d: got %v, want %v", f.Fact, f.Card, f.Seat, got, f.want()))
		}
	}
	return out
}

func (f ScenarioFact) want() string {
	switch {
	case f.AtLeast != nil:
		return fmt.Sprint("at least ", *f.AtLeast)
	case f.AtMost != nil:
		return fmt.Sprint("at most ", *f.AtMost)
	}
	return fmt.Sprint(f.Is)
}

func (f ScenarioFact) value(gs *gameengine.GameState, start []int) any {
	s := gs.Seats[f.Seat]
	count := func(cards []*gameengine.Card) (n int) {
		for _, c := range cards {
			if c != nil && sameCard(c.DisplayName(), f.Card) {
				n++
			}
		}
		return
	}
	alive := func(i int) bool { return !gs.Seats[i].Lost && !gs.Seats[i].LeftGame }
	switch f.Fact {
	case "life":
		return s.Life
	case "in_game":
		return alive(f.Seat)
	case "won":
		for i := range gs.Seats {
			if i != f.Seat && alive(i) {
				return false
			}
		}
		return alive(f.Seat)
	case "hand_size":
		return len(s.Hand)
	case "library_size":
		return len(s.Library)
	case "graveyard_size":
		return len(s.Graveyard)
	case "exile_size":
		return len(s.Exile)
	case "hand_count":
		return count(s.Hand)
	case "library_count":
		return count(s.Library)
	case "graveyard_count":
		return count(s.Graveyard)
	case "exile_count":
		return count(s.Exile)
	case "command_count":
		return count(s.CommandZone)
	case "tokens_made": // on the battlefield, or already sacrificed
		n := gs.Flags["sacrificed:"+strconv.Itoa(f.Seat)+":"+strings.ToLower(f.Card)]
		for _, p := range s.Battlefield {
			if p.IsToken() && strings.EqualFold(strings.TrimSuffix(p.Card.DisplayName(), " Token"), f.Card) {
				n++
			}
		}
		return n
	case "active_player":
		return gs.Active
	case "total_life_lost":
		n := 0
		for _, i := range f.Seats {
			n += start[i] - gs.Seats[i].Life
		}
		return n
	case "can_cast":
		return canCast(gs, f.Seat, f.Card)
	}
	creatures, power, here, tapped, counters, pt := 0, 0, 0, 0, 0, []int(nil)
	for _, p := range s.Battlefield {
		ch := gameengine.GetEffectiveCharacteristics(gs, p)
		if slices.Contains(ch.Types, "creature") {
			creatures++
			power += ch.Power
		}
		if name := p.Card.DisplayName(); sameCard(name, f.Card) || p.IsToken() && strings.EqualFold(strings.TrimSuffix(name, " Token"), f.Card) || p.IsToken() && strings.Contains(strings.ToLower(name), strings.ToLower(f.Card)+" token") {
			here++
			pt = []int{ch.Power, ch.Toughness}
			counters += p.Counters[f.Kind]
			if p.Tapped {
				tapped++
			}
		}
	}
	switch f.Fact {
	case "creature_count":
		return creatures
	case "total_power":
		return power
	case "battlefield_count":
		return here
	case "tapped_count":
		return tapped
	case "power_toughness":
		return pt
	case "counters":
		return counters
	}
	return "unknown fact " + f.Fact
}

// canCast tries it for real, so it changes the board: failing asks it last.
// CanCastNow says which cards of the seat the scenario asks about can be cast. It changes the board: ask it last.
func CanCastNow(gs *gameengine.GameState, sc *Scenario, seat int) []string {
	out := []string{}
	for _, f := range sc.Expect {
		if f.Fact == "can_cast" && f.Seat == seat && canCast(gs, seat, f.Card) {
			out = append(out, f.Card)
		}
	}
	return out
}

// CanCastFacts are the indexes of the scenario's can_cast facts.
func CanCastFacts(sc *Scenario) []int {
	var out []int
	for k, f := range sc.Expect {
		if f.Fact == "can_cast" {
			out = append(out, k)
		}
	}
	return out
}

// CanCastFact asks the k-th expected fact, a can_cast. It changes the board.
func CanCastFact(gs *gameengine.GameState, sc *Scenario, k int) bool {
	f := sc.Expect[k]
	return canCast(gs, f.Seat, f.Card)
}

func canCast(gs *gameengine.GameState, seat int, name string) bool {
	s := gs.Seats[seat]
	tapAllManaSources(gs, s)
	for _, c := range s.CommandZone {
		if sameCard(c.DisplayName(), name) {
			return gameengine.CommanderCastCost(s, engineName(s.CommanderNames, name), gameengine.ManaCostOf(c)) <= s.Mana.Total()
		}
	}
	list := buildInstantCastableList(gs, seat)
	if seat == gs.Active {
		list = buildCastableList(gs, seat)
	}
	for _, c := range list {
		if sameCard(c.DisplayName(), name) {
			return gameengine.CastSpell(gs, seat, c, nil) == nil
		}
	}
	return false
}

func btoi(b bool) int {
	if b {
		return 1
	}
	return 0
}

// sameCard: the names agree on a face. A script names a two-faced card by its whole name or by the face it uses
// ("play_land Malakir Mire" for Malakir Rebirth // Malakir Mire).
func sameCard(a, b string) bool {
	for _, x := range append(strings.Split(a, " // "), a) {
		for _, y := range append(strings.Split(b, " // "), b) {
			if strings.EqualFold(x, y) {
				return true
			}
		}
	}
	return false
}
