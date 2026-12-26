//! Added for the benchmark: writes down what happens in a game. It reads the game and never changes it: everything that
//! needs the engine's own functions runs on a copy. Copies of a marked game are unmarked, so the player's own look-ahead isn't recorded.
use crate::cast::CastCtx;
use crate::dsl::Ability;
use crate::*;
use crate::types::*;
use serde_json::{json, Map, Value};
use std::cell::RefCell;

#[derive(Default, Debug)]
pub struct Mark(pub bool);
impl Clone for Mark { fn clone(&self) -> Mark { Mark(false) } }

/// Which part of the game loop is running.
#[derive(Clone, Copy, PartialEq, Default)]
enum At { #[default] Other, Cost(CardId, PlayerId), Resolve, Cleanup }

type By = (Option<String>, Option<PlayerId>);
#[derive(Default)]
struct Rec {
    out: Vec<Value>, at: At, src0: Option<CardId>, mana: Option<(CardId, PlayerId)>, from_damage: bool, sba: Vec<(CardId, &'static str)>, sac: Vec<CardId>,
    hit: Vec<By>, poison: Vec<(i32, By)>, empty: Vec<By>, lose_turn: Vec<(PlayerId, By)>, could: Vec<Value>, state: Value,
}
thread_local! { static R: RefCell<Rec> = RefCell::default(); }
fn with<T>(f: impl FnOnce(&mut Rec) -> T) -> T { R.with(|r| f(&mut r.borrow_mut())) }

pub fn start(g: &mut Game) { g.rec = Mark(true); let n = g.players.len(); with(|r| *r = Rec { hit: vec![Default::default(); n], poison: vec![Default::default(); n], empty: vec![Default::default(); n], ..Default::default() }) }
pub fn take() -> Vec<Value> { with(|r| std::mem::take(&mut r.out)) }
pub fn put(v: Value) { with(|r| r.out.push(v)) }

/// Printed front name; tokens are called "Shark 0-0 Blue Flying" and Armies "Army" here, so those get the name the token has in play.
pub fn name(g: &Game, id: CardId) -> String {
    let c = g.card(id);
    let d = if c.token { g.db.def(c.def) } else { g.db.def(c.front) };
    if !d.token { return d.display_name.split(" // ").next().unwrap().to_string() }
    if d.display_name == "Army" { let k: Vec<String> = c.cur.subtypes.iter().map(|s| s.name().to_string()).filter(|s| s != "Army").collect(); return format!("{} Army", k.last().cloned().unwrap_or_default()).trim().to_string() }
    let w: Vec<&str> = d.display_name.split(' ').collect();
    let num = |s: &str| s.chars().all(|c| c.is_ascii_digit() || c == 'X');
    let at = w.iter().position(|x| x.split_once('-').map_or(false, |(a, b)| !a.is_empty() && num(a) && num(b))).unwrap_or(w.len());
    w[..at].join(" ")
}
fn zone(z: Zone) -> String { format!("{z:?}").to_lowercase() }
fn obj(g: &Game, o: &Obj) -> Value {
    match o {
        Obj::Player { id } => json!({"player": id}),
        Obj::Card { id } => json!({"id": id.0, "name": name(g, *id), "seat": seat_of(g, *id)}),
        Obj::Stack { id } => g.stack.iter().find(|s| s.id == *id).map_or(Value::Null, |s| json!({"id": s.source.0, "name": name(g, s.source), "seat": s.controller})),
    }
}
fn seat_of(g: &Game, id: CardId) -> PlayerId { let c = g.card(id); if matches!(c.zone, Zone::Battlefield | Zone::Stack) { c.cur.controller } else { c.owner } }
fn put_by(m: &mut Value, name: &str, seat: &str, b: &By) { if let Some(n) = &b.0 { m[name] = json!(n) } if let Some(s) = b.1 { m[seat] = json!(s) } }

/// What is making this happen: the source of the mana ability, the spell or ability being paid for, or the effect being carried out.
fn cause(g: &Game) -> By {
    let (at, src0, mana) = with(|r| (r.at, r.src0, r.mana));
    let src = g.cause_src.get();
    if let Some((c, p)) = mana { return (Some(name(g, c)), Some(p)) }
    match at {
        // an effect left over from an earlier step isn't the cause of this one
        At::Resolve if src.is_some() => (Some(name(g, src.unwrap())), g.cause_ctl.get()),
        _ if src.is_some() && src != src0 => (Some(name(g, src.unwrap())), g.cause_ctl.get()),
        At::Cost(c, p) => (Some(name(g, c)), Some(p)),
        _ => (None, None),
    }
}
fn paying(g: &Game) -> bool { with(|r| r.mana.is_some() || matches!(r.at, At::Cost(..)) && (g.cause_src.get().is_none() || g.cause_src.get() == r.src0)) }

pub(crate) fn step(g: &Game, run: &Run) {
    if !g.rec.0 { return }
    let at = match run {
        Run::Cast(c) => { let c: &CastCtx = c; if matches!(c.item.kind, ItemKind::Triggered { .. } | ItemKind::Delayed { .. }) { At::Other } else { At::Cost(c.item.source, c.player) } }
        Run::EnterPay { card, .. } | Run::EnterUnless { card, .. } => At::Cost(*card, g.card(*card).cur.controller),
        Run::Resolve(_) => At::Resolve,
        Run::Cleanup => At::Cleanup,
        _ => At::Other,
    };
    with(|r| { r.at = at; r.src0 = g.cause_src.get(); r.sba.clear(); r.from_damage = false });
}
pub(crate) struct ManaGuard(bool);
impl Drop for ManaGuard { fn drop(&mut self) { if self.0 { with(|r| r.mana = None) } } }
pub(crate) fn mana(g: &Game, card: CardId, p: PlayerId) -> ManaGuard { if g.rec.0 { with(|r| r.mana = Some((card, p))) } ManaGuard(g.rec.0) }
pub(crate) fn from_damage(g: &Game, on: bool) { if g.rec.0 { with(|r| r.from_damage = on) } }
pub(crate) fn sba(g: &Game, id: CardId, why: &'static str) { if g.rec.0 { let c = g.card(id); let w = if why == "damage" || c.cur.types.has(CardType::Creature) && c.cur.toughness <= 0 { why } else { "other" }; with(|r| r.sba.push((id, w))) } }
pub(crate) fn empty_draw(g: &Game, p: PlayerId) { if g.rec.0 { let b = cause(g); with(|r| r.empty[p as usize] = b) } }
pub(crate) fn lose_turn(g: &Game, p: PlayerId) { if g.rec.0 { let b = cause(g); with(|r| r.lose_turn.push((p, b))) } }

fn state(g: &Game) -> Value {
    let kws = [(Keyword::Flying, "flying"), (Keyword::Reach, "reach"), (Keyword::Menace, "menace"), (Keyword::Trample, "trample"), (Keyword::Deathtouch, "deathtouch"), (Keyword::DoubleStrike, "double strike"), (Keyword::Indestructible, "indestructible"), (Keyword::Hexproof, "hexproof"), (Keyword::Unblockable, "can't be blocked")];
    g.players.iter().filter(|p| !p.lost).map(|p| {
        let board: Vec<Value> = g.battlefield.iter().copied().filter(|&o| g.card(o).cur.controller == p.id && !g.card(o).phased_out).map(|o| {
            let c = g.card(o);
            let mut m = json!({"id": o.0, "name": name(g, o), "tapped": c.tapped, "keywords": kws.iter().filter(|k| c.cur.kw.has(k.0)).map(|k| k.1).collect::<Vec<_>>()});
            if c.cur.types.has(CardType::Creature) { m["power"] = json!(c.cur.power); m["toughness"] = json!(c.cur.toughness); }
            m
        }).collect();
        json!({"seat": p.id, "life": p.life, "hand": p.hand.iter().map(|&o| name(g, o)).collect::<Vec<_>>(), "library": p.library.len(), "board": board})
    }).collect()
}
fn copy(g: &Game) -> Game { let mut h = g.clone(); h.recompute_layers(); h }

/// Before attackers are declared: what could attack whom.
pub(crate) fn attack_from(g: &Game) {
    if !g.rec.0 { return }
    let h = copy(g);
    let could = h.attacker_options(h.active).iter().map(|o| json!({"id": o.card.0, "to": o.players})).collect();
    let s = state(&h);
    with(|r| { r.could = could; r.state = s });
}
pub(crate) fn attack(g: &Game, attacks: &[(CardId, Obj)]) {
    if !g.rec.0 { return }
    let list: Vec<Value> = attacks.iter().map(|(c, o)| {
        let k = g.card(*c);
        let mut m = json!({"id": c.0, "name": name(g, *c), "power": k.cur.power, "toughness": k.cur.toughness});
        match o { Obj::Player { id } => m["to"] = json!(id), Obj::Card { id } => { m["to"] = json!(seat_of(g, *id)); m["at"] = json!({"id": id.0, "name": name(g, *id)}) } _ => {} }
        m
    }).collect();
    let seat = g.active;
    with(|r| { let (c, s) = (std::mem::take(&mut r.could), r.state.take()); r.out.push(json!({"e": "attack", "seat": seat, "attackers": list, "could_attack": c, "state": s})) });
}
pub(crate) fn block(g: &Game, p: PlayerId, options: &[BlockerOpt], pairs: &[(CardId, CardId)]) {
    if !g.rec.0 { return }
    let could: Vec<Value> = options.iter().map(|o| { let c = g.card(o.card); json!({"id": o.card.0, "name": name(g, o.card), "power": c.cur.power, "toughness": c.cur.toughness, "attackers": o.can_block.iter().map(|a| a.0).collect::<Vec<_>>()}) }).collect();
    put(json!({"e": "block", "seat": p, "blocks": pairs.iter().map(|(b, a)| json!({"blocker": b.0, "attacker": a.0})).collect::<Vec<_>>(), "could_block": could}));
}
pub(crate) fn main_end(g: &Game) {
    if !g.rec.0 || !g.alive(g.active) { return }
    let (h, p) = (copy(g), g.active);
    let mut seen = vec![];
    let mut play = vec![];
    for a in h.legal_actions(p) {
        let (card, kind) = match a {
            Action::PlayLand { card } | Action::PlayLandFace { card } => (card, "land"),
            Action::Cast { card, .. } => (card, if h.card(card).is_commander && h.card(card).zone == Zone::Command { "commander" } else { "spell" }),
            Action::Activate { card, ability } if h.is_equip_action(card, ability) => (card, "equip"),
            _ => continue,
        };
        if seen.contains(&(card, kind)) { continue }
        seen.push((card, kind));
        play.push(json!({"name": name(&h, card), "kind": kind, "id": card.0, "x": kind != "land" && kind != "equip" && h.db.def(h.card(card).front).cost.has_x(), "from": zone(h.card(card).zone)}));
    }
    let mut by_card: std::collections::BTreeMap<u32, u32> = Default::default();
    for m in h.mana_sources(p) { let n = m.outputs.iter().map(|o| o.iter().map(|x| x.1 as u32).sum::<u32>()).max().unwrap_or(0); let e = by_card.entry(m.card.0).or_default(); *e = (*e).max(n); }
    let left = by_card.values().sum::<u32>() + h.players[p as usize].pool.0.iter().map(|n| *n as u32).sum::<u32>();
    put(json!({"e": "main_end", "seat": p, "playable": play, "lands_played": h.players[p as usize].lands_played, "mana_left": left}));
}

/// Called with every event, before the engine acts on it.
pub(crate) fn event(g: &Game, e: &Event) {
    match e {
        Event::TurnBegin { turn, player } => { let s = state(&copy(g)); put(json!({"e": "turn", "n": turn, "seat": player, "extra": g.in_extra_turn, "state": s})) }
        Event::LandPlayed { card, player, .. } => put(json!({"e": "land", "seat": player, "id": card.0, "name": name(g, *card)})),
        Event::Cast { card, player } => {
            let Some(it) = g.stack.iter().rev().find(|s| s.source == *card) else { return };
            let h = copy(g);
            let mut can = Map::new();
            for q in h.players.iter().filter(|q| q.id != *player && !q.lost) {
                let mut l: Vec<String> = h.legal_actions(q.id).iter().filter_map(|a| match a { Action::Cast { card, .. } => Some(*card), _ => None }).filter(|c| { let d = h.def_of(*c); d.types.has(CardType::Instant) || d.oracle_text.to_lowercase().contains("counter target") }).map(|c| name(&h, c)).collect();
                l.sort(); l.dedup();
                can.insert(q.id.to_string(), json!(l));
            }
            let mut m = json!({"e": "cast", "seat": player, "id": card.0, "name": name(g, *card), "targets": it.targets.iter().map(|t| obj(g, &t.obj)).collect::<Vec<_>>(), "could_respond": can});
            if let Some(z) = g.card(*card).cast_from { m["from"] = json!(zone(z)) }
            let d = g.db.def(it.def);
            if d.cost.has_x() { m["x"] = json!(it.x) }
            let face = d.display_name.split(" // ").next().unwrap();
            if m["name"] != face { m["face"] = json!(face) }
            put(m)
        }
        Event::Activated { card, ability, player, mana: false, .. } => {
            let t = g.stack.iter().rev().find(|s| s.source == *card).map_or(vec![], |s| s.targets.iter().map(|t| obj(g, &t.obj)).collect());
            put(json!({"e": "activate", "seat": player, "id": card.0, "name": name(g, *card), "ability": ability, "targets": t, "equip": g.is_equip_action(*card, *ability)}))
        }
        Event::Countered { card, by } => { let mut m = json!({"e": "countered", "id": card.0, "name": name(g, *card)}); let mut b = cause(g); if by.is_some() { b.1 = *by } put_by(&mut m, "by_name", "by_seat", &b); put(m) }
        Event::Damage { source, target, amount, combat } => {
            let mut m = json!({"e": "damage", "to": obj(g, target), "amount": amount, "combat": combat});
            let ctl = g.dmg_log.last().and_then(|d| d.source_ctrl);
            let by = (source.map(|s| name(g, s)), ctl);
            if let Some(s) = source { m["id"] = json!(s.0) }
            put_by(&mut m, "name", "seat", &by);
            if let Obj::Player { id } = target { let now = g.players[*id as usize].poison; with(|r| { let k = &mut r.poison[*id as usize]; if now > k.0 { *k = (now, by.clone()) } r.hit[*id as usize] = by }) }
            put(m)
        }
        Event::PlayerCounters { player, kind: CounterKind::Poison, by, .. } => { let mut b = cause(g); if by.is_some() { b.1 = *by } let n = g.players[*player as usize].poison; with(|r| r.poison[*player as usize] = (n, b)) }
        Event::Life { player, delta } => {
            if *delta < 0 && with(|r| r.from_damage) { return }
            let b = cause(g);
            let mut m = json!({"e": "life", "seat": player, "amount": delta, "paid": *delta < 0 && paying(g)});
            put_by(&mut m, "name", "by_seat", &b);
            if *delta < 0 { with(|r| r.hit[*player as usize] = b) }
            put(m)
        }
        Event::LifePaid { player, .. } => with(|r| if let Some(m) = r.out.last_mut() { if m["e"] == "life" && m["seat"] == json!(player) && m["amount"].as_i64() < Some(0) { m["paid"] = json!(true) } }),
        Event::Moved { card, from: Zone::Battlefield, to } if *to != Zone::Battlefield => {
            let c = g.card(*card);
            if g.players[c.owner as usize].lost { return }
            let Some(l) = g.lki_slot.as_ref().filter(|l| l.card == *card) else { return };
            let known = with(|r| r.sba.iter().rposition(|x| x.0 == *card).map(|i| r.sba.remove(i).1));
            let sac = with(|r| r.sac.iter().position(|x| x == card).map(|i| r.sac.remove(i)).is_some());
            let why = known.unwrap_or(if g.cause_destroy.get() { "destroy" } else if sac { "sacrifice" } else { match to { Zone::Exile => "exile", Zone::Hand => "bounce", _ => "other" } });
            let by = match why {
                "damage" => g.dmg_log.iter().rev().find(|d| d.target == Obj::card(*card)).map_or((None, None), |d| (d.source.map(|s| name(g, s)), d.source_ctrl)),
                "toughness" => g.effects.iter().rev().find(|x| matches!(x.modif, Modif::Pump { toughness, .. } if toughness < 0) && x.affects.iter().any(|a| a.0 == *card)).map(|x| (Some(name(g, x.source)), Some(x.controller)))
                    .or_else(|| g.counters_log.iter().rev().find(|x| x.0 == *card && x.2 == CounterKind::MinusOneMinusOne).map(|x| (None, x.3))).unwrap_or_default(),
                _ => cause(g),
            };
            let mut m = json!({"e": "leave", "id": card.0, "name": name(g, *card), "seat": l.controller, "to": zone(*to), "why": why, "creature": l.derived.types.has(CardType::Creature)});
            put_by(&mut m, "by_name", "by_seat", &by);
            put(m)
        }
        Event::Sacrificed { card, .. } => with(|r| {
            let n = r.out.len();
            // most of the engine moves the card first, some of it says "sacrificed" first
            match r.out[n.saturating_sub(12)..].iter_mut().rev().find(|m| m["e"] == "leave" && m["id"] == json!(card.0) && m["why"] != "sacrifice") { Some(m) if g.card(*card).zone != Zone::Battlefield => m["why"] = json!("sacrifice"), _ => r.sac.push(*card) }
        }),
        Event::Discarded { card, player, .. } => {
            let why = if with(|r| r.at == At::Cleanup) { "hand size" } else if paying(g) { "cost" } else { "effect" };
            let mut m = json!({"e": "discard", "seat": player, "id": card.0, "name": name(g, *card), "why": why});
            if why != "hand size" { put_by(&mut m, "by_name", "by_seat", &cause(g)) }
            put(m)
        }
        Event::Lost { player, reason } => {
            let i = *player as usize;
            let (why, by) = match reason.as_str() {
                "life total 0 or less" => ("life", with(|r| r.hit[i].clone())),
                "drew from an empty library" => ("library", with(|r| r.empty[i].clone())),
                "ten poison counters" => ("poison", with(|r| r.poison[i].1.clone())),
                "21 commander damage" => ("commander damage", g.players[i].commander_damage.iter().find(|x| x.1 >= g.cfg.commander_damage).map_or((None, None), |x| (Some(name(g, x.0)), Some(g.card(x.0).owner)))),
                "lost at the end of an extra turn" => ("card", with(|r| r.lose_turn.iter().rev().find(|x| x.0 == *player).map(|x| x.1.clone())).unwrap_or_default()),
                _ => ("card", cause(g)),
            };
            let mut m = json!({"e": "lose", "seat": player, "why": why, "life": g.players[i].life, "reason": reason});
            put_by(&mut m, "by_name", "by_seat", &by);
            put(m)
        }
        _ => {}
    }
}

impl Game {
    fn is_equip_action(&self, card: CardId, ability: u16) -> bool { self.ability_owned(card, ability).as_ref().map_or(false, |a: &Ability| self.is_equip_for(card, a)) }
}
