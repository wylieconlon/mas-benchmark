# patch.py ENGINE: adds the recorder's hooks to HexDek. Every hook only runs when a recorder is attached.
import re,sys,shutil,os
R=sys.argv[1]; G=R+'/internal/gameengine/'
def sub(f,old,new,n=1):
    t=open(G+f).read(); c=t.count(old)
    if c!=n: raise SystemExit(f'{f}: {c} of {n} places: {old[:70]!r}')
    open(G+f,'w').write(t.replace(old,new))
def line(f,ln,must,new):   # insert before a line number of the released file
    L=open(G+f).read().split('\n')
    assert must in L[ln-1],(f,ln,L[ln-1]); L[ln-1]=new+L[ln-1]; open(G+f,'w').write('\n'.join(L))
H='if gs.Pen != nil { %s }; '
# single lines first: numbers are those of the released file
for f,ln,must,why in [
 ('activation.go',1028,'DiscardCard(','cost'),('activation.go',1060,'DiscardCard(','cost'),('mandatory_additional_cost.go',398,'DiscardCard(','cost'),
 ('ward_alt_payment.go',327,'DiscardCard(','cost'),('paid_optional_cost_r178.go',92,'DiscardCard(','cost'),('paid_optional_cost_r178.go',111,'DiscardCard(','cost'),
 ('keywords_misc.go',625,'DiscardCard(','cost'),('keywords_misc.go',690,'DiscardCard(','cost'),('keywords_misc.go',943,'DiscardCard(','cost'),
 ('tokens.go',389,'DiscardCard(','cost'),('keywords_bloodrush.go',272,'DiscardCard(','cost'),('keywords_p0.go',107,'DiscardCard(','cost'),
 ('mana_artifacts.go',261,'DiscardCard(','cost'),('keywords_channel.go',145,'DiscardCard(','cost'),('phases.go',1182,'DiscardCard(','hand size')]:
    line(f,ln,must,f'penDiscard(gs, "{why}"); ')
for f,ln in [('entry_life_payment.go',93),('activation.go',971),('keywords_batch6.go',297),('mandatory_additional_cost.go',402),('zone_cast.go',373),('land_mana_source.go',144),
 ('paid_optional_cost_r178.go',82),('costs.go',268),('costs.go',403),('ward_alt_payment.go',412),('resolve_helpers.go',636),('resolve_helpers.go',4107),('resolve_helpers.go',4113)]:
    line(f,ln,'LoseLife(','PenPay(gs); ')
for f,ln in [('per_card/game_changers.go',1494),('per_card/gen_erebos_god_of_the_dead.go',109),('per_card/fetchlands.go',97)]: line(f,ln,'LoseLife(','gameengine.PenPay(gs); ')
for f,ln in [('keywords_champion.go',151),('keywords_misc.go',3386)]: line(f,ln,'removePermanent(','penWhy(gs, "other", "", nil); ')
line('control_change_302_6_r102.go',90,'removePermanent(p)','penWhy(gs, "control", "", nil); ')
line('zone_change.go',61,'func destroyPermanentImpl','')
line('zone_change.go',450,'removePermanent','penWhy(gs, "bounce", dest, source); ')
line('zone_change.go',331,'removePermanent','penWhy(gs, "sacrifice", destZone, source); ')
line('zone_change.go',226,'removePermanent','penWhy(gs, "exile", destZone, source); ')
line('zone_change.go',216,'would_be_exiled',H%'gs.Pen.tried(gs, perm)')if 0 else None
line('zone_change.go',125,'removePermanent','penWhy(gs, "destroy", destZone, source); ')
line('sba.go',2442,'removePermanent','penWhy(gs, "sacrifice", destZone, p); ')
line('sba.go',2363,'removePermanent','penWhy(gs, reason, destZone, nil); ')
# state
sub('state.go','	EventTap func(gs *GameState, ev *Event)\n','	EventTap func(gs *GameState, ev *Event)\n\n	// Pen records full games for the penalty count. nil = off.\n	Pen *PenRec\n')
sub('state.go','				gs.Seats[p.Controller].Battlefield = append(bf[:i], bf[i+1:]...)\n','				gs.Seats[p.Controller].Battlefield = append(bf[:i], bf[i+1:]...)\n				if gs.Pen != nil { gs.Pen.leave(gs, p) }\n')
sub('state.go','				s.Battlefield = append(s.Battlefield[:i], s.Battlefield[i+1:]...)\n','				s.Battlefield = append(s.Battlefield[:i], s.Battlefield[i+1:]...)\n				if gs.Pen != nil { gs.Pen.leave(gs, p) }\n')
sub('state.go','	s.Life += amount\n','	s.Life += amount\n	if gs.Pen != nil { gs.Pen.lifeChange(gs, seat, amount, source) }\n')
sub('state.go','	s.Life -= amount\n	s.Turn.LifeLost += amount\n	if s.Flags','	s.Life -= amount\n	if gs.Pen != nil { gs.Pen.lifeChange(gs, seat, -amount, source) }\n	s.Turn.LifeLost += amount\n	if s.Flags')
sub('state.go','	s.Life -= amount\n	s.Turn.LifeLost += amount\n	s.Turn.DamageReceived','	s.Life -= amount\n	if gs.Pen != nil { gs.Pen.playerHit(gs, nil, source, seat, amount, false, true) }\n	s.Turn.LifeLost += amount\n	s.Turn.DamageReceived')
sub('resolve.go','		gs.Seats[t.Seat].Life -= modified\n','		gs.Seats[t.Seat].Life -= modified\n		if gs.Pen != nil { gs.Pen.playerHit(gs, src, "", t.Seat, modified, false, true) }\n')
sub('resolve.go','		gs.Seats[seat].Life -= modified\n','		gs.Seats[seat].Life -= modified\n		if gs.Pen != nil { gs.Pen.lifeChange(gs, seat, -modified, sourceName(src)) }\n')
sub('resolve.go','		t.Permanent.MarkedDamage += modified\n','		t.Permanent.MarkedDamage += modified\n		if gs.Pen != nil { gs.Pen.damage(gs, src, "", 0, t.Permanent, modified, false) }\n')
sub('combat.go','		gs.Seats[seatIdx].PoisonCounters += amount\n','		gs.Seats[seatIdx].PoisonCounters += amount\n		if gs.Pen != nil { gs.Pen.playerHit(gs, src, "", seatIdx, amount, true, false) }\n')
sub('combat.go','		gs.Seats[seatIdx].Life -= amount\n','		gs.Seats[seatIdx].Life -= amount\n		if gs.Pen != nil { gs.Pen.playerHit(gs, src, "", seatIdx, amount, true, true) }\n')
sub('combat.go','	target.MarkedDamage += amount\n','	target.MarkedDamage += amount\n	if gs.Pen != nil { gs.Pen.damage(gs, src, "", 0, target, amount, true) }\n')
sub('combat.go','	if HasInfect(gs, src) {\n		target.AddCounter("-1/-1", amount)\n','	if HasInfect(gs, src) {\n		if gs.Pen != nil { gs.Pen.counterHit(gs, src, target, amount) }\n		target.AddCounter("-1/-1", amount)\n')
sub('combat.go','		ApplyWitherDamageToCreature(gs, src, target, amount)\n','		if gs.Pen != nil { gs.Pen.counterHit(gs, src, target, amount) }\n		ApplyWitherDamageToCreature(gs, src, target, amount)\n')
sub('commander.go','	PushStackItem(gs, item)\n	// #1329','	if gs.Pen != nil { gs.Pen.command = true }\n	PushStackItem(gs, item)\n	// #1329')
# attack and block
sub('combat.go','	// Hat picks which creatures to attack with (§506.1).\n	chosen := legal','	var pen J\n	if gs.Pen != nil { pen = gs.Pen.beforeAttack(gs, attackerSeat, legal, livingOpps) }\n\n	// Hat picks which creatures to attack with (§506.1).\n	chosen := legal')
sub('combat.go','	// #1292: "attacking creatures you control have …" grants read the\n','	if gs.Pen != nil { gs.Pen.attacked(gs, pen, declared) }\n	// #1292: "attacking creatures you control have …" grants read the\n')
sub('combat.go','		hatMap := seat.Hat.AssignBlockers(gs, defenderSeat, attackers)\n','		var pen []J\n		if gs.Pen != nil { pen = gs.Pen.couldBlock(gs, defenderSeat, attackers) }\n		hatMap := seat.Hat.AssignBlockers(gs, defenderSeat, attackers)\n		if gs.Pen != nil && hatMap == nil { gs.Pen.blocked(gs, defenderSeat, pen, attackers, nil) }\n')
sub('combat.go','				out[a] = blockers\n			}\n','				out[a] = blockers\n			}\n			if gs.Pen != nil { gs.Pen.blocked(gs, defenderSeat, pen, attackers, out) }\n')
# stack
sub('stack.go','	gs.Stack = append(gs.Stack, item)\n	if item.Kind == "triggered" && item.Targets == nil {','	gs.Stack = append(gs.Stack, item)\n	if gs.Pen != nil { gs.Pen.pushed(gs, item) }\n	if item.Kind == "triggered" && item.Targets == nil {')
sub('stack.go','		top := gs.Stack[len(gs.Stack)-1]\n		// CR §702.61a: with a split','		top := gs.Stack[len(gs.Stack)-1]\n		if gs.Pen != nil { gs.Pen.announceAll(gs) }\n		// CR §702.61a: with a split')
sub('stack.go','	item := gs.Stack[len(gs.Stack)-1]\n	gs.Stack = gs.Stack[:len(gs.Stack)-1]\n\n	// Census','	item := gs.Stack[len(gs.Stack)-1]\n	gs.Stack = gs.Stack[:len(gs.Stack)-1]\n	if gs.Pen != nil {\n		gs.Pen.popped(gs, item)\n		defer gs.Pen.done(gs, item)\n	}\n\n	// Census')
sub('resolve.go','	gs.Seats[seat].Turn.Discarded++\n','	gs.Seats[seat].Turn.Discarded++\n	if gs.Pen != nil { gs.Pen.discarded(gs, card, seat) }\n')
sub('keywords_batch6.go','	// Detach from previous creature if any.\n','	if gs.Pen != nil { gs.Pen.equipped(gs, seatIdx, equipment, target) }\n	// Detach from previous creature if any.\n')
t=open(G+'zone_change.go').read()
for a in ('func destroyPermanentImpl(','func exilePermanent('):
    i=t.index(a); k='	if gs == nil || perm == nil {\n		return false\n	}\n'; j=t.index(k,i)+len(k); t=t[:j]+'	if gs.Pen != nil { gs.Pen.tried(gs, perm) }\n'+t[j:]
open(G+'zone_change.go','w').write(t)
D=os.path.dirname(os.path.abspath(__file__))
shutil.copy(D+'/pen_rec.go',G+'pen_rec.go'); shutil.copy(D+'/pen_play.go',R+'/internal/tournament/pen_play.go')
os.makedirs(R+'/cmd/hexdek-record',exist_ok=True); shutil.copy(D+'/main.go',R+'/cmd/hexdek-record/main.go')
