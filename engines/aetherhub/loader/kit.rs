//! Loads the benchmark's prepared positions into Aetherhub's engine, follows their scripts and prints the board.
//! `kit positions.json rules [id]`, `kit positions.json ai SEEDS PART OF [id]`, `kit tables.json games PART OF SECONDS [table]`. KIT_REC=FOLDER also writes each game's penalty record there and checks that replaying the same choices without the recorder gives the same game. KIT_LEVEL=Easy|Normal|Hard (default Hard).
use mtg_ai::*;
use mtg_engine::describe::ability_text;
use mtg_engine::dsl::Ability;
use mtg_engine::types::*;
use mtg_engine::*;
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::panic::{catch_unwind, AssertUnwindSafe};

fn front(n: &str) -> String { n.split(" // ").next().unwrap().to_lowercase() }
fn same(a: &str, b: &str) -> bool { front(a) == front(b) }
fn strs(v: &Value) -> Vec<String> { v.as_array().into_iter().flatten().map(|x| x.as_str().unwrap().to_string()).collect() }
fn cpu() -> f64 { std::fs::read_to_string("/proc/thread-self/schedstat").unwrap().split(' ').next().unwrap().parse::<f64>().unwrap() / 1e9 }

/// Its card name; tokens are called "Shark 0-0 Blue Flying" and Armies "Army" here, so those get the name the token has in play.
fn cast_name(g: &Game, id: CardId) -> String {
    let d = g.def_of(id);
    if !d.token { return d.display_name.clone() }
    if d.display_name == "Army" { let k: Vec<String> = g.card(id).cur.subtypes.iter().map(|s| s.name()).filter(|s| s != "Army").collect(); return format!("{} Army", k.last().cloned().unwrap_or_default()) } // "Zombie Army Orc" after amass Orcs
    let w: Vec<&str> = d.display_name.split(' ').collect();
    let at = w.iter().position(|x| x.split_once('-').map_or(false, |(a, b)| !a.is_empty() && a.chars().all(|c| c.is_ascii_digit() || c == 'X') && b.chars().all(|c| c.is_ascii_digit() || c == 'X'))).unwrap_or(w.len());
    w[..at].join(" ")
}
fn other_name(g: &Game, id: CardId) -> String { g.def_of(id).other_face.map_or(String::new(), |o| g.db.def(o).name.clone()) }
fn obj_name(g: &Game, o: &Obj) -> String {
    match o { Obj::Card { id } => cast_name(g, *id), Obj::Player { .. } => String::new(), Obj::Stack { id } => g.stack.iter().find(|s| s.id == *id).map_or("?".into(), |s| g.db.def(s.def).name.clone()) }
}
fn opt_name(g: &Game, o: &Opt) -> String { match o { Opt::Obj { obj } => obj_name(g, obj), Opt::Text { text } => text.clone(), Opt::Color { c } => match c { Color::W => "White", Color::U => "Blue", Color::B => "Black", Color::R => "Red", Color::G => "Green" }.into() } }

fn counter(s: &str) -> Result<CounterKind, String> { Ok(match s { "+1/+1" => CounterKind::PlusOnePlusOne, "-1/-1" => CounterKind::MinusOneMinusOne, "loyalty" => CounterKind::Loyalty, "lore" => CounterKind::Lore, "time" => CounterKind::Time, "charge" => CounterKind::Charge, "stun" => CounterKind::Stun, "ice" => CounterKind::Ice, "quest" => CounterKind::Quest, o => return Err(format!("counter {o}")) }) }

fn names_in(all: &[Value]) -> Vec<String> {
    let mut s = BTreeSet::new();
    for x in all { for p in x["players"].as_array().unwrap() {
        for k in ["hand", "library", "graveyard", "exile", "command", "commanders"] { s.extend(strs(&p[k])) }
        for b in p["battlefield"].as_array().into_iter().flatten() { s.insert(b["name"].as_str().unwrap().into()); }
    } }
    s.into_iter().collect()
}

fn load(db: &std::sync::Arc<CardDb>, s: &Value, seed: u64) -> Result<(Game, HashMap<String, CardId>), String> {
    let seats = s["players"].as_array().unwrap();
    let mut g = Game::new_blank(db.clone(), seats.len(), seed);
    g.cfg = Config::commander();
    let known = |n: &str| if db.find(n).is_some() { Ok(()) } else { Err(format!("unknown card {n}")) };
    let (mut short, mut attach) = (HashMap::new(), vec![]);
    for (i, p) in seats.iter().enumerate() {
        let me = i as u8;
        for (key, zone) in [("command", Zone::Command), ("library", Zone::Library), ("hand", Zone::Hand), ("graveyard", Zone::Graveyard), ("exile", Zone::Exile)] {
            let mut l = strs(&p[key]);
            if key == "library" { l.reverse() } // the last one is the top here
            for n in l { known(&n)?; g.add_card(&n, me, zone); }
        }
    }
    for (i, p) in seats.iter().enumerate() {
        let me = i as u8;
        for b in p["battlefield"].as_array().into_iter().flatten() {
            let n = b["name"].as_str().unwrap();
            known(n)?;
            let owner = b["owner"].as_u64().map_or(me, |o| o as u8);
            let id = g.add_card(n, owner, Zone::Battlefield);
            // as the engine's own scenario runner does: lands that ask how they enter start untapped, echo is already paid
            g.enter_choices.retain(|c| *c != id);
            let z = g.card(id).zcc;
            let c = g.card_mut(id);
            if owner != me && !p["battlefield"].as_array().unwrap().iter().any(|a| !b["id"].is_null() && a["attached_to"] == b["id"]) { c.controller = me; c.cur.controller = me; }
            c.tapped = b["tapped"] == true;
            if b["sick"] == true { c.since = 1 } else { c.echo_done_zcc = z }
            for (k, n) in b["counters"].as_object().into_iter().flatten() { let k = counter(k)?; let have = c.counter(k); c.remove_counters(k, have); c.add_counters(k, n.as_i64().unwrap() as i32); }
            if let Some(k) = b["id"].as_str() { short.insert(k.to_string(), id); }
            if let Some(k) = b["attached_to"].as_str() { attach.push((id, k.to_string())) }
        }
    }
    for (a, k) in attach { g.attach(a, Some(short[&k])) }
    let find = |g: &Game, o: u8, n: &str| g.cards.iter().find(|c| c.owner == o && same(&g.db.def(c.front).name, n)).map(|c| c.id);
    for (i, p) in seats.iter().enumerate() { for c in strs(&p["commanders"]) { let id = find(&g, i as u8, &c).ok_or(format!("no commander {c}"))?; g.card_mut(id).is_commander = true; } }
    for (i, p) in seats.iter().enumerate() {
        for (n, k) in p["commander_casts"].as_object().into_iter().flatten() { let id = find(&g, i as u8, n).unwrap(); g.players[i].commander_cast.push((id, k.as_u64().unwrap() as u32)); }
        for h in p["commander_damage"].as_array().into_iter().flatten() { let id = find(&g, h["from"].as_u64().unwrap() as u8, h["card"].as_str().unwrap()).unwrap(); g.players[i].commander_damage.push((id, h["damage"].as_i64().unwrap() as i32)); }
        let q = &mut g.players[i];
        q.life = p["life"].as_i64().unwrap() as i32;
        q.life_turn_start = q.life;
        q.poison = p["poison"].as_i64().unwrap_or(0) as i32;
        q.starting_deck = 100;
    }
    // as the engine's own scenario runner does: nothing that the set-up did "happened"
    g.pending_triggers.clear(); g.events.clear(); g.gy_entries.clear(); g.exile_entries.clear(); g.left_graveyard_by.clear(); g.left_graveyard_creature_by.clear();
    g.sacrificed_turn.clear(); g.tokens_made_by.clear(); g.bounced_turn.clear(); g.left_bf_turn.clear(); g.died_turn.clear(); g.attacked_players_turn.clear(); g.entered_log.clear(); g.attackers_log.clear();
    for p in g.players.iter_mut() { p.lands_entered = 0; p.creatures_entered = 0; p.creatures_entered_last = 0; }
    g.lands_entered_turn = 0;
    for c in g.cards.iter_mut() { c.entered_turn = 0; }
    g.layers_dirty = true;
    g.start_at(s["active"].as_u64().unwrap() as u8, Step::Main1);
    // everyone has had their permanents since before their last turn, except those marked "sick" (since turn 1)
    for p in g.players.iter_mut() { p.last_turn_start = 1; }
    for (i, p) in seats.iter().enumerate() { g.players[i].lands_played = p["lands_played"].as_u64().unwrap_or(0) as u8; }
    Ok((g, short))
}

fn place(g: &Game) -> u32 { match g.step { Step::Untap => 0, Step::Upkeep => 1, Step::Draw => 2, Step::Main1 => 3, Step::BeginCombat => 4, Step::DeclareAttackers => 5, Step::DeclareBlockers => 6, Step::FirstStrikeDamage | Step::CombatDamage => 7, Step::EndCombat => 8, Step::Main2 => 9, Step::End => 10, Step::Cleanup => 11 } }
fn named_step(s: &str) -> u32 { match s { "upkeep" => 1, "draw" => 2, "main1" => 3, "combat_begin" => 4, "attackers" => 5, "blockers" => 6, "damage" => 7, "main2" => 9, "end" => 10, o => panic!("step {o}") } }

struct Script {
    used: HashMap<String, u32>, played: HashSet<String>, start: u32, last: u32, standing: Vec<String>, todo: VecDeque<Value>, now: Value, targets: Vec<String>, short: HashMap<String, CardId>,
    check: String, attacks: bool, scripted: bool, ai: bool, notes: Vec<String>, trace: bool, seen: HashSet<CardId>, made: Vec<String>, tries: (u32, u32, String),
}

impl Script {
    fn words(&self) -> Vec<String> { strs(&self.now["choices"]).into_iter().chain(self.standing.iter().cloned()).collect() }
    fn says(&self, t: &str) -> bool { self.words().iter().any(|c| c.to_lowercase().contains(&t.to_lowercase())) }
    fn how(&self) -> String { self.now["how"].as_str().unwrap_or("").to_lowercase() }
    fn due(&self, g: &Game, n: &Value) -> bool {
        let late = n["turn"].as_u64().unwrap_or(0);
        let step = n["step"].as_str().or(if late > 0 && !matches!(n["do"].as_str(), Some("attack" | "block")) { Some("main1") } else { None });
        g.turn == self.start + late as u32 && step.map_or(true, |s| named_step(s) == place(g))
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
    fn find(&self, g: &Game, w: &str) -> Option<Obj> {
        let me = self.now["seat"].as_u64().unwrap_or(0) as u8;
        let field = |mine: bool, n: &str| g.battlefield.iter().copied().find(|&o| (!mine || g.card(o).cur.controller == me) && same(&cast_name(g, o), n)).map(Obj::card);
        match w.split_once(':') {
            Some(("seat", s)) => Some(Obj::player(s.parse().unwrap())),
            Some(("name", n)) => field(true, n).or_else(|| field(false, n)),
            Some(("spell", n)) => g.stack.iter().rev().find(|e| matches!(e.kind, ItemKind::Spell { .. }) && same(&g.db.def(e.def).name, n)).map(|e| Obj::Stack { id: e.id }),
            Some(("graveyard", r)) => { let (s, n) = r.split_once(':').unwrap(); g.players[s.parse::<usize>().unwrap()].graveyard.iter().copied().find(|&o| same(&cast_name(g, o), n)).map(Obj::card) }
            _ => self.short.get(w.trim_start_matches("id:")).map(|o| Obj::card(*o)),
        }
    }
    fn at_check(&self, g: &Game) -> bool {
        let (t, p, quiet) = (g.turn, place(g), g.stack.is_empty());
        let later = t > self.start + self.last;
        match self.check.as_str() {
            c if c.starts_with("turn:") => { let mut q = c.split(':').skip(1); let at = self.start + q.next().unwrap().parse::<u32>().unwrap(); let st = q.next().map_or(3, named_step); t > at || t == at && p >= st && quiet }
            "after_script" => later || self.todo.is_empty() && quiet && t == self.start + self.last && (!self.attacks || p > 8),
            "end_of_turn" => later || quiet && p == 10,
            "next_turn" => t > self.start && (quiet && p >= 1 || p > 1),
            "next_main" => t > self.start && quiet && p == 3,
            o => { let s: u8 = o.strip_prefix("end_of_seat:").unwrap().parse().unwrap(); later && quiet && g.active == s && p == 10 || t > self.start + 5 }
        }
    }
    fn look(&mut self, g: &Game) {
        for &id in g.battlefield.iter() { if g.card(id).token && self.seen.insert(id) { self.made.push(format!("{}:{}", g.card(id).cur.controller, cast_name(g, id))) } }
        while self.todo.front().map_or(false, |n| n["do"] == "block" && (g.turn > self.start + n["turn"].as_u64().unwrap_or(0) as u32 || g.turn == self.start + n["turn"].as_u64().unwrap_or(0) as u32 && place(g) >= 7)) { self.begin() }
    }
    fn say(&self, g: &Game, a: &Action) -> String {
        match a {
            Action::Cast { card, alt } => format!("cast {} {}", cast_name(g, *card), alt_text(g, *card, *alt)),
            Action::Activate { card, ability } | Action::ActivateMana { card, ability } => format!("use {} [{ability}] {}", cast_name(g, *card), act_text(g, *card, *ability)),
            Action::PlayLand { card } => format!("play {}", cast_name(g, *card)),
            o => format!("{o:?}"),
        }
    }
    fn act(&mut self, g: &Game, p: u8, all: &[Action]) -> Option<Choice> {
        loop {
            let n = self.todo.front().cloned()?;
            let timely = match n["in_response_to"].as_str() { Some(x) => g.stack.last().map_or(false, |t| same(&g.db.def(t.def).name, x.trim_start_matches("trigger:")) && x.starts_with("trigger:") != matches!(t.kind, ItemKind::Spell { .. })), None => g.stack.is_empty() };
            let what = n["do"].as_str().unwrap();
            if n["seat"].as_u64() != Some(p as u64) || !timely || !self.due(g, &n) || matches!(what, "attack" | "block") { return None }
            let name = n["card"].as_str().unwrap();
            let zone = match n["from"].as_str() { Some("graveyard") => Some(Zone::Graveyard), Some("exile") => Some(Zone::Exile), Some("command") => Some(Zone::Command), Some("library") => Some(Zone::Library), Some("hand") => Some(Zone::Hand), _ => None };
            self.now = n.clone();
            let how = self.how();
            let ab = n["ability"].as_str().unwrap_or("").replace('\u{2212}', "-").to_lowercase();
            let called = |id: CardId| (same(&cast_name(g, id), name) || same(&g.db.def(g.card(id).front).name, name) || !other_name(g, id).is_empty() && same(&other_name(g, id), name)) && zone.map_or(true, |z| z == g.card(id).zone);
            let mut best: Option<(i32, usize)> = None;
            let mut seen = 0;
            for (i, a) in all.iter().enumerate() {
                let sc = match (a, what) {
                    (Action::PlayLand { card }, "play_land") if called(*card) => if same(&cast_name(g, *card), name) { 5 } else { -500 },
                    (Action::PlayLandFace { card }, "play_land") if called(*card) => if same(&cast_name(g, *card), name) { -500 } else { 5 },
                    (Action::Cast { card, alt }, "cast") if called(*card) => {
                        let mut sc = 0;
                        let key = how.split([',', ' ']).next().unwrap_or("");
                        let other = *alt == Some(FACE_ALT);
                        if other != (key == "adventure" || !same(&cast_name(g, *card), name)) { sc -= 200 }
                        let down = *alt == Some(FACE_DOWN_ALT);
                        let normal = alt.is_none();
                        match key {
                            "" | "kicked" | "delve" | "convoke" | "both" | "adventure" => if !normal && !other { sc -= if zone.is_some() || g.card(*card).zone != Zone::Hand { 0 } else { 150 } },
                            "face" => sc += if down { 50 } else { -150 },
                            _ => sc += if normal { -150 } else { 50 },
                        }
                        if normal && zone == Some(Zone::Library) { sc -= 1 } // Bolas's Citadel: it also offers the card for mana
                        if down && key != "face" { sc -= 200 }
                        sc
                    }
                    (Action::TurnFaceUp { card }, "turn_up") if called(*card) => 1,
                    // Aetherhub turns a face-down card up with an ability
                    (Action::Activate { card, .. }, "turn_up") if called(*card) && g.card(*card).face_down => 1,
                    (Action::Activate { card, ability }, "activate") if called(*card) => { seen += 1; let t = act_text(g, *card, *ability); if self.trace { eprintln!("   ability {ability}: {t}") } score(&t, &ab) - (*ability as i32) % 100 }
                    (Action::ActivateMana { card, ability }, "activate") if called(*card) => { seen += 1; score(&act_text(g, *card, *ability), &ab) - 30 - (*ability as i32) % 100 }
                    _ => continue,
                };
                if best.map_or(true, |(b, _)| sc > b) { best = Some((sc, i)) }
            }
            if seen > 1 { self.notes.push(format!("{seen} abilities of {name}, took {:?}", best.map(|(_, i)| self.say(g, &all[i])))) }
            match best {
                Some((s, i)) if s > -120 => {
                    // an action the engine takes back is offered again: try it once more, then give up
                    let k = (g.turn, place(g), n.to_string());
                    if self.trace { eprintln!("  [t{} {}] {}", g.turn, place(g), self.say(g, &all[i])) }
                    self.tries = k;
                    self.begin();
                    return Some(Choice::Priority { action: Some(i) });
                }
                // mana abilities aren't in the list of actions: they are a separate answer
                _ if what == "activate" && g.mana_sources(p).iter().any(|m| called(m.card)) => {
                    let all = g.mana_sources(p);
                    let m = all.iter().filter(|m| called(m.card)).max_by_key(|m| score(&act_text(g, m.card, m.ability), &ab)).unwrap();
                    use mtg_engine::mana::ManaType as T;
                    let want = [("white", T::W), ("blue", T::U), ("black", T::B), ("red", T::R), ("green", T::G)].iter().find(|x| self.says(x.0)).map(|x| x.1);
                    if self.trace { eprintln!("  [t{} {}] mana {} {}", g.turn, place(g), cast_name(g, m.card), act_text(g, m.card, m.ability)) }
                    self.begin();
                    return Some(Choice::Mana { card: m.card, ability: m.ability, produce: want.filter(|w| m.outputs.iter().any(|o| o.iter().any(|(t, _)| t == w))), x: None, picks: vec![] });
                }
                _ if n["refused"] == true => { self.todo.pop_front(); continue }
                // only payable with mana made first (a land that makes extra mana): tap for it, as a person would
                _ if what == "cast" && self.floats(g, p, &called) => { let m = g.mana_sources(p).into_iter().next().unwrap(); if self.trace { eprintln!("  tap {} first", cast_name(g, m.card)) } return Some(Choice::Mana { card: m.card, ability: m.ability, produce: None, x: None, picks: vec![] }) }
                b => { let t = format!("not offered: {what} {name} (best {:?})", b.map(|(s, i)| (s, self.say(g, &all[i])))); if !self.notes.contains(&t) { if self.trace { eprintln!("   OFFERED {} {} {:?}", g.turn, place(g), all.iter().map(|x| self.say(g, x)).collect::<Vec<_>>()) } self.notes.push(t) } return None }
            }
        }
    }
    /// Whether the card can be cast once every mana source has been tapped.
    fn floats(&self, g: &Game, p: u8, called: &dyn Fn(CardId) -> bool) -> bool {
        let mut h = g.clone();
        for _ in 0..30 {
            let Some(m) = h.mana_sources(p).into_iter().next() else { break };
            if h.apply(Choice::Mana { card: m.card, ability: m.ability, produce: None, x: None, picks: vec![] }).is_err() || h.run() == Status::Over { return false }
            let Some(Decision { kind: DecisionKind::Priority { actions, .. }, .. }) = h.decision() else { return false };
            if actions.iter().any(|a| matches!(a, Action::Cast { card, .. } if called(*card))) { return true }
        }
        false
    }
    fn asked(&self, source: &str, text: &str) -> bool {
        if text.contains("unless that player pays") { return true }
        let w = self.words();
        let k = format!("pay for {}:", front(source));
        if let Some(x) = w.iter().map(|x| x.to_lowercase()).find(|x| !source.is_empty() && x.contains(&k)) { return x.contains(": yes") }
        let l = text.to_lowercase();
        if l.contains("pay the kicker") { return self.how().contains("kick") }
        if l.contains("promise a gift") { return false }
        if l.contains("your commander") { return !self.says("keep it in hand") }
        let l = l.replace("without paying", "for free");
        let pay = l.contains("pay") || l.contains("unless");
        if self.says("never") { false } else if pay { self.says(": yes") && !(self.says("pay") && self.says(": no")) } else if self.says(": yes") { true } else { !(self.says(": no") && !self.says("pay")) }
    }
    fn attack(&mut self, g: &Game, p: u8, options: &[AttackerOpt]) -> Option<Choice> {
        if !self.todo.front().map_or(false, |n| n["do"] == "attack" && n["seat"] == json!(p) && self.due(g, n)) { return None }
        self.begin();
        let mut out: Vec<(CardId, Obj)> = vec![];
        for a in self.now["attackers"].as_array().unwrap().clone() {
            let to = self.find(g, a["defender"].as_str().unwrap()).unwrap();
            let id = a["id"].as_str().unwrap();
            let exact = self.find(g, id);
            let ok = |o: &AttackerOpt| match to { Obj::Player { id } => o.players.contains(&id), Obj::Card { id } => o.permanents.contains(&id), _ => false };
            let who = options.iter().find(|o| !out.iter().any(|x| x.0 == o.card) && match id.strip_prefix("name:") { Some(n) => same(&cast_name(g, o.card), n), None => exact == Some(Obj::card(o.card)) } && ok(o));
            match who { Some(o) => out.push((o.card, to)), None => self.notes.push(format!("no attacker {id}")) }
        }
        Some(Choice::Attackers { attacks: out })
    }
    fn block(&mut self, g: &Game, p: u8, options: &[BlockerOpt]) -> Option<Choice> {
        let at = self.todo.iter().position(|n| n["do"] == "block" && n["seat"] == json!(p) && self.due(g, n))?;
        let n = self.todo.remove(at).unwrap();
        let mut out = vec![];
        for b in n["blocks"].as_array().unwrap() {
            let (Some(Obj::Card { id: w }), Some(Obj::Card { id: a })) = (self.find(g, b["blocker"].as_str().unwrap()), self.find(g, b["attacker"].as_str().unwrap())) else { continue };
            if options.iter().any(|o| o.card == w && o.can_block.contains(&a)) { out.push((w, a)) } else if n["refused"] != true { self.notes.push("block not offered".into()) }
        }
        Some(Choice::Blockers { blocks: out })
    }
    /// The script's answer to a question that isn't "what do you do now".
    fn answer(&mut self, g: &Game, d: &Decision) -> Choice {
        let usual = g.default_choice(d);
        match &d.kind {
            DecisionKind::Priority { .. } => Choice::Priority { action: None },
            DecisionKind::Attackers { .. } => usual,
            DecisionKind::Blockers { .. } => Choice::Blockers { blocks: vec![] },
            DecisionKind::PayMana { .. } => Choice::Pay { answer: PayAnswer::Auto },
            DecisionKind::YesNo { prompt, source } => Choice::YesNo { yes: self.asked(&source.map_or(String::new(), |s| cast_name(g, s)), prompt) },
            DecisionKind::Number { prompt, min, max, .. } => {
                let l = prompt.to_lowercase();
                let n = if l.contains("times do you kick") { if self.how().contains("twice") { 2 } else { i32::from(self.how().contains("kick")) } }
                    else if self.now["x"].is_u64() { self.now["x"].as_i64().unwrap() as i32 } else if self.says(": yes") { (*max).min(99) } else { return usual };
                Choice::Number { n: n.clamp(*min, *max) }
            }
            DecisionKind::Order { items, .. } => { let names: Vec<String> = items.iter().map(|o| opt_name(g, o)).collect(); let mut o = self.ranked(&names, names.len()); if o.is_empty() { return usual } for i in 0..names.len() { if !o.contains(&i) { o.push(i) } } Choice::Order { order: o } }
            DecisionKind::Pick { prompt, options, min, max, purpose, .. } => {
                let (min, max) = (*min as usize, (*max as usize).min(if matches!(purpose, PickPurpose::ModeRepeat) { 99 } else { options.len() }));
                let l = prompt.to_lowercase();
                let how = self.how();
                let names: Vec<String> = options.iter().map(|o| opt_name(g, o)).collect();
                let mut pick: Vec<usize> = vec![];
                let is_target = matches!(purpose, PickPurpose::Targets { .. });
                if ["delve", "convoke"].iter().any(|k| how.contains(k) || self.says(k) || self.says("exile seven")) && !is_target && min == 0 && (l.contains("delve") || l.contains("convoke")) { return Choice::Pick { indices: (0..max).collect() } }
                if matches!(purpose, PickPurpose::Legend) && self.says("original") { pick = (0..options.len()).min_by_key(|&i| match &options[i] { Opt::Obj { obj: Obj::Card { id } } => id.0, _ => u32::MAX }).into_iter().collect() }
                if is_target && self.targets.is_empty() && self.says("same target") { self.targets = strs(&self.now["targets"]) }
                for t in self.targets.clone() { if let Some(x) = self.find(g, &t) { if let Some(i) = options.iter().position(|o| matches!(o, Opt::Obj { obj } if *obj == x)) { if pick.len() < max && !pick.contains(&i) { pick.push(i); if is_target { self.targets.retain(|y| *y != t) } } } } }
                if pick.is_empty() { pick = self.ranked(&names, max) }
                if pick.is_empty() { pick = (0..options.len()).filter(|&i| matches!(&options[i], Opt::Obj { obj: Obj::Player { id } } if ["at", "to", "targets"].iter().any(|w| self.says(&format!("{w} seat {id}"))))).take(max).collect() }
                if pick.is_empty() && !is_target && options.iter().any(|o| matches!(o, Opt::Text { .. })) {
                    let words: Vec<String> = strs(&self.now["choices"]).iter().chain([&how]).flat_map(|w| w.to_lowercase().split(' ').map(|x| x.trim_matches(|c: char| !c.is_alphanumeric()).to_string()).collect::<Vec<_>>()).filter(|w| w.len() > 3).collect();
                    if how == "both modes" { pick = (0..max).collect() } else {
                        let mut sc: Vec<(i32, usize)> = names.iter().enumerate().map(|(i, n)| { let n = n.to_lowercase().replace("{w}", "white").replace("{u}", "blue").replace("{b}", "black").replace("{r}", "red").replace("{g}", "green"); (-(words.iter().filter(|w| n.contains(w.as_str())).count() as i32), i) }).collect();
                        sc.sort();
                        if sc.first().map_or(false, |x| x.0 < 0) { pick = sc.into_iter().take(min.max(1)).map(|x| x.1).collect(); pick.sort() }
                    }
                }
                if pick.is_empty() && matches!(purpose, PickPurpose::Search) && max > 0 && !self.says(": no") { pick = vec![(0..names.len()).find(|&i| self.todo.iter().any(|t| t["card"].as_str().map_or(false, |x| same(x, &names[i])))).unwrap_or(0)] }
                // an "up to" target that the script doesn't mention: the first one offered
                if pick.is_empty() && is_target && min == 0 && max > 0 && strs(&self.now["targets"]).is_empty() { pick = vec![0] }
                if pick.is_empty() { return usual }
                for i in 0..options.len() { if pick.len() < min && !pick.contains(&i) { pick.push(i) } }
                Choice::Pick { indices: pick }
            }
            _ => usual,
        }
    }
}

fn alt_text(g: &Game, card: CardId, alt: Option<u8>) -> String {
    match alt { None => String::new(), Some(FACE_ALT) => "(other face)".into(), Some(FACE_DOWN_ALT) => "(face down)".into(), Some(i) => format!("(alt {i}: {})", g.def_of(card).abilities.iter().filter(|a| matches!(a, Ability::AlternativeCost { .. })).nth(i as usize).map_or("granted".into(), |a| format!("{a:?}").chars().take(120).collect::<String>())) }
}
/// The printed line of an activated ability if the engine can tell which one it is, else its own words for it.
fn act_text(g: &Game, id: CardId, ability: u16) -> String {
    let own = if ability >= mtg_engine::cast::GRANTED_BASE { g.card(id).cur.granted.get((ability - mtg_engine::cast::GRANTED_BASE) as usize).map(|a| ability_text(a)).unwrap_or_default() } else { ability_text(&g.def_of(id).abilities[ability as usize]) };
    let d = g.def_of(id);
    let line = if ability < mtg_engine::cast::GRANTED_BASE {
        let k = d.activated.iter().position(|x| *x == ability);
        let kw = ["equip", "cycling", "crew", "level up", "ninjutsu", "commander ninjutsu", "reconfigure", "unearth", "embalm", "eternalize", "scavenge", "encore", "channel", "saddle", "fortify", "outlast", "adapt", "monstrosity", "boast", "suspend", "foretell", "plot", "transmute", "craft", "forecast", "station"];
        let lines: Vec<&str> = d.oracle_text.lines().filter(|l| { let x = l.to_lowercase(); let head = x.split('(').next().unwrap(); head.split('"').next().unwrap().contains(": ") || kw.iter().any(|k| head.starts_with(k)) || head.contains("cycling {") }).collect();
        if lines.len() == d.activated.len() { k.map(|k| lines[k].to_string()) } else { None }
    } else { None };
    format!("{} | {own}", line.unwrap_or_default()).trim_start_matches(" | ").replace('\u{2212}', "-").to_lowercase()
}
fn score(t: &str, ab: &str) -> i32 {
    if ab.is_empty() { return 0 }
    let mut sc = if t.starts_with(ab) { 120 } else if t.contains(ab) { 100 } else { 0 };
    for x in ab.split(|c: char| !c.is_alphanumeric()).filter(|x| x.len() > 3) { if t.contains(x) { sc += 6 } }
    if let Some((l, _)) = ab.split_once(':') { if l.len() < 5 && (t.starts_with(&format!("{l}:")) || t.contains(&format!("| {l}:"))) { sc += 60 } }
    sc
}

fn board(g: &mut Game, id: &str, seed: u64) -> Value {
    g.recompute_layers();
    let g = &*g;
    let list = |v: &[CardId]| v.iter().map(|&o| cast_name(g, o)).collect::<Vec<_>>();
    let won = match &g.over { Some(GameResult::Winner { player }) => Some(*player), _ => None };
    let seats: Vec<Value> = g.players.iter().map(|p| {
        let field: Vec<Value> = g.battlefield.iter().copied().filter(|&o| g.card(o).cur.controller == p.id).map(|o| {
            let x = g.card(o);
            let c: Vec<String> = x.counters.iter().filter(|c| c.1 > 0).map(|(k, n)| format!("{} x {n}", match k { CounterKind::PlusOnePlusOne => "P1P1".into(), CounterKind::MinusOneMinusOne => "M1M1".into(), k => format!("{k:?}").to_uppercase() })).collect();
            json!({"name": if x.token { cast_name(g, o) } else { g.view_name(&g.view(o)) }, "counters": format!("[{}]", c.join(", ")), "token": x.token, "tapped": x.tapped, "creature": x.cur.types.has(CardType::Creature), "power": x.cur.power, "toughness": x.cur.toughness})
        }).collect();
        let castable: BTreeSet<String> = if p.lost || g.over.is_some() { Default::default() } else { g.legal_actions(p.id).iter().filter_map(|a| match a { Action::Cast { card, .. } => Some(cast_name(g, *card)), _ => None }).collect() };
        let mut lib = p.library.clone(); lib.reverse();
        let cmd: Vec<CardId> = p.command.iter().copied().filter(|&c| g.card(c).is_commander).collect();
        json!({"in_game": won.map_or(!p.lost, |w| w == p.id), "life": p.life, "castable": castable, "hand": list(&p.hand), "library": list(&lib), "graveyard": list(&p.graveyard), "exile": list(&p.exile), "command": list(&cmd), "battlefield": field})
    }).collect();
    json!({"id": id, "seed": seed, "active": g.active, "seconds": 0.0, "seats": seats})
}

fn level() -> Difficulty { match std::env::var("KIT_LEVEL").as_deref() { Ok("Easy") => Difficulty::Easy, Ok("Normal") => Difficulty::Normal, _ => Difficulty::Hard } }
fn player(seed: u64) -> MctsAgent { let mut c = level().mcts_config(); c.threads = 1; MctsAgent::new(seed, c) }

fn short_kind(g: &Game, d: &Decision) -> String {
    match &d.kind {
        DecisionKind::Pick { prompt, options, min, max, purpose, source, .. } => format!("pick {min}..{max} {purpose:?} \"{prompt}\" [{}] {:?}", source.map_or(String::new(), |s| cast_name(g, s)), options.iter().take(14).map(|o| opt_name(g, o)).collect::<Vec<_>>()),
        k => format!("{k:?}").chars().take(300).collect(),
    }
}

fn go(a: Vec<String>) {
    let v: Value = serde_json::from_str(&std::fs::read_to_string(&a[1]).unwrap()).unwrap();
    let num = |i: usize| a[i].parse::<usize>().unwrap();
    if a[2] == "games" { return games(&v, num(3), num(4), num(5) as f64, a.get(6)) }
    let ai = a[2] == "ai";
    let (seeds, part, of) = if ai { (num(3), num(4), num(5)) } else { (1, 0, 1) };
    let only = if ai { a.get(6) } else { a.get(3) };
    let all: Vec<Value> = v.as_array().unwrap().iter().enumerate().filter(|(k, s)| k % of == part && only.map_or(true, |o| s["id"] == json!(o))).map(|(_, s)| s.clone()).collect();
    let (db, notes) = mtg_cards::build_db_subset(&mtg_cards::default_cards_dir(), &names_in(&all), &[]);
    for n in notes { eprintln!("{n}") }
    for s in &all { for seed in 1..=seeds as u64 {
        let id = s["id"].as_str().unwrap();
        let r = catch_unwind(AssertUnwindSafe(|| -> Result<(), String> {
            let (mut g, short) = load(&db, s, seed)?;
            let todo: VecDeque<Value> = s["script"].as_array().into_iter().flatten().cloned().collect();
            let mut sc = Script { used: HashMap::new(), played: HashSet::new(), start: g.turn, last: todo.iter().map(|t| t["turn"].as_u64().unwrap_or(0) as u32).max().unwrap_or(0), standing: strs(&s["choices"]), attacks: todo.iter().any(|t| t["do"] == "attack"), scripted: !todo.is_empty(), ai, todo, now: Value::Null, targets: vec![], short, check: s["check_at"].as_str().unwrap().into(), notes: vec![], trace: only.is_some(), seen: g.battlefield.iter().copied().collect(), made: vec![], tries: Default::default() };
            let mut who: Vec<MctsAgent> = (0..g.players.len()).map(|i| player(seed * 100 + i as u64)).collect();
            let t = cpu();
            for n in 0.. {
                if g.run() == Status::Over { break }
                let d = g.decision().cloned().unwrap();
                sc.look(&g);
                let prio = matches!(d.kind, DecisionKind::Priority { .. });
                if prio && sc.at_check(&g) { break }
                if n > 20000 { sc.notes.push("no end".into()); break }
                let source = match &d.kind { DecisionKind::Pick { source, .. } | DecisionKind::YesNo { source, .. } => source.map(|s| front(&cast_name(&g, s))), _ => None };
                let own = sc.ai && (!sc.scripted || d.player == 0 || !prio && !matches!(d.kind, DecisionKind::PayMana { .. } | DecisionKind::Attackers { .. } | DecisionKind::Number { .. } | DecisionKind::AssignDamage { .. }) && !source.map_or(false, |x| sc.played.contains(&x)));
                let c = if own {
                    let p = d.player;
                    who[p as usize].reseed(seed ^ ((p as u64 + 1) << 40) ^ (g.decision_log.len() as u64).wrapping_mul(0x9e3779b97f4a7c15));
                    who[p as usize].decide(&g, &d)
                } else {
                    match &d.kind {
                        DecisionKind::Priority { actions, .. } => sc.act(&g, d.player, actions).unwrap_or(Choice::Priority { action: None }),
                        DecisionKind::Attackers { options, .. } => sc.attack(&g, d.player, options).unwrap_or_else(|| sc.answer(&g, &d)),
                        DecisionKind::Blockers { options } => sc.block(&g, d.player, options).unwrap_or_else(|| sc.answer(&g, &d)),
                        _ => sc.answer(&g, &d),
                    }
                };
                if sc.trace && (!prio || !matches!(c, Choice::Priority { action: None })) {
                    let act = match (&d.kind, &c) { (DecisionKind::Priority { actions, .. }, Choice::Priority { action: Some(i) }) => sc.say(&g, &actions[*i]), _ => format!("{} -> {c:?}", short_kind(&g, &d)) };
                    eprintln!("  t{} {} seat {} {}{act}", g.turn, place(&g), d.player, if own { "AI " } else { "" });
                }
                if let Err(e) = g.apply(c.clone()) { sc.notes.push(format!("answer refused: {e} for {}", short_kind(&g, &d))); g.apply(Choice::Default).map_err(|e| e.to_string())?; }
            }
            let secs = cpu() - t;
            for n in &sc.todo { sc.notes.push(format!("not played: {} {}", n["do"], n["card"])) }
            let mut b = board(&mut g, id, seed);
            b["seconds"] = json!(secs);
            println!("TOKENS\t{id}\t{seed}\t{}", sc.made.join(","));
            println!("BOARD\t{b}");
            for n in sc.notes { println!("NOTE\t{id}\t{seed}\t{n}") }
            Ok(())
        }));
        match r { Ok(Ok(())) => {}, Ok(Err(e)) => println!("ERROR\t{id}\t{e}"), Err(_) => println!("ERROR\t{id}\tpanic") }
    } }
}

/// The engine's own player in all four seats.
fn games(v: &Value, part: usize, of: usize, limit: f64, only: Option<&String>) {
    let folder = std::env::var("KIT_REC").ok();
    let tables: Vec<(usize, &Value)> = v["tables"].as_array().unwrap().iter().enumerate().filter(|(i, t)| i % of == part && only.map_or(true, |o| t["table"].to_string().trim_matches('"') == o)).collect();
    let (db, notes) = mtg_cards::build_db_lenient(&mtg_cards::default_cards_dir());
    for n in notes { eprintln!("{n}") }
    for (i, t) in tables {
        let i = t["index"].as_u64().map_or(i, |x| x as usize);
        let mut missing = vec![];
        let decks: Vec<DeckSpec> = strs(&t["seats"]).iter().map(|d| {
            let k = &v["decks"][d.as_str()];
            let cs = strs(&k["commanders"]);
            let mut one = |n: &str| { let r = db.find(n); if r.is_none() { missing.push(n.to_string()) } r };
            let commanders: Vec<DefId> = cs.iter().filter_map(|c| one(c)).collect();
            let mut main = vec![];
            for c in k["cards"].as_array().unwrap() { let n = c[0].as_str().unwrap(); if cs.iter().any(|x| x == n) { continue } if let Some(x) = one(n) { for _ in 0..c[1].as_u64().unwrap() { main.push(x) } } }
            DeckSpec { name: d.clone(), main, commanders, sideboard: vec![], companion: None }
        }).collect();
        let seed = 1000 + i as u64;
        let t0 = cpu();
        let (mut casts, mut n, mut refused) = (0, 0u64, 0);
        let mut end = "finished";
        let mut g = Game::new(db.clone(), Config::commander(), decks.clone(), seed);
        if let Ok(from) = std::env::var("KIT_FROM") {
            // The saved game again up to turn FROM; from there the player is asked at every decision the saved game had, and the saved answer is played.
            let from: u32 = from.parse().unwrap();
            let log: Vec<Choice> = serde_json::from_str(&std::fs::read_to_string(std::env::var("KIT_LOG").unwrap()).unwrap()).unwrap();
            let mut who: Vec<MctsAgent> = (0..4).map(|k| player(seed * 7 + k)).collect();
            for (k, c) in log.into_iter().enumerate() {
                if g.run() == Status::Over { break }
                let d = g.decision().cloned().unwrap();
                if g.turn >= from {
                    let p = d.player as usize;
                    who[p].reseed(seed ^ ((p as u64 + 1) << 40) ^ (k as u64).wrapping_mul(0x9e3779b97f4a7c15));
                    let x = who[p].decide(&g, &d);
                    println!("{k} turn {} {:?} seat {p} now {:?} | then {:?}", g.turn, g.step, x, c);
                }
                g.apply(c).unwrap();
            }
            return;
        }
        if folder.is_some() {
            rec::start(&mut g);
            rec::put(json!({"e": "game", "engine": "aetherhub", "setting": format!("{}s", level().budget().as_secs_f64()), "version": "cccaad3b", "table": t["table"], "kind": t["kind"], "seed": seed, "missing": missing,
                "players": strs(&t["seats"]).iter().enumerate().map(|(i, d)| json!({"seat": i, "deck": d, "commanders": strs(&v["decks"][d.as_str()]["commanders"])})).collect::<Vec<_>>()}));
        }
        let mut who: Vec<MctsAgent> = (0..4).map(|k| player(seed * 7 + k)).collect();
        let r = catch_unwind(AssertUnwindSafe(|| loop {
            if g.run() == Status::Over { break }
            if cpu() - t0 > limit { end = "time"; break }
            let d = g.decision().cloned().unwrap();
            let p = d.player as usize;
            who[p].reseed(seed ^ ((p as u64 + 1) << 40) ^ (g.decision_log.len() as u64).wrapping_mul(0x9e3779b97f4a7c15));
            let c = who[p].decide(&g, &d);
            if let (DecisionKind::Priority { actions, .. }, Choice::Priority { action: Some(i) }) = (&d.kind, &c) { if matches!(actions.get(*i), Some(Action::Cast { .. })) { casts += 1 } }
            n += 1;
            if g.apply(c).is_err() { refused += 1; g.apply(Choice::Default).unwrap(); }
        }));
        if r.is_err() { end = "panic" }
        let winner = match &g.over { Some(GameResult::Winner { player }) => json!(player), _ => Value::Null };
        let mut same = Value::Null;
        if let Some(f) = &folder {
            let mut l = rec::take();
            l.push(json!({"e": "end", "end": if end == "panic" { "crash" } else { end }, "winner": winner, "seconds": (cpu() - t0).round(), "turns": g.turn}));
            std::fs::write(format!("{f}/{}.jsonl", t["table"].to_string().trim_matches('"')), l.iter().map(|x| x.to_string() + "\n").collect::<String>()).unwrap();
            std::fs::write(format!("{f}/{}.log.json", t["table"].to_string().trim_matches('"')), serde_json::to_string(&g.decision_log).unwrap()).unwrap();
            if end != "panic" { same = match Game::replay(db.clone(), Config::commander(), decks, seed, &g.decision_log) { Ok(h) => json!(h.state_hash() == g.state_hash() && h.turn == g.turn), Err(e) => json!(e) } }
        }
        println!("{}", json!({"table": t["table"], "same_without_recorder": same, "kind": t["kind"], "end": end, "seconds": cpu() - t0, "decisions": n, "refused": refused, "casts": casts, "turns": g.turn, "winner": match &g.over { Some(GameResult::Winner { player }) => json!(player), _ => Value::Null }, "life": g.players.iter().map(|p| p.life).collect::<Vec<_>>(), "missing": missing}));
    }
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    std::thread::Builder::new().stack_size(512 << 20).spawn(move || go(a)).unwrap().join().unwrap();
}
