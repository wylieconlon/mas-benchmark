//! Loads the benchmark's prepared positions into RustyForge, follows their scripts and prints the board.
//! `rf-scen RES boards.json rules [id]` (with an id it also prints every question and answer)
//! `rf-scen RES boards.json ai|quick TRIES PART OF [id]`: RustyForge's own player decides (`quick`: without playing ahead)
//! `rf-scen RES tables.json games ai|quick PART OF SECONDS [DIR [TABLE...]]`: full games; with DIR, everything that happens is written there
use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use rf_cards::CoreType;
use rf_engine::agents::Simple;
use rf_engine::library::Library;
use rf_engine::rules::{Alt, CardRules, CounterKind, Extra, Face, Phase, Special, Zone};
use rf_engine::state::{CardId, Target};
use rf_engine::{Agent, Choice, Decision, Game, PlayerId, Question};
use serde_json::{Value, json};

fn front(n: &str) -> String { n.split(" // ").next().unwrap().trim_end_matches(" Token").to_lowercase() }
fn same(a: &str, b: &str) -> bool { front(a) == front(b) }
fn strs(v: &Value) -> Vec<String> { v.as_array().into_iter().flatten().map(|x| x.as_str().unwrap().to_string()).collect() }
fn seat(v: &Value) -> PlayerId { PlayerId(v.as_u64().unwrap() as u8) }

struct Setup { game: Game, short: HashMap<String, CardId>, first: usize }

fn load(res: &std::path::Path, lib: Library, s: &Value, seed: i64) -> Result<Setup, String> {
    let _ = res;
    let seats = s["players"].as_array().unwrap();
    let decks = (0..seats.len()).map(|i| (format!("seat{i}"), vec![])).collect();
    let mut g = Game::new(lib, decks, seed, true);
    let find = |g: &Game, n: &str| -> Result<Arc<CardRules>, String> {
        g.library.find(n).or_else(|e| g.library.find(n.split(" // ").next().unwrap()).map_err(|_| format!("{e:?}")))
    };
    g.turn = s["turn"].as_u64().unwrap() as u32;
    g.active = seat(&s["active"]);
    g.phase = Phase::Main1;
    let mut short = HashMap::new();
    let mut attach = vec![];
    for (i, p) in seats.iter().enumerate() {
        let me = PlayerId(i as u8);
        let c = strs(&p["command"]).iter().map(|n| find(&g, n)).collect::<Result<Vec<_>, _>>()?;
        g.add_commanders(me, c);
        for (key, zone) in [("library", Zone::Library), ("hand", Zone::Hand), ("graveyard", Zone::Graveyard), ("exile", Zone::Exile)] {
            for n in strs(&p[key]) { let r = find(&g, &n)?; g.place(r, me, zone); }
        }
        for b in p["battlefield"].as_array().into_iter().flatten() {
            let owner = b["owner"].as_u64().map_or(me, |o| PlayerId(o as u8));
            let token = !b["token"].is_null();
            let r = if token { g.library.token("w_1_1_soldier").map_err(|e| format!("{e:?}"))? } else { find(&g, b["name"].as_str().unwrap())? };
            let id = g.place(r, owner, Zone::Battlefield);
            let card = &mut g.cards[id.0 as usize];
            card.tapped = b["tapped"] == true;
            card.settled = b["sick"] != true;
            card.token = token;
            card.entered_turn = if b["sick"] == true { s["turn"].as_u64().unwrap() as u32 } else { 1 };
            card.entered_under = me;
            for (k, n) in b["counters"].as_object().into_iter().flatten() {
                let kind = match k.as_str() { "+1/+1" => CounterKind::P1P1, "-1/-1" => CounterKind::M1M1, o => CounterKind::named(&o.to_uppercase()) };
                card.counters.push((kind, n.as_i64().unwrap() as i32));
            }
            if let Some(k) = b["id"].as_str() { short.insert(k.to_string(), id); }
            if let Some(k) = b["attached_to"].as_str() { attach.push((id, k.to_string())); }
        }
    }
    for (a, k) in attach { g.cards[a.0 as usize].attached_to = Some(short[&k]); }
    for (i, p) in seats.iter().enumerate() {
        let me = PlayerId(i as u8);
        for c in strs(&p["commanders"]) {
            if g.player(me).commanders.iter().any(|id| same(&g.card(*id).whole.name, &c)) { continue; }
            let id = (0..g.cards.len() as u32).map(CardId).find(|&o| g.card(o).owner == me && same(&g.card(o).whole.name, &c)).ok_or(format!("no commander {c}"))?;
            g.make_commander(id);
        }
    }
    let of = |g: &Game, p: PlayerId, n: &str| *g.player(p).commanders.iter().find(|id| same(&g.card(**id).whole.name, n)).unwrap();
    for (i, p) in seats.iter().enumerate() {
        let me = PlayerId(i as u8);
        for (n, k) in p["commander_casts"].as_object().into_iter().flatten() { let id = of(&g, me, n); g.cards[id.0 as usize].commander_casts = k.as_i64().unwrap() as i32; }
        for h in p["commander_damage"].as_array().into_iter().flatten() {
            let id = of(&g, seat(&h["from"]), h["card"].as_str().unwrap());
            g.player_mut(me).commander_damage.push((id, h["damage"].as_i64().unwrap() as i32));
        }
        let q = g.player_mut(me);
        q.life = p["life"].as_i64().unwrap() as i32;
        q.turns = 5;
        q.lands_played = p["lands_played"].as_u64().unwrap_or(0) as u32;
        if let Some(n) = p["poison"].as_i64() { q.counters.push((CounterKind::Named("POISON".into()), n as i32)); }
    }
    g.first = Some(PlayerId(0));
    g.refresh();
    let first = g.cards.len();
    Ok(Setup { game: g, short, first })
}

fn named_step(s: &str) -> Phase {
    match s { "upkeep" => Phase::Upkeep, "draw" => Phase::Draw, "main1" => Phase::Main1, "combat_begin" => Phase::BeginCombat, "attackers" => Phase::DeclareAttackers, "blockers" => Phase::DeclareBlockers, "damage" => Phase::CombatDamage, "main2" => Phase::Main2, "end" => Phase::End, o => panic!("step {o}") }
}

struct Script {
    played: HashSet<String>, used: HashMap<String, u32>, start: u32, last: u32, standing: Vec<String>, todo: VecDeque<Value>,
    now: Value, targets: Vec<String>, short: HashMap<String, CardId>, check: String, attacks: bool, notes: Vec<String>, trace: bool, end: Option<Game>, simple: Simple,
}

fn say(g: &Game, c: &Choice) -> String {
    let t = |t: &Target| match t { Target::Player(p) => format!("seat {}", p.0), Target::Card(o) => g.name(o.id).to_string(), Target::Ability(_) => "ability".into() };
    match c {
        Choice::Card(id) => format!("{}#{}", g.name(*id), id.0),
        Choice::Cast(id) => format!("cast {}", g.name(*id)),
        Choice::CastAs(id, w) => { let r = &g.as_face(*id, w.face).rules; format!("cast {} {:?} {:?}", r.name, w.face, w.alt.map(|i| r.ways[i].alt)) }
        Choice::Activate(id, i) => format!("use {} [{i}] {}", g.name(*id), g.card(*id).rules.activated.get(*i).map_or("", |a| &a.text)),
        Choice::Attack(id, to) => format!("attack {} at {}", g.name(*id), t(to)),
        o => format!("{o:?}"),
    }
}

impl Script {
    fn words(&self) -> Vec<String> { strs(&self.now["choices"]).into_iter().chain(self.standing.iter().cloned()).collect() }
    fn says(&self, t: &str) -> bool { self.words().iter().any(|c| c.to_lowercase().contains(&t.to_lowercase())) }
    fn wants(&self, name: &str) -> bool { let n = front(name); !n.is_empty() && (self.says(&n) || n.contains(',') && self.says(n.split(',').next().unwrap())) }
    fn how(&self) -> String { self.now["how"].as_str().unwrap_or("").to_lowercase() }
    fn due(&self, g: &Game, n: &Value) -> bool {
        let t = self.start + n["turn"].as_u64().unwrap_or(0) as u32;
        let step = n["step"].as_str().or(if n["turn"].as_u64().unwrap_or(0) > 0 && !matches!(n["do"].as_str(), Some("attack" | "block")) { Some("main1") } else { None });
        g.turn == t && step.is_none_or(|s| named_step(s) == g.phase)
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
    fn find(&self, g: &Game, w: &str) -> Option<Target> {
        let me = self.now["seat"].as_u64().unwrap_or(0) as u8;
        let on = |zone: Zone, f: &dyn Fn(CardId) -> bool, n: &str| (0..g.cards.len() as u32).map(CardId).find(|&o| g.card(o).zone == zone && f(o) && (same(&g.card(o).printed.name, n) || same(g.name(o), n) || same(&g.card(o).whole.name, n))).map(|o| Target::Card(g.obj(o)));
        match w.split_once(':') {
            Some(("seat", s)) => Some(Target::Player(PlayerId(s.parse().unwrap()))),
            Some(("name", n)) => on(Zone::Battlefield, &|o| g.card(o).controller.0 == me, n).or_else(|| on(Zone::Battlefield, &|_| true, n)),
            Some(("spell", n)) => on(Zone::Stack, &|_| true, n),
            Some(("graveyard", r)) => { let (s, n) = r.split_once(':').unwrap(); let s: u8 = s.parse().unwrap(); on(Zone::Graveyard, &|o| g.card(o).owner.0 == s, n) }
            _ => self.short.get(w.trim_start_matches("id:")).map(|o| Target::Card(g.obj(*o))),
        }
    }
    fn at_check(&self, g: &Game) -> bool {
        let turn = self.start;
        let later = g.turn > turn + self.last;
        let quiet = g.stack.is_empty();
        match self.check.as_str() {
            c if c.starts_with("turn:") => { let mut p = c.split(':').skip(1); let t = turn + p.next().unwrap().parse::<u32>().unwrap(); let st = p.next().map_or(Phase::Main1, named_step); g.turn > t || g.turn == t && g.phase >= st && quiet }
            "after_script" => later || self.todo.is_empty() && quiet && g.turn == turn + self.last && (!self.attacks || g.phase > Phase::EndCombat),
            "end_of_turn" => later || quiet && g.phase == Phase::End,
            "next_turn" => g.turn > turn && (quiet && g.phase >= Phase::Upkeep || g.phase > Phase::Upkeep),
            "next_main" => g.turn > turn && quiet && g.phase == Phase::Main1,
            o => { let s: u8 = o.strip_prefix("end_of_seat:").unwrap().parse().unwrap(); later && quiet && g.active.0 == s && g.phase == Phase::End || g.turn > turn + 5 }
        }
    }
    fn priority(&mut self, g: &Game, p: PlayerId, choices: &[Choice]) -> usize {
        loop {
            let Some(n) = self.todo.front().cloned() else { return 0 };
            let top = g.stack.last();
            let timely = match n["in_response_to"].as_str() {
                Some(x) => top.is_some_and(|t| same(g.name(t.spell.unwrap_or(t.ctx.source.obj.id)), x.trim_start_matches("trigger:")) && x.starts_with("trigger:") == t.spell.is_none()),
                None => g.stack.is_empty(),
            };
            let what = n["do"].as_str().unwrap();
            if n["seat"].as_u64() != Some(p.0 as u64) || !timely || !self.due(g, &n) || matches!(what, "attack" | "block") { return 0 }
            let name = n["card"].as_str().unwrap();
            let zone = match n["from"].as_str() { Some("graveyard") => Some(Zone::Graveyard), Some("exile") => Some(Zone::Exile), Some("command") => Some(Zone::Command), Some("library") => Some(Zone::Library), Some("hand") => Some(Zone::Hand), _ => None };
            self.now = n.clone();
            let how = self.how();
            let ab = n["ability"].as_str().unwrap_or("").replace('\u{2212}', "-").to_lowercase();
            let called = |c: CardId, face: Option<Face>| {
                let o = g.card(c);
                (same(g.name(c), name) || same(&o.whole.name, name) || same(&o.printed.name, name) || face.is_some_and(|f| same(&g.as_face(c, f).rules.name, name))) && zone.is_none_or(|z| z == o.zone)
            };
            let mut best: Option<(i32, usize)> = None;
            let mut seen = 0;
            for (i, c) in choices.iter().enumerate() {
                let alt_wanted = match how.split([',', ' ']).next().unwrap_or("") { "escape" => Some(Alt::Escape), "evoke" => Some(Alt::Evoke), "overload" => Some(Alt::Overload), "without" | "exile" => Some(Alt::AltCost), "face" => Some(Alt::FaceDown), "bestow" => Some(Alt::Bestow), "flashback" => Some(Alt::Flashback), _ => None };
                let sc = match (c, what) {
                    (Choice::PlayLand(id), "play_land") if called(*id, None) => 1,
                    (Choice::PlayLandAs(id, w), "play_land") if called(*id, Some(w.face)) => if same(&g.as_face(*id, w.face).rules.name, name) { 2 } else { -500 },
                    (Choice::Cast(id), "cast") if called(*id, None) => if alt_wanted.is_some() { -150 } else { 5 },
                    (Choice::CastAs(id, w), "cast") if called(*id, Some(w.face)) => {
                        let r = &g.as_face(*id, w.face).rules;
                        let alt = w.alt.map(|k| r.ways[k].alt);
                        let mut sc = if alt == alt_wanted { 10 } else if alt.is_none() { 0 } else { -150 };
                        if same(&r.name, name) || how == "adventure" && w.face != Face::Original { sc += 5 } else if w.face != Face::Original && alt != Some(Alt::FaceDown) { sc -= 200 }
                        if alt_wanted.is_none() && matches!(alt, Some(Alt::Suspended | Alt::Foretold | Alt::Plotted)) { sc += 150 }
                        sc
                    }
                    (Choice::Special(id, Special::TurnUp | Special::Unmanifest), "turn_up") if g.card(*id).face == Face::Original || called(*id, None) || same(&g.card(*id).whole.name, name) => 1,
                    (Choice::Special(id, k), "activate") if called(*id, None) && ab.contains(&format!("{k:?}").to_lowercase()) => 80,
                    (Choice::Activate(id, k), "activate") if called(*id, None) => {
                        seen += 1;
                        let a = &g.card(*id).rules.activated[*k];
                        let t = a.text.replace('\u{2212}', "-").to_lowercase();
                        let mut sc = -(*k as i32);
                        let cost = format!("{:?}", a.cost);
                        if let Some((l, _)) = ab.split_once(':') {
                            if let Some(k) = l.strip_prefix('-') { if cost.contains(&format!("pay: Counters(Some(Loyalty), Source), amount: Fixed({k})")) { sc += 60 } }
                            if let Some(k) = l.strip_prefix('+') { if cost.contains(&format!("PutCounters(Loyalty, Source), amount: Fixed({k})")) { sc += 60 } }
                        }
                        if ab.starts_with("remove a") && cost.contains("pay: Counters(Some") { sc += 60 }
                        if self.trace { eprintln!("   ability {k}: {t} | {cost}") }
                        if !ab.is_empty() && t.contains(&ab) { sc += 100 }
                        for x in ab.split(|c: char| !c.is_alphanumeric()).filter(|x| x.len() > 3) { if t.contains(x) { sc += 6 } }
                        if let Some((l, _)) = ab.split_once(':') { if l.len() < 5 && (t.starts_with(&format!("{l}:")) || t.starts_with(&format!("[{l}]"))) { sc += 60 } }
                        sc
                    }
                    (Choice::MakeMana(id, k), "activate") if called(*id, None) => { seen += 1; (if ab.contains("add") { 200 } else { -30 }) - *k as i32 }
                    _ => continue,
                };
                if best.is_none_or(|(b, _)| sc > b) { best = Some((sc, i)) }
            }
            if seen > 1 { self.notes.push(format!("{seen} abilities of {name}, took {:?}", best.map(|(_, i)| say(g, &choices[i])))) }
            match best {
                Some((s, i)) if s > -120 => { if self.trace { eprintln!("  [{:?} t{}] {}", g.phase, g.turn, say(g, &choices[i])) } self.begin(); return i }
                _ if n["refused"] == true => { self.todo.pop_front(); continue }
                b => { let t = format!("not offered: {what} {name} (best {:?})", b.map(|(s, i)| (s, say(g, &choices[i])))); if !self.notes.contains(&t) { self.notes.push(t) } return 0 }
            }
        }
    }
    fn answer(&mut self, g: &Game, d: &Decision) -> Vec<usize> {
        let who = d.player;
        let n = d.choices.len();
        let most = d.max.min(n);
        let names: Vec<String> = d.choices.iter().map(|c| match c {
            Choice::Card(id) => { let c = g.card(*id); if c.zone == Zone::Battlefield { g.name(*id).to_string() } else { c.whole.name.clone() } }
            Choice::Player(p) => if ["at", "to", "targets"].iter().any(|w| self.says(&format!("{w} seat {}", p.0))) || !matches!(d.question, Question::Target { .. }) { format!("seat {}", p.0) } else { String::new() },
            Choice::Text(t) | Choice::Mode(t) | Choice::Ability { text: t, .. } => t.clone(),
            Choice::Cast(id) | Choice::CastAs(id, _) | Choice::PlayLand(id) | Choice::PlayLandAs(id, _) => g.card(*id).whole.name.clone(),
            Choice::Trigger { source, .. } | Choice::Replacement { source, .. } => g.name(*source).to_string(),
            _ => String::new(),
        }).collect();
        let fill = |mut pick: Vec<usize>| { for i in 0..n { if pick.len() >= d.min { break } if !pick.contains(&i) { pick.push(i) } } pick };
        let yes = d.choices.iter().position(|c| *c == Choice::Yes);
        let no = d.choices.iter().position(|c| *c == Choice::No);
        let how = self.how();
        match &d.question {
            Question::Priority => return vec![self.priority(g, who, &d.choices)],
            Question::Attack => {
                if self.todo.front().is_some_and(|n| n["do"] == "attack" && n["seat"] == json!(who.0) && self.due(g, n)) {
                    self.begin();
                    let mut out: Vec<usize> = vec![];
                    let mut sent: Vec<CardId> = vec![];
                    for a in self.now["attackers"].as_array().unwrap().clone() {
                        let to = self.find(g, a["defender"].as_str().unwrap()).unwrap();
                        let id = a["id"].as_str().unwrap();
                        let one = id.strip_prefix("name:").map(String::from);
                        let exact = self.find(g, id);
                        let i = d.choices.iter().position(|c| match c { Choice::Attack(x, t) => *t == to && !sent.contains(x) && match &one { Some(n) => same(g.name(*x), n), None => exact == Some(Target::Card(g.obj(*x))) }, _ => false });
                        match i { Some(i) => { if let Choice::Attack(x, _) = d.choices[i] { sent.push(x) } out.push(i) } None => self.notes.push(format!("no attacker {id}")) }
                    }
                    return out;
                }
                return vec![];
            }
            Question::Block(b) => {
                // Asked once for each creature that can block, all part of one line of the script.
                let Some(n) = self.todo.iter().find(|n| n["do"] == "block" && n["seat"] == json!(who.0) && self.due(g, n)).cloned() else { return vec![] };
                return n["blocks"].as_array().unwrap().iter().filter(|x| self.find(g, x["blocker"].as_str().unwrap()) == Some(Target::Card(g.obj(*b))))
                    .filter_map(|x| { let a = self.find(g, x["attacker"].as_str().unwrap()); d.choices.iter().position(|c| match c { Choice::Card(i) => a == Some(Target::Card(g.obj(*i))), _ => false }) }).take(d.max).collect();
            }
            Question::X => { let x = self.now["x"].as_i64().unwrap_or(0) as i32; if let Some(i) = d.choices.iter().position(|c| *c == Choice::Number(x)) { return vec![i] } }
            Question::Extra(e) => {
                let take = match e { Extra::Kicker | Extra::SecondKicker => how.contains("kick"), _ => self.says(": yes") || how.contains(&format!("{e:?}").to_lowercase()) };
                return vec![if take { yes } else { no }.unwrap_or(0)];
            }
            Question::Times(_) => { let k = if how.contains("twice") { 2 } else if how.contains("kick") { 1 } else { 0 }; if let Some(i) = d.choices.iter().position(|c| *c == Choice::Number(k)) { return vec![i] } }
            Question::Mode => {
                let mut score: Vec<(i32, usize)> = names.iter().enumerate().map(|(i, t)| {
                    let l = t.to_lowercase();
                    let w: i32 = strs(&self.now["choices"]).iter().chain([&how]).flat_map(|c| c.to_lowercase().split(' ').map(|x| x.trim_matches(|c: char| !c.is_alphanumeric()).to_string()).collect::<Vec<_>>()).filter(|w| w.len() > 3 && l.contains(w)).count() as i32;
                    (-w, i)
                }).collect();
                score.sort();
                let k = if how == "both modes" { most } else { d.min.max(1).min(most) };
                let mut p: Vec<usize> = score.into_iter().take(k).map(|x| x.1).collect();
                p.sort();
                return p;
            }
            Question::Target { .. } | Question::NewTarget { .. } => {
                if matches!(d.question, Question::NewTarget { .. }) && self.says("same target") && d.min == 0 { return vec![] }
                let mut pick = vec![];
                if self.targets.is_empty() && self.says("same target") { self.targets = strs(&self.now["targets"]); }
                for t in self.targets.clone() {
                    let Some(x) = self.find(g, &t) else { continue };
                    let at = d.choices.iter().enumerate().position(|(i, c)| !pick.contains(&i) && match (c, x) { (Choice::Card(i), Target::Card(o)) => *i == o.id, (Choice::Player(p), Target::Player(q)) => *p == q, _ => false });
                    if let Some(i) = at { if pick.len() < most { pick.push(i); self.targets.retain(|y| *y != t); } }
                }
                if pick.is_empty() || pick.len() < most {
                    for i in self.ranked(&names, most) { if pick.len() < most && !pick.contains(&i) { pick.push(i) } }
                }
                if pick.is_empty() && self.targets.is_empty() && !strs(&self.now["targets"]).is_empty() && d.min == 0 { return vec![] }
                if pick.is_empty() { return if d.min == 0 { vec![0] } else { fill(self.simple.decide(g, d)) } }
                return fill(pick);
            }
            Question::Surveil | Question::ScryBottom => {
                let key = if d.question == Question::Surveil { "graveyard" } else { "bottom" };
                return (0..n).filter(|&i| self.words().iter().any(|w| { let w = w.to_lowercase(); w.contains(&front(&names[i])) && w.contains(key) })).take(most).collect();
            }
            Question::ScryTop | Question::Arrange => {
                let r = self.ranked(&names, most);
                return fill(r);
            }
            Question::KeepLegend if self.says("original") => return vec![0],
            _ => {}
        }
        if let (Some(y), Some(k)) = (yes, no) {
            if g.player(who).library.is_empty() && format!("{:?}", d.question).contains("Repeat this") { return vec![k] }
            let pay = matches!(d.question, Question::PayUnless { .. } | Question::PayTrigger(_) | Question::PayAttack(_) | Question::Exert | Question::Miracle);
            let pick = if self.says("never") || self.says("keep it in hand") { k } else if pay { if self.says(": yes") && !(self.says("pay") && self.says(": no")) { y } else { k } } else if self.says(": yes") { y } else if self.says(": no") && !self.says("pay") { k } else { y };
            return vec![pick];
        }
        let pick = self.ranked(&names, most);
        if !pick.is_empty() { return fill(pick) }
        if d.choices.iter().all(|c| matches!(c, Choice::Number(_))) && self.says(": yes") { return vec![n - 1] }
        if matches!(d.question, Question::Find(_) | Question::PlayAs) && d.min == 0 {
            if self.says(": no") { return vec![] }
            let next = (0..n).find(|&i| self.todo.iter().any(|t| t["card"].as_str().is_some_and(|c| same(c, &names[i]))));
            return vec![next.unwrap_or(0)];
        }
        if self.says("one card on top") { return fill(vec![0]) }
        fill(self.simple.decide(g, d))
    }
}

/// The last field is RustyForge's own player, for the plays where it decides.
struct Seat(PlayerId, Rc<RefCell<Script>>, Option<rf_ai::Ai>, bool);
impl Agent for Seat {
    fn has_priority(&mut self, g: &Game, p: PlayerId, c: &[Choice]) -> bool {
        if let Some(ai) = &mut self.2 { ai.has_priority(g, p, c); }
        let mut s = self.1.borrow_mut();
        // A block line is over once its step is.
        while s.todo.front().is_some_and(|n| n["do"] == "block" && s.due(g, &json!({"turn": n["turn"]})) && g.phase >= Phase::DeclareBlockers || n["do"] == "block" && g.turn > s.start + n["turn"].as_u64().unwrap_or(0) as u32) { s.begin(); }
        if s.end.is_none() && s.at_check(g) { s.end = Some(g.clone()); g.leave.store(true, Ordering::Relaxed); }
        false
    }
    fn offer_mana(&self) -> bool { self.1.borrow().todo.front().is_some_and(|n| n["do"] == "activate") }
    fn decide(&mut self, g: &Game, d: &Decision) -> Vec<usize> {
        let mut s = self.1.borrow_mut();
        if s.end.is_some() { return if d.question == Question::Priority { vec![0] } else { (0..d.min).collect() } }
        let own = |s: &Script| match &d.question {
            // With a script, the other seats do what it says and otherwise pass.
            Question::Priority => !self.3 || self.0 == PlayerId(0),
            Question::Attack | Question::Block(_) => !s.todo.front().is_some_and(|n| n["do"] == "attack" && n["seat"] == json!(self.0.0)) && (!self.3 || self.0 == PlayerId(0) || d.question != Question::Attack),
            _ => self.0 == PlayerId(0) || !s.played.iter().any(|c| d.source.is_some_and(|o| same(c, &g.card(o).whole.name))),
        };
        let mut a = None;
        if let Some(ai) = &mut self.2 { if own(&s) { a = Some(ai.decide(g, d)) } }
        let a = a.unwrap_or_else(|| s.answer(g, d));
        if s.trace && d.question != Question::Priority { eprintln!("     seat {} {:?} {}..{} {:?}\n        -> {:?}", self.0.0, d.question, d.min, d.max, d.choices.iter().take(14).map(|c| say(g, c)).collect::<Vec<_>>(), a.iter().map(|i| say(g, &d.choices[*i])).collect::<Vec<_>>()) }
        if !d.allows(&a) { s.notes.push(format!("bad answer to {:?}: {a:?}", d.question)); return (0..d.min).collect() }
        a
    }
    fn settled(&mut self, g: &Game, d: &Decision, a: &[usize]) {
        if let Some(ai) = &mut self.2 { ai.settled(g, d, a) }
        let s = self.1.borrow();
        if s.trace && d.question != Question::Priority { eprintln!("     seat {} (only answer) {:?} -> {:?}", self.0.0, d.question, a.iter().map(|i| say(g, &d.choices[*i])).collect::<Vec<_>>()) }
    }
}

fn board(g: &Game, id: &str, first: usize, seed: i64) -> (Value, String) {
    let list = |v: &[CardId]| v.iter().map(|&o| front_name(g, o)).collect::<Vec<_>>();
    let seats: Vec<Value> = g.players.iter().enumerate().map(|(i, p)| {
        let me = PlayerId(i as u8);
        let field: Vec<Value> = g.battlefield.iter().copied().filter(|o| g.card(*o).controller == me).map(|o| {
            let c = g.card(o);
            let counters: Vec<String> = c.counters.iter().map(|(k, n)| format!("{} x {n}", k.name())).collect();
            json!({"name": g.name(o), "counters": format!("[{}]", counters.join(", ")), "token": c.token, "tapped": c.tapped, "creature": c.rules.is(CoreType::Creature), "power": c.now.power, "toughness": c.now.toughness})
        }).collect();
        let castable: std::collections::BTreeSet<String> = if p.lost { Default::default() } else { g.priority_choices(me, false).into_iter().filter_map(|c| match c { Choice::Cast(o) | Choice::CastAs(o, _) => Some(front_name(g, o)), _ => None }).collect() };
        let command: Vec<CardId> = p.command.iter().copied().filter(|o| g.card(*o).commander).collect();
        json!({"in_game": !p.lost, "life": p.life, "castable": castable, "hand": list(&p.hand), "library": list(&p.library), "graveyard": list(&p.graveyard), "exile": list(&p.exile), "command": list(&command), "battlefield": field})
    }).collect();
    let made: Vec<String> = g.cards.iter().skip(first).filter(|c| c.token && c.entered_turn > 0).map(|c| format!("{}:{}", c.entered_under.0, c.printed.name.trim_end_matches(" Token"))).collect();
    (json!({"id": id, "seed": seed, "active": g.active.0, "seconds": 0.0, "seats": seats}), made.join(","))
}
fn front_name(g: &Game, o: CardId) -> String { g.card(o).whole.name.clone() }

fn cpu() -> f64 { std::fs::read_to_string("/proc/self/schedstat").unwrap().split(' ').next().unwrap().parse::<f64>().unwrap() / 1e9 }

/// Counts what is decided and stops a game that takes too long.
struct Counted(Box<dyn Agent>, Rc<RefCell<(u64, HashSet<u32>)>>, f64);
impl Agent for Counted {
    fn has_priority(&mut self, g: &Game, p: PlayerId, c: &[Choice]) -> bool { if cpu() > self.2 { g.leave.store(true, Ordering::Relaxed) } self.0.has_priority(g, p, c) }
    fn decide(&mut self, g: &Game, d: &Decision) -> Vec<usize> {
        // a player that says yes to "you may repeat this" without end never gets priority again
        if cpu() > self.2 { g.leave.store(true, Ordering::Relaxed) }
        let a = self.0.decide(g, d);
        let mut m = self.1.borrow_mut(); m.0 += 1;
        if d.question == Question::Priority { if let Choice::Cast(id) | Choice::CastAs(id, _) = d.choices[a[0]] { m.1.insert(id.0); } }
        a
    }
    fn settled(&mut self, g: &Game, d: &Decision, a: &[usize]) { self.0.settled(g, d, a) }
}

/// One game a table, every shuffle from seed 1, the four players on seeds 0 to 3.
fn games(lib: Library, file: &str, mode: &str, part: usize, of: usize, limit: f64, dir: Option<&String>, only: &[String]) {
    use std::io::Write;
    let v: Value = serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
    for (_, t) in v["tables"].as_array().unwrap().iter().enumerate().filter(|(i, _)| i % of == part) {
        let name = t["table"].as_str().unwrap();
        if !only.is_empty() && !only.iter().any(|o| o == name) { continue }
        let mut decks = vec![]; let mut heads = vec![]; let mut missing = vec![]; let mut names = vec![];
        for (k, d) in strs(&t["seats"]).iter().enumerate() {
            let deck = &v["decks"][d.as_str()];
            let cs = strs(&deck["commanders"]);
            let mut get = |n: &str| match lib.find(n).or_else(|e| lib.find(n.split(" // ").next().unwrap()).map_err(|_| e)) { Ok(r) => Some(r), Err(e) => { missing.push(format!("{e:?}")); None } };
            let mut cards = vec![];
            for c in deck["cards"].as_array().unwrap() { let n = c[0].as_str().unwrap(); if cs.iter().any(|x| x == n) { continue } if let Some(r) = get(n) { for _ in 0..c[1].as_u64().unwrap() { cards.push(r.clone()) } } }
            heads.push(cs.iter().filter_map(|c| get(c)).collect::<Vec<_>>());
            decks.push((format!("seat{k}"), cards));
            names.push(json!({"seat": k, "commanders": cs.iter().map(|c| c.split(" // ").next().unwrap()).collect::<Vec<_>>()}));
        }
        let start = cpu();
        let count: Rc<RefCell<(u64, HashSet<u32>)>> = Rc::default();
        let mut g = Game::new(lib.clone(), decks, 1, dir.is_some());
        for (k, h) in heads.into_iter().enumerate() { g.add_commanders(PlayerId(k as u8), h) }
        let mut io: Vec<Box<dyn Agent>> = (0..4).map(|k| { let p = rf_ai::Ai::new(k); let a: Box<dyn Agent> = if mode == "quick" { Box::new(p.without_playouts()) } else { Box::new(p) }; Box::new(Counted(a, count.clone(), start + limit)) as Box<dyn Agent> }).collect();
        let out = catch_unwind(AssertUnwindSafe(|| format!("{:?}", g.play(&mut io, 400)))).unwrap_or("panic".into());
        let seconds = cpu() - start;
        let life: Vec<i32> = g.players.iter().map(|p| p.life).collect();
        let winner = g.winner.flatten().map(|p| p.0);
        if let Some(d) = dir {
            let mut f = std::io::BufWriter::new(std::fs::File::create(format!("{d}/{name}.jsonl")).unwrap());
            writeln!(f, "{}", json!({"e": "game", "table": name, "seed": 1, "players": names, "missing": missing})).unwrap();
            for e in g.log.iter().flatten() {
                // `x` is what the engine's own log says, to compare with
                if e.parts.is_empty() { writeln!(f, "{}", e.detail.as_deref().unwrap_or("{}")).unwrap() } else { writeln!(f, "{}", json!({"e": "x", "line": e.line()})).unwrap() }
            }
            writeln!(f, "{}", json!({"e": "end", "end": out, "winner": winner, "turns": g.turn, "seconds": seconds, "life": life})).unwrap();
        }
        let m = count.borrow();
        println!("{}", json!({"table": name, "mode": mode, "end": out, "seconds": seconds, "decisions": m.0, "casts": m.1.len(), "turns": g.turn, "life": life, "winner": winner, "missing": missing}));
    }
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let res = std::path::Path::new(&a[1]);
    let lib = Library::load(res).unwrap();
    let mode = a.get(3).map_or("rules", |s| s.as_str()).to_string();
    let num = |i: usize| a[i].parse::<usize>().unwrap();
    if mode == "games" { return games(lib, &a[2], &a[4], num(5), num(6), num(7) as f64, a.get(8), a.get(9..).unwrap_or(&[])) }
    // `ai SEEDS PART OF [id]`: RustyForge's own player decides.
    let ai = mode == "ai" || mode == "quick";
    let (seeds, part, of) = if ai { (num(4), num(5), num(6)) } else { (1, 0, 1) };
    let only = if ai { a.get(7) } else { a.get(4) };
    let all: Vec<Value> = serde_json::from_str(&std::fs::read_to_string(&a[2]).unwrap()).unwrap();
    for (k, s) in all.iter().enumerate() {
        let id = s["id"].as_str().unwrap();
        if only.is_some_and(|o| o != id) || k % of != part { continue }
        for seed in 1..=seeds as i64 {
            let r = catch_unwind(AssertUnwindSafe(|| -> Result<(), String> {
                let Setup { mut game, short, first } = load(res, lib.clone(), s, seed)?;
                if s["kind"] == "hand" {
                    let mut p = rf_ai::Ai::new(seed * 10); if mode == "quick" { p = p.without_playouts() }
                    let d = Decision { player: PlayerId(0), question: Question::Mulligan, source: None, choices: vec![Choice::Yes, Choice::No], min: 1, max: 1, about: None };
                    println!("HAND\t{id}\t{seed}\t{}", if p.decide(&game, &d) == vec![1] { "keep" } else { "mulligan" });
                    return Ok(())
                }
                let todo: VecDeque<Value> = s["script"].as_array().into_iter().flatten().cloned().collect();
                let scripted = !todo.is_empty();
                let attacks = todo.iter().any(|t| t["do"] == "attack");
                let last = todo.iter().map(|t| t["turn"].as_u64().unwrap_or(0) as u32).max().unwrap_or(0);
                let sc = Rc::new(RefCell::new(Script { played: HashSet::new(), used: HashMap::new(), start: game.turn, last, standing: strs(&s["choices"]), todo, now: Value::Null, targets: vec![], short, check: s["check_at"].as_str().unwrap().into(), attacks, notes: vec![], trace: only.is_some(), end: None, simple: Simple::default() }));
                let mut io: Vec<Box<dyn Agent>> = (0..4).map(|i| Box::new(Seat(PlayerId(i), sc.clone(), ai.then(|| { let p = rf_ai::Ai::new(seed * 10 + i as i64); if mode == "quick" { p.without_playouts() } else { p } }), scripted)) as Box<dyn Agent>).collect();
                let active = game.active;
                let t0 = cpu();
                let out = game.play_out(&mut io, active, 24);
                drop(io);
                let mut sc = Rc::try_unwrap(sc).ok().unwrap().into_inner();
                if sc.trace { for l in game.log.iter().flatten() { eprintln!("LOG {}", l.line()) } }
                if sc.end.is_none() { sc.notes.push(format!("ended before the check: {out:?}")) }
                for n in &sc.todo { sc.notes.push(format!("not played: {} {}", n["do"], n["card"])) }
                let g = sc.end.take().unwrap_or(game);
                let (mut b, made) = board(&g, id, first, seed);
                b["seconds"] = json!(cpu() - t0);
                println!("TOKENS\t{id}\t{seed}\t{made}");
                println!("BOARD\t{b}");
                for n in sc.notes { println!("NOTE\t{id}\t{seed}\t{n}") }
                Ok(())
            }));
            match r { Ok(Ok(())) => {}, Ok(Err(e)) => println!("ERROR\t{id}\t{e}"), Err(_) => println!("ERROR\t{id}\tpanic") }
        }
    }
}
