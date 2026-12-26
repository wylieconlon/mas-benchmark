package gameengine

// The penalty recorder: writes down what happens in a game, one JSON object
// per event. It only reads the game. Every hook is a no-op when gs.Pen is nil.

import (
	"regexp"
	"strings"

	"github.com/hexdek/hexdek/internal/gameast"
)

type J = map[string]any

type penCause struct {
	Name string
	Seat int
}

type PenRec struct {
	Rows []J

	ids     map[*Permanent]int
	life    []int
	marked  map[*Permanent]int
	lastHit map[*Permanent]penCause // last damage to a permanent
	shrunk  map[*Permanent]penCause // what took its toughness to 0
	lastBad []J                     // last thing that lowered each player's life

	why       string // set just before a permanent leaves
	whyDest   string
	whySource *Permanent
	paid      bool
	discard   string
	command   bool // the next spell comes from the command zone

	extra      bool
	dead       map[int]bool
	casts      map[*StackItem]J // spells and abilities whose targets aren't read yet
	reported   map[*StackItem]bool
	hits       map[*StackItem][]J // permanents a spell tried to destroy or exile
	needHits   map[*StackItem]J
	wander     []J // left play, final zone not checked yet
	wanderCard []*Card
	resolving  []*StackItem
}

func NewPenRec(gs *GameState) *PenRec {
	n := len(gs.Seats)
	r := &PenRec{ids: map[*Permanent]int{}, marked: map[*Permanent]int{}, lastHit: map[*Permanent]penCause{},
		shrunk: map[*Permanent]penCause{}, lastBad: make([]J, n), life: make([]int, n), dead: map[int]bool{},
		casts: map[*StackItem]J{}, reported: map[*StackItem]bool{}, hits: map[*StackItem][]J{}, needHits: map[*StackItem]J{}}
	for i, s := range gs.Seats {
		r.life[i] = s.Life
	}
	return r
}

func (r *PenRec) Add(j J) { r.Rows = append(r.Rows, j) }

func (r *PenRec) id(p *Permanent) int {
	if n, ok := r.ids[p]; ok {
		return n
	}
	r.ids[p] = len(r.ids) + 1
	return r.ids[p]
}

var penCopyNote = regexp.MustCompile(` \([^()]* Token\)$`) // "Ancient Silver Dragon (Miirym Token)"
var penTokenWords = regexp.MustCompile(`(?i)\b(creature|artifact|enchantment|legendary|token)\b`)

// PenName: front face; the engine calls its tokens "creature token elf warrior Token".
func PenName(s string) string {
	s = penCopyNote.ReplaceAllString(strings.TrimSpace(strings.SplitN(s, " // ", 2)[0]), "")
	if strings.HasSuffix(s, " Token") {
		if t := strings.Join(strings.Fields(penTokenWords.ReplaceAllString(s, " ")), " "); t != "" {
			w := strings.Fields(t)
			for i := range w {
				w[i] = strings.ToUpper(w[i][:1]) + w[i][1:]
			}
			return strings.Join(w, " ")
		}
	}
	return s
}

func penCard(c *Card) string {
	if c == nil {
		return ""
	}
	return PenName(c.DisplayName())
}

func (r *PenRec) ref(p *Permanent) J {
	return J{"id": r.id(p), "name": penCard(p.Card), "seat": p.Controller}
}

func itemCause(it *StackItem) (penCause, bool) {
	if it == nil {
		return penCause{}, false
	}
	if it.Card != nil {
		return penCause{penCard(it.Card), it.Controller}, true
	}
	if it.Source != nil && it.Source.Card != nil {
		return penCause{penCard(it.Source.Card), it.Controller}, true
	}
	return penCause{}, false
}

func (r *PenRec) top() *StackItem {
	if n := len(r.resolving); n > 0 {
		return r.resolving[n-1]
	}
	return nil
}

// owner finds who controls a source that the engine names only by its card
// name: the spell or ability resolving now, else the one permanent or the one
// player that has it. ok is false when two players have one.
func (r *PenRec) owner(gs *GameState, name string) (id any, seat int, ok bool) {
	for i := len(r.resolving) - 1; i >= 0; i-- {
		it := r.resolving[i]
		if it.Card != nil && penCard(it.Card) == name {
			return "s" + itoa(it.ID), it.Controller, true
		}
		if it.Source != nil && it.Source.Card != nil && penCard(it.Source.Card) == name {
			return r.id(it.Source), it.Controller, true
		}
	}
	seat = -1
	n := 0
	for _, s := range gs.Seats {
		for _, p := range s.Battlefield {
			if p != nil && penCard(p.Card) == name {
				if seat >= 0 && seat != p.Controller {
					return nil, -1, false
				}
				seat, id, n = p.Controller, r.id(p), n+1
			}
		}
	}
	if n > 1 {
		id = nil
	}
	return id, seat, seat >= 0
}

func cleanSource(s string) string { return PenName(strings.TrimSuffix(s, " (optional cost)")) }

// known: engine labels that aren't cards.
var penLabels = map[string]bool{"": true, "equip_pay_life": true, "rad_counters": true, "ward_alt_pay_life": true, "<unknown>": true}

func PenPay(gs *GameState) {
	if gs.Pen != nil {
		gs.Pen.paid = true
	}
}

func penDiscard(gs *GameState, why string) {
	if gs.Pen != nil {
		gs.Pen.discard = why
	}
}

// Life lost or gained not by damage.
func (r *PenRec) lifeChange(gs *GameState, seat, amount int, source string) {
	paid := r.paid
	r.paid = false
	r.life[seat] += amount
	j := J{"e": "life", "seat": seat, "amount": amount}
	if paid {
		j["paid"] = true
	}
	if n := cleanSource(source); !penLabels[n] {
		j["name"] = n
		if _, s, ok := r.owner(gs, n); ok {
			j["by_seat"] = s
		} else if paid {
			j["by_seat"] = seat
		}
	} else if c, ok := itemCause(r.top()); ok && n != "rad_counters" {
		j["name"], j["by_seat"] = c.Name, c.Seat
	}
	r.Add(j)
	if amount < 0 {
		r.lastBad[seat] = j
	}
}

// Damage to a player from a source known by its permanent (or, for a spell, a stand-in).
func (r *PenRec) damage(gs *GameState, src *Permanent, source string, seat int, target *Permanent, amount int, combat bool) {
	j := J{"e": "damage", "amount": amount, "combat": combat}
	c := penCause{Seat: -1}
	if src != nil && src.Card != nil {
		c = penCause{penCard(src.Card), src.Controller}
		j["id"], j["name"], j["seat"] = r.id(src), c.Name, c.Seat
		if it := r.top(); it != nil && it.Card == src.Card {
			j["id"] = "s" + itoa(it.ID)
		}
	} else if n := cleanSource(source); !penLabels[n] {
		c.Name = n
		j["name"] = n
		if id, s, ok := r.owner(gs, n); ok {
			j["seat"], c.Seat = s, s
			if id != nil {
				j["id"] = id
			}
		}
	}
	if target != nil {
		j["to"] = r.ref(target)
		r.marked[target] += amount
		r.lastHit[target] = c
	} else {
		j["to"] = J{"player": seat}
	}
	r.Add(j)
	if target == nil {
		r.lastBad[seat] = j
	}
}

// counterHit: infect and wither damage, which leaves counters and no marked damage.
func (r *PenRec) counterHit(gs *GameState, src, target *Permanent, amount int) {
	r.damage(gs, src, "", 0, target, amount, true)
	r.marked[target] -= amount
}

func (r *PenRec) playerHit(gs *GameState, src *Permanent, source string, seat, amount int, combat, lifeLoss bool) {
	if lifeLoss {
		r.life[seat] -= amount
	}
	r.damage(gs, src, source, seat, nil, amount, combat)
}

func penWhy(gs *GameState, why, dest string, source *Permanent) {
	if gs.Pen != nil {
		gs.Pen.why, gs.Pen.whyDest, gs.Pen.whySource = why, dest, source
	}
}

var penSBA = map[string]string{"lethal_damage": "damage", "deathtouch_damage": "damage", "toughness_zero_or_less": "toughness"}

func (r *PenRec) leave(gs *GameState, p *Permanent) {
	why, dest, src := r.why, r.whyDest, r.whySource
	r.why, r.whyDest, r.whySource = "", "", nil
	if why == "control" || p.Card == nil {
		return
	}
	j := r.ref(p)
	j["e"] = "leave"
	var c penCause
	ok := false
	switch {
	case penSBA[why] == "damage":
		c, ok = r.lastHit[p], r.lastHit[p].Name != ""
	case penSBA[why] == "toughness":
		c, ok = r.shrunk[p]
	case src != nil && src.Card != nil:
		c, ok = penCause{penCard(src.Card), src.Controller}, true
	case why == "destroy" || why == "exile" || why == "bounce" || why == "sacrifice":
		c, ok = itemCause(r.top())
	}
	if w := penSBA[why]; w != "" {
		why = w
	}
	switch why {
	case "destroy", "sacrifice", "exile", "bounce", "damage", "toughness":
	default:
		why = "other"
	}
	j["why"] = why
	if ok {
		j["by_name"] = c.Name
		if c.Seat >= 0 {
			j["by_seat"] = c.Seat
		}
	}
	if dest != "" {
		j["to"] = dest
	}
	r.Add(j)
	if !p.IsToken() {
		r.wander, r.wanderCard = append(r.wander, j), append(r.wanderCard, p.Card)
	}
}

// settle reads where cards that left play really went (a commander may have gone home).
func (r *PenRec) settle(gs *GameState) {
	for i, j := range r.wander {
		c := r.wanderCard[i]
		for _, s := range gs.Seats {
			for _, z := range []struct {
				n string
				l []*Card
			}{{"command", s.CommandZone}, {"graveyard", s.Graveyard}, {"exile", s.Exile}, {"hand", s.Hand}, {"library", s.Library}} {
				for _, x := range z.l {
					if x == c {
						j["to"] = z.n
					}
				}
			}
		}
	}
	r.wander, r.wanderCard = nil, nil
}

func (r *PenRec) targets(gs *GameState, it *StackItem) []J {
	out := []J{}
	for _, t := range it.Targets {
		switch t.Kind {
		case TargetKindSeat:
			out = append(out, J{"player": t.Seat})
		case TargetKindPermanent:
			if t.Permanent != nil && t.Permanent.Card != nil {
				out = append(out, r.ref(t.Permanent))
			}
		case TargetKindStackItem:
			if t.Stack != nil {
				if c, ok := itemCause(t.Stack); ok {
					out = append(out, J{"id": "s" + itoa(t.Stack.ID), "name": c.Name, "seat": c.Seat})
				}
			}
		case TargetKindCard:
			if t.Card != nil {
				out = append(out, J{"name": penCard(t.Card), "seat": t.Card.Owner})
			}
		}
	}
	return out
}

var penAddsMana = regexp.MustCompile(`(?i):[^:]*\badds? ([^.]*\bmana\b|\{)`)

// penManaAbility: the engine puts some mana abilities on the stack (City of
// Traitors, Three Tree City); by the rules they are still mana abilities.
func penManaAbility(it *StackItem) bool {
	c := it.Source.Card
	if c.AST == nil || it.AbilityIdx < 0 || it.AbilityIdx >= len(c.AST.Abilities) || it.Source.IsPlaneswalker() {
		return false
	}
	ab, ok := c.AST.Abilities[it.AbilityIdx].(*gameast.Activated)
	if !ok {
		return false
	}
	if !strings.HasPrefix(ab.Raw, "<") {
		return penAddsMana.MatchString(ab.Raw) && !penTargetWord.MatchString(ab.Raw)
	}
	// The engine has its own code for this ability and no text: it is a mana
	// ability if every activated ability on the card is one.
	n := 0
	for _, l := range strings.Split(OracleTextLower(c), "\n") {
		if strings.Contains(l, ": ") {
			if !penAddsMana.MatchString(l) || penTargetWord.MatchString(l) {
				return false
			}
			n++
		}
	}
	return n > 0
}

func (r *PenRec) pushed(gs *GameState, it *StackItem) {
	r.settle(gs)
	switch {
	case it.Kind == "activated" && it.Source != nil && it.Source.Card != nil:
		if penManaAbility(it) {
			return
		}
		j := r.ref(it.Source)
		j["e"], j["seat"] = "activate", it.Controller
		r.Add(j)
		r.casts[it] = j
	case it.Card != nil && it.Source == nil && !it.IsCopy && it.Kind != "triggered":
		j := J{"e": "cast", "seat": it.Controller, "id": "s" + itoa(it.ID), "name": penCard(it.Card)}
		from := it.CastZone
		if from == "" {
			from = "hand"
		}
		if r.command {
			from = "command"
		}
		r.command = false
		if from == "command_zone" {
			from = "command"
		}
		j["from"] = from
		if ManaCostContainsX(it.Card) {
			j["x"] = it.ChosenX
		}
		r.Add(j)
		r.casts[it] = j
	}
}

var penTargetWord = regexp.MustCompile(`(?i)\btargets?\b`)

// announce reads targets and possible answers when players first get to
// respond, or at the latest when the item starts to resolve.
func (r *PenRec) announce(gs *GameState, it *StackItem) {
	j := r.casts[it]
	if j == nil {
		return
	}
	delete(r.casts, it)
	t := r.targets(gs, it)
	src := it.Card
	if src == nil {
		src = it.Source.Card
	}
	text := OracleTextLower(src)
	if len(t) > 0 {
		j["targets"] = t
	} else if !penTargetWord.MatchString(text) {
		j["targets"] = t
	} else {
		r.needHits[it] = j // the engine picks this one's targets while it resolves
	}
	if j["e"] == "cast" {
		if it.CastZone != "" && it.CastZone != "hand" {
			j["from"] = strings.TrimSuffix(it.CastZone, "_zone")
		}
		if _, has := j["x"]; has {
			j["x"] = it.ChosenX
		}
		j["could_respond"] = r.couldRespond(gs, it)
	}
}

func (r *PenRec) announceAll(gs *GameState) {
	for _, it := range gs.Stack {
		r.announce(gs, it)
	}
}

// couldRespond uses the engine's own checks for a counterspell (filter,
// colours, cost). Other instants are listed when they need no target or the
// engine can list a legal one.
func (r *PenRec) couldRespond(gs *GameState, it *StackItem) J {
	out := J{}
	for i, s := range gs.Seats {
		if i == it.Controller || s == nil || s.Lost {
			continue
		}
		names := []string{}
		if !SplitSecondActive(gs) && !OppRestrictsDefenderToSorcerySpeed(gs, i) {
			est := AvailableResponseManaEstimate(gs, s)
			for _, c := range s.Hand {
				if c == nil {
					continue
				}
				if b, _ := SpellCapBlocksCast(gs, i, c); b {
					continue
				}
				if CardHasCounterSpell(c) {
					cost, free := ResponseCounterCost(gs, c, i)
					if CounterCanTarget(CounterSpellEffectOf(c), it) && CanPayCounterResponse(est, c, cost, free) {
						names = append(names, penCard(c))
					}
					continue
				}
				if cardHasType(c, "instant") && !penTargetWord.MatchString(OracleTextLower(c)) && c.ManaCostString != "" &&
					CalculateTotalCost(gs, c, i) <= est.Total() && CanPayColoredCost(est, c) && CanPayMandatoryAdditionalCosts(gs, i, c) {
					names = append(names, penCard(c))
				}
			}
		}
		out[itoa(i)] = names
	}
	return out
}

func (r *PenRec) popped(gs *GameState, it *StackItem) {
	r.settle(gs)
	r.announce(gs, it)
	r.checkCountered(gs, it, nil)
	r.resolving = append(r.resolving, it)
}

func (r *PenRec) checkCountered(gs *GameState, it, by *StackItem) {
	if it == nil || !it.Countered || r.reported[it] || it.Card == nil || it.Source != nil || it.IsCopy {
		return
	}
	r.reported[it] = true
	j := J{"e": "countered", "id": "s" + itoa(it.ID), "name": penCard(it.Card)}
	if c, ok := itemCause(by); ok {
		j["by_name"], j["by_seat"] = c.Name, c.Seat
	}
	r.Add(j)
}

// done runs when an item has finished resolving.
func (r *PenRec) done(gs *GameState, it *StackItem) {
	r.resolving = r.resolving[:len(r.resolving)-1]
	for _, x := range gs.Stack {
		r.checkCountered(gs, x, it)
	}
	if j := r.needHits[it]; j != nil {
		delete(r.needHits, it)
		src := it.Card
		if src == nil {
			src = it.Source.Card
		}
		// One "target" in the text and one permanent hit: that was the target.
		if len(penTargetWord.FindAllString(OracleTextLower(src), -1)) == 1 && len(r.hits[it]) == 1 {
			j["targets"] = r.hits[it]
		}
	}
	delete(r.hits, it)
	if c, ok := itemCause(it); ok {
		for _, s := range gs.Seats {
			for _, p := range s.Battlefield {
				if p == nil || !p.IsCreature() {
					continue
				}
				if gs.ToughnessOf(p) <= 0 {
					if _, had := r.shrunk[p]; !had {
						r.shrunk[p] = c
					}
				} else {
					delete(r.shrunk, p)
				}
			}
		}
	}
}

// tried notes a permanent that the resolving item tries to destroy or exile, before any replacement.
func (r *PenRec) tried(gs *GameState, p *Permanent) {
	if it := r.top(); it != nil && r.needHits[it] != nil {
		for _, h := range r.hits[it] {
			if h["id"] == r.id(p) {
				return
			}
		}
		r.hits[it] = append(r.hits[it], r.ref(p))
	}
}

func (r *PenRec) discarded(gs *GameState, c *Card, seat int) {
	why := r.discard
	r.discard = ""
	if why == "" {
		why = "effect"
	}
	r.Add(J{"e": "discard", "seat": seat, "name": penCard(c), "why": why})
}

func (r *PenRec) equipped(gs *GameState, seat int, e, t *Permanent) {
	j := r.ref(e)
	j["e"], j["seat"], j["equip"], j["targets"] = "activate", seat, true, []J{r.ref(t)}
	r.Add(j)
}

var penKeywords = []string{"flying", "reach", "menace", "trample", "deathtouch", "indestructible", "hexproof", "double strike"}

func (r *PenRec) State(gs *GameState) []J {
	out := []J{}
	for i, s := range gs.Seats {
		if s == nil || s.Lost {
			continue
		}
		hand, board := []string{}, []J{}
		for _, c := range s.Hand {
			hand = append(hand, penCard(c))
		}
		for _, p := range s.Battlefield {
			if p == nil || p.Card == nil || p.PhasedOut {
				continue
			}
			b := J{"id": r.id(p), "name": penCard(p.Card), "tapped": p.Tapped}
			kw := []string{}
			for _, k := range penKeywords {
				if keywordActive(gs, p, k) {
					kw = append(kw, k)
				}
			}
			if p.IsCreature() {
				b["power"], b["toughness"] = gs.PowerOf(p), gs.ToughnessOf(p)
				if newAttackerBlockProfile(gs, p).unblockable || hasCombatIsolatedStatic(gs, p) {
					kw = append(kw, "can't be blocked")
				}
			}
			b["keywords"] = kw
			board = append(board, b)
		}
		out = append(out, J{"seat": i, "life": s.Life, "hand": hand, "library": len(s.Library), "board": board})
	}
	return out
}

// beforeAttack is called with the engine's own list of legal attackers, before its player chooses.
func (r *PenRec) beforeAttack(gs *GameState, seat int, legal []*Permanent, opps []int) J {
	r.settle(gs)
	could := []J{}
	for _, p := range legal {
		to := []int{}
		for _, d := range filterGoaderFromDefenders(gs, p, opps) {
			if propagandaTaxFor(gs, d) <= gs.Seats[seat].ManaPool {
				to = append(to, d)
			}
		}
		if len(to) > 0 {
			could = append(could, J{"id": r.id(p), "to": to})
		}
	}
	return J{"e": "attack", "seat": seat, "could_attack": could, "state": r.State(gs)}
}

func (r *PenRec) attacked(gs *GameState, j J, declared []*Permanent) {
	a := []J{}
	for _, p := range declared {
		d, _ := AttackerDefender(p)
		a = append(a, J{"id": r.id(p), "name": penCard(p.Card), "power": gs.PowerOf(p), "toughness": gs.ToughnessOf(p), "to": d})
	}
	j["attackers"] = a
	r.Add(j)
}

func (r *PenRec) couldBlock(gs *GameState, seat int, attackers []*Permanent) []J {
	out := []J{}
	for _, b := range gs.Seats[seat].Battlefield {
		if b == nil || !b.IsCreature() {
			continue
		}
		ids := []int{}
		for _, a := range attackers {
			if canBlockGS(gs, a, b) {
				ids = append(ids, r.id(a))
			}
		}
		if len(ids) > 0 {
			out = append(out, J{"id": r.id(b), "name": penCard(b.Card), "power": gs.PowerOf(b), "toughness": gs.ToughnessOf(b), "attackers": ids})
		}
	}
	return out
}

func (r *PenRec) blocked(gs *GameState, seat int, could []J, attackers []*Permanent, m map[*Permanent][]*Permanent) {
	bl := []J{}
	for _, a := range attackers {
		for _, b := range m[a] {
			bl = append(bl, J{"blocker": r.id(b), "attacker": r.id(a)})
		}
	}
	r.Add(J{"e": "block", "seat": seat, "blocks": bl, "could_block": could})
}

var penLoss = map[string]string{"life_zero_or_less": "life", "ten_or_more_poison_counters": "poison", "twenty_one_commander_damage": "commander damage", "attempted_empty_library_draw": "library", "you_lose_the_game_effect": "card"}

// Tap is attached to gs.EventTap. It also catches the few card scripts that
// change life or mark damage without the shared functions.
func (r *PenRec) Tap(gs *GameState, ev *Event) {
	for i, s := range gs.Seats {
		if d := s.Life - r.life[i]; d != 0 {
			src := ""
			if ev.Kind == "life_change" || ev.Kind == "gain_life" || ev.Kind == "lose_life" || ev.Kind == "set_life" || ev.Kind == "per_card_handler" {
				src = ev.Source
			}
			r.lifeChange(gs, i, d, src)
		}
		for _, p := range s.Battlefield {
			if p == nil {
				continue
			}
			if d := p.MarkedDamage - r.marked[p]; d > 0 {
				src, it := "", r.top()
				if ev.Kind == "damage" {
					src = ev.Source
				} else if c, ok := itemCause(it); ok {
					src = c.Name
				}
				r.damage(gs, nil, src, 0, p, d, false)
			}
			if p.MarkedDamage == 0 {
				delete(r.marked, p)
			} else {
				r.marked[p] = p.MarkedDamage
			}
		}
	}
	switch ev.Kind {
	case "extra_turn_begin":
		r.extra = true
	case "turn_start":
		r.settle(gs)
		r.Add(J{"e": "turn", "n": gs.Turn, "seat": gs.Active, "extra": r.extra, "state": r.State(gs)})
		r.extra = false
	case "play_land":
		s := gs.Seats[ev.Seat]
		if p := s.Battlefield[len(s.Battlefield)-1]; p.Card.DisplayName() == ev.Source {
			j := r.ref(p)
			j["e"] = "land"
			r.Add(j)
		}
	case "seat_eliminated":
		if r.dead[ev.Seat] {
			return
		}
		r.dead[ev.Seat] = true
		j := J{"e": "lose", "seat": ev.Seat, "life": gs.Seats[ev.Seat].Life}
		cat, _ := ev.Details["loss_category"].(string)
		if w := penLoss[cat]; w != "" {
			j["why"] = w
		} else {
			j["why"] = cat // concession or a loop that ends in a draw: neither is in the format
		}
		if b := r.lastBad[ev.Seat]; j["why"] == "life" && b != nil {
			if n, ok := b["name"]; ok {
				j["by_name"] = n
			}
			if n, ok := b["by_seat"]; ok {
				j["by_seat"] = n
			} else if n, ok := b["seat"]; ok && b["e"] == "damage" {
				j["by_seat"] = n
			}
		}
		r.Add(j)
	}
}

func (r *PenRec) Finish(gs *GameState) {
	r.settle(gs)
}
