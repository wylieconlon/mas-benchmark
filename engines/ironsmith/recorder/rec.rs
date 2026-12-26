//! Writes down what happens in a full game, for the penalty rules. It only reads the game:
//! questions like "what could it cast" are asked on a copy.
use super::*;
use ironsmith::ability::AbilityKind;
use ironsmith::events::{self as ev, DamageTarget, EventCause};
use ironsmith::facts::FactLog;
use ironsmith::provenance::{ProvNodeId, ProvenanceNodeKind as Pk};
use ironsmith::static_abilities::StaticAbilityId as Sid;
use ironsmith::triggers::TriggerEvent;
use ironsmith_core::ActivatedAbilityKeyword;
use std::sync::Mutex;

/// The real game's log as of the last decision, for a game that has to be stopped from outside.
pub static LAST: Mutex<Option<FactLog>> = Mutex::new(None);
/// CPU seconds spent writing things down, when the last step ended, and whether the recorder is at work now.
pub static CLOCK: Mutex<(f64, f64, bool)> = Mutex::new((0.0, 0.0, false));
pub fn step() { let mut c = CLOCK.lock().unwrap(); c.1 = cpu(); c.2 = false }
fn begin() -> f64 { let t = cpu(); let mut c = CLOCK.lock().unwrap(); c.1 = t; c.2 = true; t }

fn oid(o: ObjectId) -> Value { json!(o.0) }
fn who(g: &GameState, o: ObjectId) -> (Value, Value) { (g.object(o).map_or(Value::Null, |x| json!(x.name.to_string())), g.current_controller(o).map_or(Value::Null, |p| json!(p.index()))) }
fn src(g: &GameState, o: Option<ObjectId>) -> Value { match o { None => Value::Null, Some(o) => { let (n, s) = who(g, o); json!({"id": oid(o), "name": n, "seat": s}) } } }
fn chain(g: &GameState, p: ProvNodeId) -> Value {
    let gr = g.provenance_graph(); let mut n = gr.node(p);
    for _ in 0..40 { let Some(x) = n else { break };
        if let Pk::EffectExecution { source, controller } | Pk::TriggerMatched { source, controller } = &x.kind { let mut v = src(g, Some(*source)); v["seat"] = json!(controller.index()); return v }
        n = x.parent.and_then(|i| gr.node(i)); }
    Value::Null
}
fn cause(g: &GameState, c: &EventCause) -> Value { let mut s = src(g, c.source.or(c.resolving_spell)); if let (Some(p), true) = (c.source_controller, s.is_object()) { s["seat"] = json!(p.index()) } json!({"type": format!("{:?}", c.cause_type), "by": s}) }
fn types(t: &[CardType]) -> Vec<String> { t.iter().map(|t| format!("{t:?}").to_lowercase()).collect() }
pub fn phase(g: &GameState) -> String { match (g.turn.phase, g.turn.step) { (Phase::FirstMain, _) => "main1".into(), (Phase::NextMain, _) => "main2".into(), (_, Some(s)) => format!("{s:?}").to_lowercase(), (p, _) => format!("{p:?}").to_lowercase() } }

pub fn hook(g: &GameState, e: &TriggerEvent) -> Option<String> {
    let s = |p: PlayerId| p.index();
    let v = if let Some(c) = e.downcast::<ev::spells::SpellCastEvent>() {
        let mv = g.object(c.spell).and_then(|x| x.mana_cost.as_ref().map(|m| m.mana_value()));
        json!({"k": "cast", "id": oid(c.spell), "name": who(g, c.spell).0, "seat": s(c.caster), "from": format!("{:?}", c.from_zone).to_lowercase(), "mv": mv, "phase": phase(g)})
    } else if let Some(c) = e.downcast::<ev::LandPlayedEvent>() {
        let n = who(g, c.land).0; let n = if n.is_null() { c.snapshot.as_ref().map_or(n, |x| json!(x.name)) } else { n };
        json!({"k": "land", "id": oid(c.land), "name": n, "seat": s(c.player), "from": format!("{:?}", c.from_zone).to_lowercase()})
    } else if let Some(c) = e.downcast::<ev::spells::AbilityActivatedEvent>() {
        if c.is_mana_ability { return None }
        let eq = c.activated_ability.as_ref().is_some_and(|a| matches!(&a.kind, AbilityKind::Activated(a) if a.keyword == Some(ActivatedAbilityKeyword::Equip)));
        json!({"k": "activate", "id": oid(c.source), "name": c.snapshot.as_ref().map_or(who(g, c.source).0, |x| json!(x.name)), "seat": s(c.activator), "equip": eq, "x": c.x_value, "phase": phase(g), "stack": c.stack_entry_provenance.map(|p| p.raw())})
    } else if let Some(c) = e.downcast::<ev::SpellCounteredEvent>() {
        json!({"k": "countered", "id": oid(c.spell), "name": c.snapshot.as_ref().map(|x| x.name.clone()), "seat": s(c.controller), "cause": c.cause.as_ref().map(|c| cause(g, c))})
    } else if let Some(c) = e.downcast::<ev::DamageEvent>() {
        let to = match c.target { DamageTarget::Player(p) => json!({"player": s(p), "left": g.player(p).map(|p| p.life)}), DamageTarget::Object(o) => { let (n, q) = who(g, o); json!({"id": oid(o), "name": n, "seat": q}) } };
        json!({"k": "damage", "by": src(g, Some(c.source)), "cause": cause(g, &c.cause), "to": to, "amount": c.amount, "combat": c.is_combat})
    } else if let Some(c) = e.downcast::<ev::LifeGainEvent>() {
        json!({"k": "life", "seat": s(c.player), "amount": c.amount, "by": if c.source.is_some() { src(g, c.source) } else { chain(g, e.provenance()) }, "left": g.player(c.player).map(|p| p.life)})
    } else if let Some(c) = e.downcast::<ev::LifeLossEvent>() {
        if c.from_damage { return None }
        json!({"k": "life", "seat": s(c.player), "amount": -(c.amount as i64), "paid": c.from_payment, "radiation": c.from_radiation, "by": chain(g, e.provenance()), "left": g.player(c.player).map(|p| p.life)})
    } else if let Some(c) = e.downcast::<ev::ZoneChangeEvent>() {
        if c.from != Zone::Battlefield { return None }
        let l: Vec<Value> = c.objects.iter().map(|&o| match c.snapshots.iter().chain(c.snapshot.iter()).find(|x| x.object_id == o) {
            Some(x) => json!({"id": oid(o), "name": x.name, "seat": x.controller.index(), "token": x.is_token, "mv": x.mana_value(), "types": types(&x.card_types), "power": x.power, "toughness": x.toughness, "player_lost": g.player(x.controller).is_none_or(|p| p.has_lost || !p.is_in_game())}),
            None => json!({"id": oid(o)}) }).collect();
        json!({"k": "leave", "objects": l, "to": format!("{:?}", c.to).to_lowercase(), "cause": cause(g, &c.cause)})
    } else if let Some(c) = e.downcast::<ev::DestroyEvent>() {
        json!({"k": "destroy", "id": oid(c.permanent), "by": src(g, c.source), "cause": c.cause.as_ref().map(|c| cause(g, c))})
    } else if let Some(c) = e.downcast::<ev::SacrificeEvent>() {
        json!({"k": "sacrifice", "id": oid(c.permanent), "by": src(g, c.source), "seat": c.sacrificing_player.map(s)})
    } else if let Some(c) = e.downcast::<ev::other::CardDiscardedEvent>() {
        json!({"k": "discard", "seat": s(c.player), "id": oid(c.card), "name": c.snapshot.as_ref().map_or(who(g, c.card).0, |x| json!(x.name)), "cause": c.cause.as_ref().map(|c| cause(g, c)), "phase": phase(g)})
    } else if let Some(c) = e.downcast::<ev::CardsDrawnEvent>() {
        json!({"k": "draw", "seat": s(c.player), "n": c.cards.len(), "by": chain(g, e.provenance())})
    } else if let Some(c) = e.downcast::<ev::other::PlayerLosesGameEvent>() {
        let p = g.player(c.player)?;
        let most = p.commander_damage.iter().max_by_key(|x| (*x.1, x.0.0)).map(|(o, n)| json!({"id": o.0, "amount": n}));
        json!({"k": "lose", "seat": s(c.player), "life": p.life, "poison": p.poison_counters, "empty": p.attempted_draw_from_empty_library, "commander": most, "by": chain(g, e.provenance())})
    } else { return None };
    Some(v.to_string())
}

fn alive(g: &GameState) -> Vec<PlayerId> { g.players.iter().filter(|p| p.is_in_game() && !p.has_lost).map(|p| p.id).collect() }
pub fn state(g: &GameState) -> Value {
    json!(alive(g).into_iter().map(|me| { let p = g.player(me).unwrap();
        let field: Vec<Value> = g.battlefield.iter().copied().filter(|&o| g.current_controller(o) == Some(me) && !g.is_phased_out(o)).map(|o| {
            let x = g.object(o).unwrap(); let c = g.calculated_characteristics_arc(o); let t = g.calculated_card_types(o);
            let kw: Vec<&str> = [(Sid::Flying, "flying"), (Sid::Reach, "reach"), (Sid::Menace, "menace"), (Sid::Trample, "trample"), (Sid::Deathtouch, "deathtouch"), (Sid::Indestructible, "indestructible"), (Sid::Hexproof, "hexproof"), (Sid::DoubleStrike, "double strike"), (Sid::Unblockable, "can't be blocked"), (Sid::FirstStrike, "first strike"), (Sid::Lifelink, "lifelink"), (Sid::Vigilance, "vigilance"), (Sid::Haste, "haste"), (Sid::Defender, "defender")].into_iter().filter(|k| g.object_has_static_ability_id(o, k.0)).map(|k| k.1).collect();
            let mut v = json!({"id": oid(o), "name": c.map_or(x.name.to_string(), |c| c.name.to_string()), "tapped": g.is_tapped(o), "types": types(&t), "token": x.kind == ObjectKind::Token, "keywords": kw});
            if t.contains(&CardType::Creature) { v["power"] = json!(g.calculated_power(o).unwrap_or(0)); v["toughness"] = json!(g.calculated_toughness(o).unwrap_or(0)); v["damage"] = json!(g.damage_on(o)); v["sick"] = json!(g.is_summoning_sick(o)); }
            if let Some(AttachmentTarget::Object(a)) = x.attached_to { v["attached_to"] = oid(a) }
            v }).collect();
        json!({"seat": me.index(), "life": p.life, "hand": p.hand.iter().map(|&o| nm(g, o)).collect::<Vec<_>>(), "library": p.library.len(), "board": field}) }).collect::<Vec<_>>())
}
fn legal(g: &GameState, me: PlayerId) -> Vec<LegalAction> {
    let mut h = g.clone(); h.turn.priority_player = Some(me);
    compute_legal_actions(&h, me).unwrap_or_default().into_iter().chain(ironsmith::decision::compute_commander_actions(&h, me).unwrap_or_default()).collect()
}
fn is_instant(g: &GameState, o: ObjectId) -> bool { g.object(o).is_some_and(|x| x.card_types.contains(&CardType::Instant)) }

#[derive(Default)]
pub struct Rec { pub on: bool, pub cpu: f64, seen: HashSet<u64>, last_end: Option<(u32, String)>,
    /// The log when time ran out. The turn is then finished with nobody doing anything, and that part isn't play.
    pub cut: Option<FactLog> }
impl Rec {
    /// New spells and abilities on the stack: their targets, X, and who could answer the spell right now.
    pub fn stack(&mut self, g: &GameState) {
        if !self.on { return }
        let t = begin();
        for e in g.stack.iter() {
            if !self.seen.insert(e.provenance.raw()) { continue }
            let tg: Vec<Value> = e.targets.iter().map(|t| match t { Target::Object(o) => src(g, Some(*o)), Target::Player(p) => json!({"player": p.index()}) }).collect();
            let hasx = g.object(e.object_id).and_then(|x| x.mana_cost.as_ref().map(|m| m.has_x())).unwrap_or(false);
            let mut v = json!({"k": "stack", "id": oid(e.object_id), "stack": e.provenance.raw(), "ability": e.is_ability, "seat": e.controller.index(), "targets": tg});
            if !e.is_ability {
                if hasx { v["x"] = json!(e.x_value.unwrap_or(0)) }
                let mut r = serde_json::Map::new();
                for q in alive(g) { if q == e.controller { continue }
                    let any = { let p = g.player(q).unwrap(); p.hand.iter().chain(p.graveyard.iter()).any(|&o| is_instant(g, o)) || g.exile.iter().any(|&o| is_instant(g, o)) || g.command_zone.iter().any(|&o| is_instant(g, o)) };
                    let mut l: Vec<String> = if any { legal(g, q).into_iter().filter_map(|a| match a { LegalAction::CastSpell { spell_id, .. } if is_instant(g, spell_id) => Some(nm(g, spell_id)), _ => None }).collect() } else { vec![] };
                    l.sort(); l.dedup(); r.insert(q.index().to_string(), json!(l)); }
                v["could_respond"] = Value::Object(r);
            }
            g.facts.push(v.to_string());
        }
        *LAST.lock().unwrap() = Some(g.facts.clone());
        self.cpu += cpu() - t; CLOCK.lock().unwrap().0 = self.cpu; step();
    }
    /// The active player has nothing more to do in a main phase.
    pub fn main_end(&mut self, g: &GameState, me: PlayerId) {
        if !self.on || g.turn.active_player != me || !g.stack.is_empty() || !matches!(g.turn.phase, Phase::FirstMain | Phase::NextMain) { return }
        let t = begin();
        let mut l: Vec<Value> = vec![]; let mut had = HashSet::new();
        for a in legal(g, me) {
            let mut one = |o: ObjectId, kind: &str, more: Value| { if !had.insert((o, kind.to_string())) { return }
                let x = g.object(o).unwrap(); let mut v = json!({"id": oid(o), "name": x.name.to_string(), "kind": kind, "types": types(&x.card_types)});
                if x.zone != Zone::Hand && kind != "equip" { v["from"] = json!(format!("{:?}", x.zone).to_lowercase()) }
                if kind != "equip" && kind != "land" && x.mana_cost.as_ref().is_some_and(|m| m.has_x()) { v["x"] = json!(true) }
                for (k, y) in more.as_object().into_iter().flatten() { v[k] = y.clone() } l.push(v) };
            match a {
                LegalAction::PlayLand { land_id } | LegalAction::PlayLandBackFace { land_id } => one(land_id, "land", json!({})),
                LegalAction::CastSpell { spell_id, casting_method, .. } => { let m = format!("{casting_method:?}"); let m = m.split(|c: char| !c.is_alphanumeric()).next().unwrap().to_string(); one(spell_id, if g.is_commander_object(spell_id) { "commander" } else { "spell" }, if m == "Normal" { json!({}) } else { json!({"method": m}) }) }
                LegalAction::ActivateAbility { source, ability_index } => {
                    let eq = g.calculated_characteristics_arc(source).is_some_and(|c| c.abilities.iter().nth(ability_index).is_some_and(|a| matches!(&a.kind, AbilityKind::Activated(a) if a.keyword == Some(ActivatedAbilityKeyword::Equip))));
                    if eq { let at = match g.object(source).unwrap().attached_to { Some(AttachmentTarget::Object(a)) => oid(a), _ => Value::Null }; one(source, "equip", json!({"attached_to": at})) }
                }
                _ => {}
            }
        }
        let s = json!({"k": "main_end", "seat": me.index(), "phase": phase(g), "playable": l, "lands_played": g.player(me).unwrap().lands_played_this_turn}).to_string();
        if self.last_end.as_ref() != Some(&(g.turn.turn_number, s.clone())) { g.facts.push(s.clone()); self.last_end = Some((g.turn.turn_number, s)) }
        self.cpu += cpu() - t; CLOCK.lock().unwrap().0 = self.cpu; step();
    }
    pub fn turn(&mut self, g: &GameState) { if self.on { g.facts.push(json!({"k": "turn", "n": g.turn.turn_number, "seat": g.turn.active_player.index(), "extra": g.turn_store.current_turn_is_extra, "state": state(g)}).to_string()); *LAST.lock().unwrap() = Some(g.facts.clone()) } }
    pub fn attack(&mut self, g: &GameState, c: &AttackersContext, a: &[AttackerDeclaration]) {
        if !self.on { return } let t = begin();
        let at = |t: &AttackTarget| match t { AttackTarget::Player(p) => (Some(p.index()), None), AttackTarget::Planeswalker(o) | AttackTarget::Battle(o) => (g.current_controller(*o).map(|p| p.index()), Some(*o)), _ => (None, None) };
        let could: Vec<Value> = c.attacker_options.iter().map(|o| { let to: BTreeSet<usize> = o.valid_targets.iter().filter_map(|t| match t { AttackTarget::Player(p) => Some(p.index()), _ => None }).collect(); json!({"id": oid(o.creature), "to": to}) }).collect();
        let l: Vec<Value> = a.iter().map(|d| { let (to, w) = at(&d.target); let mut v = json!({"id": oid(d.creature), "name": nm(g, d.creature), "power": g.calculated_power(d.creature), "toughness": g.calculated_toughness(d.creature), "to": to}); if let Some(w) = w { v["at"] = json!({"id": oid(w), "name": nm(g, w)}) } v }).collect();
        g.facts.push(json!({"k": "attack", "seat": c.player.index(), "attackers": l, "could_attack": could, "state": state(g)}).to_string());
        self.cpu += cpu() - t; CLOCK.lock().unwrap().0 = self.cpu; step();
    }
    pub fn block(&mut self, g: &GameState, c: &BlockersContext, a: &[BlockerDeclaration]) {
        if !self.on { return } let t = begin();
        let mut m: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
        for o in &c.blocker_options { for (b, _) in &o.valid_blockers { m.entry(b.0 as u64).or_default().push(o.attacker.0 as u64) } }
        let could: Vec<Value> = m.into_iter().map(|(b, l)| { let o = ObjectId::from_raw(b as _); json!({"id": b, "name": nm(g, o), "power": g.calculated_power(o), "toughness": g.calculated_toughness(o), "attackers": l}) }).collect();
        let on: Vec<Value> = c.blocker_options.iter().map(|o| json!({"id": oid(o.attacker), "need": o.min_blockers})).collect();
        g.facts.push(json!({"k": "block", "seat": c.player.index(), "blocks": a.iter().map(|b| json!({"blocker": oid(b.blocker), "attacker": oid(b.blocking)})).collect::<Vec<_>>(), "could_block": could, "attackers": on}).to_string());
        self.cpu += cpu() - t; CLOCK.lock().unwrap().0 = self.cpu; step();
    }
}

/// One table: what happened, one line each, then an `end` line. A game that a decision never lets go of is written from outside.
pub fn one(path: &str, v: &Value, mode: &str, i: usize, limit: f64, out: &str) {
    let on = std::env::var("NOREC").is_err();
    if on { let _ = ironsmith::facts::HOOK.set(hook); }
    let t = &v["tables"][i]; let name = t["table"].as_str().unwrap().to_string();
    let mut need = BTreeSet::new();
    for d in strs(&t["seats"]) { let k = &v["decks"][d.as_str()]; need.extend(strs(&k["commanders"])); need.extend(k["cards"].as_array().unwrap().iter().map(|c| c[0].as_str().unwrap().to_string())) }
    let cards = Cards::load(path, need);
    let file = format!("{out}/{name}.jsonl");
    let players: Vec<Value> = strs(&t["seats"]).iter().enumerate().map(|(s, d)| json!({"seat": s, "commanders": v["decks"][d.as_str()]["commanders"]})).collect();
    let head = json!({"k": "game", "table": name, "seed": 1, "players": players}).to_string();
    let write = move |l: &[String], end: Value| { let mut s = head.clone(); for x in l { s.push('\n'); s.push_str(x) } s.push('\n'); s.push_str(&end.to_string()); s.push('\n'); std::fs::write(format!("{file}.tmp"), s).unwrap(); std::fs::rename(format!("{file}.tmp"), &file).unwrap(); };
    let t0 = cpu();
    if on { // stops a game whose decision never ends
        let me = std::fs::read_link("/proc/thread-self").unwrap(); let w = write.clone();
        std::thread::spawn(move || loop { std::thread::sleep(std::time::Duration::from_secs(1));
            let c = std::fs::read_to_string(format!("/proc/{}/schedstat", me.display())).ok().and_then(|s| s.split(' ').next().and_then(|x| x.parse::<f64>().ok())).unwrap_or(0.0) / 1e9 - t0;
            let (rec, last, inrec) = *CLOCK.lock().unwrap(); let c = c - rec; let now = c + rec + t0 - last;
            if c > limit * 1.6 + 30.0 || now > 210.0 { let l = LAST.lock().unwrap().as_ref().map(|f| f.lines()).unwrap_or_default(); w(&l, json!({"k": "end", "end": "time", "why": if now > 20.0 { format!("ironsmith was still listing the legal plays of one step after {now:.0} s") } else { "time ran out inside one step".into() }, "in_recorder": inrec, "recording": rec, "cpu": c})); std::process::exit(0) } });
    }
    let mut missing = vec![];
    let mut g = GameState::new((0..4).map(|i| format!("seat{i}")).collect(), 40);
    g.set_commander_damage_loss_enabled(true);
    register(&mut g, &cards);
    let mut ai = player::Player::new(1000 + i as u64);
    let seated = catch_unwind(AssertUnwindSafe(|| {
        for (s, d) in strs(&t["seats"]).iter().enumerate() {
            let k = &v["decks"][d.as_str()]; let cs = strs(&k["commanders"]); let mut deck = vec![];
            for c in &cs { match cards.get(c) { Ok(d) => { let id = g.create_object_from_definition(d, pid(s), Zone::Command); g.set_as_commander(id, pid(s)); deck.push(d.clone()) } Err(e) => missing.push(e) } }
            for c in k["cards"].as_array().unwrap() { let n = c[0].as_str().unwrap(); if cs.iter().any(|x| x == n) { continue } match cards.get(n) { Ok(d) => for _ in 0..c[1].as_u64().unwrap() { g.create_object_from_definition(d, pid(s), Zone::Library); deck.push(d.clone()) }, Err(e) => missing.push(e) } }
            if mode == "search" { ai.set_simulation_seat(pid(s), ForgeProfile::Default, &deck) } else { ai.set_seat(pid(s), ForgeProfile::Default, &deck) }
        }
        for s in 0..4 { g.shuffle_player_library(pid(s)); g.draw_cards(pid(s), 7); }
    }));
    let mut dm = Table { ai, end: t0 + limit, over: false, casts: 0, decisions: 0, think: 0.0, rec: Rec { on, ..Default::default() } };
    let (mut end, mut why, mut winner) = ("finished", String::new(), None);
    if seated.is_err() { end = "crash"; why = "its player crashed while it looked through a deck, before the first turn".into() } else {
        let r = catch_unwind(AssertUnwindSafe(|| {
            let (mut combat, mut q) = (CombatState::default(), TriggerQueue::new());
            for _ in 0..400 {
                dm.rec.turn(&g);
                match execute_turn_with(&mut g, &mut combat, &mut q, &mut dm) {
                    Ok(ExecutionProgress::Complete(())) => {}
                    Ok(ExecutionProgress::GameOver(r)) => { if let ironsmith::decision::GameResult::Winner(p) = r { winner = Some(p.index()) } return }
                    Ok(ExecutionProgress::Pending(p)) => { end = "crash"; why = format!("pending {p:?}").chars().take(200).collect(); return }
                    Err(e) => { end = "crash"; why = format!("error {e:?}").chars().take(200).collect(); return }
                }
                if alive(&g).len() <= 1 { return }
                if dm.over { end = "time"; why = format!("{limit} s of computing"); return }
                g.next_turn();
                if std::env::var("TURNS").is_ok_and(|n| g.turn.turn_number > n.parse().unwrap()) { end = "time"; why = "TURNS".into(); return } // for comparing with and without the recorder
            }
            end = "time"; why = "400 turns".into();
        }));
        if r.is_err() { end = "crash"; why = "the engine or its player crashed".into() }
    }
    if end == "finished" && winner.is_none() { let a = alive(&g); if a.len() == 1 { winner = Some(a[0].index()) } }
    let e = json!({"k": "end", "cut": true, "end": end, "why": why, "winner": winner, "turns": g.turn.turn_number, "missing": missing, "cpu": cpu() - t0, "recording": dm.rec.cpu, "casts": dm.casts, "decisions": dm.decisions,
        "bad": cards.bad, "life": g.players.iter().map(|p| p.life).collect::<Vec<_>>(), "libraries": g.players.iter().map(|p| p.library.iter().map(|&o| nm(&g, o)).collect::<Vec<_>>().join("|").bytes().fold(7u64, |h, b| h.wrapping_mul(1099511628211) ^ b as u64)).collect::<Vec<_>>()});
    println!("{e}");
    if on { write(&dm.rec.cut.as_ref().unwrap_or(&g.facts).lines(), e) }
    std::process::exit(0);
}
