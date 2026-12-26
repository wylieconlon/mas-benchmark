package dirac

import (
	"strings"

	"github.com/adams-shaun/gorge/dirac/kop"
)

// Loader support for the benchmark's prepared positions. No rule is changed here:
// a game starts with InitNStart, and OurPlace then says which turn and step it is.

// OurPerm is what a scripted start cannot say about a permanent.
type OurPerm struct {
	Obj      Obj
	Sick     bool
	Host     Obj // NoObj: not attached here
	Counters []StartCounter
	// a token: the table's token whose name ends in Token enters under Seat; Obj is set to it
	IsTok  bool
	Token  string
	Seat   uint8
	Tapped bool // any permanent
}

type OurSeat struct {
	Lands  uint8
	Life   int32
	Casts  [2]uint8
	Damage [MaxSeats]uint8 // from seat i's commander
	Poison uint8
}

// OurPlace puts the started game at a main phase of active, with a question for it.
func (s *State) OurPlace(active uint8, turn uint16, step kop.Step, seats []OurSeat, perms []OurPerm) {
	k := s.k()
	for i := range perms {
		o := &perms[i]
		if o.IsTok {
			id := -1
			for c := range k.t.Cards {
				if strings.HasSuffix(k.t.Cards[c].Name, o.Token) {
					id = c
				}
			}
			if id < 0 {
				panic("not loadable: no token " + o.Token)
			}
			o.Obj = s.newToken(CardID(id), o.Seat)
			s.enterNF(k, o.Obj, o.Seat, o.Tapped, kop.ZoneNone, 0)
		}
		sl := s.objs[o.Obj].slot
		if sl == NoSlot {
			continue
		}
		s.touchSl(sl)
		if o.Sick {
			s.perms[sl].flags |= pfSick
		} else {
			s.perms[sl].flags &^= pfSick
		}
		for _, c := range o.Counters {
			s.perms[sl].setCtrN(s, int(c.Kind), int(c.N))
		}
		if o.Host != NoObj {
			if h := s.objs[o.Host].slot; h != NoSlot {
				s.attachTo(k, sl, h)
			}
		}
	}
	for p := range seats {
		pl := &s.pl[p]
		pl.life = int16(seats[p].Life)
		pl.landsPlayed = seats[p].Lands
		pl.mark, pl.drawnTurn = 0, 0 // the opening hands are gone
		if s.cfg&cfgCommander != 0 && pl.cmd != NoObj {
			*s.cmdCastAt(uint8(p), 0) = seats[p].Casts[0]
			if s.partnerCold() != nil && s.partnerCold().cmd[p] != NoObj && seats[p].Casts[1] > 0 {
				*s.cmdCastAt(uint8(p), 1) = seats[p].Casts[1]
			}
		}
		for q := range seats {
			pl.cmdDmg[q] = seats[p].Damage[q]
		}
	}
	for p := range seats {
		s.g.poison[SeatIx(uint8(p))] = seats[p].Poison
	}
	s.npend = 0
	s.turn = turn
	s.active = active
	s.g.exBase = active
	s.startPl = uint8((int(active) + int(s.nSeats()) - int(turn-1)%int(s.nSeats())) % int(s.nSeats()))
	s.step = step
	s.carry = carryNone
	s.ctl = ctlPriority
	s.prio = active
	s.passes = 0
}

// OurLife puts a seat's life back after the questions its lands ask as they enter.
func (s *State) OurLife(p, life int) { s.pl[p].life = int16(life) }

// OurTap puts the taps back.
func (s *State) OurTap(perms []OurPerm) {
	for i := range perms {
		if sl := s.objs[perms[i].Obj].slot; sl != NoSlot {
			s.touchSl(sl)
			if perms[i].Tapped {
				s.perms[sl].flags |= pfTapped
			} else {
				s.perms[sl].flags &^= pfTapped
			}
		}
	}
}
