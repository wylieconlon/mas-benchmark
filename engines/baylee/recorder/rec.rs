//! Records one game for engine-benchmark/full-games-design/penalties/README.md. It only reads the engine's state and journal between two answers.
use super::*;
use baylee_core::types::TypeSet;
use baylee_cards_dsl::KeywordSet;
use baylee_engine::event::{DamageTarget, GameEvent, LossReason};
use std::collections::BTreeMap;

/// A permanent or a spell as it was before the last answer.
#[derive(Clone)]
struct Was { name: String, id: u64, seat: usize }
type Source = Option<(String, usize)>;

pub struct Rec {
    pub rows: Vec<Value>, seen: usize, ids: HashMap<(ObjectId, u32), u64>, was: HashMap<ObjectId, Was>, from: HashMap<ObjectId, Zone>,
    cur: Source, doing: Source, extra: Option<PlayerId>, attack: Option<Value>, attacked: bool, defending: BTreeMap<usize, Value>, main: Option<Value>,
    hit: HashMap<usize, Source>, hurt: HashMap<ObjectId, Source>, named: HashMap<ObjectId, String>, last: HashMap<ObjectId, u64>, pub winner: Option<usize>, pub cpu: f64,
}

fn zone(z: Zone) -> String { match z { Zone::OutsideGame => "outside".into(), z => format!("{z:?}").to_lowercase() } }
fn face(n: &str) -> String { n.split(" // ").next().unwrap().to_string() }
/// The printed name; a copy has the name of what it copies.
fn called_now(g: &GameState, id: ObjectId) -> String {
    let now = now_name(g, id);
    match def_of(g, id) { Some(d) if now.is_empty() || d.faces.iter().any(|f| f.name == now) => face(d.name()), _ => face(&now) }
}

impl Rec {
    pub fn new() -> Self { Rec { rows: vec![], seen: 0, ids: HashMap::new(), was: HashMap::new(), from: HashMap::new(), cur: None, doing: None, extra: None, attack: None, attacked: true, defending: BTreeMap::new(), main: None, hit: HashMap::new(), hurt: HashMap::new(), named: HashMap::new(), last: HashMap::new(), winner: None, cpu: 0.0 } }
    fn id(&mut self, g: &GameState, o: ObjectId) -> u64 { let v = g.object(o).map_or(0, |x| x.version); let n = self.ids.len() as u64 + 1; let i = *self.ids.entry((o, v)).or_insert(n); self.last.insert(o, i); i }
    fn look(&mut self, g: &GameState, o: ObjectId) -> Option<Was> {
        if let Some(w) = self.was.get(&o) { return Some(w.clone()) }
        let x = g.object(o)?;
        Some(Was { name: called_now(g, o), id: self.id(g, o), seat: x.controller.get() as usize })
    }
    /// What a damage source or a resolving ability's source is called; tokens that are gone keep their name in `named`.
    fn source(&self, g: &GameState, o: ObjectId, who: PlayerId) -> Source {
        let name = self.was.get(&o).map(|w| w.name.clone()).or_else(|| g.object(o).map(|_| called_now(g, o)).filter(|n| !n.is_empty())).or_else(|| self.named.get(&o).cloned())?;
        Some((name, who.get() as usize))
    }
    fn alive(g: &GameState) -> Vec<usize> { (0..g.players.len()).filter(|&i| !g.players[i].has_lost()).collect() }
    fn keywords(g: &GameState, o: ObjectId) -> Vec<&'static str> {
        let k = g.object(o).unwrap().characteristics().keywords;
        [(KeywordSet::FLYING, "flying"), (KeywordSet::REACH, "reach"), (KeywordSet::MENACE, "menace"), (KeywordSet::TRAMPLE, "trample"), (KeywordSet::DEATHTOUCH, "deathtouch"), (KeywordSet::INDESTRUCTIBLE, "indestructible"), (KeywordSet::HEXPROOF, "hexproof"), (KeywordSet::DOUBLE_STRIKE, "double strike"), (KeywordSet::UNBLOCKABLE, "can't be blocked")]
            .into_iter().filter(|(b, _)| k.contains(*b)).map(|x| x.1).collect()
    }
    fn card(&mut self, g: &GameState, o: ObjectId) -> Value {
        let c = g.object(o).unwrap().characteristics();
        let mut v = json!({"id": self.id(g, o), "name": called_now(g, o)});
        if c.types.contains(TypeSet::CREATURE) { v["power"] = json!(c.power); v["toughness"] = json!(c.toughness) }
        v
    }
    fn state(&mut self, g: &GameState) -> Value {
        Self::alive(g).into_iter().map(|i| {
            let mine: Vec<ObjectId> = list(g, Loc::Battlefield).into_iter().filter(|&o| { let x = g.object(o).unwrap(); x.controller == seat(i) && !x.status.contains(Status::PHASED_OUT) }).collect();
            let board: Vec<Value> = mine.into_iter().map(|o| { let mut v = self.card(g, o); v["tapped"] = json!(g.object(o).unwrap().status.contains(Status::TAPPED)); v["keywords"] = json!(Self::keywords(g, o)); v }).collect();
            json!({"seat": i, "life": g.players[i].life, "hand": list(g, Loc::Hand(seat(i))).into_iter().map(|o| face(&whole(g, o))).collect::<Vec<_>>(), "library": list(g, Loc::Library(seat(i))).len(), "board": board})
        }).collect()
    }
    fn targets(&mut self, g: &GameState, o: ObjectId) -> Vec<Value> {
        let Some(x) = g.object(o) else { return vec![] };
        let mut objects = x.targets.to_vec();
        let mut players = vec![x.target_players];
        if let Some(s) = &x.second { objects.extend(s.targets.iter()); players.push(s.players); for e in &s.extra { objects.extend(e.targets.iter()); players.push(e.players) } }
        let mut out: Vec<Value> = (0..g.players.len()).filter(|&i| players.iter().any(|s| s.contains(seat(i)))).map(|i| json!({"player": i})).collect();
        for t in objects { if let Some(w) = self.look(g, t) { out.push(json!({"id": w.id, "name": w.name, "seat": w.seat})) } }
        out
    }
    fn defender(g: &GameState, d: Defender) -> usize { match d { Defender::Player(p) => p.get() as usize, Defender::Planeswalker(o) | Defender::Battle(o) => g.object(o).map_or(0, |x| x.controller.get() as usize) } }

    /// What `p` may play and pay for now, with its own planner for the mana.
    fn playable(s: &mut Session, p: PlayerId) -> (Vec<(ObjectId, Value)>, u32) {
        let legal = s.bench_engine().compute_legal(p);
        let view = s.observe_view(p);
        let Some(pool) = view.seat(p).map(|x| x.mana_pool) else { return (vec![], 0) };
        let g = s.bench_engine().state();
        let mut out: Vec<(ObjectId, Value)> = vec![];
        let mut add = |o: ObjectId, kind: &str, x: bool| {
            if out.iter().any(|y| y.0 == o && y.1["kind"] == kind) { return }
            let z = g.object(o).unwrap().zone;
            let mut v = json!({"name": called_now(g, o), "kind": if kind == "spell" && z == Zone::Command { "commander" } else { kind }});
            if x { v["x"] = json!(true) }
            if kind != "equip" && z != Zone::Hand { v["from"] = json!(zone(z)) }
            out.push((o, v));
        };
        for &o in &legal.lands { add(o, "land", false) }
        let has_x = |o: ObjectId| def_of(g, o).is_some_and(|d| d.faces[0].mana_cost.has_variable());
        for &o in &legal.castable { add(o, "spell", has_x(o)) }
        let can = |o: ObjectId, k: CastModeKind, c: ManaCost| { let c = if c.has_variable() { c.with_x(0) } else { c }; baylee_ai::plan_for_spell(&c, &pool, &view, &legal, o, k).is_some() };
        for w in &legal.cast_ways { if can(w.0, w.1.kind, w.1.cost) { add(w.0, "spell", w.1.cost.has_variable()) } }
        for &o in &legal.payable {
            let printed = def_of(g, o).map_or(ManaCost::ZERO, |d| d.faces[0].mana_cost);
            let tax = if g.object(o).is_some_and(|x| x.zone == Zone::Command) { g.commanders[p.get() as usize].iter().find(|k| k.object == o).map_or(0, |k| 2 * u32::from(k.casts)) } else { 0 };
            let c = baylee_ai::spell_price(&view, o, None, &legal, CastModeKind::Normal, printed.with_more_generic(tax));
            if can(o, CastModeKind::Normal, c) { add(o, "spell", c.has_variable()) }
        }
        let equip = |o: ObjectId, k: u32| ability_text(g, o, k).starts_with("equip");
        for &(o, k) in &legal.abilities { if equip(o, k) { add(o, "equip", false) } }
        for &(o, k, c) in &legal.unpaid_abilities { if equip(o, k) && baylee_ai::seat_plan_for_ability(&c, &pool, &view, &legal, o, k, false).is_some() { add(o, "equip", false) } }
        // The most generic mana its planner can make, asked for a card that isn't in play.
        let any = [Loc::Hand(p), Loc::Command(p), Loc::Library(p), Loc::Graveyard(p)].into_iter().flat_map(|z| list(g, z)).next();
        let mut left = 0;
        if let Some(o) = any { while left < 60 && baylee_ai::seat_plan_for_activation(&ManaCost::ZERO.with_more_generic(left + 1), &pool, &view, &legal, o, false).is_some() { left += 1 } }
        (out, left)
    }

    /// Before an answer: what the question allows, and what things are called now.
    pub fn before(&mut self, s: &mut Session) {
        let t = cpu();
        let q = s.bench_engine().pending().clone();
        if let Pending::Priority { player, .. } = &q {
            let g = s.bench_engine().state();
            if g.turn.active == *player && g.turn.phase == Phase::SecondMain && list(g, Loc::Stack).is_empty() {
                let played = g.players[player.get() as usize].lands_played_this_turn;
                let (l, left) = Self::playable(s, *player);
                self.main = Some(json!({"e": "main_end", "seat": player.get(), "playable": l.into_iter().map(|x| x.1).collect::<Vec<_>>(), "lands_played": played, "mana_left": left}));
            }
        }
        let g = s.bench_engine().state();
        self.extra = g.extra_turns.front().copied();
        self.was.clear();
        for o in list(g, Loc::Battlefield).into_iter().chain(list(g, Loc::Stack)) {
            let x = g.object(o).unwrap();
            if x.kind == ObjectKind::AbilityOnStack { continue }
            let w = Was { name: called_now(g, o), id: self.id(g, o), seat: x.controller.get() as usize };
            self.named.insert(o, w.name.clone());
            self.was.insert(o, w);
        }
        match &q {
            Pending::ChooseAttackers { player, attackers, defenders, limits, .. } => {
                let could: Vec<Value> = attackers.iter().map(|a| {
                    let d = limits.iter().find(|l| l.creature == *a).map_or(defenders, |l| &l.defenders);
                    let mut to: Vec<usize> = d.iter().filter(|d| matches!(d, Defender::Player(_))).map(|d| Self::defender(g, *d)).collect(); to.dedup();
                    json!({"id": self.id(g, *a), "to": to})
                }).collect();
                self.attack = Some(json!({"e": "attack", "seat": player.get(), "could_attack": could, "state": self.state(g)}));
            }
            Pending::ChooseBlockers { player, blockers, .. } => {
                let could: Vec<Value> = blockers.iter().filter(|b| !b.attackers.is_empty()).map(|b| { let mut v = self.card(g, b.blocker); v["attackers"] = b.attackers.iter().map(|a| json!(self.id(g, *a))).collect(); v }).collect();
                self.defending.insert(player.get() as usize, json!({"e": "block", "seat": player.get(), "could_block": could, "blocks": [], "asked": true}));
            }
            _ => {}
        }
        baylee_engine::bench::SAID.with(|x| x.borrow_mut().clear());
        baylee_engine::bench::RESOLVING.with(|x| x.borrow_mut().clear());
        baylee_engine::bench::CHECKED.with(|x| x.borrow_mut().clear());
        self.cpu += cpu() - t;
    }

    /// Blocks are complete when the next thing happens in combat.
    fn blocks(&mut self) { for (_, mut b) in std::mem::take(&mut self.defending) { b.as_object_mut().unwrap().remove("asked"); self.rows.push(b) } }

    /// After an answer: what the journal says has happened.
    pub fn after(&mut self, s: &mut Session) {
        let t = cpu();
        for (p, a) in baylee_engine::bench::SAID.with(|x| x.borrow().clone()) {
            if matches!(a, PlayerAction::CastSpell { .. } | PlayerAction::ActivateAbility { .. }) { self.cur = None }
            let g = s.bench_engine().state();
            let o = match a { PlayerAction::CastSpell { card } | PlayerAction::PlayLand { card } => card, PlayerAction::ActivateManaAbility { source } | PlayerAction::ActivateAbility { source, .. } => source, _ => continue };
            self.doing = self.look(g, o).map(|w| (w.name, p.get() as usize));
        }
        let begun = baylee_engine::bench::RESOLVING.with(|x| x.borrow().clone());
        let checked = baylee_engine::bench::CHECKED.with(|x| x.borrow().clone());
        let base = self.seen;
        let journal = &s.bench_engine().state().journal;
        let all = journal.entries()[self.seen..].to_vec();
        self.seen = journal.len();
        for (i, j) in all.iter().enumerate() {
            let g = s.bench_engine().state();
            if self.attack.is_some() && !matches!(j.event, GameEvent::BecameAttacker { .. } | GameEvent::ObjectTapped { .. } | GameEvent::Banded { .. } | GameEvent::LifeChanged { cause: Cause::TurnBased, .. } | GameEvent::ManaExpended { .. }) { self.declared() }
            for b in begun.iter().filter(|b| b.0 == base + i) { self.cur = self.source(g, b.2, b.3); self.doing = None }
            let named = |v: &mut Value, by: &Source| if let Some((n, k)) = by { v["by_name"] = json!(n); v["by_seat"] = json!(k) };
            match &j.event {
                GameEvent::TurnStarted { number, active } => {
                    if let Some(m) = self.main.take() { self.rows.push(m) }
                    self.blocks(); self.attacked = false; self.hurt.clear();
                    let st = self.state(g);
                    self.rows.push(json!({"e": "turn", "n": number, "seat": active.get(), "extra": self.extra == Some(*active), "state": st}));
                }
                GameEvent::StepChanged { active, phase, step } => {
                    self.cur = None; self.doing = None;
                    if !self.defending.is_empty() && !matches!(step, Step::DeclareBlockers | Step::DeclareAttackers) { self.blocks() }
                    if *phase == Phase::SecondMain && !self.attacked { // nothing could attack, so the engine did not ask
                        self.attacked = true;
                        let st = self.state(g);
                        self.rows.push(json!({"e": "attack", "seat": active.get(), "attackers": [], "could_attack": [], "state": st}));
                    }
                    if matches!(step, Step::End) { if let Some(m) = self.main.take() { self.rows.push(m) } }
                }
                GameEvent::LandPlayed { object, player } => { let v = self.look(g, *object); let mut r = json!({"e": "land", "seat": player.get()}); if let Some(w) = v { r["id"] = json!(w.id); r["name"] = json!(w.name) } self.rows.push(r) }
                GameEvent::SpellCast { object, player, .. } => {
                    self.was.remove(object);
                    let Some(w) = self.look(g, *object) else { continue };
                    let targets = self.targets(g, *object);
                    let mut r = json!({"e": "cast", "seat": player.get(), "id": w.id, "name": w.name, "targets": targets});
                    if def_of(g, *object).is_some_and(|d| d.faces[g.object(*object).unwrap().face_index as usize % d.faces.len()].mana_cost.has_variable()) { r["x"] = json!(g.object(*object).unwrap().x_value) }
                    if let Some(z) = self.from.get(object) { r["from"] = json!(zone(*z)) }
                    let mut could = serde_json::Map::new();
                    for i in Self::alive(g).into_iter().filter(|&i| seat(i) != *player) {
                        let (l, _) = Self::playable(s, seat(i));
                        let g = s.bench_engine().state();
                        could.insert(i.to_string(), l.into_iter().filter(|(o, v)| v["kind"] != "land" && v["kind"] != "equip" && def_of(g, *o).is_some_and(|d| d.faces[0].types.contains(TypeSet::INSTANT))).map(|x| x.1["name"].clone()).collect());
                    }
                    r["could_respond"] = Value::Object(could);
                    self.rows.push(r);
                }
                GameEvent::AbilityActivated { ability, source, player, mana_ability: false, .. } => {
                    let o = source.object;
                    let mut r = json!({"e": "activate", "seat": player.get(), "targets": ability.map_or(vec![], |a| self.targets(g, a.object))});
                    if let Some(w) = self.look(g, o) { r["id"] = json!(w.id); r["name"] = json!(w.name) }
                    let k = baylee_engine::bench::SAID.with(|x| x.borrow().iter().rev().find_map(|(_, a)| if let PlayerAction::ActivateAbility { source, ability_index } = a { (*source == o).then_some(*ability_index) } else { None }));
                    if let Some(k) = k { self.from.insert(o, Zone::Battlefield); if ability_text(g, o, k).starts_with("equip") { r["equip"] = json!(true) } }
                    self.rows.push(r);
                }
                GameEvent::SpellCountered { object } => { let mut r = json!({"e": "countered"}); if let Some(w) = self.look(g, *object) { r["id"] = json!(w.id); r["name"] = json!(w.name) } named(&mut r, &self.cur); self.rows.push(r) }
                GameEvent::BecameAttacker { object, defending } => {
                    let to = Self::defender(g, *defending);
                    let mut v = self.card(g, *object); v["to"] = json!(to);
                    if let Defender::Planeswalker(o) | Defender::Battle(o) = defending { if let Some(w) = self.look(g, *o) { v["at"] = json!({"id": w.id, "name": w.name}) } }
                    if let Some(a) = &mut self.attack { if a["attackers"].is_null() { a["attackers"] = json!([]) } a["attackers"].as_array_mut().unwrap().push(v) }
                    if self.attack.is_some() || !self.defending.is_empty() { self.defending.entry(to).or_insert_with(|| json!({"e": "block", "seat": to, "could_block": [], "blocks": []})); }
                }
                GameEvent::BecameBlocker { object, attacker } => {
                    let who = g.object(*object).map_or(0, |x| x.controller.get() as usize);
                    let v = json!({"blocker": self.id(g, *object), "attacker": self.id(g, *attacker)});
                    if let Some(b) = self.defending.get_mut(&who) { b["blocks"].as_array_mut().unwrap().push(v) }
                }
                GameEvent::DamageDealt { source, target, amount, is_combat } => {
                    if *is_combat { self.blocks() }
                    let by = source.and_then(|o| self.look(g, o).or_else(|| self.named.get(&o).map(|n| Was { name: n.clone(), id: 0, seat: 99 })));
                    let to = match target { DamageTarget::Player(p) => json!({"player": p.get()}), DamageTarget::Object(o) => self.look(g, *o).map_or(json!({}), |w| json!({"id": w.id, "name": w.name, "seat": w.seat})) };
                    let mut r = json!({"e": "damage", "to": to, "amount": amount, "combat": is_combat});
                    if let Some(w) = &by { if w.id > 0 { r["id"] = json!(w.id) } r["name"] = json!(w.name); if w.seat < 99 { r["seat"] = json!(w.seat) } }
                    let by = by.filter(|w| w.seat < 99).map(|w| (w.name, w.seat)); // a source that is gone has no known controller
                    match target { DamageTarget::Player(p) => { self.hit.insert(p.get() as usize, by); } DamageTarget::Object(o) => { self.hurt.insert(*o, by); } }
                    self.rows.push(r);
                }
                GameEvent::LifeChanged { player, old, new, cause } => {
                    if new < old && matches!(all.get(i + 1).map(|x| &x.event), Some(GameEvent::DamageDealt { target: DamageTarget::Player(p), .. }) if p == player) { continue }
                    if new == old { continue }
                    let by = match cause { Cause::Cost => self.doing.clone().or(self.cur.clone()), Cause::Spell | Cause::Ability | Cause::Effect => self.cur.clone(), _ => None };
                    let mut r = json!({"e": "life", "seat": player.get(), "amount": new - old});
                    if let Some((n, k)) = &by { r["name"] = json!(n); r["by_seat"] = json!(k) }
                    if *cause == Cause::Cost { r["paid"] = json!(true) }
                    if new < old { self.hit.insert(player.get() as usize, by); }
                    self.rows.push(r);
                }
                GameEvent::ZoneChanged { object, from, to, cause, .. } => {
                    self.from.insert(*object, *from);
                    if *from == Zone::Stack && *to == Zone::Battlefield { // the permanent keeps its spell's number
                        if let (Some(&n), Some(x)) = (self.last.get(object), g.object(*object)) { self.ids.insert((*object, x.version), n); }
                    }
                    let was = self.was.get(object).cloned();
                    if *from == Zone::Battlefield {
                        let owner_out = g.object(*object).is_some_and(|x| g.players[x.owner.get() as usize].has_lost());
                        if *cause != Cause::PlayerLeft && !owner_out {
                            let d = j.departure.as_deref();
                            let (why, by) = if d.is_some_and(|d| d.sacrificed) || *cause == Cause::Cost && *to == Zone::Graveyard { ("sacrifice", if *cause == Cause::Cost { self.doing.clone().or(self.cur.clone()) } else { self.cur.clone() }) }
                                else if *cause == Cause::Destroy { if checked.contains(&(base + i)) { ("damage", self.hurt.get(object).cloned().flatten()) } else { ("destroy", self.cur.clone()) } }
                                else if *cause == Cause::StateBased { if d.is_some_and(|d| d.toughness <= 0) && *to != Zone::Exile && self.look(g, *object).is_some() && g.object(*object).is_none_or(|x| x.base.types.contains(TypeSet::CREATURE)) { ("toughness", None) } else { ("other", None) } }
                                else { (match to { Zone::Exile => "exile", Zone::Hand => "bounce", _ => "other" }, if *cause == Cause::Cost { self.doing.clone().or(self.cur.clone()) } else { self.cur.clone() }) };
                            let mut r = json!({"e": "leave", "to": zone(*to), "why": why});
                            if let Some(w) = &was { r["id"] = json!(w.id); r["name"] = json!(w.name) } else { // it also entered during this answer
                                let n = self.ids.len() as u64 + 1;
                                r["id"] = json!(self.last.get(object).copied().unwrap_or_else(|| *self.ids.entry((*object, u32::MAX)).or_insert(n)));
                                if g.object(*object).is_some() { r["name"] = json!(called_now(g, *object)) } else if let Some(n) = self.named.get(object) { r["name"] = json!(n) }
                            }
                            if let Some(d) = d { r["seat"] = json!(d.controller.get()) } else if let Some(w) = &was { r["seat"] = json!(w.seat) }
                            named(&mut r, &by);
                            self.rows.push(r);
                        }
                    }
                    if *from == Zone::Battlefield || *from == Zone::Stack || *to == Zone::Battlefield { /* later lines of this answer still mean the old object */ if *to == Zone::Battlefield || *to == Zone::Stack { self.was.remove(object); } }
                }
                GameEvent::Discarded { object, player, .. } => {
                    let clean = g.turn.step == Step::Cleanup && self.cur.is_none();
                    let cause = all[..i].iter().rev().chain(all[i..].iter()).find_map(|x| if let GameEvent::ZoneChanged { object: o, from: Zone::Hand, cause, .. } = &x.event { (o == object).then_some(*cause) } else { None });
                    self.rows.push(json!({"e": "discard", "seat": player.get(), "name": called_now(g, *object), "why": if clean || cause == Some(Cause::TurnBased) { "hand size" } else if cause == Some(Cause::Cost) { "cost" } else { "effect" }}));
                }
                GameEvent::PlayerLost { player, reason } => {
                    let i = player.get() as usize;
                    let mut r = json!({"e": "lose", "seat": i, "life": g.players[i].life});
                    let (why, by) = match reason {
                        LossReason::Life => ("life", self.hit.get(&i).cloned().flatten()),
                        LossReason::CommanderDamage => ("commander damage", g.players[i].commander_damage.iter().find(|d| d.1 >= 21).map(|d| (face(&whole(g, d.0)), g.object(d.0).map_or(0, |x| x.owner.get() as usize)))),
                        LossReason::Poison => ("poison", self.hit.get(&i).cloned().flatten()),
                        LossReason::EmptyDraw => ("library", self.cur.clone()),
                        LossReason::Conceded => ("card", None), LossReason::Effect => ("card", self.cur.clone()),
                    };
                    r["why"] = json!(why); named(&mut r, &by); self.rows.push(r);
                }
                _ => {}
            }
        }
        // A resolution that has written nothing yet but is asking a question.
        if let Some(b) = begun.iter().rfind(|b| b.0 >= base + all.len()) { let g = s.bench_engine().state(); self.cur = self.source(g, b.2, b.3) }
        if let Pending::GameOver(r) = s.bench_engine().pending() { if let Some(baylee_engine::win::Victor::Player(p)) = r.winner { self.winner = Some(p.get() as usize) } }
        if self.attack.is_some() && !matches!(s.bench_engine().pending(), Pending::ChooseAttackers { .. }) { self.declared() }
        self.cpu += cpu() - t;
    }
    fn declared(&mut self) {
        let mut a = self.attack.take().unwrap();
        if a["attackers"].is_null() { a["attackers"] = json!([]) }
        self.attacked = true;
        self.rows.push(a);
    }
    pub fn finish(&mut self) { self.blocks(); if let Some(m) = self.main.take() { self.rows.push(m) } }
}
