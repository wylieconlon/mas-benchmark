package tournament

import (
	"math/rand"
	"time"

	"github.com/hexdek/hexdek/internal/deckparser"
	"github.com/hexdek/hexdek/internal/gameengine"
)

// PenPlayable lists what the active seat could still play from its floating
// mana when its last main phase is over, with the engine's own checks. The
// engine has tapped all its lands and mana artifacts by then; it never counts
// creatures as mana.
func PenPlayable(gs *gameengine.GameState, seatIdx int) []gameengine.J {
	seat := gs.Seats[seatIdx]
	type mark struct {
		c          *gameengine.Card
		a, b, d, e bool
	}
	var saved []mark
	from := map[*gameengine.Card]string{}
	note := func(cs []*gameengine.Card, zone string) {
		for _, c := range cs {
			if c != nil {
				saved = append(saved, mark{c, c.CastingBackFace, c.CastingFlashback, c.CastingEscape, c.CastingZoneGrant})
				from[c] = zone
			}
		}
	}
	for _, s := range gs.Seats {
		note(s.Exile, "exile")
	}
	note(seat.Graveyard, "graveyard")
	note(seat.CommandZone, "command")
	note(seat.Hand, "")
	defer func() {
		for _, m := range saved {
			m.c.CastingBackFace, m.c.CastingFlashback, m.c.CastingEscape, m.c.CastingZoneGrant = m.a, m.b, m.d, m.e
		}
	}()
	out := []gameengine.J{}
	add := func(c *gameengine.Card, kind string) {
		j := gameengine.J{"name": gameengine.PenName(c.DisplayName()), "kind": kind}
		if from[c] != "" {
			j["from"] = from[c]
		}
		if gameengine.ManaCostContainsX(c) {
			j["x"] = true
		}
		out = append(out, j)
	}
	if canPlayAnotherLand(gs, seatIdx) {
		for _, c := range seat.Hand {
			if c != nil && isLand(c) {
				add(c, "land")
			}
		}
	}
	for _, c := range buildCastableList(gs, seatIdx) {
		add(c, "spell")
	}
	gameengine.EnsureTypedPool(seat)
	mana := seat.Mana.Total()
	for _, c := range seat.CommandZone {
		if c == nil {
			continue
		}
		tax := 0
		for _, n := range seat.CommanderNames {
			if c.DisplayName() == n || gameengine.DFCCardMatchesName(c, n) {
				tax = seat.CommanderTax[n]
			}
		}
		if blocked, _ := gameengine.SpellCapBlocksCast(gs, seatIdx, c); !blocked && gameengine.ManaCostOf(c)+2*tax <= mana && gameengine.CanSupplyColoredPips(seat.Mana, c) {
			add(c, "commander")
		}
	}
	creature := false
	for _, p := range seat.Battlefield {
		creature = creature || p != nil && p.IsCreature() && !p.IsEquipment() && !p.PhasedOut
	}
	for _, p := range seat.Battlefield {
		if p == nil || !p.IsEquipment() || !creature {
			continue
		}
		if parts, ok := gameengine.ParseEquipCost(p.Card); ok && parts.Mana <= mana && (parts.Life == 0 || seat.Life > parts.Life) {
			out = append(out, gameengine.J{"name": gameengine.PenName(p.Card.DisplayName()), "kind": "equip"})
		}
	}
	return out
}

type PenResult struct {
	End    string
	Winner int
	Turns  int
	Events int64
	Seconds float64
}

// PenPlay plays one Commander game with the shipped turn loop. rec=false plays the same game without the recorder.
func PenPlay(decks []*deckparser.TournamentDeck, hats []func() gameengine.Hat, seed int64, maxTurns int, limit time.Duration, rec bool) (res PenResult, rows []gameengine.J) {
	rng := rand.New(rand.NewSource(seed))
	n := len(decks)
	gs := gameengine.NewGameState(n, rng, nil)
	gs.Seed = seed
	gs.EventPolicy = gameengine.EventLogNone
	cds := make([]*gameengine.CommanderDeck, n)
	for i, t := range decks {
		lib, cm := deckparser.CloneLibrary(t.Library), deckparser.CloneCards(t.CommanderCards)
		for _, c := range append(append([]*gameengine.Card{}, lib...), cm...) {
			c.Owner = i
		}
		rng.Shuffle(len(lib), func(a, b int) { lib[a], lib[b] = lib[b], lib[a] })
		cds[i] = &gameengine.CommanderDeck{CommanderCards: cm, Library: lib}
	}
	gameengine.SetupCommanderGame(gs, cds)
	for i := range hats {
		gs.Seats[i].Hat = hats[i]()
	}
	for i := 0; i < n; i++ {
		RunLondonMulligan(gs, i)
	}
	gs.Active = rng.Intn(n)
	gs.Turn = 1
	var pen *gameengine.PenRec
	var hook func(*gameengine.GameState)
	if rec {
		pen = gameengine.NewPenRec(gs)
		gs.Pen, gs.EventTap = pen, pen.Tap
		hook = func(gs *gameengine.GameState) {
			if gs.Step == "postcombat_main" && !gs.Seats[gs.Active].Lost {
				gameengine.EnsureTypedPool(gs.Seats[gs.Active])
				pen.Add(gameengine.J{"e": "main_end", "seat": gs.Active, "playable": PenPlayable(gs, gs.Active),
					"lands_played": landsPlayedThisTurn(gs, gs.Active), "mana_left": gs.Seats[gs.Active].Mana.Total()})
			}
		}
	}
	gs.LogEvent(gameengine.Event{Kind: "game_start", Seat: gs.Active, Target: -1, Details: map[string]interface{}{"on_the_play": gs.Active, "n_seats": n, "commander_format": true}})
	if gs.Flags == nil {
		gs.Flags = map[string]int{}
	}
	t0 := time.Now()
	round, start, ended, late := 1, gs.Active, false, false
	defer func() {
		res.Turns, res.Events, res.Seconds = gs.Turn, gs.EventsLogged, time.Since(t0).Seconds()
		if e := recover(); e != nil {
			res.End, res.Winner = "crash", -1
		}
		if pen != nil {
			pen.Finish(gs)
			rows = pen.Rows
		}
	}()
	for turn := 1; turn <= maxTurns; turn++ {
		gs.Turn = turn
		gs.Flags["round"] = round
		takeTurnImpl(gs, hook)
		gameengine.StateBasedActions(gs)
		if gs.CheckEnd() {
			ended = true
			break
		}
		if late = time.Since(t0) > limit; late {
			break
		}
		prev := gs.Active
		if same := gameengine.AdvanceActiveSeat(gs); !same && (gs.Active <= prev || gs.Active == start) {
			round++
		}
	}
	res.End, res.Winner = "time", -1
	if ended {
		res.End = "finished"
		res.Winner, _ = AdjudicateGameEnd(gs, n, ended)
	}
	return
}
