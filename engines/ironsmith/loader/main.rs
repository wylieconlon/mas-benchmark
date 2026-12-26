//! Loads the benchmark's prepared positions into Ironsmith, follows their scripts and prints the board.
//! `ironsmith-scen CARDS.json positions.json rules [id]`, `... ai|search SEEDS PART OF [id]`, `... tables.json games ai|search PART OF SECONDS`
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;
mod player;
mod rec;

use ironsmith::object::AttachmentTarget;
use ironsmith::combat_state::{AttackTarget, CombatState};
use ironsmith::decision::{DecisionMaker, LegalAction, SelectFirstDecisionMaker, compute_legal_actions};
use ironsmith::decisions::context::*;
use ironsmith::decisions::spec::{AttackerDeclaration, BlockerDeclaration};
use ironsmith::engine::prelude::*;
use ironsmith::game_state::{Phase, Step, Target};
use ironsmith::ids::ObjectId;
use ironsmith::object::{CounterType, ObjectKind};
use ironsmith::special_actions::SpecialAction;
use ironsmith::targeting::normalize_targets_for_requirements;
use ironsmith::types::CardType;
use ironsmith::{CastingMethod, TurnAction, TurnRunner, TurnRunnerState, run_priority_loop_with};
use ironsmith_duel_ai::{ForgeController, ForgeProfile};
use serde_json::{Value, json};

fn front(n: &str) -> String { n.split(" // ").next().unwrap().trim_end_matches(" Token").to_lowercase() }
fn same(a: &str, b: &str) -> bool { front(a) == front(b) }
fn nm_or(g: &GameState, id: Option<ObjectId>) -> String { id.map_or(String::new(), |i| nm(g, i)) }
fn strs(v: &Value) -> Vec<String> { v.as_array().into_iter().flatten().map(|x| x.as_str().unwrap().to_string()).collect() }
fn pid(i: usize) -> PlayerId { PlayerId::from_index(i as u8) }

struct Cards { faces: HashMap<String, Vec<CardDefinition>>, bad: BTreeMap<String, String> }
impl Cards {
    fn load(path: &str, names: BTreeSet<String>) -> Cards {
        let all: Vec<String> = names.into_iter().collect();
        let got = ironsmith_tools::load_card_payloads_by_names(path, &all).unwrap();
        let (mut faces, mut bad) = (HashMap::new(), BTreeMap::new());
        for n in all {
            let Some(p) = got.get(&n) else { bad.insert(n, "no such card".into()); continue };
            let mut out = vec![];
            for f in p {
                match catch_unwind(AssertUnwindSafe(|| ironsmith_tools::compile_definition_from_payload(f))) {
                    Ok(Ok(d)) => { if ironsmith::cards::generated_definition_has_unimplemented_content(&d) { bad.insert(n.clone(), "incomplete".into()); } out.push(d) }
                    Ok(Err(e)) => { bad.insert(n.clone(), e); }
                    Err(_) => { bad.insert(n.clone(), "panic".into()); }
                }
            }
            if let [a, b] = out.as_mut_slice() { // the released tooling links only transform, split and flip cards; its web version links the rest this way
                use ironsmith::card::LinkedFaceLayout as L;
                if a.card.linked_face_layout == L::None && !b.card.subtypes.contains(&ironsmith::types::Subtype::Adventure) {
                    let l = if p[1].oracle_text.starts_with("Aftermath") { L::Split } else { L::TransformLike };
                    a.card.linked_face_layout = l; b.card.linked_face_layout = l;
                }
                (a.card.other_face, b.card.other_face) = (Some(b.card.id), Some(a.card.id));
                (a.card.other_face_name, b.card.other_face_name) = (Some(b.card.name.to_string()), Some(a.card.name.to_string()));
            }
            for d in &out { ironsmith::cards::register_runtime_custom_card(d.clone()); }
            if !out.is_empty() { faces.insert(n, out); }
        }
        Cards { faces, bad }
    }
    fn get(&self, n: &str) -> Result<&CardDefinition, String> { self.faces.get(n).map(|f| &f[0]).ok_or_else(|| format!("{n}: {}", self.bad.get(n).cloned().unwrap_or_default())) }
}

fn names_in(all: &[Value]) -> BTreeSet<String> {
    let mut s = BTreeSet::new();
    for x in all { for p in x["players"].as_array().unwrap() {
        for k in ["hand", "library", "graveyard", "exile", "command", "commanders"] { s.extend(strs(&p[k])) }
        for b in p["battlefield"].as_array().into_iter().flatten() { if b["token"].is_null() { s.insert(b["name"].as_str().unwrap().into()); } }
    } }
    s
}

fn register(g: &mut GameState, cards: &Cards) { for f in cards.faces.values() { if f.len() > 1 { for d in f { g.register_linked_face_definition(d) } } } }

fn load(cards: &Cards, s: &Value, soldier: &CardDefinition) -> Result<(GameState, HashMap<String, ObjectId>), String> {
    let seats = s["players"].as_array().unwrap();
    let mut g = GameState::new((0..seats.len()).map(|i| format!("seat{i}")).collect(), 40);
    g.set_commander_damage_loss_enabled(true);
    register(&mut g, cards);
    g.turn.turn_number = s["turn"].as_u64().unwrap() as u32;
    g.turn.active_player = pid(s["active"].as_u64().unwrap() as usize);
    g.turn.priority_player = Some(g.turn.active_player);
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    let mut short = HashMap::new();
    let mut attach = vec![];
    for (i, p) in seats.iter().enumerate() {
        let me = pid(i);
        for c in strs(&p["command"]) { let id = g.create_object_from_definition(cards.get(&c)?, me, Zone::Command); g.set_as_commander(id, me); }
        for (key, zone) in [("library", Zone::Library), ("hand", Zone::Hand), ("graveyard", Zone::Graveyard), ("exile", Zone::Exile)] {
            let mut l = strs(&p[key]);
            if key == "library" { l.reverse() } // the last one is the top here
            for n in l { g.create_object_from_definition(cards.get(&n)?, me, zone); }
        }
        for b in p["battlefield"].as_array().into_iter().flatten() {
            let owner = b["owner"].as_u64().map_or(me, |o| pid(o as usize));
            let id = if b["token"].is_null() { g.create_object_from_definition(cards.get(b["name"].as_str().unwrap())?, owner, Zone::Battlefield) } else { g.create_token_object_from_definition(soldier, me, Zone::Battlefield) };
            for (k, n) in b["counters"].as_object().into_iter().flatten() {
                let n = n.as_u64().unwrap() as u32;
                let kind = match k.as_str() { "+1/+1" => CounterType::PlusOnePlusOne, "-1/-1" => CounterType::MinusOneMinusOne, "loyalty" => CounterType::Loyalty, "lore" => CounterType::Lore, "time" => CounterType::Time, "charge" => CounterType::Charge, "stun" => CounterType::Stun, "ice" => CounterType::Ice, o => return Err(format!("counter {o}")) };
                let had = g.object(id).unwrap().counters.get(&kind).copied().unwrap_or(0);
                if n > had { g.object_mut(id).unwrap().add_counters(kind, n - had); } else { g.object_mut(id).unwrap().counters.insert(kind, n); }
            }
            if b["tapped"] == true { g.tap(id) }
            if b["sick"] == true { g.set_summoning_sick(id) } else { g.remove_summoning_sickness(id) }
            if let Some(k) = b["id"].as_str() { short.insert(k.to_string(), id); }
            if let Some(k) = b["attached_to"].as_str() { attach.push((id, k.to_string())) }
        }
    }
    for (a, k) in attach { if !g.attach_object_to_target(a, AttachmentTarget::Object(short[&k])) { return Err("could not attach".into()) } }
    let find = |g: &GameState, o: PlayerId, n: &str| (0..5000).map(ObjectId::from_raw).find(|&id| g.object(id).is_some_and(|x| x.owner == o && same(&x.name, n)));
    for (i, p) in seats.iter().enumerate() {
        let me = pid(i);
        for c in strs(&p["commanders"]) {
            if g.player(me).unwrap().get_commanders().iter().any(|&id| g.current_commander_object(id).and_then(|o| g.object(o)).is_some_and(|x| same(&x.name, &c))) { continue }
            let id = find(&g, me, &c).ok_or(format!("no commander {c}"))?;
            g.set_as_commander(id, me);
        }
    }
    for (i, p) in seats.iter().enumerate() {
        let me = pid(i);
        for (n, k) in p["commander_casts"].as_object().into_iter().flatten() { let id = find(&g, me, n).unwrap(); for _ in 0..k.as_u64().unwrap() { g.record_commander_cast_from_command_zone(id) } }
        for h in p["commander_damage"].as_array().into_iter().flatten() {
            let id = find(&g, pid(h["from"].as_u64().unwrap() as usize), h["card"].as_str().unwrap()).unwrap();
            let key = g.object(id).unwrap().stable_id.object_id();
            g.player_mut(me).unwrap().record_commander_damage(key, h["damage"].as_u64().unwrap() as u32);
        }
        let q = g.player_mut(me).unwrap();
        q.life = p["life"].as_i64().unwrap() as i32;
        q.lands_played_this_turn = p["lands_played"].as_u64().unwrap_or(0) as u32;
        q.poison_counters = p["poison"].as_u64().unwrap_or(0) as u32;
    }
    let _ = g.refresh_continuous_state();
    Ok((g, short))
}

/// Where the turn is: one number, so that places can be compared.
fn place(g: &GameState) -> u32 {
    match (g.turn.phase, g.turn.step) {
        (Phase::Beginning, Some(Step::Untap) | None) => 0, (_, Some(Step::Upkeep)) => 1, (_, Some(Step::Draw)) => 2, (Phase::FirstMain, _) => 3,
        (_, Some(Step::BeginCombat)) => 4, (_, Some(Step::DeclareAttackers)) => 5, (_, Some(Step::DeclareBlockers)) => 6, (_, Some(Step::CombatDamage)) => 7, (_, Some(Step::EndCombat)) => 8,
        (Phase::NextMain, _) => 9, (_, Some(Step::End)) => 10, _ => 11,
    }
}
fn named_step(s: &str) -> u32 { match s { "upkeep" => 1, "draw" => 2, "main1" => 3, "combat_begin" => 4, "attackers" => 5, "blockers" => 6, "damage" => 7, "main2" => 9, "end" => 10, o => panic!("step {o}") } }

struct Script {
    used: HashMap<String, u32>, played: HashSet<String>, start: u32, last: u32, standing: Vec<String>, todo: VecDeque<Value>, now: Value, targets: Vec<String>, short: HashMap<String, ObjectId>,
    check: String, attacks: bool, scripted: bool, notes: Vec<String>, trace: bool, end: Option<GameState>, seen: HashSet<ObjectId>, made: Vec<String>, ai: Option<player::Player>, first: SelectFirstDecisionMaker,
}

fn nm(g: &GameState, id: ObjectId) -> String { g.object(id).map_or_else(|| g.stack.iter().find(|e| e.ability_id == Some(id)).and_then(|e| g.object(e.object_id)).map_or("?".into(), |o| o.name.to_string()), |o| o.name.to_string()) }
fn zone_of(g: &GameState, id: ObjectId) -> Option<Zone> { g.object(id).map(|o| o.zone) }

impl Script {
    fn words(&self) -> Vec<String> { strs(&self.now["choices"]).into_iter().chain(self.standing.iter().cloned()).collect() }
    fn says(&self, t: &str) -> bool { self.words().iter().any(|c| c.to_lowercase().contains(&t.to_lowercase())) }
    fn how(&self) -> String { self.now["how"].as_str().unwrap_or("").to_lowercase() }
    fn due(&self, g: &GameState, n: &Value) -> bool {
        let late = n["turn"].as_u64().unwrap_or(0);
        let step = n["step"].as_str().or(if late > 0 && !matches!(n["do"].as_str(), Some("attack" | "block")) { Some("main1") } else { None });
        g.turn.turn_number == self.start + late as u32 && step.is_none_or(|s| named_step(s) == place(g))
    }
    /// Options in the order the script's choices name them, choices not used yet first.
    fn ranked(&mut self, names: &[String], max: usize) -> Vec<usize> {
        let mut w = self.words();
        w.sort_by_key(|c| *self.used.get(c).unwrap_or(&0));
        let mut out = vec![];
        for c in w {
            let l = c.to_lowercase();
            let many = ["both", "three", "two", "seven"].iter().any(|x| l.contains(x));
            let mut hit: Vec<(usize, usize)> = vec![];
            for (i, n) in names.iter().enumerate() {
                let n = front(n);
                let at = if n.is_empty() { None } else { l.match_indices(&n).map(|x| x.0).find(|&k| k == 0 || !l.as_bytes()[k - 1].is_ascii_alphabetic()).or_else(|| n.split(',').next().filter(|x| n.contains(',') && !x.is_empty()).and_then(|x| l.find(x))) };
                if let Some(k) = at { if !out.contains(&i) && (many || !hit.iter().any(|h| h.0 == k)) { hit.push((k, i)) } }
            }
            hit.sort();
            let before = out.len();
            for (_, i) in hit { if out.len() < max { out.push(i) } }
            if out.len() > before { *self.used.entry(c).or_insert(0) += 1; if before == 0 { break } }
        }
        out
    }
    fn begin(&mut self) { self.now = self.todo.pop_front().unwrap(); self.used.clear(); if let Some(c) = self.now["card"].as_str() { self.played.insert(front(c)); } self.targets = strs(&self.now["targets"]); }
    fn find(&self, g: &GameState, w: &str) -> Option<Target> {
        let me = self.now["seat"].as_u64().unwrap_or(0) as usize;
        let field = |mine: bool, n: &str| g.battlefield.iter().copied().find(|&o| (!mine || g.current_controller(o) == Some(pid(me))) && same(&nm(g, o), n)).map(Target::Object);
        match w.split_once(':') {
            Some(("seat", s)) => Some(Target::Player(pid(s.parse().unwrap()))),
            Some(("name", n)) => field(true, n).or_else(|| field(false, n)),
            Some(("spell", n)) => g.stack.iter().rev().find(|e| e.ability_id.is_none() && same(&nm(g, e.object_id), n)).map(|e| Target::Object(e.object_id)),
            Some(("graveyard", r)) => { let (s, n) = r.split_once(':').unwrap(); g.player(pid(s.parse().unwrap()))?.graveyard.iter().copied().find(|&o| same(&nm(g, o), n)).map(Target::Object) }
            _ => self.short.get(w.trim_start_matches("id:")).map(|o| Target::Object(*o)),
        }
    }
    fn at_check(&self, g: &GameState) -> bool {
        let (t, p, quiet) = (g.turn.turn_number, place(g), g.stack.is_empty());
        let later = t > self.start + self.last;
        match self.check.as_str() {
            c if c.starts_with("turn:") => { let mut q = c.split(':').skip(1); let at = self.start + q.next().unwrap().parse::<u32>().unwrap(); let st = q.next().map_or(3, named_step); t > at || t == at && p >= st && quiet }
            "after_script" => later || self.todo.is_empty() && quiet && t == self.start + self.last && (!self.attacks || p > 8),
            "end_of_turn" => later || quiet && p == 10,
            "next_turn" => t > self.start && (quiet && p >= 1 || p > 1),
            "next_main" => t > self.start && quiet && p == 3,
            o => { let s: usize = o.strip_prefix("end_of_seat:").unwrap().parse().unwrap(); later && quiet && g.turn.active_player == pid(s) && p == 10 || t > self.start + 5 }
        }
    }
    fn look(&mut self, g: &GameState, priority: bool) {
        for &id in g.battlefield.iter() { if g.object(id).is_some_and(|o| o.kind == ObjectKind::Token) && self.seen.insert(id) { self.made.push(format!("{}:{}", g.current_controller(id).map_or(9, |p| p.index()), nm(g, id).trim_end_matches(" Token"))) } }
        while self.todo.front().is_some_and(|n| n["do"] == "block" && (g.turn.turn_number > self.start + n["turn"].as_u64().unwrap_or(0) as u32 || self.due(g, &json!({"turn": n["turn"], "do": "block"})) && place(g) >= 7)) { self.begin() }
        if priority && self.end.is_none() && self.at_check(g) { self.end = Some(g.clone()) }
    }
    fn act(&mut self, g: &GameState, p: PlayerId, all: &[LegalAction]) -> LegalAction {
        loop {
            let Some(n) = self.todo.front().cloned() else { return LegalAction::PassPriority };
            let top = g.stack.last();
            let timely = match n["in_response_to"].as_str() { Some(x) => top.is_some_and(|t| same(&nm(g, t.object_id), x.trim_start_matches("trigger:")) && x.starts_with("trigger:") == t.ability_id.is_some()), None => g.stack.is_empty() };
            let what = n["do"].as_str().unwrap();
            if n["seat"].as_u64() != Some(p.index() as u64) || !timely || !self.due(g, &n) || matches!(what, "attack" | "block") { return LegalAction::PassPriority }
            let name = n["card"].as_str().unwrap();
            let zone = match n["from"].as_str() { Some("graveyard") => Some(Zone::Graveyard), Some("exile") => Some(Zone::Exile), Some("command") => Some(Zone::Command), Some("library") => Some(Zone::Library), Some("hand") => Some(Zone::Hand), _ => None };
            self.now = n.clone();
            let how = self.how();
            let ab = n["ability"].as_str().unwrap_or("").replace('\u{2212}', "-").to_lowercase();
            let called = |id: ObjectId| g.object(id).is_some_and(|o| (same(&o.name, name) || o.other_face_name.as_ref().is_some_and(|f| same(f, name)) || o.name.split(" // ").any(|x| same(x, name))) && zone.is_none_or(|z| z == o.zone));
            let mut best: Option<(i32, usize)> = None;
            let mut seen = 0;
            for (i, a) in all.iter().enumerate() {
                let sc = match (a, what) {
                    (LegalAction::PlayLand { land_id }, "play_land") if called(*land_id) => if same(&nm(g, *land_id), name) || g.object(*land_id).is_some_and(|o| !o.card_types.contains(&CardType::Land)) { 5 } else { -500 },
                    (LegalAction::PlayLandBackFace { land_id }, "play_land") if called(*land_id) => if same(&nm(g, *land_id), name) { -500 } else { 5 },
                    (LegalAction::CastSpell { spell_id, casting_method: m, .. }, "cast") if called(*spell_id) => {
                        let o = g.object(*spell_id).unwrap();
                        let t = method_text(g, *spell_id, m).to_lowercase();
                        let mut sc = 0;
                        let key = how.split([',', ' ']).next().unwrap_or("");
                        let other = matches!(m.origin_method(), CastingMethod::SplitOtherHalf | CastingMethod::SplitOtherHalfPlayFrom { .. });
                        if other != (!same(&o.name, name) && !o.name.to_lowercase().starts_with(&name.to_lowercase())) { sc -= 200 }
                        let normal = matches!(m, CastingMethod::Normal);
                        match key {
                            "" | "kicked" | "delve" | "convoke" | "both" | "adventure" => { if !normal && !other && !matches!(m, CastingMethod::PlayFrom { .. }) { sc -= if zone.is_some() || o.zone != Zone::Hand { 0 } else { 150 } } }
                            "face" => sc += if matches!(m.origin_method(), CastingMethod::FaceDown) { 50 } else { -150 },
                            "without" | "exile" => sc += if normal { -150 } else { 50 },
                            k => sc += if t.contains(k) { 80 } else if normal { -150 } else { 10 },
                        }
                        if matches!(m.origin_method(), CastingMethod::FaceDown) && key != "face" { sc -= 200 }
                        sc
                    }
                    (LegalAction::TurnFaceUp { .. }, "turn_up") => 1,
                    (LegalAction::SpecialAction(x), "activate") if special(x).is_some_and(|(id, k)| called(id) && ab.contains(k)) => 90,
                    (LegalAction::ActivateAbility { source, ability_index }, "activate") if called(*source) => {
                        seen += 1;
                        let t = ability_text(g, *source, *ability_index);
                        if self.trace { eprintln!("   ability {ability_index}: {t}") }
                        ability_score(&t, &ab) - *ability_index as i32
                    }
                    (LegalAction::ActivateManaAbility { source, ability_index }, "activate") if called(*source) => { seen += 1; ability_score(&ability_text(g, *source, *ability_index), &ab) - 30 - *ability_index as i32 }
                    _ => continue,
                };
                if best.is_none_or(|(b, _)| sc > b) { best = Some((sc, i)) }
            }
            if seen > 1 { self.notes.push(format!("{seen} abilities of {name}, took {:?}", best.map(|(_, i)| say(g, &all[i])))) }
            match best {
                Some((s, i)) if s > -120 => { if self.trace { eprintln!("  [t{} {}] {}", g.turn.turn_number, place(g), say(g, &all[i])) } self.begin(); return all[i].clone() }
                _ if n["refused"] == true => { self.todo.pop_front(); continue }
                b => { let t = format!("not offered: {what} {name} (best {:?})", b.map(|(s, i)| (s, say(g, &all[i])))); if !self.notes.contains(&t) { if self.trace { eprintln!("   OFFERED {} {:?}", g.turn.turn_number, all.iter().map(|x| say(g, x)).collect::<Vec<_>>()) } self.notes.push(t) } return LegalAction::PassPriority }
            }
        }
    }
    /// Whether Ironsmith's copy of Forge's player answers this question.
    fn own(&self, g: &GameState, p: PlayerId, source: Option<ObjectId>) -> bool {
        self.ai.is_some() && (!self.scripted || p.index() == 0 || !source.is_some_and(|s| self.played.contains(&front(&nm(g, s)))))
    }
    fn tell<T: std::fmt::Debug>(&self, what: &str, p: PlayerId, about: &str, options: &[String], a: &T) { if self.trace { eprintln!("     seat {} {what} \"{about}\" {:?}\n        -> {a:?}", p.index(), options.iter().take(16).collect::<Vec<_>>()) } }
    fn asked(&self, source: &str, text: &str) -> bool {
        if text.contains("unless that player pays") { return true }
        let w = self.words();
        let k = format!("pay for {}:", front(source));
        if let Some(x) = w.iter().map(|x| x.to_lowercase()).find(|x| !source.is_empty() && x.contains(&k)) { return x.contains(": yes") }
        self.yes(text)
    }
    fn yes(&self, text: &str) -> bool {
        let l = text.to_lowercase();
        let l = l.replace("without paying", "for free");
        let pay = l.contains("pay") || l.contains("unless") || l.contains("to prevent effect");
        if l.contains("command zone") { return !self.says("keep it in hand") }
        if self.says("never") { false } else if pay { self.says(": yes") && !(self.says("pay") && self.says(": no")) } else if self.says(": yes") { true } else { !(self.says(": no") && !self.says("pay")) }
    }
}

fn special(x: &SpecialAction) -> Option<(ObjectId, &'static str)> { match x { SpecialAction::Suspend { card_id } => Some((*card_id, "suspend")), SpecialAction::Foretell { card_id } => Some((*card_id, "foretell")), SpecialAction::Plot { card_id } => Some((*card_id, "plot")), _ => None } }
fn ability_text(g: &GameState, id: ObjectId, i: usize) -> String {
    let Some(o) = g.object(id) else { return String::new() };
    o.ability_label(i).or_else(|| o.abilities.get(i).map(ironsmith::runtime_display::ability_surface_text)).unwrap_or_default().replace('\u{2212}', "-").to_lowercase()
}
fn ability_score(t: &str, ab: &str) -> i32 {
    if ab.is_empty() { return 0 }
    let mut sc = if t.starts_with(ab) { 120 } else if t.contains(ab) { 100 } else { 0 };
    for x in ab.split(|c: char| !c.is_alphanumeric()).filter(|x| x.len() > 3) { if t.contains(x) { sc += 6 } }
    if let Some((l, _)) = ab.split_once(':') { if l.len() < 5 && (t.starts_with(&format!("{l}:")) || t.starts_with(&format!("[{l}]"))) { sc += 60 } }
    sc
}
fn method_text(g: &GameState, id: ObjectId, m: &CastingMethod) -> String {
    let o = g.object(id).unwrap();
    match m { CastingMethod::Alternative(i) | CastingMethod::PlayFrom { use_alternative: Some(i), .. } => format!("{m:?} {:?}", o.alternative_casts.get(*i)).chars().take(200).collect(), _ => format!("{m:?}") }
}
fn say(g: &GameState, a: &LegalAction) -> String {
    match a {
        LegalAction::CastSpell { spell_id, casting_method: m, .. } => format!("cast {} {}", nm(g, *spell_id), method_text(g, *spell_id, m).chars().take(90).collect::<String>()),
        LegalAction::ActivateAbility { source, ability_index: i } | LegalAction::ActivateManaAbility { source, ability_index: i } => format!("use {} [{i}] {}", nm(g, *source), ability_text(g, *source, *i)),
        LegalAction::PlayLand { land_id } => format!("play {}", nm(g, *land_id)),
        o => format!("{o:?}").chars().take(140).collect(),
    }
}

macro_rules! ai { ($s:ident, $f:ident, $g:ident, $c:ident) => { $s.ai.as_mut().unwrap().$f($g, $c) } }

struct Dm(Rc<RefCell<Script>>);
impl DecisionMaker for Dm {
    fn answers_player_choices(&self) -> bool { self.0.borrow().ai.is_some() }
    fn view_cards(&mut self, g: &GameState, p: PlayerId, ids: &[ObjectId], c: &ironsmith::decisions::context::ViewCardsContext) { if let Some(a) = &mut self.0.borrow_mut().ai { a.view_cards(g, p, ids, c) } }
    fn on_auto_pass(&mut self, g: &GameState, p: PlayerId) { let mut s = self.0.borrow_mut(); s.look(g, true); if let Some(a) = &mut s.ai { a.on_auto_pass(g, p) } }
    fn on_action_cancelled(&mut self, g: &GameState, why: &str) { let mut s = self.0.borrow_mut(); if s.trace { eprintln!("    CANCELLED {why}") } if s.end.is_none() && s.ai.is_none() { s.notes.push(format!("cancelled: {why}")) } if let Some(a) = &mut s.ai { a.on_action_cancelled(g, why) } }
    fn before_priority_context(&mut self, g: &GameState, q: &TriggerQueue, l: &ironsmith::game_loop::PriorityLoopState, c: &DecisionContext) { let mut s = self.0.borrow_mut(); if let Some(a) = &mut s.ai { a.before_priority_context(g, q, l, c) } }
    fn decide_priority(&mut self, g: &GameState, c: &PriorityContext) -> LegalAction {
        let mut s = self.0.borrow_mut();
        s.look(g, true);
        if s.end.is_some() { return LegalAction::PassPriority }
        if s.ai.is_some() && (!s.scripted || c.player.index() == 0) { let a = ai!(s, decide_priority, g, c); if s.trace && a != LegalAction::PassPriority { eprintln!("  AI [{}] {}", place(g), say(g, &a)) } return a }
        let l: Vec<LegalAction> = c.actions.iter().cloned().collect();
        s.act(g, c.player, &l)
    }
    fn decide_attackers(&mut self, g: &GameState, c: &AttackersContext) -> Vec<AttackerDeclaration> {
        let mut s = self.0.borrow_mut();
        if s.end.is_some() { return vec![] }
        if s.todo.front().is_some_and(|n| n["do"] == "attack" && n["seat"] == json!(c.player.index()) && s.due(g, n)) {
            s.begin();
            let mut out: Vec<AttackerDeclaration> = vec![];
            for a in s.now["attackers"].as_array().unwrap().clone() {
                let to = match s.find(g, a["defender"].as_str().unwrap()).unwrap() { Target::Player(p) => AttackTarget::Player(p), Target::Object(o) => AttackTarget::Planeswalker(o) };
                let id = a["id"].as_str().unwrap();
                let exact = s.find(g, id);
                let who = c.attacker_options.iter().find(|o| !out.iter().any(|x| x.creature == o.creature) && match id.strip_prefix("name:") { Some(n) => same(&nm(g, o.creature), n), None => exact == Some(Target::Object(o.creature)) } && o.valid_targets.contains(&to));
                match who { Some(o) => out.push(AttackerDeclaration { creature: o.creature, target: to }), None => s.notes.push(format!("no attacker {id}")) }
            }
            return out;
        }
        if s.ai.is_some() && (!s.scripted || c.player.index() == 0) { return ai!(s, decide_attackers, g, c) }
        c.attacker_options.iter().filter(|o| o.must_attack && !o.valid_targets.is_empty()).map(|o| AttackerDeclaration { creature: o.creature, target: o.valid_targets[0].clone() }).collect()
    }
    fn decide_blockers(&mut self, g: &GameState, c: &BlockersContext) -> Vec<BlockerDeclaration> {
        let mut s = self.0.borrow_mut();
        if s.end.is_some() { return vec![] }
        if let Some(n) = s.todo.iter().find(|n| n["do"] == "block" && n["seat"] == json!(c.player.index()) && s.due(g, n)).cloned() {
            let mut out = vec![];
            for b in n["blocks"].as_array().unwrap() {
                let (Some(Target::Object(w)), Some(Target::Object(a))) = (s.find(g, b["blocker"].as_str().unwrap()), s.find(g, b["attacker"].as_str().unwrap())) else { continue };
                if c.blocker_options.iter().any(|o| o.attacker == a && o.valid_blockers.iter().any(|v| v.0 == w)) { out.push(BlockerDeclaration { blocker: w, blocking: a }) } else if n["refused"] != true { s.notes.push("block not offered".into()) }
            }
            let at = s.todo.iter().position(|x| *x == n).unwrap();
            s.todo.remove(at);
            return out;
        }
        if s.ai.is_some() { return ai!(s, decide_blockers, g, c) }
        vec![]
    }
    fn decide_boolean(&mut self, g: &GameState, c: &BooleanContext) -> bool {
        let mut s = self.0.borrow_mut();
        let a = if s.end.is_some() { false } else if s.own(g, c.player, c.source) { ai!(s, decide_boolean, g, c) } else { c.can_accept && !(c.description.contains("repeat this process") && g.players[c.player.index()].library.is_empty()) && s.asked(&nm_or(g, c.source), &c.description) };
        s.tell("yes/no", c.player, &c.description, &[], &a);
        a
    }
    fn decide_number(&mut self, g: &GameState, c: &NumberContext) -> u32 {
        let mut s = self.0.borrow_mut();
        let l = c.description.to_lowercase();
        let a = if s.end.is_some() { c.min } else if s.own(g, c.player, c.source) { ai!(s, decide_number, g, c) }
            else if c.is_x_value { s.now["x"].as_u64().unwrap_or(0) as u32 }
            else if l.contains("kick") || l.contains("times") { if s.how().contains("twice") { 2 } else if s.how().contains("kick") { 1 } else { c.min } }
            else if s.says(": yes") { c.max.min(99) } else { c.min };
        s.tell("number", c.player, &c.description, &[format!("{}..{}", c.min, c.max)], &a);
        a
    }
    fn decide_text(&mut self, g: &GameState, c: &TextInputContext) -> String {
        let mut s = self.0.borrow_mut();
        let a = if s.own(g, c.player, c.source) { ai!(s, decide_text, g, c) } else {
            let w = s.words();
            w.iter().find_map(|w| { let n = w.split_once("name ").map_or(w.as_str(), |x| x.1).trim(); c.allows_card_name(g, n).then(|| n.to_string()) }).unwrap_or_else(|| s.first.decide_text(g, c))
        };
        s.tell("text", c.player, &c.description, &[], &a);
        a
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        let mut s = self.0.borrow_mut();
        let legal: Vec<ObjectId> = c.candidates.iter().filter(|x| x.legal).map(|x| x.id).collect();
        let names: Vec<String> = legal.iter().map(|&i| nm(g, i)).collect();
        let max = c.max.unwrap_or(legal.len()).min(legal.len());
        let a = if s.end.is_some() { s.first.decide_objects(g, c) } else if s.own(g, c.player, c.source) { ai!(s, decide_objects, g, c) } else {
            let l = c.description.to_lowercase();
            let mut pick: Vec<ObjectId> = vec![];
            if l.contains("legend") && s.says("original") { pick = legal.iter().min().copied().into_iter().collect() }
            for t in s.targets.clone() { if let Some(Target::Object(o)) = s.find(g, &t) { if legal.contains(&o) && pick.len() < max && !pick.contains(&o) { pick.push(o) } } }
            if pick.is_empty() { pick = s.ranked(&names, max).into_iter().map(|i| legal[i]).collect() }
            if pick.is_empty() && c.min == 0 && max > 0 && !s.says(": no") && (l.contains("search") || l.contains("library") || l.contains("look")) {
                let i = (0..legal.len()).find(|&i| s.todo.iter().any(|t| t["card"].as_str().is_some_and(|x| same(x, &names[i])))).unwrap_or(0);
                pick = vec![legal[i]];
            }
            if pick.is_empty() && s.says("one card on top") { pick = legal[..1].to_vec() }
            if pick.is_empty() { s.first.decide_objects(g, c) } else { for &i in &legal { if pick.len() < c.min && !pick.contains(&i) { pick.push(i) } } pick }
        };
        s.tell(&format!("cards {}..{:?}", c.min, c.max), c.player, &c.description, &names, &a.iter().map(|&i| nm(g, i)).collect::<Vec<_>>());
        a
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        let mut s = self.0.borrow_mut();
        let legal: Vec<&SelectableOption> = c.options.iter().filter(|o| o.legal).collect();
        let names: Vec<String> = legal.iter().map(|o| o.description.clone()).collect();
        let a = if s.end.is_some() { s.first.decide_options(g, c) } else if s.own(g, c.player, c.source) { ai!(s, decide_options, g, c) } else {
            let how = s.how();
            let kick = names.iter().any(|n| n.to_lowercase().contains("kicker")) || c.description.to_lowercase().contains("optional cost");
            let mut words: Vec<String> = strs(&s.now["choices"]).iter().chain([&how]).flat_map(|w| w.to_lowercase().split(' ').map(|x| x.trim_matches(|c: char| !c.is_alphanumeric()).to_string()).collect::<Vec<_>>()).filter(|w| w.len() > 3).collect();
            words.dedup();
            if kick {
                let n = if how.contains("twice") { 2 } else { usize::from(how.contains("kick")) };
                let k: Vec<usize> = legal.iter().filter(|o| o.description.to_lowercase().contains("kicker")).map(|o| o.index).collect();
                if n == 0 && c.min == 0 { vec![] } else if n > 0 && !k.is_empty() { (0..n).map(|i| k[i % k.len()]).collect() } else { s.first.decide_options(g, c) }
            } else {
                let byobj: Vec<String> = legal.iter().map(|o| o.object_id.map_or(String::new(), |i| nm(g, i))).collect();
                let mut pick: Vec<usize> = s.ranked(&byobj, c.max).into_iter().map(|i| legal[i].index).collect();
                if pick.is_empty() { pick = s.ranked(&names, c.max).into_iter().map(|i| legal[i].index).collect() }
                if pick.is_empty() && !c.player_choices.is_empty() { pick = legal.iter().filter(|o| c.player_choices.get(o.index).is_some_and(|p| s.says(&format!("seat {}", p.index())))).map(|o| o.index).take(c.max).collect() }
                if pick.is_empty() {
                    let mut sc: Vec<(i32, usize)> = legal.iter().map(|o| { let l = o.description.to_lowercase(); (-(words.iter().filter(|w| l.contains(w.as_str())).count() as i32), o.index) }).collect();
                    sc.sort();
                    let want = if how == "both modes" { c.max } else { c.min.max(usize::from(sc.first().is_some_and(|x| x.0 < 0))) };
                    if sc.first().is_some_and(|x| x.0 < 0) || how == "both modes" { pick = sc.into_iter().take(want).map(|x| x.1).collect(); pick.sort() }
                }
                if pick.is_empty() || pick.len() < c.min { let f = s.first.decide_options(g, c); for i in f { if pick.len() < c.min && !pick.contains(&i) { pick.push(i) } } }
                pick
            }
        };
        s.tell(&format!("options {}..{}", c.min, c.max), c.player, &c.description, &names, &a);
        a
    }
    fn decide_mana_payment(&mut self, g: &GameState, c: &ManaPaymentContext) -> ironsmith::mana_payment::ManaPaymentResponse {
        let mut s = self.0.borrow_mut();
        if s.own(g, c.player, Some(c.source)) { return ai!(s, decide_mana_payment, g, c) }
        if s.trace { eprintln!("     pay for {} payable {}", c.subject, c.plan.payable) }
        if c.plan.payable { ironsmith::mana_payment::ManaPaymentResponse::Confirm { plan_id: c.plan.id, request_hash: c.plan.request_hash } } else { ironsmith::mana_payment::ManaPaymentResponse::Cancel }
    }
    fn decide_order(&mut self, g: &GameState, c: &OrderContext) -> Vec<ObjectId> {
        let mut s = self.0.borrow_mut();
        let names: Vec<String> = c.items.iter().map(|x| nm(g, x.0)).collect();
        let a = if s.own(g, c.player, c.source) { ai!(s, decide_order, g, c) } else {
            let mut o: Vec<usize> = s.ranked(&names, names.len());
            for i in 0..names.len() { if !o.contains(&i) { o.push(i) } }
            o.into_iter().map(|i| c.items[i].0).collect()
        };
        s.tell("order", c.player, &c.description, &names, &a.iter().map(|&i| nm(g, i)).collect::<Vec<_>>());
        a
    }
    fn decide_distribute(&mut self, g: &GameState, c: &DistributeContext) -> Vec<(Target, u32)> {
        let mut s = self.0.borrow_mut();
        let a = if s.own(g, c.player, c.source) { ai!(s, decide_distribute, g, c) } else if c.min_per_target == 0 && c.targets.len() > 1 && c.description.contains(" combat damage from ") {
            // combat damage: what kills each creature in turn, and the rest to the last one (with trample, the player)
            let touch = c.source.is_some_and(|s| g.object_has_ability(s, &ironsmith::static_abilities::StaticAbility::deathtouch()));
            let mut left = c.total; let last = c.targets.len() - 1;
            c.targets.iter().enumerate().map(|(i, t)| { let n = if i == last { left } else { match t.target { Target::Object(o) => (if touch { 1 } else { (g.calculated_toughness(o).unwrap_or(0) - g.damage_on(o) as i32).max(0) as u32 }).min(left), _ => 0 } }; left -= n; (t.target.clone(), n) }).filter(|x| x.1 > 0).collect()
        } else if c.targets.len() > 1 && c.total > 0 {
            // one to each until the last, which gets the rest: with deathtouch one is enough
            let least = c.min_per_target.max(1); let n = (c.targets.len() as u32).min(c.total / least).max(1) as usize;
            let mut v: Vec<(Target, u32)> = c.targets[c.targets.len() - n..].iter().map(|t| (t.target.clone(), least)).collect();
            v.last_mut().unwrap().1 = c.total - least * (n as u32 - 1);
            v
        } else { s.first.decide_distribute(g, c) };
        s.tell("divide", c.player, &c.description, &c.targets.iter().map(|t| t.name.clone()).collect::<Vec<_>>(), &a);
        a
    }
    fn decide_colors(&mut self, g: &GameState, c: &ColorsContext) -> Vec<ironsmith::color::Color> {
        let mut s = self.0.borrow_mut();
        if s.own(g, c.player, c.source) { return ai!(s, decide_colors, g, c) }
        let all = c.available_colors.clone().unwrap_or_else(|| { use ironsmith::color::Color::*; vec![White, Blue, Black, Red, Green] });
        let k: Vec<_> = all.iter().copied().filter(|x| s.says(&format!("{x:?}"))).collect();
        let a = if k.is_empty() { s.first.decide_colors(g, c) } else { (0..c.count as usize).map(|i| k[i % k.len()]).collect() };
        s.tell("colors", c.player, &c.description, &[], &a);
        a
    }
    fn decide_counters(&mut self, g: &GameState, c: &CountersContext) -> Vec<(CounterType, u32)> { let mut s = self.0.borrow_mut(); if s.own(g, c.player, c.source) { ai!(s, decide_counters, g, c) } else { s.first.decide_counters(g, c) } }
    fn decide_partition(&mut self, g: &GameState, c: &PartitionContext) -> Vec<ObjectId> {
        let mut s = self.0.borrow_mut();
        let a = if s.own(g, c.player, c.source) { ai!(s, decide_partition, g, c) } else {
            c.cards.iter().map(|x| x.0).filter(|&i| s.words().iter().any(|w| { let w = w.to_lowercase(); w.contains(&front(&nm(g, i))) && (w.contains("graveyard") || w.contains("bottom")) })).collect()
        };
        s.tell(&format!("{} / {}", c.primary_label, c.secondary_label), c.player, &c.description, &c.cards.iter().map(|x| x.1.clone()).collect::<Vec<_>>(), &a.iter().map(|&i| nm(g, i)).collect::<Vec<_>>());
        a
    }
    fn decide_proliferate(&mut self, g: &GameState, c: &ProliferateContext) -> ironsmith::decisions::specs::ProliferateResponse {
        let mut s = self.0.borrow_mut();
        if s.own(g, c.player, c.source) { return ai!(s, decide_proliferate, g, c) }
        let mut r = ironsmith::decisions::specs::ProliferateResponse::default();
        r.permanents = c.eligible_permanents.iter().map(|x| x.0).filter(|&i| g.current_controller(i) == Some(c.player) || s.says(&nm(g, i))).collect();
        r.players = c.eligible_players.iter().map(|x| x.0).filter(|p| s.says(&format!("seat {}", p.index()))).collect();
        r
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        let mut s = self.0.borrow_mut();
        let a = if s.end.is_some() { s.first.decide_targets(g, c) } else if s.own(g, c.player, Some(c.source)) { ai!(s, decide_targets, g, c) } else {
            let mut all: Vec<Target> = vec![];
            for r in &c.requirements {
                let max = r.max_targets.unwrap_or(r.legal_targets.len()).min(r.legal_targets.len());
                let mut pick: Vec<Target> = vec![];
                if s.targets.is_empty() && s.says("same target") { s.targets = strs(&s.now["targets"]) }
                for t in s.targets.clone() { if let Some(x) = s.find(g, &t) { if r.legal_targets.contains(&x) && pick.len() < max && !pick.contains(&x) { pick.push(x); s.targets.retain(|y| *y != t) } } }
                let names: Vec<String> = r.legal_targets.iter().map(|t| match t { Target::Object(o) => nm(g, *o), Target::Player(p) => if ["at", "to", "targets"].iter().any(|w| s.says(&format!("{w} seat {}", p.index()))) { format!("seat {}", p.index()) } else { String::new() } }).collect();
                if pick.len() < max { for i in s.ranked(&names, max) { if pick.len() < max && !pick.contains(&r.legal_targets[i]) { pick.push(r.legal_targets[i].clone()) } } }
                if pick.is_empty() && r.min_targets == 0 && strs(&s.now["targets"]).is_empty() && max > 0 { pick.push(r.legal_targets[0].clone()) }
                for x in &r.legal_targets { if pick.len() < r.min_targets && !pick.contains(x) { pick.push(x.clone()) } }
                all.extend(pick);
            }
            normalize_targets_for_requirements(&c.requirements, all.clone()).unwrap_or(all)
        };
        s.tell("targets", c.player, &c.context, &c.requirements.iter().map(|r| format!("{} {}..{:?}: {}", r.description, r.min_targets, r.max_targets, r.legal_targets.iter().take(9).map(|t| match t { Target::Object(o) => nm(g, *o), Target::Player(p) => format!("seat {}", p.index()) }).collect::<Vec<_>>().join(", "))).collect::<Vec<_>>(), &a.iter().map(|t| match t { Target::Object(o) => nm(g, *o), Target::Player(p) => format!("seat {}", p.index()) }).collect::<Vec<_>>());
        a
    }
}

/// The rest of the turn from where `runner` is, as the engine's own `execute_turn_with` does it.
fn drive(g: &mut GameState, runner: &mut TurnRunner, q: &mut TriggerQueue, dm: &mut Dm) -> Result<bool, String> {
    let e = |x: &dyn std::fmt::Debug| format!("{x:?}").chars().take(300).collect::<String>();
    loop {
        if dm.0.borrow().end.is_some() { return Ok(true) }
        match runner.advance(g, q).map_err(|x| e(&x))? {
            TurnAction::Continue => {}
            TurnAction::RunPriority => match run_priority_loop_with(g, q, dm).map_err(|x| e(&x))? { ExecutionProgress::Complete(()) => runner.priority_done(), ExecutionProgress::Pending(p) => return Err(format!("pending {}", e(&p))), ExecutionProgress::GameOver(r) => { over(&r); return Ok(true) } },
            TurnAction::Decision(c) => match &c {
                DecisionContext::Attackers(a) => { let d = dm.decide_attackers(g, a).into_iter().map(|d| ironsmith::decision::AttackerDeclaration { creature: d.creature, target: d.target }).collect(); runner.respond_attackers(d) }
                DecisionContext::Blockers(b) => { let d = dm.decide_blockers(g, b).into_iter().map(|d| ironsmith::decision::BlockerDeclaration { blocker: d.blocker, blocking: d.blocking }).collect(); runner.respond_blockers(d, b.player) }
                DecisionContext::SelectObjects(x) => runner.respond_discard(dm.decide_objects(g, x)),
                DecisionContext::Boolean(x) => runner.respond_boolean(dm.decide_boolean(g, x)),
                DecisionContext::SelectOptions(x) => runner.respond_options(dm.decide_options(g, x)),
                DecisionContext::ManaPayment(x) => runner.respond_mana_payment(dm.decide_mana_payment(g, x)),
                DecisionContext::Order(x) => runner.respond_order(dm.decide_order(g, x)),
                DecisionContext::Distribute(x) => runner.respond_distribute(dm.decide_distribute(g, x)),
                DecisionContext::Number(x) => runner.respond_number(dm.decide_number(g, x)),
                DecisionContext::TextInput(x) => runner.respond_text(dm.decide_text(g, x)),
                DecisionContext::Colors(x) => runner.respond_colors(dm.decide_colors(g, x)),
                DecisionContext::Counters(x) => runner.respond_counters(dm.decide_counters(g, x)),
                DecisionContext::Partition(x) => runner.respond_partition(dm.decide_partition(g, x)),
                DecisionContext::Proliferate(x) => runner.respond_proliferate(dm.decide_proliferate(g, x)),
                DecisionContext::Targets(x) => runner.respond_targets(dm.decide_targets(g, x)),
                DecisionContext::Priority(x) => runner.respond_priority(dm.decide_priority(g, x)),
                x => return Err(format!("question {}", e(x))),
            },
            TurnAction::TurnComplete => return Ok(false),
            TurnAction::GameOver(r) => { over(&r); return Ok(true) },
        }
    }
}

thread_local! { static WON: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) }; }
/// "You win the game" ends it without marking the others as having lost.
fn over(r: &ironsmith::decision::GameResult) { if let ironsmith::decision::GameResult::Winner(p) = r { WON.set(Some(p.index())) } }
fn board(g: &GameState, id: &str, seed: u64) -> Value {
    let list = |v: Vec<ObjectId>| v.iter().map(|&o| nm(g, o)).collect::<Vec<_>>();
    let seats: Vec<Value> = g.players.iter().map(|p| {
        let me = p.id;
        let field: Vec<Value> = g.battlefield.iter().copied().filter(|&o| g.current_controller(o) == Some(me)).map(|o| {
            let x = g.object(o).unwrap();
            let c: Vec<String> = x.counters.iter().map(|(k, n)| format!("{} x {n}", match k { CounterType::PlusOnePlusOne => "P1P1".into(), CounterType::MinusOneMinusOne => "M1M1".into(), k => k.description().to_uppercase() })).collect();
            let name = g.calculated_characteristics(o).map_or(x.name.to_string(), |c| c.name.to_string());
            json!({"name": name, "counters": format!("[{}]", c.join(", ")), "token": x.kind == ObjectKind::Token, "tapped": g.is_tapped(o), "creature": g.calculated_card_types(o).contains(&CardType::Creature), "power": g.calculated_power(o).unwrap_or(0), "toughness": g.calculated_toughness(o).unwrap_or(0)})
        }).collect();
        let castable: BTreeSet<String> = if p.has_lost { Default::default() } else { let mut h = g.clone(); h.turn.priority_player = Some(me); compute_legal_actions(&h, me).unwrap_or_default().into_iter().chain(ironsmith::decision::compute_commander_actions(&h, me).unwrap_or_default()).filter_map(|a| match a { LegalAction::CastSpell { spell_id, .. } => Some(nm(g, spell_id)), _ => None }).collect() };
        let own = |z: Vec<ObjectId>| z.into_iter().filter(|&o| g.object(o).is_some_and(|x| x.owner == me)).collect::<Vec<_>>();
        let mut lib: Vec<ObjectId> = p.library.iter().copied().collect(); lib.reverse();
        json!({"in_game": WON.get().map_or(p.is_in_game() && !p.has_lost, |w| w == me.index()), "life": p.life, "castable": castable, "hand": list(p.hand.iter().copied().collect()), "library": list(lib), "graveyard": list(p.graveyard.iter().copied().collect()), "exile": list(own(g.exile.iter().copied().collect())), "command": list(own(g.command_zone.iter().copied().collect()).into_iter().filter(|&o| g.is_commander_object(o)).collect()), "battlefield": field})
    }).collect();
    json!({"id": id, "seed": seed, "active": g.turn.active_player.index(), "seconds": 0.0, "seats": seats})
}
fn cpu() -> f64 { std::fs::read_to_string("/proc/thread-self/schedstat").unwrap().split(' ').next().unwrap().parse::<f64>().unwrap() / 1e9 }

fn go(a: Vec<String>) {
    let mode = a[3].clone();
    let num = |i: usize| a[i].parse::<usize>().unwrap();
    let v: Value = serde_json::from_str(&std::fs::read_to_string(&a[2]).unwrap()).unwrap();
    if mode == "record" { return rec::one(&a[1], &v, &a[4], num(5), num(6) as f64, &a[7]) }
    if mode == "games" { return games(&a[1], &v, &a[4], num(5), num(6), num(7) as f64) }
    let ai = mode != "rules";
    let (seeds, part, of) = if ai { (num(4), num(5), num(6)) } else { (1, 0, 1) };
    let only = if ai { a.get(7) } else { a.get(4) };
    let all: Vec<Value> = v.as_array().unwrap().iter().enumerate().filter(|(k, s)| k % of == part && only.is_none_or(|o| s["id"] == json!(o))).map(|(_, s)| s.clone()).collect();
    let t0 = std::time::Instant::now();
    let cards = Cards::load(&a[1], names_in(&all));
    eprintln!("cards {} loaded in {:?}, not whole: {:?}", cards.faces.len(), t0.elapsed(), cards.bad);
    let soldier = token();
    let from: u64 = std::env::var("FROM").map_or(1, |x| x.parse().unwrap()); for s in &all { for seed in from..=seeds as u64 {
        let id = s["id"].as_str().unwrap();
        let r = catch_unwind(AssertUnwindSafe(|| -> Result<(), String> {
            WON.set(None);
            let (mut g, short) = load(&cards, s, &soldier)?;
            let todo: VecDeque<Value> = s["script"].as_array().into_iter().flatten().cloned().collect();
            let ctl = ai.then(|| { let mut c = player::Player::new(seed); for (i, p) in s["players"].as_array().unwrap().iter().enumerate() { let mut d: Vec<CardDefinition> = vec![]; for k in ["library", "hand", "graveyard", "command"] { for n in strs(&p[k]) { d.push(cards.get(&n).unwrap().clone()) } } if mode == "search" { c.set_simulation_seat(pid(i), ForgeProfile::Default, &d) } else { c.set_seat(pid(i), ForgeProfile::Default, &d) } } c });
            let start = g.turn.turn_number;
            let sc = Rc::new(RefCell::new(Script { used: HashMap::new(), played: HashSet::new(), start, last: todo.iter().map(|t| t["turn"].as_u64().unwrap_or(0) as u32).max().unwrap_or(0), standing: strs(&s["choices"]), attacks: todo.iter().any(|t| t["do"] == "attack"), scripted: !todo.is_empty(), todo, now: Value::Null, targets: vec![], short, check: s["check_at"].as_str().unwrap().into(), notes: vec![], trace: only.is_some(), end: None, seen: g.battlefield.iter().copied().collect(), made: vec![], ai: ctl, first: SelectFirstDecisionMaker }));
            let mut dm = Dm(sc.clone());
            let mut q = TriggerQueue::new();
            let mut runner = TurnRunner::from_state_for_sync(TurnRunnerState::FirstMainPriority);
            let t = cpu();
            // FirstMainPriority is the state after the main phase's priority, so that priority is given here
            let mut out = match run_priority_loop_with(&mut g, &mut q, &mut dm) { Ok(ExecutionProgress::Complete(())) => drive(&mut g, &mut runner, &mut q, &mut dm), Ok(ExecutionProgress::GameOver(r)) => { over(&r); Ok(true) }, x => Err(format!("{x:?}").chars().take(300).collect()) };
            while matches!(out, Ok(false)) && g.turn.turn_number < start + 24 {
                if g.turn.turn_number == start && place(&g) >= 10 || true { g.next_turn(); }
                runner = TurnRunner::new();
                out = drive(&mut g, &mut runner, &mut q, &mut dm);
            }
            let secs = cpu() - t;
            drop(dm);
            let mut sc = Rc::try_unwrap(sc).ok().unwrap().into_inner();
            if sc.end.is_none() { sc.notes.push(format!("ended before the check: {out:?}")) }
            for n in &sc.todo { sc.notes.push(format!("not played: {} {}", n["do"], n["card"])) }
            let g = sc.end.take().unwrap_or(g);
            let mut b = board(&g, id, seed);
            b["seconds"] = json!(secs);
            println!("TOKENS\t{id}\t{seed}\t{}", sc.made.join(","));
            println!("BOARD\t{b}");
            for n in sc.notes { println!("NOTE\t{id}\t{seed}\t{n}") }
            Ok(())
        }));
        match r { Ok(Ok(())) => {}, Ok(Err(e)) => println!("ERROR\t{id}\t{e}"), Err(_) => println!("ERROR\t{id}\tpanic") }
    } }
}

fn token() -> CardDefinition {
    let mut d = ironsmith_tools::parse_card_definition_with_runtime_builder("Soldier", "Type: Token Creature \u{2014} Soldier\nPower/Toughness: 1/1", false).unwrap();
    d.card.is_token = true;
    d.card.color_indicator = Some(ironsmith::color::ColorSet::WHITE);
    d
}

/// Forge's player in all four seats; counts casts and stops a game that takes too long.
struct Table { ai: player::Player, end: f64, over: bool, casts: usize, decisions: u64, think: f64, rec: rec::Rec }
macro_rules! fwd { ($($f:ident($t:ty) -> $r:ty;)*) => { $(fn $f(&mut self, g: &GameState, c: &$t) -> $r { let t = cpu(); let a = self.ai.$f(g, c); self.think += cpu() - t; self.decisions += 1; rec::step(); a })* } }
impl DecisionMaker for Table {
    fn on_auto_pass(&mut self, g: &GameState, p: PlayerId) { self.rec.stack(g); self.rec.main_end(g, p); self.ai.on_auto_pass(g, p) }
    fn on_action_cancelled(&mut self, g: &GameState, w: &str) { self.ai.on_action_cancelled(g, w) }
    fn answers_player_choices(&self) -> bool { self.ai.answers_player_choices() }
    fn view_cards(&mut self, g: &GameState, p: PlayerId, ids: &[ObjectId], c: &ironsmith::decisions::context::ViewCardsContext) { self.ai.view_cards(g, p, ids, c) }
    fn before_priority_context(&mut self, g: &GameState, q: &TriggerQueue, l: &ironsmith::game_loop::PriorityLoopState, c: &DecisionContext) { self.rec.stack(g); let t = cpu(); self.ai.before_priority_context(g, q, l, c); self.think += cpu() - t }
    fn decide_priority(&mut self, g: &GameState, c: &PriorityContext) -> LegalAction {
        let t = cpu();
        if t > self.end + self.rec.cpu { if !self.over { self.rec.cut = Some(g.facts.clone()) } self.over = true; return LegalAction::PassPriority }
        let a = self.ai.decide_priority(g, c);
        self.think += cpu() - t; self.decisions += 1; rec::step();
        if matches!(a, LegalAction::CastSpell { .. }) { self.casts += 1 }
        if matches!(a, LegalAction::PassPriority) { self.rec.main_end(g, c.player) }
        a
    }
    fn decide_attackers(&mut self, g: &GameState, c: &AttackersContext) -> Vec<AttackerDeclaration> { let t = cpu(); let a = self.ai.decide_attackers(g, c); self.think += cpu() - t; self.decisions += 1; rec::step(); self.rec.attack(g, c, &a); a }
    fn decide_blockers(&mut self, g: &GameState, c: &BlockersContext) -> Vec<BlockerDeclaration> { let t = cpu(); let a = self.ai.decide_blockers(g, c); self.think += cpu() - t; self.decisions += 1; rec::step(); self.rec.block(g, c, &a); a }
    fwd! {
        decide_boolean(BooleanContext) -> bool; decide_number(NumberContext) -> u32; decide_text(TextInputContext) -> String; decide_objects(SelectObjectsContext) -> Vec<ObjectId>; decide_options(SelectOptionsContext) -> Vec<usize>;
        decide_mana_payment(ManaPaymentContext) -> ironsmith::mana_payment::ManaPaymentResponse; decide_order(OrderContext) -> Vec<ObjectId>;
        decide_distribute(DistributeContext) -> Vec<(Target, u32)>; decide_colors(ColorsContext) -> Vec<ironsmith::color::Color>; decide_counters(CountersContext) -> Vec<(CounterType, u32)>; decide_partition(PartitionContext) -> Vec<ObjectId>;
        decide_proliferate(ProliferateContext) -> ironsmith::decisions::specs::ProliferateResponse; decide_targets(TargetsContext) -> Vec<Target>;
    }
}

fn games(path: &str, v: &Value, mode: &str, part: usize, of: usize, limit: f64) {
    let tables: Vec<(usize, &Value)> = v["tables"].as_array().unwrap().iter().enumerate().filter(|(i, _)| i % of == part).collect();
    let mut need = BTreeSet::new();
    for (_, t) in &tables { for d in strs(&t["seats"]) { let k = &v["decks"][d.as_str()]; need.extend(strs(&k["commanders"])); need.extend(k["cards"].as_array().unwrap().iter().map(|c| c[0].as_str().unwrap().to_string())) } }
    let cards = Cards::load(path, need);
    for (i, t) in tables {
        let mut missing = vec![];
        let mut g = GameState::new((0..4).map(|i| format!("seat{i}")).collect(), 40);
        g.set_commander_damage_loss_enabled(true);
        register(&mut g, &cards);
        let mut ai = player::Player::new(1000 + t["index"].as_u64().unwrap_or(i as u64));
        for (s, d) in strs(&t["seats"]).iter().enumerate() {
            let k = &v["decks"][d.as_str()];
            let cs = strs(&k["commanders"]);
            let mut deck = vec![];
            for c in &cs { match cards.get(c) { Ok(d) => { let id = g.create_object_from_definition(d, pid(s), Zone::Command); g.set_as_commander(id, pid(s)); deck.push(d.clone()) } Err(e) => missing.push(e) } }
            for c in k["cards"].as_array().unwrap() { let n = c[0].as_str().unwrap(); if cs.iter().any(|x| x == n) { continue } match cards.get(n) { Ok(d) => for _ in 0..c[1].as_u64().unwrap() { g.create_object_from_definition(d, pid(s), Zone::Library); deck.push(d.clone()) }, Err(e) => missing.push(e) } }
            if mode == "search" { ai.set_simulation_seat(pid(s), ForgeProfile::Default, &deck) } else { ai.set_seat(pid(s), ForgeProfile::Default, &deck) }
        }
        for s in 0..4 { g.shuffle_player_library(pid(s)); g.draw_cards(pid(s), 7); }
        let t0 = cpu();
        let mut dm = Table { ai, end: t0 + limit, over: false, casts: 0, decisions: 0, think: 0.0, rec: Default::default() };
        let mut end = String::from("finished");
        let r = catch_unwind(AssertUnwindSafe(|| {
            let (mut combat, mut q) = (CombatState::default(), TriggerQueue::new());
            for _ in 0..400 {
                match execute_turn_with(&mut g, &mut combat, &mut q, &mut dm) {
                    Ok(ExecutionProgress::Complete(())) => {}
                    Ok(ExecutionProgress::GameOver(_)) => return,
                    Ok(ExecutionProgress::Pending(p)) => { end = format!("pending {p:?}").chars().take(200).collect(); return }
                    Err(e) => { end = format!("error {e:?}").chars().take(200).collect(); return }
                }
                if g.players.iter().filter(|p| p.is_in_game() && !p.has_lost).count() <= 1 { return }
                if dm.over { end = "time".into(); return }
                g.next_turn();
            }
            end = "turns".into();
        }));
        if r.is_err() { end = "panic".into() }
        println!("{}", json!({"table": t["table"], "kind": t["kind"], "mode": mode, "end": end, "seconds": cpu() - t0, "think": dm.think, "decisions": dm.decisions, "casts": dm.casts, "turns": g.turn.turn_number, "life": g.players.iter().map(|p| p.life).collect::<Vec<_>>(), "missing": missing}));
    }
    println!("CARDS\t{}\t{:?}", cards.faces.len(), cards.bad);
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    std::thread::Builder::new().stack_size(512 << 20).spawn(move || go(a)).unwrap().join().unwrap();
}
