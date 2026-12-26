//! Runs our prepared positions through mtg-sim: builds the board, follows the script, prints the result.
//! kit FILE.json [ONLY-ID]
use mtg_api::{describe, legal};
use mtg_engine::ability::{AbilityKind, TokenSpec};
use mtg_engine::card::CardDb;
use mtg_engine::decision::*;
use mtg_engine::game::{Game, GameConfig, GameResult, Variant};
use mtg_engine::object::{CastMethod, ObjKind, Zone};
use mtg_engine::testing::place_card;
use mtg_engine::turn::{Stage, Step, TurnState};
use mtg_engine::types::*;
use serde_json::{json, Value};
use smol_str::SmolStr;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const FIRST: u32 = 21;

fn front(s: &str) -> String {
    s.split(" // ").next().unwrap_or("").to_lowercase()
}
fn strs(v: &Value) -> Vec<String> {
    v.as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default()
}
fn text<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or("")
}
fn plain(s: &str) -> String {
    s.to_lowercase().replace('\u{2212}', "-").replace('\u{2019}', "'")
}

#[derive(Clone, Default)]
struct Script {
    s: Value,
    ids: HashMap<String, ObjectId>,
    todo: Vec<Value>,
    now: Value,
    used: HashMap<String, usize>,
    targets: Vec<String>,
    notes: Vec<String>,
    last: u32,
    attacks: bool,
    made: Vec<String>,
    seen: HashSet<ObjectId>,
    ending: bool,
    tried: HashSet<String>,
    trace: bool,
    snap: Option<Box<Game>>,
}

struct Follow(Arc<Mutex<Script>>);
impl Agent for Follow {
    fn decide(&mut self, g: &Game, p: PlayerId, d: &Decision) -> Answer {
        let mut s = self.0.lock().unwrap();
        let a = s.decide(g, p, d);
        if s.trace && !matches!(d, Decision::Priority { .. }) {
            let q: String = format!("{d:?}").chars().take(420).collect();
            eprintln!("   seat {} {q}\n       -> {a:?}", p.0);
        }
        a
    }
    fn name(&self) -> &str {
        "script"
    }
}

fn nm(g: &Game, id: ObjectId) -> String {
    let o = g.obj(id);
    let n = o.chars.name.to_string();
    let n = if n.is_empty() { o.card.as_ref().map_or(String::new(), |c| c.name.to_string()) } else { n };
    n.trim_end_matches(" Token").to_string()
}
fn printed(g: &Game, id: ObjectId) -> Vec<String> {
    let o = g.obj(id);
    let mut out = vec![front(&nm(g, id))];
    if let Some(c) = &o.card {
        out.push(front(&c.name));
        out.extend(c.faces.iter().map(|f| front(&f.chars.name)));
    }
    if let Some(st) = &o.stack {
        if let mtg_engine::object::StackKind::Activated { source: src, .. } | mtg_engine::object::StackKind::Triggered { source: src, .. } = &st.kind {
            out.push(front(&nm(g, *src)));
        }
    }
    out
}

const COLORS: [&str; 5] = ["white", "blue", "black", "red", "green"];

impl Script {
    fn words(&self) -> Vec<String> {
        let mut w = strs(&self.now["choices"]);
        w.extend(strs(&self.s["choices"]));
        w
    }
    fn says(&self, t: &str) -> bool {
        self.words().iter().any(|w| w.to_lowercase().contains(&t.to_lowercase()))
    }
    fn how(&self) -> String {
        text(&self.now, "how").to_lowercase()
    }
    fn x(&self) -> i64 {
        self.now["x"].as_i64().unwrap_or(0)
    }

    /// The options the script's words name, in the order it names them.
    fn ranked(&mut self, names: &[String], max: usize) -> Vec<usize> {
        let mut out: Vec<usize> = Vec::new();
        let mut w = self.words();
        w.sort_by_key(|x| self.used.get(x).copied().unwrap_or(0));
        for c in w {
            let l = c.to_lowercase();
            let many = ["both", "three", "two", "seven"].iter().any(|m| l.contains(m));
            let mut hits: Vec<(usize, usize)> = Vec::new();
            for (i, n) in names.iter().enumerate() {
                let n = front(n);
                if n.is_empty() || out.contains(&i) {
                    continue;
                }
                let find = |n: &str| l.match_indices(n).map(|(at, _)| at).find(|&at| at == 0 || !l.as_bytes()[at - 1].is_ascii_alphabetic());
                let at = find(&n).or_else(|| n.split_once(',').and_then(|(a, _)| find(a)));
                if let Some(at) = at {
                    if many || !hits.iter().any(|h| h.0 == at) {
                        hits.push((at, i));
                    }
                }
            }
            hits.sort();
            let before = out.len();
            for (_, i) in hits {
                if out.len() < max {
                    out.push(i);
                }
            }
            if out.len() > before {
                *self.used.entry(c).or_default() += 1;
                if before == 0 {
                    break;
                }
            }
        }
        out
    }

    fn begin(&mut self) {
        self.now = self.todo.remove(0);
        self.used.clear();
        self.targets = strs(&self.now["targets"]);
    }

    fn find(&self, g: &Game, w: &str) -> Option<Entity> {
        let field = |seat: Option<u8>, n: &str| {
            g.battlefield.iter().copied().find(|&id| seat.is_none_or(|p| g.obj(id).controller == PlayerId(p)) && front(&nm(g, id)) == front(n))
        };
        if let Some((k, v)) = w.split_once(':') {
            match k {
                "seat" => return v.parse().ok().map(|n| Entity::Player(PlayerId(n))),
                "name" => {
                    let me = self.now["seat"].as_u64().unwrap_or(0) as u8;
                    return field(Some(me), v).or_else(|| field(None, v)).map(Entity::Object);
                }
                "spell" => {
                    return g.stack.iter().rev().copied().find(|&i| g.obj(i).kind != ObjKind::StackAbility && printed(g, i).contains(&front(v))).map(Entity::Object);
                }
                "graveyard" => {
                    let (p, n) = v.split_once(':')?;
                    let p: usize = p.parse().ok()?;
                    return g.players[p].graveyard.iter().copied().find(|&id| printed(g, id).contains(&front(n))).map(Entity::Object);
                }
                _ => {}
            }
        }
        // The very object the board was built with: one that left and came back is a new one.
        Some(Entity::Object(*self.ids.get(w.strip_prefix("id:").unwrap_or(w))?))
    }

    fn due(&self, g: &Game, n: &Value) -> bool {
        let turn = n["turn"].as_u64().unwrap_or(0) as u32;
        let mut st = text(n, "step");
        let kind = text(n, "do");
        if st.is_empty() && turn > 0 && kind != "attack" && kind != "block" {
            st = "main1";
        }
        g.turn.number == FIRST + turn && (kind == "block" || st.is_empty() || Some(g.turn.step) == step_of(st))
    }

    fn at_check(&self, g: &Game) -> bool {
        let quiet = g.stack.is_empty();
        let (t, step) = (g.turn.number, g.turn.step);
        let later = t > FIRST + self.last;
        let c = text(&self.s, "check_at");
        if let Some(q) = c.strip_prefix("turn:") {
            let mut q = q.split(':');
            let at = FIRST + q.next().and_then(|n| n.parse::<u32>().ok()).unwrap_or(0);
            let st = q.next().and_then(step_of).unwrap_or(Step::PrecombatMain);
            return t > at || t == at && step >= st && quiet;
        }
        match c {
            "after_script" => later || self.todo.is_empty() && quiet && t == FIRST + self.last && (!self.attacks || step > Step::EndOfCombat),
            "end_of_turn" => later || quiet && step == Step::End,
            "next_turn" => t > FIRST && (quiet && step >= Step::Upkeep || step > Step::Upkeep),
            "next_main" => t > FIRST && quiet && step == Step::PrecombatMain,
            _ => {
                let n: u8 = c.strip_prefix("end_of_seat:").and_then(|n| n.parse().ok()).unwrap_or(0);
                later && quiet && g.turn.active == PlayerId(n) && step == Step::End || t > FIRST + 5
            }
        }
    }

    fn look(&mut self, g: &Game) {
        for &id in &g.battlefield {
            if g.obj(id).kind == ObjKind::Token && self.seen.insert(id) {
                self.made.push(format!("{}:{}", g.obj(id).controller.0, nm(g, id)));
            }
        }
        while let Some(n) = self.todo.first() {
            let turn = FIRST + n["turn"].as_u64().unwrap_or(0) as u32;
            if text(n, "do") == "block" && (g.turn.number > turn || g.turn.number == turn && g.turn.step >= Step::FirstStrikeDamage) {
                self.begin();
            } else {
                break;
            }
        }
    }

    /// The offered play the script's step means, by how well its words fit.
    fn wanted(&self, g: &Game, n: &Value, options: &[Action]) -> Option<usize> {
        let kind = text(n, "do");
        let card = front(text(n, "card"));
        let how = text(n, "how").to_lowercase();
        let from = text(n, "from");
        let ability = plain(text(n, "ability"));
        let mut best: Option<(i32, usize)> = None;
        for (i, o) in options.iter().enumerate() {
            let mut score = 0;
            let src = match (kind, o) {
                ("cast", Action::Cast { card: c, method }) => {
                    let d = plain(&describe::cast_method_text(g, *c, method));
                    let faced = match method {
                        CastMethod::Half(f) => g.obj(*c).card.as_ref().and_then(|x| x.faces.get(*f as usize)).is_some_and(|f| front(&f.chars.name) == card),
                        _ => front(&g.obj(*c).chars.name) == card || g.obj(*c).card.as_ref().is_some_and(|x| front(&x.name) == card),
                    };
                    score += if faced { 100 } else { -100 };
                    let simple = matches!(method, CastMethod::Normal | CastMethod::Half(_));
                    match ["without paying", "overload", "flashback", "escape", "face down", "evoke", "bestow", "exile"].iter().find(|w| how.contains(**w)) {
                        Some(w) => score += if d.contains(w) || *w == "without paying" && *method == CastMethod::Free { 30 } else if simple { 0 } else { 5 },
                        None => score += if simple { 20 } else { 0 },
                    }
                    *c
                }
                ("play_land", Action::PlayLand { card: c }) => *c,
                ("activate", Action::Activate { source, ability: uid }) => {
                    let d = plain(&describe::ability_text(g, Some(*source), *uid).unwrap_or_default());
                    if d.starts_with(&ability) {
                        score += 60;
                    } else if d.contains(&ability) {
                        score += 40;
                    } else {
                        let words: Vec<&str> = ability.split(|c: char| !c.is_alphanumeric()).filter(|w| w.len() > 2).collect();
                        let hit = words.iter().filter(|w| d.contains(**w)).count() as i32;
                        // Its text may differ from the printed one ("Cycling" for basic landcycling): then the only one it has.
                        if hit == 0 && d.contains("add {") {
                            continue;
                        }
                        score += hit * 10 - words.len() as i32;
                    }
                    *source
                }
                ("activate" | "turn_up", Action::Special(s)) => {
                    let Some(c) = s.object() else { continue };
                    let d = plain(&format!("{s:?}"));
                    if kind == "turn_up" && !d.contains("turnfaceup") || kind == "activate" && !ability.split(' ').any(|w| w.len() > 3 && d.contains(w)) {
                        continue;
                    }
                    c
                }
                _ => continue,
            };
            if !printed(g, src).contains(&card) {
                continue;
            }
            let z = match g.obj(src).zone {
                Zone::Command => "command",
                Zone::Graveyard(_) => "graveyard",
                Zone::Exile => "exile",
                Zone::Library(_) => "library",
                Zone::Battlefield => "battlefield",
                _ => "hand",
            };
            if !from.is_empty() && from != z {
                continue;
            }
            if best.is_none_or(|b| score > b.0) {
                best = Some((score, i));
            }
        }
        best.filter(|b| b.0 > -50).map(|b| b.1)
    }

    fn act(&mut self, g: &Game, p: PlayerId, listed: &[Action]) -> Answer {
        let pass = Answer::Action(Action::Pass);
        while let Some(n) = self.todo.first().cloned() {
            let kind = text(&n, "do").to_string();
            let response = text(&n, "in_response_to").to_string();
            let timely = if response.is_empty() {
                g.stack.is_empty()
            } else {
                g.stack.last().is_some_and(|&top| {
                    let trigger = response.strip_prefix("trigger:");
                    trigger.is_some() == (g.obj(top).kind == ObjKind::StackAbility) && printed(g, top).contains(&front(trigger.unwrap_or(&response)))
                })
            };
            let refused = n["refused"].as_bool().unwrap_or(false);
            if n["seat"].as_u64().unwrap_or(0) as u8 != p.0 || !timely || !self.due(g, &n) || kind == "attack" || kind == "block" {
                return pass;
            }
            let options = legal::priority_options(g, p, listed, &legal::PriorityOptions { verify: false, mana_abilities: true, concede: false });
            let here = format!("{}|{}|{:?}|{}|{}", self.todo.len(), g.turn.number, g.turn.step, g.stack.len(), response);
            if !self.tried.contains(&here) {
                if let Some(i) = self.wanted(g, &n, &options) {
                    if self.trace {
                        eprintln!("[t{} {:?}] {} -> {}", g.turn.number, g.turn.step, text(&n, "card"), describe::action_text(g, None, &options[i]));
                    }
                    self.tried.insert(here);
                    let mut c = self.clone();
                    c.trace = std::env::var("DEEP").is_ok();
                    c.begin();
                    if let Err(e) = goes(g, p, &options[i], c) {
                        if refused {
                            self.todo.remove(0);
                            continue;
                        }
                        self.notes.push(format!("couldn't be finished: {kind} {} {e}", text(&n, "card")));
                        return pass;
                    }
                    if refused {
                        self.notes.push(format!("allowed: {}", text(&n, "card")));
                    }
                    self.begin();
                    return Answer::Action(options[i].clone());
                }
            }
            if refused {
                self.todo.remove(0);
                continue;
            }
            let t = format!("not offered: {kind} {}", text(&n, "card"));
            if self.notes.last() != Some(&t) {
                if self.trace {
                    eprintln!("{t}");
                    for o in &options {
                        eprintln!("      {}", describe::action_text(g, None, o));
                    }
                }
                self.notes.push(t);
            }
            return pass;
        }
        pass
    }

    fn entity_name(&self, g: &Game, t: &Entity) -> String {
        match *t {
            Entity::Object(id) => nm(g, id),
            Entity::Player(p) => {
                for w in ["at", "to", "targets", "chooses", "choose", "pays"] {
                    if self.says(&format!("{w} seat {}", p.0)) || self.words().iter().any(|w| w.to_lowercase().starts_with(&format!("seat {} gets", p.0))) {
                        return format!("seat {}", p.0);
                    }
                }
                String::new()
            }
        }
    }
    fn pick(&mut self, g: &Game, candidates: &[Entity], _least: usize, most: usize) -> Vec<Entity> {
        if self.targets.is_empty() && self.says("same target") {
            self.targets = strs(&self.now["targets"]);
        }
        let mut pick: Vec<Entity> = Vec::new();
        let mut left = Vec::new();
        for t in std::mem::take(&mut self.targets) {
            match self.find(g, &t) {
                Some(x) if pick.len() < most && candidates.contains(&x) && !pick.contains(&x) => pick.push(x),
                _ => left.push(t),
            }
        }
        self.targets = left;
        if pick.len() < most {
            let names: Vec<String> = candidates.iter().map(|t| self.entity_name(g, t)).collect();
            for i in self.ranked(&names, most) {
                if pick.len() < most && !pick.contains(&candidates[i]) {
                    pick.push(candidates[i]);
                }
            }
        }
        pick
    }
    fn overlap(&self, label: &str) -> usize {
        let l = label.to_lowercase();
        let mut w = strs(&self.now["choices"]);
        w.push(self.how());
        w.iter().flat_map(|c| c.to_lowercase().split(|c: char| !c.is_ascii_alphanumeric()).map(String::from).collect::<Vec<_>>()).filter(|x| x.len() > 2 && l.contains(x.as_str())).count()
    }
    fn agree(&self, t: &str) -> bool {
        let l = t.to_lowercase().replace("without paying", "");
        let pay = l.contains("pay") || l.contains("unless");
        if self.says("never") {
            false
        } else if l.contains("command zone") {
            !self.says("keep it in hand")
        } else if pay {
            self.says(": yes") && !(self.says("pay") && self.says(": no"))
        } else if self.says(": yes") {
            true
        } else {
            !(self.says(": no") && !self.says("pay"))
        }
    }
    fn number(&self) -> Option<i64> {
        let w = self.words().join(" ").to_lowercase();
        let mut w = w;
        for n in 0..4 {
            w = w.replace(&format!("seat {n}"), "");
        }
        let names = ["zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten"];
        w.split(|c: char| !c.is_ascii_alphanumeric()).find_map(|x| x.parse().ok().or_else(|| names.iter().position(|n| *n == x).map(|n| n as i64)))
    }

    fn split(&self, g: &Game, cards: &[ObjectId], away: &str) -> Answer {
        let (mut top, mut other) = (Vec::new(), Vec::new());
        for &c in cards {
            let n = front(&nm(g, c));
            let gone = self.words().iter().any(|w| {
                let w = w.to_lowercase();
                w.contains(&n) && w.contains(away)
            });
            if gone { other.push(c) } else { top.push(c) }
        }
        Answer::Split(top, other)
    }

    fn decide(&mut self, g: &Game, p: PlayerId, d: &Decision) -> Answer {
        match d {
            Decision::Priority { actions } => {
                self.look(g);
                if self.ending || self.at_check(g) {
                    if !self.ending {
                        self.ending = true;
                        self.snap = Some(Box::new(legal::sandbox(g, |_| Box::new(PassiveAgent))));
                    }
                    return Answer::Action(Action::Pass);
                }
                self.act(g, p, actions)
            }
            Decision::Mulligan { .. } => Answer::Bool(false),
            Decision::ChooseX { min, max, .. } => Answer::Number(self.x().clamp(*min, *max)),
            Decision::OptionalCost { name, repeatable, max, .. } => {
                let how = self.how();
                let n = plain(name);
                let want = if n.contains("kick") {
                    if how.contains("twice") { 2 } else { how.contains("kicked") as i64 }
                } else {
                    (self.overlap(&n) > 0) as i64
                };
                if *repeatable { Answer::Number(max.map_or(want, |m| want.min(m as i64))) } else { Answer::Bool(want > 0) }
            }
            Decision::ChooseTargets { candidates, min, max, .. } => {
                let mut t = self.pick(g, candidates, *min as usize, *max as usize);
                if t.is_empty() && *min == 0 && *max > 0 && strs(&self.now["targets"]).is_empty() && !self.says(": no") && !candidates.is_empty() {
                    t.push(candidates[0]);
                }
                for &c in candidates {
                    if t.len() < *min as usize && !t.contains(&c) {
                        t.push(c);
                    }
                }
                Answer::Entities(t)
            }
            Decision::ChooseEntities { prompt, candidates, min, max, .. } => {
                let (least, most) = (*min as usize, *max as usize);
                let mut t = self.pick(g, candidates, least, most);
                let l = prompt.to_lowercase();
                let how = self.how();
                if ["delve", "convoke"].iter().any(|w| how.contains(w) && l.contains(w)) || self.says("seven cards") && l.contains("delve") {
                    return Answer::Entities(candidates.iter().copied().take(most).collect());
                }
                let search = l.contains("search") || candidates.iter().any(|c| matches!(c, Entity::Object(o) if matches!(g.obj(*o).zone, Zone::Library(_))));
                if t.is_empty() && least == 0 && !self.says(": no") {
                    if search {
                        for n in &self.todo {
                            if let Some(&c) = candidates.iter().find(|c| matches!(c, Entity::Object(o) if printed(g, *o).contains(&front(text(n, "card"))))) {
                                t = vec![c];
                            }
                        }
                        for &c in candidates {
                            if t.len() < most && !t.contains(&c) && (t.is_empty() || self.words().is_empty()) {
                                t.push(c);
                            }
                        }
                    } else {
                        t = candidates.iter().copied().take(most.min(1)).collect();
                    }
                }
                if t.len() < least {
                    if t.is_empty() {
                        return Answer::Default;
                    }
                    for &c in candidates {
                        if t.len() < least && !t.contains(&c) {
                            t.push(c);
                        }
                    }
                }
                Answer::Entities(t)
            }
            Decision::ChooseModes { modes, min, max, available, combinations, .. } => {
                let mut order = available.clone();
                order.sort_by_key(|&i| std::cmp::Reverse(self.overlap(&modes[i])));
                let n = if self.how() == "both modes" { 2 } else { (*min).max(1) }.min(*max) as usize;
                let mut pick: Vec<usize> = order.into_iter().take(n).collect();
                pick.sort();
                if combinations.as_ref().is_some_and(|c| !c.contains(&pick)) { Answer::Default } else { Answer::Indices(pick) }
            }
            Decision::ChooseCastingMethod { options, .. } | Decision::ChooseOption { options, .. } | Decision::ChooseReplacement { options } => {
                let w = self.words().join(" ").to_lowercase();
                let named = |o: &str| COLORS.iter().zip(["w", "u", "b", "r", "g"]).any(|(c, l)| (o == *c || o == l) && w.contains(c));
                if let Some(i) = options.iter().position(|o| named(&o.to_lowercase())) {
                    return Answer::Index(i);
                }
                let best = (0..options.len()).max_by_key(|&i| (self.overlap(&options[i]), std::cmp::Reverse(i))).unwrap_or(0);
                if self.overlap(&options[best]) == 0 { Answer::Default } else { Answer::Index(best) }
            }
            Decision::Divide { total, recipients, .. } => {
                let n = recipients.len() as u32;
                Answer::Numbers((0..n).map(|i| (total / n + u32::from(i < total % n)) as i64).collect())
            }
            Decision::YesNo { prompt, .. } => Answer::Bool(self.agree(prompt)),
            Decision::ChooseNumber { prompt, min, max, .. } => {
                let n = if self.x() > 0 { Some(self.x()) } else { self.number() };
                match n {
                    Some(n) => Answer::Number(n.clamp(*min, *max)),
                    None if prompt.to_lowercase().contains("draw") => Answer::Number(*max),
                    None => Answer::Default,
                }
            }
            Decision::NameCard { .. } => {
                let w = self.words().join(" ");
                Answer::Text(w.split_once("name ").map_or(w.clone(), |x| x.1.to_string()))
            }
            Decision::DeclareAttackers { .. } => {
                self.look(g);
                let mine = self.todo.first().is_some_and(|n| text(n, "do") == "attack" && n["seat"].as_u64().unwrap_or(0) as u8 == p.0 && self.due(g, n));
                if !mine {
                    return Answer::Attackers(vec![]);
                }
                self.begin();
                let mut out: Vec<(ObjectId, Entity)> = Vec::new();
                for a in self.now["attackers"].as_array().cloned().unwrap_or_default() {
                    let to = self.find(g, text(&a, "defender"));
                    let id = text(&a, "id");
                    let who = match id.strip_prefix("name:") {
                        Some(n) => g.battlefield.iter().copied().find(|&c| g.obj(c).controller == p && front(&nm(g, c)) == front(n) && !out.iter().any(|o| o.0 == c)).map(Entity::Object),
                        None => self.find(g, id),
                    };
                    match (who, to) {
                        (Some(Entity::Object(c)), Some(t)) => out.push((c, t)),
                        _ => self.notes.push(format!("no attacker {id}")),
                    }
                }
                Answer::Attackers(out)
            }
            Decision::DeclareBlockers { options } => {
                let at = self.todo.iter().position(|n| text(n, "do") == "block" && n["seat"].as_u64().unwrap_or(0) as u8 == p.0 && self.due(g, n));
                let Some(at) = at else { return Answer::Blockers(vec![]) };
                let n = self.todo.remove(at);
                let mut out = Vec::new();
                for b in n["blocks"].as_array().cloned().unwrap_or_default() {
                    match (self.find(g, text(&b, "blocker")), self.find(g, text(&b, "attacker"))) {
                        (Some(Entity::Object(w)), Some(Entity::Object(a))) if options.iter().any(|o| o.0 == w && o.1.contains(&a)) => out.push((w, a)),
                        _ if n["refused"].as_bool() != Some(true) => self.notes.push("block not offered".into()),
                        _ => {}
                    }
                }
                Answer::Blockers(out)
            }
            Decision::AssignCombatDamage { amount, recipients, .. } => {
                if self.says("the rest to the player") && recipients.len() > 1 {
                    let mut v = vec![1i64; recipients.len()];
                    v[recipients.len() - 1] = *amount as i64 - (recipients.len() as i64 - 1);
                    return Answer::Numbers(v);
                }
                Answer::Default
            }
            Decision::Scry { cards } => self.split(g, cards, "bottom"),
            Decision::Surveil { cards } => self.split(g, cards, "graveyard"),
            Decision::PutOnBottom { .. } | Decision::Order { .. } => Answer::Default,
        }
    }
}

/// Whether the play can be made and paid for, tried on a copy of the game.
fn goes(g: &Game, p: PlayerId, a: &Action, c: Script) -> Result<(), String> {
    let c = Arc::new(Mutex::new(c));
    let mut copy = legal::sandbox(g, |_| Box::new(Follow(c.clone())));
    copy.perform_action(p, a.clone()).map(|_| ()).map_err(|e| format!("({e:?})"))
}

fn castable(g: &Game, p: PlayerId) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    if g.is_over() || !g.player(p).in_game() {
        return out;
    }
    let mut c = legal::sandbox(g, |_| Box::new(PassiveAgent));
    c.turn.priority = Some(p);
    for a in c.legal_actions(p) {
        if let Action::Cast { card, .. } = &a {
            let n = nm(&c, *card);
            if !out.contains(&n) && legal::can_take(&c, p, &a) {
                out.push(n);
            }
        }
    }
    out.sort();
    out
}

fn board(g: &Game, id: &Value, seconds: f64) -> Value {
    let names = |ids: Vec<ObjectId>| -> Vec<String> { ids.into_iter().map(|i| nm(g, i)).collect() };
    let seats: Vec<Value> = g
        .player_ids()
        .into_iter()
        .map(|p| {
            let pl = g.player(p);
            let field: Vec<Value> = g
                .battlefield
                .iter()
                .copied()
                .filter(|&i| g.obj(i).controller == p && !g.obj(i).phased_out)
                .map(|i| {
                    let o = g.obj(i);
                    let creature = o.chars.is(CardType::Creature);
                    let counters: Vec<String> = o.counters.iter().filter(|c| *c.1 > 0).map(|(k, n)| format!("{k} x {n}")).collect();
                    json!({"name": nm(g, i), "counters": format!("[{}]", counters.join(", ")), "token": o.kind == ObjKind::Token, "tapped": o.tapped, "creature": creature,
                        "power": if creature { o.power() } else { 0 }, "toughness": if creature { o.toughness() } else { 0 }})
                })
                .collect();
            let beaten = matches!(&g.result, Some(GameResult::Win(w)) if !w.contains(&p));
            json!({"in_game": pl.in_game() && !beaten, "life": pl.life, "castable": castable(g, p), "hand": names(pl.hand.clone()),
                "library": names(pl.library.iter().rev().copied().collect()), "graveyard": names(pl.graveyard.clone()),
                "exile": names(g.exile.iter().copied().filter(|&i| g.obj(i).owner == p).collect()),
                "command": names(g.command.iter().copied().filter(|&i| g.obj(i).owner == p && g.obj(i).is_commander).collect()), "battlefield": field})
        })
        .collect();
    json!({"id": id, "seed": 1, "active": g.turn.active.0, "seconds": seconds, "seats": seats})
}

fn step_of(s: &str) -> Option<Step> {
    Some(match s {
        "upkeep" => Step::Upkeep,
        "draw" => Step::Draw,
        "main1" => Step::PrecombatMain,
        "combat_begin" => Step::BeginningOfCombat,
        "attackers" => Step::DeclareAttackers,
        "blockers" => Step::DeclareBlockers,
        "damage" => Step::CombatDamage,
        "main2" => Step::PostcombatMain,
        "end" => Step::End,
        _ => return None,
    })
}

fn load(s: &Value, script: Arc<Mutex<Script>>) -> Result<(Game, HashMap<String, ObjectId>), String> {
    let players = s["players"].as_array().cloned().unwrap_or_default();
    let mut missing: Vec<String> = Vec::new();
    let db = CardDb::global();
    let mut check = |n: &str| {
        if db.get(n).is_none() {
            missing.push(n.to_string());
        }
    };
    for p in &players {
        for k in ["library", "hand", "graveyard", "exile", "commanders"] {
            strs(&p[k]).iter().for_each(|n| check(n));
        }
        for b in p["battlefield"].as_array().into_iter().flatten().filter(|b| b["token"].is_null()) {
            check(text(b, "name"));
        }
    }
    if !missing.is_empty() {
        missing.sort();
        missing.dedup();
        return Err(format!("not loadable: no {}", missing.join("; ")));
    }
    let card = |n: &str| db.get(n).unwrap();
    let config = GameConfig { variant: Variant::Commander, starting_life: 40, seed: 7, starting_player: Some(PlayerId(0)), skip_mulligans: true, ..GameConfig::default() };
    let agents = players.iter().map(|_| Box::new(Follow(script.clone())) as Box<dyn Agent>).collect();
    let mut g = Game::new(config, players.iter().map(|_| vec![]).collect(), agents);
    g.turn.number = FIRST - 1;
    g.turn.starting_player = PlayerId(0);
    let mut ids = HashMap::new();
    let mut attach = Vec::new();
    for (seat, p) in players.iter().enumerate() {
        let me = PlayerId(seat as u8);
        g.players[seat].life = p["life"].as_i64().unwrap_or(40) as i32;
        g.players[seat].turns_taken = 5 + u32::from(seat == 0);
        for n in strs(&p["library"]).iter().rev() {
            place_card(&mut g, me, card(n), Zone::Library(me));
        }
        for n in strs(&p["hand"]) {
            place_card(&mut g, me, card(&n), Zone::Hand(me));
        }
        for n in strs(&p["graveyard"]) {
            place_card(&mut g, me, card(&n), Zone::Graveyard(me));
        }
        for n in strs(&p["exile"]) {
            place_card(&mut g, me, card(&n), Zone::Exile);
        }
        let coms = strs(&p["commanders"]);
        let waiting = strs(&p["command"]);
        for n in &coms {
            g.players[seat].commander_names.push(card(n).name.clone());
        }
        for n in &waiting {
            let id = place_card(&mut g, me, card(n), Zone::Command);
            g.obj_mut(id).is_commander = true;
        }
        for (n, v) in p["commander_casts"].as_object().cloned().unwrap_or_default() {
            g.players[seat].commander_casts.insert(card(&n).name.clone(), v.as_u64().unwrap_or(0) as u32);
        }
        for d in p["commander_damage"].as_array().cloned().unwrap_or_default() {
            g.players[seat].commander_damage.insert(card(text(&d, "card")).name.clone(), d["damage"].as_u64().unwrap_or(0) as u32);
        }
        for b in p["battlefield"].as_array().cloned().unwrap_or_default() {
            let owner = PlayerId(b["owner"].as_u64().unwrap_or(seat as u64) as u8);
            let id = if let Some(t) = b["token"].as_object() {
                let spec = TokenSpec {
                    name: SmolStr::new(format!("{} Token", text(&b, "name"))),
                    colors: ColorSet::single(Color::White),
                    supertypes: vec![],
                    card_types: vec![CardType::Creature],
                    subtypes: vec![Subtype::new(text(&b, "name"))],
                    power: t["power"].as_i64().map(|n| n as i32),
                    toughness: t["toughness"].as_i64().map(|n| n as i32),
                    abilities: vec![],
                    scryfall_name: None,
                    pt_values: None,
                };
                let c = mtg_engine::tokens::token_characteristics(&spec);
                let id = place_card(&mut g, me, Arc::new(mtg_engine::card::CardDef::custom(c)), Zone::Battlefield);
                g.obj_mut(id).kind = ObjKind::Token;
                id
            } else {
                place_card(&mut g, owner, card(text(&b, "name")), Zone::Battlefield)
            };
            let name = text(&b, "name");
            let o = g.obj_mut(id);
            o.controller = me;
            // A creature taken by an Aura is still its owner's under that effect.
            o.base_controller = owner;
            o.tapped = b["tapped"].as_bool().unwrap_or(false);
            o.summoning_sick = b["sick"].as_bool().unwrap_or(false);
            o.is_commander = b["token"].is_null() && coms.iter().any(|c| c == name) && !waiting.iter().any(|c| c == name);
            for (k, v) in b["counters"].as_object().cloned().unwrap_or_default() {
                o.counters.insert(k.as_str().into(), v.as_u64().unwrap_or(0) as u32);
            }
            if let Some(k) = b["id"].as_str() {
                ids.insert(k.to_string(), id);
            }
            if let Some(t) = b["attached_to"].as_str() {
                attach.push((id, t.to_string()));
            }
        }
    }
    for (id, to) in attach {
        let to = ids.get(&to).copied().ok_or("no permanent to attach to")?;
        g.obj_mut(id).attached_to = Some(Entity::Object(to));
    }
    g.turn.number = FIRST;
    g.turn.active = PlayerId(0);
    g.turn.step = Step::PrecombatMain;
    g.turn.stage = Stage::Priority;
    g.turn.priority = Some(PlayerId(0));
    g.turn.passes = 0;
    g.turn.main_phases = 1;
    let all = TurnState::default_schedule();
    let at = all.iter().position(|s| *s == Step::PrecombatMain).unwrap();
    g.turn.schedule = all[at + 1..].to_vec();
    g.recompute();
    let _ = |k: &AbilityKind| matches!(k, AbilityKind::Activated(_));
    Ok((g, ids))
}

fn run(s: Value, trace: bool) -> Result<String, String> {
    let id = text(&s, "id").to_string();
    let script = Arc::new(Mutex::new(Script::default()));
    let (mut g, ids) = load(&s, script.clone())?;
    {
        let mut k = script.lock().unwrap();
        k.todo = s["script"].as_array().cloned().unwrap_or_default();
        k.last = k.todo.iter().map(|t| t["turn"].as_u64().unwrap_or(0) as u32).max().unwrap_or(0);
        k.attacks = k.todo.iter().any(|t| text(t, "do") == "attack");
        k.seen = g.battlefield.iter().copied().collect();
        k.now = json!({});
        k.ids = ids;
        k.s = s;
        k.trace = trace;
    }
    let t0 = Instant::now();
    let limit = t0 + Duration::from_secs(40);
    let mut why = "too many steps";
    for _ in 0..20000 {
        if g.is_over() {
            why = "over";
            break;
        }
        g.advance();
        let mut k = script.lock().unwrap();
        k.look(&g);
        if k.ending {
            why = "";
            break;
        }
        if Instant::now() > limit {
            why = "time limit";
            break;
        }
        if g.turn.number > FIRST + 24 {
            why = "too late";
            break;
        }
    }
    if trace {
        for l in &g.log {
            eprintln!("LOG t{} {}", l.turn, l.text);
        }
    }
    let mut k = script.lock().unwrap();
    if !why.is_empty() {
        k.notes.push(format!("ended before the check: {why}"));
    }
    for t in k.todo.clone() {
        k.notes.push(format!("not played: {} {}", text(&t, "do"), text(&t, "card")));
    }
    let snap = k.snap.take();
    let sid = k.s["id"].clone();
    let b = board(snap.as_deref().unwrap_or(&g), &sid, t0.elapsed().as_secs_f64());
    let mut out = format!("TOKENS\t{id}\t1\t{}\nBOARD\t{b}", k.made.join(","));
    for n in &k.notes {
        out += &format!("\nNOTE\t{id}\t1\t{}", n.replace('\n', " "));
    }
    Ok(out)
}

/// A full game of four of our decks, each seat played by the engine's own random player.
fn game(t: &Value, decks: &HashMap<String, Value>, seconds: u64, seed: u64) -> Value {
    let cpu = || {
        let mut t = [0i64; 2];
        extern "C" {
            fn clock_gettime(id: i32, t: *mut i64) -> i32;
        }
        unsafe { clock_gettime(2, t.as_mut_ptr()) };
        t[0] as f64 + t[1] as f64 / 1e9
    };
    let start = cpu();
    let db = CardDb::global();
    let (mut missing, mut lost, mut replaced, mut total) = (Vec::new(), Vec::new(), 0, 0);
    let mut lists = Vec::new();
    let mut leaders: Vec<Vec<String>> = Vec::new();
    for s in strs(&t["seats"]) {
        let d = &decks[&s];
        let mut list = Vec::new();
        let mut mine = Vec::new();
        for c in strs(&d["commanders"]) {
            total += 1;
            match db.get(&c) {
                Some(x) => {
                    mine.push(c.clone());
                    list.push(x);
                }
                None => lost.push(c.clone()),
            }
        }
        for c in d["cards"].as_array().into_iter().flatten() {
            let n = c[0].as_str().unwrap_or("");
            for _ in 0..c[1].as_u64().unwrap_or(1) {
                total += 1;
                list.push(db.get(n).filter(|x| x.is_fully_supported()).unwrap_or_else(|| {
                    replaced += 1;
                    missing.push(n.to_string());
                    db.get("Wastes").unwrap()
                }));
            }
        }
        lists.push(list);
        leaders.push(mine);
    }
    let agents = (0..lists.len()).map(|i| Box::new(mtg_engine::agents::RandomAgent::new(seed * 97 + i as u64)) as Box<dyn Agent>).collect();
    let config = GameConfig { variant: Variant::Commander, starting_life: 40, seed, ..GameConfig::default() };
    let mut g = Game::new(config, lists, agents);
    for (i, l) in leaders.iter().enumerate() {
        for c in l {
            if !g.designate_commander(PlayerId(i as u8), &db.get(c).unwrap().name) {
                lost.push(c.clone());
            }
        }
    }
    let setup = cpu() - start;
    let t0 = cpu();
    let mut end = "finished";
    let mut casts = 0;
    let mut stack: HashSet<ObjectId> = HashSet::new();
    while !g.is_over() {
        g.advance();
        for &i in &g.stack {
            if g.obj(i).kind == ObjKind::Card && stack.insert(i) {
                casts += 1;
            }
        }
        if cpu() - t0 > seconds as f64 {
            end = "time";
            break;
        }
    }
    missing.sort();
    missing.dedup();
    let winner = match &g.result {
        Some(GameResult::Win(w)) => w.first().map_or(-1, |p| p.0 as i64),
        _ => -1,
    };
    json!({"table": t["table"], "kind": t["kind"], "end": end, "seconds": cpu() - t0, "setup_seconds": setup, "turns": g.turn.number, "casts": casts, "decisions": g.actions_taken,
        "winner": winner, "draw": matches!(g.result, Some(GameResult::Draw)), "life": g.players.iter().map(|p| p.life).collect::<Vec<_>>(), "cards": total, "replaced": replaced, "missing": missing, "commanders_missing": lost})
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    if a.get(2).is_some_and(|x| x == "games") {
        // kit tables.json games PART OF SECONDS
        let t: Value = serde_json::from_slice(&std::fs::read(&a[1]).expect("file")).expect("json");
        let decks: HashMap<String, Value> = match &t["decks"] {
            Value::Array(d) => d.iter().map(|d| (text(d, "id").to_string(), d.clone())).collect(),
            d => d.as_object().unwrap().iter().map(|(k, v)| (k.clone(), v.clone())).collect(),
        };
        let (part, of, seconds): (usize, usize, u64) = (a[3].parse().unwrap(), a[4].parse().unwrap(), a[5].parse().unwrap());
        CardDb::global();
        for (i, one) in t["tables"].as_array().unwrap().iter().enumerate().filter(|x| x.0 % of == part) {
            let (one2, decks) = (one.clone(), decks.clone());
            let r = std::thread::Builder::new().stack_size(256 << 20).spawn(move || game(&one2, &decks, seconds, 1 + i as u64)).unwrap().join();
            match r {
                Ok(v) => println!("{v}"),
                Err(p) => println!("{}", json!({"table": one["table"], "kind": one["kind"], "end": format!("crash: {}", p.downcast_ref::<String>().cloned().or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default().chars().take(150).collect::<String>())})),
            }
        }
        return;
    }
    let all: Vec<Value> = serde_json::from_slice(&std::fs::read(&a[1]).expect("file")).expect("json");
    let only = a.get(2).cloned().unwrap_or_default();
    for s in &all {
        let id = text(s, "id").to_string();
        if !only.is_empty() && only != id {
            continue;
        }
        let (s, trace) = (s.clone(), !only.is_empty());
        match std::thread::Builder::new().stack_size(256 << 20).spawn(move || run(s, trace)).expect("thread").join() {
            Ok(Ok(o)) => println!("{o}"),
            Ok(Err(e)) => println!("ERROR\t{id}\t{e}"),
            Err(p) => println!("ERROR\t{id}\tpanic {}", p.downcast_ref::<String>().cloned().or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default().replace('\n', " ")),
        }
    }
}
