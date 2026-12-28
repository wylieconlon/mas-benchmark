package tournament

import (
	"encoding/json"
	"fmt"
	"math/rand"
	"os"
	"strings"

	"github.com/hexdek/hexdek/internal/astload"
	"github.com/hexdek/hexdek/internal/deckparser"
	"github.com/hexdek/hexdek/internal/gameengine"
)

// Scenario is a prepared position: the start of the active player's first
// main phase, with an empty stack.
type Scenario struct {
	ID      string           `json:"id"`
	Turn    int              `json:"turn"`
	Active  int              `json:"active"`
	Decides int              `json:"decides"`
	Phase   string           `json:"phase"`
	Players []ScenarioPlayer `json:"players"`

	// What to do after loading, and the answer. Only CheckScenario reads these.
	Kind    string           `json:"kind"`
	Needs   []string         `json:"needs"`
	Script  []ScenarioAction `json:"script"`
	CheckAt string           `json:"check_at"`
	Expect  []ScenarioFact   `json:"expect"`
	HeldIf  []ScenarioFact   `json:"held_if"`
	// CountsIf proves that seat 1 made its move when nothing scripts it.
	CountsIf []ScenarioFact `json:"counts_if"`
	Counted  bool           `json:"-"`
	// AtCheck sees the board at the check point.
	AtCheck func(*gameengine.GameState) `json:"-"`

	perms map[string]*gameengine.Permanent
}

type ScenarioPlayer struct {
	Life            int            `json:"life"`
	Hand            []string       `json:"hand"`
	Library         []string       `json:"library"` // top card first
	Graveyard       []string       `json:"graveyard"`
	Exile           []string       `json:"exile"`
	Command         []string       `json:"command"`
	Commanders      []string       `json:"commanders"`
	CommanderCasts  map[string]int `json:"commander_casts"`
	CommanderDamage []struct {
		From   int    `json:"from"`
		Card   string `json:"card"`
		Damage int    `json:"damage"`
	} `json:"commander_damage"`
	Poison      int                 `json:"poison"`
	LandsPlayed int                 `json:"lands_played"`
	Battlefield []ScenarioPermanent `json:"battlefield"`
}

type ScenarioPermanent struct {
	Name       string         `json:"name"`
	ID         ref            `json:"id"`
	Tapped     bool           `json:"tapped"`
	Sick       bool           `json:"sick"`
	Counters   map[string]int `json:"counters"`
	AttachedTo ref            `json:"attached_to"`
	Owner      *int           `json:"owner"`
	Token      *struct {
		Types     string   `json:"types"`
		Power     int      `json:"power"`
		Toughness int      `json:"toughness"`
		Colors    string   `json:"colors"`
		Keywords  []string `json:"keywords"`
	} `json:"token"`
}

// ref names a permanent of a scenario. The file may hold a number or a word.
type ref string

func (r *ref) UnmarshalJSON(b []byte) error {
	*r = ref(strings.Trim(string(b), `"`))
	return nil
}

// ReadScenario reads a scenario file.
func ReadScenario(path string) (*Scenario, error) {
	b, err := os.ReadFile(path)
	if err != nil {
		return nil, err
	}
	return ParseScenario(b)
}

// ParseScenario reads one scenario.
func ParseScenario(b []byte) (*Scenario, error) {
	sc := &Scenario{}
	if err := json.Unmarshal(b, sc); err != nil {
		return nil, err
	}
	if sc.Phase != "" && sc.Phase != "main1" {
		return nil, fmt.Errorf("phase %q: only main1 can be loaded", sc.Phase)
	}
	if sc.Active < 0 || sc.Active >= len(sc.Players) {
		return nil, fmt.Errorf("active seat %d with %d players", sc.Active, len(sc.Players))
	}
	return sc, nil
}

// LoadScenario builds a game in the scenario's position. The caller attaches
// the hats and then plays it with PlayFromScenario.
//
// Permanents go down in two passes. Some per-card entry handlers both register
// a lasting effect and do something once (draw, make a token), so each handler
// first runs alone, with every other zone empty. The second pass then sets
// every zone, life total and counter to what the scenario says, which drops
// whatever the handlers did once and keeps what they registered.
func LoadScenario(sc *Scenario, seed int64, corpus *astload.Corpus, meta *deckparser.MetaDB) (*gameengine.GameState, error) {
	n := len(sc.Players)
	gs := gameengine.NewGameState(n, rand.New(rand.NewSource(seed)), corpus)
	gs.Seed = seed
	gs.EventPolicy = gameengine.EventLogNone
	gs.Active, gs.Turn = sc.Active, sc.Turn
	gs.Phase, gs.Step = "main", "precombat_main"

	var missing []string
	build := func(name string, owner int) *gameengine.Card {
		c := deckparser.BuildCardFromName(name, corpus, meta)
		if c == nil {
			missing = append(missing, name)
			return &gameengine.Card{Name: name, Owner: owner}
		}
		c.Owner = owner
		return c
	}
	pile := func(names []string, owner int) []*gameengine.Card {
		out := make([]*gameengine.Card, 0, len(names))
		for _, name := range names {
			out = append(out, build(name, owner))
		}
		return out
	}

	// Every nontoken card goes through the commander setup, which gives it the
	// identity the engine follows it by.
	type zones struct{ hand, library, graveyard, exile, command []*gameengine.Card }
	at := make([]zones, n)
	decks := make([]*gameengine.CommanderDeck, n)
	for i := range decks {
		decks[i] = &gameengine.CommanderDeck{}
	}
	onBoard := map[*ScenarioPermanent]*gameengine.Card{}
	for i := range sc.Players {
		p := &sc.Players[i]
		at[i] = zones{pile(p.Hand, i), pile(p.Library, i), pile(p.Graveyard, i), pile(p.Exile, i), pile(p.Command, i)}
		z := at[i]
		decks[i].CommanderCards = append(decks[i].CommanderCards, z.command...)
		rest := [][]*gameengine.Card{z.hand, z.library, z.graveyard, z.exile}
		for _, cards := range rest {
			decks[i].Library = append(decks[i].Library, cards...)
		}
	}
	for i := range sc.Players {
		for k := range sc.Players[i].Battlefield {
			b := &sc.Players[i].Battlefield[k]
			owner := i
			if b.Owner != nil {
				owner = *b.Owner
			}
			if b.Token != nil {
				c := &gameengine.Card{Name: b.Name, Owner: owner, BasePower: b.Token.Power, BaseToughness: b.Token.Toughness,
					Types: append([]string{"token"}, strings.Fields(strings.ToLower(b.Token.Types))...)}
				for _, col := range b.Token.Colors {
					c.Colors = append(c.Colors, string(col))
				}
				gameengine.MintTokenInstanceID(gs, c, "", "")
				onBoard[b] = c
				continue
			}
			c := build(b.Name, owner)
			onBoard[b] = c
			if isNamed(sc.Players[owner].Commanders, b.Name) {
				decks[owner].CommanderCards = append(decks[owner].CommanderCards, c)
			} else {
				decks[owner].Library = append(decks[owner].Library, c)
			}
		}
	}
	if len(missing) > 0 {
		return nil, fmt.Errorf("cards HexDek does not have: %s", strings.Join(missing, "; "))
	}
	gameengine.SetupCommanderGame(gs, decks)
	for _, s := range gs.Seats {
		s.Library, s.CommandZone = nil, nil
	}

	// First pass: register what each permanent does.
	perms := map[*ScenarioPermanent]*gameengine.Permanent{}
	byID := map[ref]*gameengine.Permanent{}
	for i := range sc.Players {
		for k := range sc.Players[i].Battlefield {
			b := &sc.Players[i].Battlefield[k]
			c := onBoard[b]
			perm := &gameengine.Permanent{Card: c, Controller: i, Owner: c.Owner, Timestamp: gs.NextTimestamp(),
				Counters: map[string]int{}, Flags: map[string]int{}}
			if b.Token != nil {
				gameengine.SetKeywordFlags(gs, perm, b.Token.Keywords...)
			}
			gs.Seats[i].Battlefield = []*gameengine.Permanent{perm}
			gameengine.RegisterReplacementsForPermanent(gs, perm)
			gameengine.InitTransformFaces(perm)
			gameengine.RegisterContinuousEffectsForPermanent(gs, perm)
			gameengine.InvokeETBHook(gs, perm)
			for _, s := range gs.Seats {
				s.Battlefield = nil
			}
			perms[b] = perm
			if b.ID != "" {
				byID[b.ID] = perm
			}
		}
	}

	// Second pass: set the position. A delayed trigger a handler registered stays: HexDek
	// keeps some printed triggers that way (Underworld Breach's end-step sacrifice).
	gs.Stack = nil
	for i := range sc.Players {
		p, s, z := &sc.Players[i], gs.Seats[i], at[i]
		s.Hand, s.Library, s.Graveyard, s.Exile, s.CommandZone = z.hand, z.library, z.graveyard, z.exile, z.command
		s.Life, s.PoisonCounters = p.Life, p.Poison
		s.Lost, s.LeftGame, s.AttemptedEmptyDraw, s.LossReason = false, false, false, ""
		s.Battlefield = nil
		for name, casts := range p.CommanderCasts {
			s.CommanderCastCounts[engineName(s.CommanderNames, name)] = casts
		}
		for _, d := range p.CommanderDamage {
			if s.CommanderDamage[d.From] == nil {
				s.CommanderDamage[d.From] = map[string]int{}
			}
			s.CommanderDamage[d.From][engineName(gs.Seats[d.From].CommanderNames, d.Card)] = d.Damage
		}
		for k := range p.Battlefield {
			b := &p.Battlefield[k]
			perm := perms[b]
			perm.Tapped, perm.SummoningSick, perm.EnteredThisTurn = b.Tapped, b.Sick, b.Sick && i == sc.Active
			perm.Counters = map[string]int{}
			for kind, count := range b.Counters {
				perm.Counters[kind] = count
			}
			perm.AttachedTo, perm.MarkedDamage = nil, 0
			if b.AttachedTo != "" {
				if perm.AttachedTo = byID[b.AttachedTo]; perm.AttachedTo == nil {
					return nil, fmt.Errorf("%s is attached to %s, which is not on the battlefield", b.Name, b.AttachedTo)
				}
			}
			s.Battlefield = append(s.Battlefield, perm)
		}
	}
	gameengine.ResetTurnTallies(gs, sc.Active)
	clearPlayedLand(gs, sc.Active)
	for k := 0; k < sc.Players[sc.Active].LandsPlayed; k++ {
		setPlayedLand(gs, sc.Active)
	}
	gs.InvalidateCharacteristicsCache()
	sc.perms = map[string]*gameengine.Permanent{}
	for id, perm := range byID {
		sc.perms[string(id)] = perm
	}
	return gs, nil
}

// PlayFromScenario plays a loaded game to its end or for maxTurns turns, and
// returns the winner's seat (-1 for none) and how it ended.
func PlayFromScenario(gs *gameengine.GameState, maxTurns int) (winner int, reason string) {
	if gs.Flags == nil {
		gs.Flags = map[string]int{}
	}
	n := len(gs.Seats)
	gs.Flags["round"] = (gs.Turn-1)/n + 1
	ended := false
	for k := 0; k < maxTurns && !ended; k++ {
		if k == 0 {
			TakeTurnFromMain(gs)
		} else {
			TakeTurn(gs)
		}
		gameengine.StateBasedActions(gs)
		if ended = gs.CheckEnd(); ended {
			break
		}
		gameengine.AdvanceActiveSeat(gs)
		gs.Turn++
		gs.Flags["round"] = (gs.Turn-1)/n + 1
	}
	return AdjudicateGameEnd(gs, n, ended)
}

func isNamed(names []string, name string) bool {
	for _, x := range names {
		if x == name {
			return true
		}
	}
	return false
}

// engineName is the name HexDek keeps for a commander: it may hold both faces.
func engineName(names []string, name string) string {
	front := strings.Split(name, " // ")[0]
	for _, x := range names {
		if x == name || strings.Split(x, " // ")[0] == front {
			return x
		}
	}
	return name
}
