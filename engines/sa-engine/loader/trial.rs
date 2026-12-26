//! Trial harness for SA-engine: `trial cards IN.json CARDS`, `trial rules RULES.json CARDS [id]`,
//! `trial games IN.json CARDS random|simple N [table prefix]`.
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::Arc;
use std::time::Instant;

use mtg_engine::card::{CardType, CounterKind, Keyword};
use mtg_engine::db::CardLibrary;
use mtg_engine::decision::{AltCast, Opt, Purpose};
use mtg_engine::dev::{CardSpec, PlayerSpec, StateSpec};
use mtg_engine::seat::CommanderRules;
use mtg_engine::target_effects::{slot_effects, TargetEffect};
use mtg_engine::{Action, CardDb, CardDef, Choices, Decision, DevOp, Event, Game, ObjectId, PlayerId, Step, Target, Zone};
use serde_json::{json, Value};

fn front(n: &str) -> String { n.split(" // ").next().unwrap().to_lowercase() }
fn same(a: &str, b: &str) -> bool { front(a) == front(b) }
fn strs(v: &Value) -> Vec<String> { v.as_array().into_iter().flatten().map(|x| x.as_str().unwrap().to_string()).collect() }

/// The engine names two-faced cards by their front, split cards by "A // B".
fn card(lib: &CardLibrary, name: &str) -> Result<Arc<CardDef>, String> {
    lib.with_db(|db| {
        let full = db.get(name);
        if full.is_ok() || !name.contains(" // ") { return full; }
        db.get(name.split(" // ").next().unwrap()).map_err(|e| format!("{e} / {}", full.unwrap_err()))
    })
}

fn load(lib: &Arc<CardLibrary>, s: &Value) -> Result<(Game, HashMap<String, ObjectId>), String> {
    let seats = s["players"].as_array().unwrap();
    let mut g = Game::new(seats.len(), 1);
    g.set_commander_rules(CommanderRules::COMMANDER);
    g.set_card_library(lib.clone());
    for (i, p) in seats.iter().enumerate() {
        for c in strs(&p["command"]) { g.add_commander(PlayerId(i as u8), card(lib, &c)?); }
    }
    let active = PlayerId(s["active"].as_u64().unwrap() as u8);
    let turn = s["turn"].as_u64().unwrap() as u32;
    let mut spec = StateSpec { turn: Some(turn), active: Some(active), step: Some(Step::Main1), ..Default::default() };
    let mut ids: HashMap<String, u32> = HashMap::new();
    let mut field: Vec<Vec<CardSpec>> = vec![vec![]; seats.len()];
    let mut order: Vec<Vec<Option<String>>> = vec![vec![]; seats.len()];
    let mut next = 1;
    for p in seats { for b in p["battlefield"].as_array().into_iter().flatten() { if let Some(k) = b["id"].as_str() { ids.insert(k.into(), next); next += 1; } } }
    let auras: HashSet<String> = seats.iter().flat_map(|p| p["battlefield"].as_array().into_iter().flatten().filter_map(|b| b["attached_to"].as_str()).map(String::from)).collect();
    for (i, p) in seats.iter().enumerate() {
        for b in p["battlefield"].as_array().into_iter().flatten() {
            let name = b["name"].as_str().unwrap();
            let token = !b["token"].is_null();
            let def = if token { lib.token("w_1_1_soldier").ok_or("no soldier token")? } else { card(lib, name)? };
            let counters = b["counters"].as_object().into_iter().flatten().map(|(k, n)| {
                let kind = match k.as_str() { "+1/+1" => CounterKind::P1P1, "-1/-1" => CounterKind::M1M1, o => CounterKind::Named(o.to_uppercase()) };
                (kind, n.as_i64().unwrap() as i32)
            }).collect();
            let mut at = i;
            let mut links = mtg_engine::dev::CardLinks::default();
            if let Some(o) = b["owner"].as_u64() {
                // A stolen permanent with an Aura on it goes to its owner; the Aura takes it.
                if b["id"].as_str().is_some_and(|k| auras.contains(k)) { at = o as usize } else { links.owner = Some(PlayerId(o as u8)) }
            }
            order[at].push(b["id"].as_str().map(String::from));
            field[at].push(CardSpec { def, token, tapped: b["tapped"] == true, sick: b["sick"] == true, counters, damage: 0, id: b["id"].as_str().map(|k| ids[k]), attached_to: b["attached_to"].as_str().map(|k| ids[k]), links });
        }
    }
    for (i, p) in seats.iter().enumerate() {
        let pile = |key: &str| -> Result<Vec<CardSpec>, String> {
            strs(&p[key]).iter().map(|n| Ok(CardSpec { def: card(lib, n)?, token: false, tapped: false, sick: false, counters: vec![], damage: 0, id: None, attached_to: None, links: Default::default() })).collect()
        };
        let mut counters = vec![];
        if let Some(n) = p["poison"].as_i64() { counters.push((CounterKind::Named("POISON".into()), n as i32)); }
        spec.players.push(PlayerSpec {
            life: p["life"].as_i64().map(|x| x as i32), lands_played: Some(p["lands_played"].as_u64().unwrap_or(0) as u32), counters: Some(counters),
            zones: vec![(Zone::Library, pile("library")?), (Zone::Hand, pile("hand")?), (Zone::Graveyard, pile("graveyard")?), (Zone::Exile, pile("exile")?), (Zone::Battlefield, std::mem::take(&mut field[i]))],
            ..Default::default()
        });
    }
    g.start_at(turn, active, Step::Main1);
    let before = g.objects.len() as u32;
    // Commander bookkeeping has to exist before the first state-based check, so mark after placing.
    g.dev(DevOp::Setup(Box::new(spec))).map_err(|e| format!("setup: {e}"))?;
    g.track.turn_first = g.objects.len() as u32;
    let mut short = HashMap::new();
    for i in 0..seats.len() {
        let owned: Vec<ObjectId> = (before..g.objects.len() as u32).map(ObjectId).filter(|&o| g.obj(o).zone == Zone::Battlefield && g.obj(o).owner.0 as usize == i).collect();
        // placed in file order within a seat; a permanent with an odd owner is matched by name
        let mut left = owned.clone();
        for b in seats.iter().enumerate().flat_map(|(at, p)| p["battlefield"].as_array().into_iter().flatten().map(move |b| (b["owner"].as_u64().unwrap_or(at as u64) as usize, b))).filter(|(o, _)| *o == i).map(|(_, b)| b) {
            let Some(at) = left.iter().position(|&o| same(&g.obj(o).card.name, b["name"].as_str().unwrap()) || !b["token"].is_null() && g.obj(o).token) else { return Err(format!("lost {b}")) };
            let o = left.remove(at);
            if let Some(k) = b["id"].as_str() { short.insert(k.to_string(), o); }
        }
    }
    for (i, p) in seats.iter().enumerate() {
        let owner = PlayerId(i as u8);
        for c in strs(&p["commanders"]) {
            if g.seat.commanders.iter().any(|(o, id)| *o == owner && same(&g.obj(*id).card.name, &c)) { continue; }
            let id = (before..g.objects.len() as u32).map(ObjectId).find(|&o| g.obj(o).owner == owner && same(&g.obj(o).card.name, &c) && g.obj(o).zone != Zone::Gone).ok_or(format!("no commander {c}"))?;
            g.seat.commanders.push((owner, id));
        }
    }
    let commander = |g: &Game, o: PlayerId, n: &str| g.seat.commanders.iter().find(|(p, id)| *p == o && same(&g.obj(*id).card.name, n)).unwrap().1;
    for (i, p) in seats.iter().enumerate() {
        for (n, k) in p["commander_casts"].as_object().into_iter().flatten() { let id = commander(&g, PlayerId(i as u8), n); g.seat.tax.insert(id, k.as_u64().unwrap() as u32); }
        for h in p["commander_damage"].as_array().into_iter().flatten() {
            let id = commander(&g, PlayerId(h["from"].as_u64().unwrap() as u8), h["card"].as_str().unwrap());
            g.seat.commander_damage.insert((id, PlayerId(i as u8)), h["damage"].as_i64().unwrap() as i32);
        }
    }
    Ok((g, short))
}

struct Script { played: HashSet<String>, used: HashMap<String, u32>, start: u32, last: u32, standing: Vec<String>, todo: VecDeque<Value>, now: Value, targets: Vec<String>, short: HashMap<String, ObjectId>, check: String, attacks: bool, notes: Vec<String>, made: Vec<String>, trace: bool }

fn cid(a: &Action) -> ObjectId { match a { Action::ActivateMana { source, .. } | Action::Activate { source, .. } => *source, _ => unreachable!() } }
/// How well the script's ability text fits the card's ability line of that number.
fn ability_match(g: &Game, o: ObjectId, index: usize, want: &str) -> i32 {
    if want.is_empty() { return 0 }
    let text = g.card_library.as_ref().and_then(|l| l.script_text(&g.chars(o).name).or_else(|| l.script_text(&g.obj(o).card.name))).unwrap_or_default();
    let Some(line) = text.lines().filter(|l| l.starts_with("A:AB$") && !l.starts_with("A:AB$ Mana")).nth(index) else { return 0 };
    let mut sc = 0;
    let w = want.replace('\u{2212}', "-");
    if let Some((n, _)) = w.split_once(':') {
        if let Some(k) = n.strip_prefix('-') { if line.contains(&format!("SubCounter<{k}/LOYALTY")) { sc += 60 } }
        if let Some(k) = n.strip_prefix('+') { if line.contains(&format!("AddCounter<{k}/LOYALTY")) { sc += 60 } }
    }
    let l = line.to_lowercase();
    for x in w.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|x| x.len() > 3) { if l.contains(x) { sc += 6 } }
    sc
}
fn named_step(s: &str) -> Step {
    match s { "upkeep" => Step::Upkeep, "draw" => Step::Draw, "main1" => Step::Main1, "combat_begin" => Step::BeginCombat, "attackers" => Step::DeclareAttackers, "blockers" => Step::DeclareBlockers, "damage" => Step::CombatDamage, "main2" => Step::Main2, "end" => Step::End, o => panic!("step {o}") }
}

impl Script {
    fn words(&self) -> Vec<String> { strs(&self.now["choices"]).into_iter().chain(self.standing.iter().cloned()).collect() }
    fn due(&self, g: &Game, n: &Value) -> bool {
        let t = self.start + n["turn"].as_u64().unwrap_or(0) as u32;
        let step = n["step"].as_str().or(if n["turn"].as_u64().unwrap_or(0) > 0 && !matches!(n["do"].as_str(), Some("attack" | "block")) { Some("main1") } else { None });
        g.turn == t && step.is_none_or(|s| named_step(s) == g.step)
    }
    fn says(&self, t: &str) -> bool { self.words().iter().any(|c| c.to_lowercase().contains(&t.to_lowercase())) }
    /// How often the script's named choices mention a card, "both" and "two" included.
    fn wants(&self, name: &str) -> bool { let n = name.split(" // ").next().unwrap(); !n.is_empty() && (self.says(n) || n.contains(',') && self.says(n.split(',').next().unwrap())) }
    /// Options in the order the choices name them, choices not yet used first.
    fn ranked(&mut self, names: &[String], max: usize) -> Vec<usize> {
        let mut w = self.words();
        w.sort_by_key(|c| *self.used.get(c).unwrap_or(&0));
        let mut out = vec![];
        for c in w {
            let l = c.to_lowercase();
            let many = l.contains("both") || l.contains("three") || l.contains("two") || l.contains("seven");
            let mut hit: Vec<(usize, usize)> = vec![];
            for (i, n) in names.iter().enumerate() {
                let n = front(n.trim_end_matches(" Token"));
                let at = if n.is_empty() { None } else { l.match_indices(&n).map(|x| x.0).find(|&k| k == 0 || !l.as_bytes()[k - 1].is_ascii_alphabetic()).or_else(|| n.split(',').next().filter(|x| n.contains(',') && !x.is_empty()).and_then(|x| l.find(x))) };
                if let Some(k) = at { if !out.contains(&i) && (many || !hit.iter().any(|h| h.0 == k)) { hit.push((k, i)) } }
            }
            hit.sort();
            let before = out.len();
            for (_, i) in hit { if out.len() < max { out.push(i) } }
            if out.len() > before { *self.used.entry(c).or_insert(0) += 1; if before == 0 && out.len() > 0 { break } }
        }
        out
    }
    fn start(&mut self) { self.now = self.todo.pop_front().unwrap(); self.used.clear(); if let Some(c) = self.now["card"].as_str() { self.played.insert(front(c)); } self.targets = strs(&self.now["targets"]); }
    fn follow(&self, g: &Game, mut id: ObjectId) -> ObjectId { while let Some(n) = g.obj(id).moved_to { id = n } id }
    fn find(&self, g: &Game, w: &str) -> Option<Target> {
        let on = |f: &dyn Fn(ObjectId) -> bool, n: &str| (0..g.objects.len() as u32).map(ObjectId).find(|&o| f(o) && (same(&g.obj(o).def.name, n) || g.obj(o).zone == Zone::Battlefield && same(g.chars(o).name.trim_end_matches(" Token"), n))).map(Target::Object);
        match w.split_once(':') {
            Some(("seat", s)) => Some(Target::Player(PlayerId(s.parse().unwrap()))),
            Some(("name", n)) => { let me = self.now["seat"].as_u64().unwrap_or(0) as u8; on(&|o| g.obj(o).zone == Zone::Battlefield && g.obj(o).controller.0 == me, n).or_else(|| on(&|o| g.obj(o).zone == Zone::Battlefield, n)).or_else(|| on(&|o| g.obj(o).zone == Zone::Battlefield && g.chars(o).name.eq_ignore_ascii_case(n), n)) }
            Some(("spell", n)) => on(&|o| g.obj(o).zone == Zone::Stack, n),
            Some(("graveyard", r)) => { let (s, n) = r.split_once(':').unwrap(); let s: u8 = s.parse().unwrap(); on(&|o| g.obj(o).zone == Zone::Graveyard && g.obj(o).owner.0 == s, n) }
            _ => self.short.get(w.trim_start_matches("id:")).map(|o| Target::Object(self.follow(g, *o))),
        }
    }
    fn at_check(&self, g: &Game, turn: u32) -> bool {
        let later = g.turn > turn + self.last;
        let quiet = g.stack.is_empty() && matches!(g.pending(), Decision::Priority { .. });
        match self.check.as_str() {
            c if c.starts_with("turn:") => { let mut p = c.split(':').skip(1); let t = turn + p.next().unwrap().parse::<u32>().unwrap(); let st = p.next().map_or(Step::Main1, named_step); g.turn > t || g.turn == t && g.step >= st && quiet }
            "after_script" => later || self.todo.is_empty() && quiet && g.turn == turn + self.last && (!self.attacks || g.step > Step::EndCombat),
            "end_of_turn" => later || quiet && g.step == Step::End,
            "next_turn" => g.turn > turn && (quiet && g.step >= Step::Upkeep || g.step > Step::Upkeep),
            "next_main" => g.turn > turn && quiet && g.step == Step::Main1,
            o => { let s: u8 = o.strip_prefix("end_of_seat:").unwrap().parse().unwrap(); later && quiet && g.active.0 == s && g.step == Step::End || g.turn > turn + 5 }
        }
    }
    fn play(&mut self, g: &Game, p: PlayerId) -> Action {
        // A free cast offered while something resolves (cascade): take it when the script says so.
        if self.says("cast ") {
            let ok = |a: &Action| match a { Action::Cast { card, choices } => g.obj(*card).zone == Zone::Exile && self.wants(&g.obj(*card).def.name) && choices.targets.iter().flatten().all(|t| match t { Target::Player(p) => self.says(&format!("at seat {}", p.0)), _ => true }), _ => false };
            if let Some(a) = g.legal_actions(p).into_iter().find(ok) { return a }
        }
        // A card cast again or for free out of exile (rebound, suspend).
        if g.stack.is_empty() && g.step == Step::Upkeep || self.says("cast it again: yes") {
            if let Some(a) = g.legal_actions(p).into_iter().filter(|a| match a { Action::Cast { card, choices } => g.obj(*card).zone == Zone::Exile && choices.alt.is_some() && self.played.contains(&front(&g.obj(*card).card.name)), _ => false }).max_by_key(|a| match a { Action::Cast { choices, .. } => choices.targets.iter().flatten().filter(|t| match t { Target::Player(p) => self.says(&format!("at seat {}", p.0)), Target::Object(o) => self.wants(&g.obj(*o).def.name) }).count(), _ => 0 }) { return a }
        }
        let Some(n) = self.todo.front().cloned() else { return Action::Pass };
        let top = g.stack.last().map(|s| g.obj(s.source).def.name.clone());
        let timely = match n["in_response_to"].as_str() { Some(x) => top.as_ref().is_some_and(|t| same(t, x.trim_start_matches("trigger:"))) && x.starts_with("trigger:") == g.stack.last().is_some_and(|s| s.card.is_none()), None => g.stack.is_empty() };
        let what = n["do"].as_str().unwrap();
        if n["seat"].as_u64() != Some(p.0 as u64) || !timely || !self.due(g, &n) || matches!(what, "attack" | "block") { return Action::Pass }
        let name = n["card"].as_str().unwrap();
        let zone = match n["from"].as_str() { Some("graveyard") => Some(Zone::Graveyard), Some("exile") => Some(Zone::Exile), Some("command") => Some(Zone::Command), Some("library") => Some(Zone::Library), Some("hand") => Some(Zone::Hand), _ => None };
        let called = |c: ObjectId| {
            let o = g.obj(c);
            (same(o.def.name.trim_end_matches(" Token"), name) || same(&o.card.name, name) || o.card.faces.iter().any(|f| same(&f.name, name))) && zone.is_none_or(|z| z == o.zone)
        };
        let how = n["how"].as_str().unwrap_or("").to_lowercase();
        let x = n["x"].as_u64().unwrap_or(0) as u32;
        let aims: Vec<Target> = strs(&n["targets"]).iter().filter_map(|t| self.find(g, t)).collect();
        self.now = n.clone();
        let mut all: Vec<Action> = vec![];
        let cards: Vec<ObjectId> = (0..g.objects.len() as u32).map(ObjectId).filter(|&c| g.obj(c).zone != Zone::Gone && called(c)).collect();
        for c in cards { all.extend(g.legal_actions_of_card(p, c)); }
        all.extend(g.legal_actions(p).into_iter().filter(|a| matches!(a, Action::ActivateMana { source, .. } if called(*source))));
        let mut best: Option<(i32, Action)> = None;
        let mut indices = HashSet::new();
        for a in all {
            let mut sc = 0;
            match (&a, what) {
                (Action::Activate { source, .. }, "turn_up") if g.obj(*source).form.face_down => {}
                (Action::PlayLand { .. }, "play_land") => {}
                (Action::ActivateMana { index, .. }, "activate") => { indices.insert(100 + *index); let ab = n["ability"].as_str().unwrap_or(""); let gen = g.mana_abilities_of(cid(&a)).get(*index).map_or(0, |m| m.cost.mana.generic);
                    let asked = ab.split('{').filter_map(|x| x.split('}').next()?.parse::<u32>().ok()).next().unwrap_or(0);
                    if ab.is_empty() || ab.starts_with("Sacrifice") { sc += 0 } else { sc -= 50 }
                    if gen == asked && asked > 0 { sc += 60 } }
                (Action::Cast { choices: c, .. }, "cast") | (Action::Activate { choices: c, .. }, "activate") => {
                    if let Action::Activate { index, source, .. } = &a {
                        indices.insert(*index);
                        sc -= *index as i32;
                        sc += ability_match(g, *source, *index, n["ability"].as_str().unwrap_or(""));
                        let _ = source;
                    }
                    let ts: Vec<Target> = c.targets.iter().flatten().copied().collect();
                    if !aims.is_empty() { if ts == aims { sc += 100 } else if ts.len() == aims.len() && ts.iter().all(|t| aims.contains(t)) { sc += 60 } else { sc -= 200 } }
                    if c.x != x { sc -= 300 }
                    if c.phyrexian_life > 0 && !how.contains("life") && !self.says("pay life") { sc -= 40 }
                    if self.says("pay life") { sc += 10 * c.phyrexian_life as i32 }
                    let kicks = if how.contains("twice") { 2 } else { how.starts_with("kick") as u32 };
                    let k = c.times.max(c.kicked as u32).max(c.optional_costs.len() as u32);
                    if k != kicks { sc -= 80 * (k as i32 - kicks as i32).abs() }
                    // A mode asked for in words: compare with the mode's own printed text in the script.
                    if c.modes.len() == 1 && how != "both modes" {
                        if let Action::Cast { card, .. } = &a {
                            let oracle = g.card_library.as_ref().and_then(|l| l.script_text(&g.obj(*card).card.name)).unwrap_or_default().replace("\\n", "\n");
                            let line = oracle.lines().filter(|l| l.starts_with('\u{2022}')).nth(c.modes[0]).unwrap_or("").to_lowercase();
                            for w in strs(&n["choices"]).iter().chain([&how]).flat_map(|c| c.to_lowercase().split(' ').map(String::from).collect::<Vec<_>>()) { if w.len() > 5 && line.contains(w.trim_matches(|c: char| !c.is_alphanumeric())) { sc += 20 } }
                        }
                    }
                    if how == "both modes" { sc += 30 * c.modes.len() as i32 }
                    let alt = match how.split([',', ' ']).next().unwrap_or("") { "escape" => c.alt == Some(AltCast::Escape), "evoke" => c.alt == Some(AltCast::Evoke), "overload" => c.alt == Some(AltCast::Overload), "without" | "exile" => c.alt.is_some(), "face" => c.face_down, "bestow" => c.bestow, "flashback" => c.flashback, "adventure" => c.face.is_some(), _ if matches!(zone, Some(Zone::Library | Zone::Graveyard | Zone::Exile)) && c.alt.is_some() => true, _ => c.alt.is_none() && !c.flashback && c.face.is_none() || zone == Some(Zone::Exile) && c.face.is_none() };
                    if !alt { sc -= 150 }
                    if c.bestow && how != "bestow" || c.face_down && how != "face down" { sc -= 100 }
                    for t in c.sacrifice.iter().chain(&c.discard).chain(c.cost_picks.iter().flatten()).chain(&c.tap).chain(c.delve.iter().flatten()) {
                        let nm = g.obj(*t).def.name.trim_end_matches(" Token");
                        if self.wants(nm) || how.contains(&front(nm)) { sc += 15 } else { sc -= 3 }
                    }
                }
                _ => continue,
            }
            if best.as_ref().is_none_or(|(b, _)| sc > *b) { best = Some((sc, a)); }
        }
        if indices.len() > 1 { self.notes.push(format!("{} abilities of {name}, took {:?}", indices.len(), best.as_ref().map(|b| brief(g, &b.1)))); }
        match best {
            b if n["refused"] == true && !b.as_ref().is_some_and(|(s, _)| *s > -120) => { self.todo.pop_front(); self.play(g, p) }
            Some((s, a)) if s > -120 => { self.start(); if !aims.is_empty() && matches!(&a, Action::Cast { choices, .. } | Action::Activate { choices, .. } if !choices.targets.is_empty()) { self.targets.clear(); } a }
            b => { let t = format!("not offered: {what} {name} (best {:?})", b.map(|(s, a)| (s, brief(g, &a)))); if !self.notes.contains(&t) { self.notes.push(t) } Action::Pass }
        }
    }
    fn answer(&mut self, g: &Game, d: &Decision) -> Option<Action> {
        let who = d.player()?;
        let default = || mtg_engine::scenario::default_answer(g).map(|(_, a)| a);
        let snap: HashSet<ObjectId> = (0..g.objects.len() as u32).map(ObjectId).filter(|&o| self.wants(g.obj(o).def.name.trim_end_matches(" Token"))).collect();
        let named = |o: ObjectId| snap.contains(&o);
        match d {
            Decision::Priority { .. } => Some(self.play(g, who)),
            Decision::DeclareAttackers { .. } if self.todo.front().is_some_and(|n| n["do"] == "attack" && n["seat"] == json!(who.0) && self.due(g, n)) => {
                self.start();
                let mut sent: Vec<(ObjectId, Target)> = vec![];
                for a in self.now["attackers"].as_array().unwrap() {
                    let to = self.find(g, a["defender"].as_str().unwrap()).unwrap();
                    let id = a["id"].as_str().unwrap();
                    let Decision::DeclareAttackers { candidates, .. } = d else { unreachable!() };
                    let who = match id.strip_prefix("name:") { Some(n) => candidates.iter().copied().find(|&c| same(&g.obj(c).def.name, n) && !sent.iter().any(|x| x.0 == c)), None => match self.find(g, id) { Some(Target::Object(o)) => Some(o), _ => None } };
                    match who { Some(w) => sent.push((w, to)), None => self.notes.push(format!("no attacker {id}")) }
                }
                Some(Action::DeclareAttackers { attackers: sent })
            }
            Decision::DeclareBlockers { .. } if self.todo.front().is_some_and(|n| n["do"] == "block" && n["seat"] == json!(who.0) && self.due(g, n)) => {
                let n = self.todo.pop_front().unwrap();
                let id = |k: &Value| match self.find(g, k.as_str().unwrap()) { Some(Target::Object(o)) => o, _ => panic!() };
                Some(Action::DeclareBlockers { blocks: n["blocks"].as_array().unwrap().iter().map(|b| (id(&b["blocker"]), id(&b["attacker"]))).collect() })
            }
            Decision::PickCards { options, min, max, purpose, .. } => {
                if *purpose == Purpose::LegendKeep && self.says("original") { return Some(Action::PickCards { cards: vec![*options.iter().min().unwrap()] }) }
                let names: Vec<String> = options.iter().map(|&o| g.obj(o).def.name.clone()).collect();
                let mut pick: Vec<ObjectId> = self.ranked(&names, *max).into_iter().map(|i| options[i]).collect();
                if pick.is_empty() && *purpose == Purpose::CastCard && self.says(": yes") { pick = options[..1].to_vec() }
                if pick.is_empty() && *purpose == Purpose::Search { pick = options.iter().copied().filter(|&o| self.todo.iter().any(|t| t["card"].as_str().is_some_and(|c| same(c, &g.obj(o).def.name)))).take((*max).min(1)).collect() }
                if pick.is_empty() && *purpose == Purpose::Search && !self.says(": no") { pick = options.iter().copied().take(*max).collect() }
                if pick.is_empty() && self.says("one card on top") { pick = options[..1].to_vec() }
                for &o in options { if pick.len() >= *min { break } if !pick.contains(&o) { pick.push(o) } }
                Some(Action::PickCards { cards: pick })
            }
            Decision::PickTargets { options, min, max, purpose, .. } => {
                let mut pick = vec![];
                if *purpose == Purpose::NewTargets && self.says("same target") {
                    let old: Vec<Target> = strs(&self.now["targets"]).iter().filter_map(|t| self.find(g, t)).filter(|t| options.contains(t)).collect();
                    if old.len() >= *min { return Some(Action::PickTargets { targets: old }) }
                }
                let aims: Vec<(String, Target)> = self.targets.iter().filter_map(|t| self.find(g, t).map(|x| (t.clone(), x))).collect();
                let mut spent = vec![];
                for (k, t) in aims { if options.contains(&t) && pick.len() < *max { pick.push(t); spent.push(k); } }
                for o in options { if pick.len() < *max && !pick.contains(o) && match o { Target::Object(o) => named(*o), Target::Player(p) => ["at", "to", "targets"].iter().any(|w| self.says(&format!("{w} seat {}", p.0))) } { pick.push(*o) } }
                self.targets.retain(|x| !spent.contains(x));
                if pick.is_empty() { return if *min == 0 && *purpose == Purpose::TriggerTargets { Some(Action::PickTargets { targets: options[..1].to_vec() }) } else { default() } }
                for o in options { if pick.len() >= *min { break } if !pick.contains(o) { pick.push(*o) } }
                Some(Action::PickTargets { targets: pick })
            }
            Decision::PickOptions { options, purpose, min, max, .. } => {
                let yes = options.iter().position(|o| *o == Opt::Yes);
                let no = options.iter().position(|o| *o == Opt::No);
                if let (Some(y), Some(n)) = (yes, no) {
                    let pick = if self.says("never") || self.says("same target") && *purpose == Purpose::NewTargets { n } else if *purpose == Purpose::PayCost { if self.says(": yes") && !(self.says("pay") && self.says(": no")) { y } else { n } } else if self.says(": yes") { y } else if self.says(": no") && !self.says("pay") { n } else { y };
                    return Some(Action::PickOptions { picks: vec![pick] });
                }
                if *purpose == Purpose::PayCost && *min == 0 { return Some(Action::PickOptions { picks: vec![] }) }
                let named: Vec<usize> = options.iter().enumerate().filter(|(_, o)| match o { Opt::CardName(n) => self.wants(n), Opt::Source(s) => named(*s), Opt::Player(p) => self.says(&format!("seat {}", p.0)), Opt::Subtype(t) => self.words().iter().any(|w| w.split(' ').any(|x| x == t)), Opt::Color(c) => self.says(&format!("{c:?}")), _ => false }).map(|(i, _)| i).take(*max).collect();
                if named.is_empty() { default() } else { Some(Action::PickOptions { picks: named }) }
            }
            Decision::PickNumber { max, .. } if self.says(": yes") => Some(Action::PickNumber { n: *max }),
            Decision::Arrange { cards, piles, .. } => {
                let mut out = vec![vec![]; piles.len()];
                for &c in cards {
                    let n = front(&g.obj(c).def.name);
                    let to = self.words().iter().filter(|w| w.to_lowercase().contains(&n)).find_map(|w| piles.iter().position(|p| w.contains(match p { mtg_engine::decision::Pile::LibraryTop => "on top", mtg_engine::decision::Pile::LibraryBottom => "bottom", _ => "graveyard" }))).unwrap_or(0);
                    out[to].push(c);
                }
                Some(Action::Arrange { piles: out })
            }
            _ => default(),
        }
    }
    fn run(&mut self, g: &mut Game) {
        let turn = g.turn;
        for _ in 0..5000 {
            if g.game_over.is_some() || self.at_check(g, turn) { break }
            let d = g.pending();
            let Some(who) = d.player() else { break };
            let mut a = self.answer(g, &d).unwrap_or(Action::Pass);
            if self.trace && a != Action::Pass { eprintln!("  [{:?} t{}] {:?}\n      -> {}", g.step, g.turn, dbrief(g, &d), brief(g, &a)); }
            let mut r = g.submit(who, a.clone());
            if let Err(e) = &r {
                self.notes.push(format!("refused {}: {e}", brief(g, &a)));
                a = mtg_engine::scenario::default_answer(g).map(|x| x.1).unwrap_or(Action::Pass);
                r = g.submit(who, a);
            }
            match r {
                Ok(ev) => for e in &ev {
                    if self.trace { eprintln!("        {e:?}") }
                    if let Event::TokenCreated { card, name } = e { self.made.push(format!("{}:{}", g.obj(*card).controller.0, name.trim_end_matches(" Token"))) }
                },
                Err(e) => { self.notes.push(format!("stuck: {e}")); break }
            }
        }
        for n in &self.todo { self.notes.push(format!("not played: {} {}", n["do"], n["card"])) }
    }
}

fn nm(g: &Game, o: ObjectId) -> String { g.objects.get(o.index()).map_or("?".into(), |x| format!("{}#{}", x.def.name, o.0)) }
fn tn(g: &Game, t: &Target) -> String { match t { Target::Player(p) => format!("seat{}", p.0), Target::Object(o) => nm(g, *o) } }
fn brief(g: &Game, a: &Action) -> String {
    match a {
        Action::Cast { card, choices } => format!("cast {} {} ts={:?}", nm(g, *card), cj(choices), choices.targets.iter().flatten().map(|t| tn(g, t)).collect::<Vec<_>>()),
        Action::Activate { source, index, choices } => format!("act {}[{index}] {} ts={:?}", nm(g, *source), cj(choices), choices.targets.iter().flatten().map(|t| tn(g, t)).collect::<Vec<_>>()),
        Action::PickCards { cards } => format!("pick {:?}", cards.iter().map(|c| nm(g, *c)).collect::<Vec<_>>()),
        Action::PickTargets { targets } => format!("target {:?}", targets.iter().map(|c| tn(g, c)).collect::<Vec<_>>()),
        o => format!("{o:?}"),
    }
}
fn cj(c: &Choices) -> String {
    let d = serde_json::to_value(Choices::default()).unwrap();
    let v = serde_json::to_value(c).unwrap();
    v.as_object().unwrap().iter().filter(|(k, x)| *k != "targets" && d.get(k.as_str()) != Some(x)).map(|(k, x)| format!("{k}={x}")).collect::<Vec<_>>().join(",")
}
fn dbrief(g: &Game, d: &Decision) -> String {
    match d {
        Decision::PickCards { player, purpose, options, min, max, .. } => format!("{player:?} PickCards {purpose:?} {min}..{max} {:?}", options.iter().map(|c| nm(g, *c)).collect::<Vec<_>>()),
        Decision::PickTargets { player, purpose, options, min, max, source, .. } => format!("{player:?} PickTargets {purpose:?} by {:?} {min}..{max} {:?}", source.map(|s| nm(g, s)), options.iter().map(|c| tn(g, c)).collect::<Vec<_>>()),
        o => format!("{o:?}").chars().take(300).collect(),
    }
}

fn castable(g: &Game, seat: usize) -> Vec<String> {
    let mut h = g.clone();
    let step = (h.turn, h.step);
    for _ in 0..8 {
        match h.pending() {
            Decision::Priority { player } if player.index() == seat => return h.legal_actions(player).into_iter().filter_map(|a| if let Action::Cast { card, .. } = a { Some(h.obj(card).def.name.clone()) } else { None }).collect::<std::collections::BTreeSet<_>>().into_iter().collect(),
            Decision::Priority { player } => { if h.submit(player, Action::Pass).is_err() { break } }
            _ => break,
        }
        if (h.turn, h.step) != step { break }
    }
    vec![]
}

fn board(g: &Game, id: &str) -> Value {
    let list = |v: &[ObjectId]| v.iter().map(|&o| g.obj(o).card.name.clone()).collect::<Vec<_>>();
    let seats: Vec<Value> = g.players.iter().map(|p| {
        let field: Vec<Value> = g.permanents_of(p.id).into_iter().map(|o| {
            let (x, c) = (g.obj(o), g.chars(o));
            let counters: Vec<String> = x.counters.iter().map(|(k, n)| format!("{} x {n}", match k { CounterKind::P1P1 => "P1P1".into(), CounterKind::M1M1 => "M1M1".into(), CounterKind::Named(s) => s.clone() })).collect();
            json!({"name": c.name, "counters": format!("[{}]", counters.join(", ")), "token": x.token, "tapped": x.tapped, "creature": c.types.has(CardType::Creature), "power": c.power.unwrap_or(0), "toughness": c.toughness.unwrap_or(0)})
        }).collect();
        let command: Vec<ObjectId> = (0..g.objects.len() as u32).map(ObjectId).filter(|&o| g.obj(o).zone == Zone::Command && g.obj(o).owner == p.id && g.is_commander(o)).collect();
        json!({"in_game": !p.lost, "life": p.life, "castable": castable(g, p.id.index()), "hand": list(&p.hand), "library": list(&p.library), "graveyard": list(&p.graveyard), "exile": list(&p.exile), "command": list(&command), "battlefield": field})
    }).collect();
    json!({"id": id, "seed": 1, "active": g.active.0, "seconds": 0.0, "seats": seats})
}

fn rules(file: &str, lib: Arc<CardLibrary>, only: Option<&String>) {
    let all: Vec<Value> = serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
    for s in &all {
        let id = s["id"].as_str().unwrap();
        if only.is_some_and(|o| o != id) { continue }
        let r = catch_unwind(AssertUnwindSafe(|| -> Result<(), String> {
            let (mut g, short) = load(&lib, s)?;
            let todo: VecDeque<Value> = s["script"].as_array().unwrap().iter().cloned().collect();
            let attacks = todo.iter().any(|t| t["do"] == "attack");
            let last = todo.iter().map(|t| t["turn"].as_u64().unwrap_or(0) as u32).max().unwrap_or(0);
            let mut sc = Script { played: HashSet::new(), used: HashMap::new(), start: g.turn, last, standing: strs(&s["choices"]), todo, now: Value::Null, targets: vec![], short, check: s["check_at"].as_str().unwrap().into(), attacks, notes: vec![], made: vec![], trace: only.is_some() };
            sc.run(&mut g);
            println!("TOKENS\t{id}\t1\t{}", sc.made.join(","));
            println!("BOARD\t{}", board(&g, id));
            for n in sc.notes { println!("NOTE\t{id}\t1\t{n}") }
            Ok(())
        }));
        match r { Ok(Ok(())) => {}, Ok(Err(e)) => println!("ERROR\t{id}\t{e}"), Err(_) => println!("ERROR\t{id}\tpanic") }
    }
}

struct Rand(u64);
impl Rand { fn below(&mut self, n: usize) -> usize { self.0 ^= self.0 << 13; self.0 ^= self.0 >> 7; self.0 ^= self.0 << 17; ((self.0 >> 11) % n.max(1) as u64) as usize } }

fn random(g: &Game, r: &mut Rand) -> Option<(PlayerId, Action)> {
    let d = g.pending();
    let who = d.player()?;
    let some = |r: &mut Rand, n: usize, min: usize, max: usize| { let k = min + r.below(max.min(n) - min + 1); let mut o: Vec<usize> = (0..n).collect(); for i in (1..n).rev() { o.swap(i, r.below(i + 1)) } o.truncate(k); o };
    let a = match d {
        Decision::Priority { player } => {
            let acts: Vec<Action> = g.legal_actions(player).into_iter().filter(|a| !matches!(a, Action::ActivateMana { .. } | Action::ActivateManaPool { .. })).collect();
            acts[r.below(acts.len())].clone()
        }
        Decision::DeclareAttackers { candidates, defenders, .. } => {
            let wanted: Vec<_> = candidates.iter().filter_map(|c| if r.below(2) == 0 { Some((*c, defenders[r.below(defenders.len())])) } else { None }).collect();
            Action::DeclareAttackers { attackers: g.legal_attack(&candidates, &defenders, &wanted) }
        }
        Decision::DeclareBlockers { candidates, attackers, .. } => {
            let mut blocks = vec![];
            for &b in &candidates { let ok: Vec<_> = attackers.iter().copied().filter(|&a| g.can_block(b, a)).collect(); if !ok.is_empty() && r.below(2) == 0 { blocks.push((b, ok[r.below(ok.len())])) } }
            Action::DeclareBlockers { blocks }
        }
        Decision::PickCards { options, min, max, .. } => Action::PickCards { cards: some(r, options.len(), min, max).into_iter().map(|i| options[i]).collect() },
        Decision::PickOptions { options, min, max, purpose, .. } if purpose != Purpose::LoopRepeat => Action::PickOptions { picks: some(r, options.len(), min, max) },
        _ => return mtg_engine::scenario::default_answer(g),
    };
    Some((who, a))
}

/// A plain player: lands, then the most expensive spell, removal at opponents, safe attacks, good blocks.
#[derive(Default)]
struct Simple { used: HashMap<(ObjectId, usize), u32>, turn: u32 }

fn mv(g: &Game, o: ObjectId) -> i32 { g.obj(o).card.mana_cost.mana_value() as i32 }
fn worth(g: &Game, o: ObjectId) -> i32 { let c = g.chars(o); mv(g, o) * 2 + c.power.unwrap_or(0) + c.toughness.unwrap_or(0) / 2 }

impl Simple {
    /// How good the chosen targets are for `me`: harm goes to opponents, help to our own.
    fn aim(&self, g: &Game, me: PlayerId, ab: Option<&mtg_engine::card::Ability>, c: &Choices) -> i32 {
        let Some(ab) = ab else { return 0 };
        let ab = ab.with_modes(&c.modes);
        let fx = slot_effects(&ab);
        let mut s = 0;
        for (i, slot) in c.targets.iter().enumerate() {
            let e = fx.get(i).copied().unwrap_or(TargetEffect::Other);
            let harm = !matches!(e, TargetEffect::Other | TargetEffect::Boon);
            for t in slot {
                let (mine, w) = match t { Target::Player(p) => (*p == me, 5 + (40 - g.player(*p).life).clamp(0, 40) / 8), Target::Object(o) => (g.obj(*o).controller == me, 1 + worth(g, *o)) };
                s += match (harm, mine) { (true, true) => -40, (true, false) => w, (false, true) => w, (false, false) => if e == TargetEffect::Boon { -30 } else { 0 } };
            }
        }
        s
    }
    fn act(&mut self, g: &Game, me: PlayerId) -> Action {
        let on_top = g.stack.last();
        let mine = g.active == me && g.step.is_main() && g.stack.is_empty();
        if let Some(top) = on_top {
            // Counter an opponent's spell worth three mana or more.
            let (Some(card), false) = (top.card, top.controller == me) else { return Action::Pass };
            if mv(g, card) < 3 { return Action::Pass }
            let hand = &g.player(me).hand;
            let counters: Vec<ObjectId> = hand.iter().copied().filter(|&h| g.obj(h).def.types.has(CardType::Instant) && g.obj(h).def.spell.as_ref().is_some_and(|a| !a.slots.is_empty() || a.modes.is_some())).collect();
            if counters.is_empty() { return Action::Pass }
            return g.legal_actions_of(me, &|c| counters.contains(&c)).into_iter().find(|a| matches!(a, Action::Cast { choices, .. } if choices.targets.iter().flatten().any(|t| *t == Target::Object(card)))).unwrap_or(Action::Pass);
        }
        if !mine { return Action::Pass }
        if self.turn != g.turn { self.turn = g.turn; self.used.clear() }
        let mut best: Option<(i32, Action)> = None;
        let _memo = g.remember_listings();
        for a in g.legal_actions(me) {
            let s = match &a {
                Action::PlayLand { card, .. } => 1000 + g.obj(*card).def.mana_abilities.len() as i32,
                Action::Cast { card, choices } => {
                    let o = g.obj(*card);
                    if o.def.types.has(CardType::Land) { continue }
                    let aim = self.aim(g, me, o.def.spell.as_ref(), choices);
                    if aim < 0 { continue }
                    let paid = choices.kicked as i32 + choices.times as i32 * 2 + choices.x as i32 * 2 + choices.modes.len() as i32 - choices.phyrexian_life as i32;
                    300 + mv(g, *card) * 10 + aim.min(40) + paid * 4
                }
                Action::Activate { source, index, choices } => {
                    if self.used.get(&(*source, *index)).copied().unwrap_or(0) >= 1 || !choices.sacrifice.is_empty() || !choices.discard.is_empty() { continue }
                    let acts = g.activated_of(*source);
                    let aim = self.aim(g, me, acts.get(*index).map(|a| &a.ability), choices);
                    if aim < 0 { continue }
                    if g.obj(*source).attached_to.is_some_and(|h| choices.targets.iter().flatten().any(|t| *t == Target::Object(h))) { continue }
                    100 + aim.min(40) + choices.x as i32
                }
                _ => continue,
            };
            if best.as_ref().is_none_or(|(b, _)| s > *b) { best = Some((s, a)) }
        }
        let Some((_, a)) = best else { return Action::Pass };
        if let Action::Activate { source, index, .. } = &a { *self.used.entry((*source, *index)).or_default() += 1 }
        a
    }
    fn answer(&mut self, g: &Game, r: &mut Rand) -> Option<(PlayerId, Action)> {
        let d = g.pending();
        let who = d.player()?;
        let pt = |o: ObjectId| { let c = g.chars(o); (c.power.unwrap_or(0), c.toughness.unwrap_or(0) - g.obj(o).damage) };
        let a = match d {
            Decision::Priority { player } => self.act(g, player),
            Decision::DeclareAttackers { player, candidates, defenders } => {
                let mut wanted = vec![];
                let mut foes: Vec<PlayerId> = defenders.iter().filter_map(|t| if let Target::Player(p) = t { Some(*p) } else { None }).collect();
                foes.sort_by_key(|p| (g.player(*p).life, r.below(100)));
                let threat: i32 = g.battlefield.iter().filter(|&&o| g.obj(o).controller != player && g.chars(o).types.has(CardType::Creature)).map(|&o| pt(o).0).max().unwrap_or(0) * 3;
                let mut home = g.player(player).life > threat;
                for &a in &candidates {
                    let (p, t) = pt(a);
                    if p <= 0 { continue }
                    for &f in &foes {
                        let blockers: Vec<ObjectId> = g.permanents_of(f).into_iter().filter(|&b| !g.obj(b).tapped && g.chars(b).types.has(CardType::Creature) && g.can_block_when_attacking(b, a)).collect();
                        let bad = blockers.iter().any(|&b| { let (bp, bt) = pt(b); (bp >= t || g.has_keyword(b, &Keyword::Deathtouch)) && !(p >= bt && worth(g, b) > worth(g, a)) });
                        if !bad && (home || g.has_keyword(a, &Keyword::Vigilance) || blockers.is_empty()) { wanted.push((a, Target::Player(f))); break }
                    }
                    home |= false;
                }
                Action::DeclareAttackers { attackers: g.legal_attack(&candidates, &defenders, &wanted) }
            }
            Decision::DeclareBlockers { player, candidates, attackers } => {
                let mut blocks = g.required_blocks(&candidates, &attackers);
                let at_me: Vec<ObjectId> = attackers.clone();
                let total: i32 = at_me.iter().map(|&a| pt(a).0).sum();
                let lethal = total >= g.player(player).life;
                for &b in &candidates {
                    if blocks.iter().any(|x| x.0 == b) { continue }
                    let (bp, bt) = pt(b);
                    let mut pick: Option<(i32, ObjectId)> = None;
                    for &a in &at_me {
                        if blocks.iter().any(|x| x.1 == a) || !g.can_block(b, a) { continue }
                        let (ap, at) = pt(a);
                        let (kill, die) = (bp >= at || g.has_keyword(b, &Keyword::Deathtouch), ap >= bt || g.has_keyword(a, &Keyword::Deathtouch));
                        let v = if kill { worth(g, a) } else { 0 } - if die { worth(g, b) } else { 0 } + if lethal { ap * 5 } else { 1 };
                        if v > 0 && pick.is_none_or(|p| v > p.0) { pick = Some((v, a)) }
                    }
                    if let Some((_, a)) = pick { blocks.push((b, a)) }
                }
                Action::DeclareBlockers { blocks }
            }
            Decision::PickCards { mut options, min, max, purpose, .. } => {
                let give = matches!(purpose, Purpose::CleanupDiscard | Purpose::Discard | Purpose::Sacrifice | Purpose::CostExile | Purpose::CostTap | Purpose::CostReturn | Purpose::CostCounter | Purpose::CostMove | Purpose::CombatCost | Purpose::CostUnattach | Purpose::PhaseOut);
                options.sort_by_key(|&o| if give { worth(g, o) } else { -worth(g, o) });
                let n = if give || purpose == Purpose::Enlist || purpose == Purpose::KeepTapped || purpose == Purpose::Dredge { min } else { max };
                options.truncate(n);
                Action::PickCards { cards: options }
            }
            Decision::PickTargets { player, options, min, max, source, .. } => {
                // Triggered targets: ask the engine what the ability does to its targets.
                let fx = g.placing.as_ref().map(|p| (slot_effects(&p.trigger.ability), p.targets.len())).and_then(|(f, i)| f.get(i).copied()).unwrap_or(TargetEffect::Other);
                let _ = source;
                let harm = !matches!(fx, TargetEffect::Other | TargetEffect::Boon);
                let val = |t: &Target| { let (mine, w) = match t { Target::Player(p) => (*p == player, 5 + (40 - g.player(*p).life).clamp(0, 40) / 8), Target::Object(o) => (g.obj(*o).controller == player, 1 + worth(g, *o)) }; if mine == harm { -w } else { w } };
                let mut o = options.clone();
                o.sort_by_key(|t| -val(t));
                let good = o.iter().filter(|t| val(t) > 0).count();
                o.truncate(good.clamp(min, max));
                Action::PickTargets { targets: o }
            }
            _ => return mtg_engine::scenario::default_answer(g),
        };
        Some((who, a))
    }
}

/// A one-move look-ahead: every sensible play is carried out on a copy, and the best board wins.
fn standing(g: &Game, me: PlayerId) -> f64 {
    let one = |p: PlayerId| -> f64 {
        let q = g.player(p);
        if q.lost { return -60.0 }
        let field: f64 = g.permanents_of(p).into_iter().map(|o| if g.chars(o).types.has(CardType::Land) { 3.0 } else { 2.0 + worth(g, o) as f64 }).sum();
        field + q.hand.len() as f64 * 3.0 + (q.life.max(0) as f64).sqrt() * 4.0
    };
    if g.game_over.as_ref().is_some_and(|w| w.contains(&me)) { return 1e6 }
    let foes: Vec<f64> = g.players.iter().filter(|p| p.id != me).map(|p| one(p.id)).collect();
    one(me) * 1.2 - foes.iter().sum::<f64>() / 3.0 - foes.iter().cloned().fold(0.0, f64::max) * 0.3
}

struct Look { tries: u64, ply: u64 }
impl Look {
    fn answer(&mut self, g: &Game, simple: &mut Simple, r: &mut Rand) -> Option<(PlayerId, Action)> {
        let Decision::Priority { player: me } = g.pending() else { return simple.answer(g, r) };
        if !(g.active == me && g.step.is_main() && g.stack.is_empty()) { return simple.answer(g, r) }
        if simple.turn != g.turn { simple.turn = g.turn; simple.used.clear() }
        let mut by: BTreeMap<(ObjectId, usize), Vec<(i32, Action)>> = BTreeMap::new();
        for a in g.legal_actions(me) {
            let (k, aim) = match &a {
                Action::PlayLand { .. } => return Some((me, a)),
                Action::Cast { card, choices } => ((*card, 99), simple.aim(g, me, g.obj(*card).def.spell.as_ref(), choices) + choices.x as i32 * 2 + choices.kicked as i32),
                Action::Activate { source, index, choices } => { if simple.used.get(&(*source, *index)).copied().unwrap_or(0) >= 1 { continue } ((*source, *index), simple.aim(g, me, g.activated_of(*source).get(*index).map(|x| &x.ability), choices)) }
                _ => continue,
            };
            by.entry(k).or_default().push((aim, a));
        }
        let mut best = (standing(g, me) + 0.5, Action::Pass);
        for (_, mut v) in by {
            v.sort_by_key(|(s, _)| -s);
            for (_, a) in v.into_iter().take(3) {
                self.tries += 1;
                let mut h = g.clone();
                if h.submit(me, a.clone()).is_err() { continue }
                for _ in 0..80 {
                    if h.game_over.is_some() || h.stack.is_empty() && matches!(h.pending(), Decision::Priority { .. }) { break }
                    self.ply += 1;
                    let x = match h.pending() { Decision::Priority { player } => Some((player, Action::Pass)), _ => simple.answer(&h, r) };
                    let Some((w, x)) = x else { break };
                    if h.submit(w, x).is_err() { let Some((w, x)) = mtg_engine::scenario::default_answer(&h) else { break }; if h.submit(w, x).is_err() { break } }
                }
                let s = standing(&h, me);
                if s > best.0 { best = (s, a) }
            }
        }
        if let Action::Activate { source, index, .. } = &best.1 { *simple.used.entry((*source, *index)).or_default() += 1 }
        Some((me, best.1))
    }
}

fn cpu() -> f64 {
    let s = std::fs::read_to_string("/proc/self/schedstat").unwrap();
    s.split(' ').next().unwrap().parse::<f64>().unwrap() / 1e9
}

fn games(file: &str, lib: Arc<CardLibrary>, mode: &str, n: usize, prefix: &str, limit: f64) {
    let v: Value = serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
    let tables: Vec<&Value> = v["tables"].as_array().unwrap().iter().filter(|t| t["table"].as_str().unwrap().starts_with(prefix)).collect();
    let mut cast: BTreeMap<String, u32> = BTreeMap::new();
    for i in 0..n {
        let t = tables[if mode == "mix" { i / 16 } else { i } % tables.len()];
        let mut g = Game::new(4, 1000 + t["index"].as_u64().unwrap_or(i as u64));
        g.set_commander_rules(CommanderRules::COMMANDER);
        g.set_card_library(lib.clone());
        for (s, d) in strs(&t["seats"]).iter().enumerate() {
            let p = PlayerId(s as u8);
            let deck = &v["decks"][d.as_str()];
            let cs = strs(&deck["commanders"]);
            for c in &cs { g.add_commander(p, card(&lib, c).unwrap()); }
            for c in deck["cards"].as_array().unwrap() {
                let name = c[0].as_str().unwrap();
                if cs.iter().any(|x| x == name) { continue }
                for _ in 0..c[1].as_u64().unwrap() { g.create_card(p, card(&lib, name).unwrap(), Zone::Library); }
            }
        }
        let start = cpu();
        let mut r = Rand(77 + i as u64 * 1_000_003);
        let mut bots: Vec<Simple> = (0..4).map(|_| Simple::default()).collect();
        let (mut steps, mut prio, mut refused, mut think, mut end, mut slow) = (0u64, 0u64, 0u64, 0.0, "finished".to_string(), 0.0f64);
        let mut casts = 0;
        let mut look = Look { tries: 0, ply: 0 };
        let res = catch_unwind(AssertUnwindSafe(|| {
            g.start(PlayerId((i % 4) as u8), 7);
            while g.game_over.is_none() {
                let t0 = Instant::now();
                let d = g.pending();
                let Some(who) = d.player() else { break };
                let choice = if mode == "random" { random(&g, &mut r) } else if mode == "look" || mode == "mix" && who.index() == i / 4 % 4 { look.answer(&g, &mut bots[who.index()], &mut r) } else { bots[who.index()].answer(&g, &mut r) };
                let Some((who, a)) = choice else { break };
                think += t0.elapsed().as_secs_f64();
                steps += 1;
                if matches!(d, Decision::Priority { .. }) { prio += 1 }
                let ev = match g.submit(who, a.clone()) {
                    Ok(e) => e,
                    Err(e) => {
                        refused += 1;
                        if refused < 3 { eprintln!("refused {} | {} | {e}", dbrief(&g, &d), brief(&g, &a)); }
                        let (w, a) = mtg_engine::scenario::default_answer(&g).unwrap();
                        match g.submit(w, a) { Ok(e) => e, Err(e) => { end = format!("stuck {e}"); break } }
                    }
                };
                for e in &ev { if let Event::SpellCast { card, .. } = e { casts += 1; *cast.entry(g.obj(*card).card.name.clone()).or_default() += 1; } }
                slow = slow.max(t0.elapsed().as_secs_f64());
                if cpu() - start > limit { end = "time".into(); break }
                if g.turn > 400 { end = "turns".into(); break }
            }
        }));
        if res.is_err() { end = "panic".into() }
        let secs = cpu() - start;
        println!("{}", json!({"table": t["table"], "kind": t["kind"], "mode": mode, "end": end, "seconds": secs, "think": think, "turns": g.turn, "decisions": steps, "priority": prio, "refused": refused, "casts": casts, "slowest": slow, "tries": look.tries, "ply": look.ply, "look_seat": i / 4 % 4, "winners": g.game_over.as_ref().map(|w| w.iter().map(|p| p.0).collect::<Vec<_>>()), "lost": g.players.iter().filter(|p| p.lost).count(), "life": g.players.iter().map(|p| p.life).collect::<Vec<_>>(), "permanents": g.battlefield.len(), "objects": g.objects.len()}));
        if i == 0 || i % 10 == 5 {
            // Copy cost of a real late position.
            let t0 = Instant::now(); let mut k = 0; for _ in 0..2000 { k += g.clone().objects.len() } eprintln!("clone {} objects {:.2} us", k / 2000, t0.elapsed().as_secs_f64() / 2000.0 * 1e6);
        }
    }
    eprintln!("different cards cast {}", cast.len());
}

/// Plays one card the same way under two script libraries and reports what the boards looked like after each step.
fn solo(lib: &Arc<CardLibrary>, name: &str) -> Result<Vec<String>, String> {
    let c = card(lib, name)?;
    let mut g = Game::new(4, 5);
    g.set_commander_rules(CommanderRules::COMMANDER);
    g.set_card_library(lib.clone());
    let get = |n: &str| card(lib, n).unwrap();
    let one = |n: &str| CardSpec { def: get(n), token: false, tapped: false, sick: false, counters: vec![], damage: 0, id: None, attached_to: None, links: Default::default() };
    let deck = ["Forest", "Craw Wurm", "Island", "Lightning Bolt", "Sol Ring", "Swamp", "Divination", "Plains", "Grizzly Bears", "Pacifism", "Mountain", "Serra Angel"];
    let mut players = vec![];
    for i in 0..4 {
        g.add_commander(PlayerId(i), get("Isamaru, Hound of Konda"));
        let field: Vec<&str> = if i == 0 { [vec!["Forest"; 5], vec!["Island"; 5], vec!["Swamp"; 5], vec!["Mountain"; 5], vec!["Plains"; 5], vec!["Llanowar Elves", "Craw Wurm", "Sol Ring"]].concat() } else { vec!["Forest", "Island", "Grizzly Bears", "Serra Angel", "Ornithopter", "Propaganda"] };
        let mut hand: Vec<CardSpec> = ["Divination", "Craw Wurm", "Sol Ring"].iter().map(|n| one(n)).collect();
        if i == 0 { hand.insert(0, CardSpec { def: c.clone(), ..one("Forest") }) }
        players.push(PlayerSpec { life: Some(40), lands_played: Some(0), zones: vec![(Zone::Library, (0..36).map(|k| one(deck[k % 12])).collect()), (Zone::Hand, hand), (Zone::Graveyard, ["Grizzly Bears", "Lightning Bolt", "Sol Ring", "Forest", "Pacifism"].iter().map(|n| one(n)).collect()), (Zone::Battlefield, field.iter().map(|n| one(n)).collect())], ..Default::default() });
    }
    g.start_at(21, PlayerId(0), Step::Main1);
    g.dev(DevOp::Setup(Box::new(StateSpec { turn: Some(21), active: Some(PlayerId(0)), step: Some(Step::Main1), players, day: None }))).map_err(|e| e.to_string())?;
    g.track.turn_first = g.objects.len() as u32;
    let hero = |g: &Game, o: ObjectId| same(&g.obj(o).card.name, &c.name);
    let snap = |g: &Game| -> String {
        let mut out = vec![];
        for p in &g.players {
            let l = |v: &[ObjectId]| { let mut n: Vec<String> = v.iter().map(|&o| g.obj(o).def.name.clone()).collect(); n.sort(); n.join(",") };
            let mut f: Vec<String> = g.permanents_of(p.id).into_iter().map(|o| { let ch = g.chars(o); format!("{} {:?}/{:?} {}{:?} kw{}", ch.name.trim_end_matches(" Token"), ch.power, ch.toughness, if g.obj(o).tapped && hero(&g, o) { "T" } else { "" }, g.obj(o).counters, { let mut k: Vec<String> = ch.keywords.iter().map(|k| format!("{k:?}").chars().take_while(|c| c.is_alphanumeric()).collect()).collect(); k.sort(); k.dedup(); k.join("+") }) }).collect();
            f.sort();
            out.push(format!("life {} lib {} hand [{}] gy [{}] exile [{}] field [{}]", p.life, p.library.len(), l(&p.hand), l(&p.graveyard), l(&p.exile), f.join("; ")));
        }
        out.join(" || ")
    };
    let mut log = vec![];
    let mut done: HashSet<String> = HashSet::new();
    let mut plays = 0;
    for _ in 0..4000 {
        if g.game_over.is_some() || g.turn > 25 { break }
        let d = g.pending();
        let Some(who) = d.player() else { break };
        let mut a = mtg_engine::scenario::default_answer(&g).unwrap().1;
        match &d {
            Decision::Priority { player } if player.0 == 0 && g.stack.is_empty() && g.active.0 == 0 && g.step == Step::Main1 && plays < 12 => {
                let mut acts: Vec<(String, Action)> = g.legal_actions(*player).into_iter().filter_map(|a| {
                    let src = match &a { Action::Cast { card, .. } | Action::PlayLand { card, .. } => *card, Action::Activate { source, .. } => *source, _ => return None };
                    if !hero(&g, src) { return None }
                    let kind = match &a { Action::Activate { index, .. } => format!("b act {index}"), _ => "a cast".into() };
                    let t = brief(&g, &a); let t: String = t.split('#').map(|x| x.trim_start_matches(|c: char| c.is_ascii_digit())).collect();
                    Some((format!("{kind} | {:03} {t}", t.len()), a))
                }).filter(|(k, _)| !done.contains(k.split(" | ").next().unwrap())).collect();
                acts.sort_by(|x, y| x.0.cmp(&y.0));
                if let Some((k, x)) = acts.into_iter().next() { done.insert(k.split(" | ").next().unwrap().to_string()); log.push(format!("PLAY {}", k.split(" | ").next().unwrap())); a = x; plays += 1; }
            }
            Decision::DeclareAttackers { player, candidates, defenders } if player.0 == 0 => {
                let w: Vec<_> = candidates.iter().filter(|&&o| hero(&g, o)).map(|&o| (o, defenders[0])).collect();
                a = Action::DeclareAttackers { attackers: g.legal_attack(candidates, defenders, &w) };
            }
            Decision::PickCards { options, min, max, .. } if *min == 0 && *max > 0 => { let mut o = options.clone(); o.sort_by_key(|&o| (g.obj(o).def.name.clone(), o)); o.truncate(1); a = Action::PickCards { cards: o } }
            Decision::PickTargets { options, min, max, purpose, .. } if *min == 0 && *max > 0 && *purpose == Purpose::TriggerTargets => a = Action::PickTargets { targets: options[..1].to_vec() },
            _ => {}
        }
        let was = (g.turn, g.step, g.stack.len());
        if let Err(e) = g.submit(who, a) { log.push(format!("refused {e}")); let (w, a) = mtg_engine::scenario::default_answer(&g).unwrap(); if g.submit(w, a).is_err() { break } }
        if g.stack.is_empty() && matches!(g.pending(), Decision::Priority { .. }) && (was.2 > 0 || was.0 != g.turn) { log.push(snap(&g)) }
    }
    log.push(snap(&g));
    Ok(log)
}

fn versus(file: &str, a: Arc<CardLibrary>, b: Arc<CardLibrary>, only: Option<&String>) {
    let v: Value = serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
    for n in strs(&v["deck"]) {
        if only.is_some_and(|o| *o != n) { continue }
        let r = |l: &Arc<CardLibrary>| catch_unwind(AssertUnwindSafe(|| solo(l, &n))).unwrap_or_else(|_| Err("panic".into()));
        let (x, y) = (r(&a), r(&b));
        let out = match (&x, &y) {
            (Ok(x), Ok(y)) if x == y => json!({"card": n, "result": "same", "plays": x.iter().filter(|l| l.starts_with("PLAY")).count()}),
            (Ok(x), Ok(y)) => { let i = x.iter().zip(y).position(|(p, q)| p != q).unwrap_or(x.len().min(y.len())); json!({"card": n, "result": "differs", "step": i, "own": x.get(i), "forge": y.get(i), "before": i.checked_sub(1).map(|k| if x[k].starts_with("PLAY") { x[k].clone() } else { String::new() })}) }
            _ => json!({"card": n, "result": "fails", "own": x.err(), "forge": y.err()}),
        };
        println!("{out}");
    }
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let lib = Arc::new(CardLibrary::new(CardDb::from_dir(&a[3])));
    match a[1].as_str() {
        "cards" => {
            let v: Value = serde_json::from_str(&std::fs::read_to_string(&a[2]).unwrap()).unwrap();
            for k in ["deck", "scenario"] {
                let (mut ok, mut bad) = (0, vec![]);
                for n in strs(&v[k]) { match card(&lib, &n) { Ok(_) => ok += 1, Err(e) => bad.push((n, e)) } }
                println!("{k}: {ok} load, {} fail", bad.len());
                for (n, e) in bad { println!("  {n}\t{e}") }
            }
        }
        "versus" => versus(&a[2], lib, Arc::new(CardLibrary::new(CardDb::from_dir(&a[4]))), a.get(5)),
        "solo" => { let v: Value = serde_json::from_str(&std::fs::read_to_string(&a[2]).unwrap()).unwrap(); for n in strs(&v) { println!("{}", json!({"card": n, "log": solo(&lib, &n).unwrap_or_default()})) } }
        "rules" => rules(&a[2], lib, a.get(4)),
        "games" => games(&a[2], lib, &a[4], a[5].parse().unwrap(), a.get(6).map_or("", |s| s), a.get(7).map_or(60.0, |s| s.parse().unwrap())),
        _ => panic!("cards, rules, versus or games"),
    }
}
