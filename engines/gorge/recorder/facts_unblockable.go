package combat

import (
	"github.com/adams-shaun/gorge/engine/cards"
	"github.com/adams-shaun/gorge/engine/state"
)

// CantBeBlocked reports whether some static or effect says that no creature may block attacker. It reads what
// BlockRestricted reads, and only watches (rules/record_facts.go).
func CantBeBlocked(b Board, attacker state.ObjID) bool {
	for _, ce := range b.Active() {
		if ce.Restriction != "CantBlockBy" {
			continue
		}
		if _, ok := ce.RestrictParamOk(cards.PKValidBlocker); ok {
			continue
		}
		spec := ce.RestrictParam(cards.PKValidAttacker)
		if spec == "" {
			spec = ce.RestrictParam(cards.PKValidCard)
		}
		if spec == "" {
			for _, r := range ce.Remembered {
				if r == attacker {
					return true
				}
			}
		} else if b.MatchesSpec(spec, attacker, ce.Source, ce.Controller, ce.Remembered, ce.RememberedPlayers, true) {
			return true
		}
	}
	for _, sv := range b.Statics("CantBlockBy") {
		if _, ok := sv.Param(cards.PKValidBlocker); ok || !b.StaticGateHolds(sv) {
			continue
		}
		spec := sv.ParamStr(cards.PKValidAttacker)
		if spec == "" {
			spec = sv.ParamStr(cards.PKValidCard)
		}
		if b.MatchesStaticSpec(spec, attacker, sv) {
			return true
		}
	}
	return false
}
