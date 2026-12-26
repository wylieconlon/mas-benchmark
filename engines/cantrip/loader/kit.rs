//! Runs our prepared positions through cantrip: builds the board, follows the script, prints the result.
//! kit FILE.json [ONLY-ID]
use cantrip_ai::pay;
use cantrip_engine::kitboard::{BOARD, IDS, Permanent, Position};
use cantrip_engine::*;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

fn front(s: &str) -> String {
    s.split(" // ").next().unwrap_or("").to_lowercase()
}
fn strs(v: &Value) -> Vec<String> {
    v.as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default()
}
fn text<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or("")
}
fn deck_id(name: &str) -> Result<CardId, String> {
    // The spare five-color commander, never cast, is a card cantrip lacks: another five-color one waits in its place.
    let name = if name == "Atogatog" { "Morophon, the Boundless" } else { name };
    let short = name.split(" // ").next().unwrap_or(name);
    decklist_card(cards(), name).or_else(|e| decklist_card(cards(), short).map_err(|_| e))
}
fn token_id(name: &str) -> Option<CardId> {
    let t = cards();
    let ok = |i: &usize| {
        let d = t.cards[*i];
        d.name.trim_end_matches(" Token") == name && !deck_card(t, *i) && d.types.has(CardType::Creature) && !d.types.has(CardType::Artifact)
    };
    let all: Vec<usize> = (0..t.cards.len()).filter(ok).collect();
    let best = all.iter().copied().find(|&i| {
        let d = t.cards[i];
        d.power == Some(1) && d.toughness == Some(1) && d.colors_are(Color::White)
    });
    best.map(|i| CardId(i as u16))
}
trait ColorsAre {
    fn colors_are(&self, c: Color) -> bool;
}
impl ColorsAre for CardDef {
    fn colors_are(&self, c: Color) -> bool {
        format!("{:?}", self.token_colors_for_kit()) == format!("{:?}", ColorSet::of(c))
    }
}
trait TokenColors {
    fn token_colors_for_kit(&self) -> ColorSet;
}
impl TokenColors for CardDef {
    fn token_colors_for_kit(&self) -> ColorSet {
        self.colors.unwrap_or(ColorSet::of(Color::Blue))
    }
}

fn kind_of(name: &str) -> Option<CounterKind> {
    CounterKind::ALL.into_iter().find(|k| k.name().eq_ignore_ascii_case(name))
}

struct Script {
    g: Game,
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
    cancelled: bool,
    tried: HashSet<String>,
    trace: bool,
    refusals: usize,
    /// Pay by trying every way on copies (when the engine's own payer finds none).
    search: bool,
    plan: Vec<Action>,
}

const COLORS: [(&str, Color); 5] = [("white", Color::White), ("blue", Color::Blue), ("black", Color::Black), ("red", Color::Red), ("green", Color::Green)];

impl Script {
    fn nm(&self, id: ObjectId) -> String {
        if id == ObjectId::NONE || id.index() >= self.g.state.objects.len() {
            return "?".into();
        }
        let n = self.g.name(id);
        let n = if n.is_empty() { self.g.cards.get(self.g.state.obj(id).card).name.to_string() } else { n.to_string() };
        n.trim_end_matches(" Token").to_string()
    }
    fn printed(&self, id: ObjectId) -> Vec<String> {
        let d = self.g.cards.get(self.g.state.obj(id).card);
        let mut out = vec![front(d.name), front(d.name.trim_end_matches(" Token"))];
        if let Some((a, b)) = d.split {
            out.push(front(a.name));
            out.push(front(b.name));
        }
        out.extend(d.inset_faces().map(|(_, f)| front(f.name)));
        out.extend(d.back.map(|b| front(b.name)));
        out.push(front(&self.nm(id)));
        out
    }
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
    fn x(&self) -> u32 {
        self.now["x"].as_u64().unwrap_or(0) as u32
    }
    fn t(&self) -> u32 {
        self.g.state.turn.number
    }
    fn step(&self) -> Step {
        self.g.state.turn.step()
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
                let find = |n: &str| {
                    l.match_indices(n).map(|(at, _)| at).find(|&at| at == 0 || !l.as_bytes()[at - 1].is_ascii_alphabetic())
                };
                let at = find(&n).or_else(|| n.split_once(',').and_then(|(a, _)| find(a)));
                if let Some(at) = at
                    && (many || !hits.iter().any(|h| h.0 == at))
                {
                    hits.push((at, i));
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

    fn find(&self, w: &str) -> Option<Target> {
        let s = &self.g.state;
        let field = |seat: Option<u8>, n: &str| {
            s.battlefield().iter().copied().find(|&id| seat.is_none_or(|p| s.obj(id).controller == PlayerId(p)) && front(&self.nm(id)) == front(n))
        };
        if let Some((k, v)) = w.split_once(':') {
            match k {
                "seat" => return v.parse().ok().map(|n| Target::Player(PlayerId(n))),
                "name" => {
                    let me = self.now["seat"].as_u64().unwrap_or(0) as u8;
                    return field(Some(me), v).or_else(|| field(None, v)).map(Target::Object);
                }
                "spell" => {
                    return s.stack.iter().rev().find(|i| i.kind == StackKind::Spell && self.printed(i.object).contains(&front(v))).map(|i| Target::Object(i.object));
                }
                "graveyard" => {
                    let (p, n) = v.split_once(':')?;
                    let p = PlayerId(p.parse().ok()?);
                    return s.graveyard_cards(p).find(|&id| self.printed(id).contains(&front(n))).map(Target::Object);
                }
                _ => {}
            }
        }
        let id = *self.ids.get(w.strip_prefix("id:").unwrap_or(w))?;
        // It may be a new object by now (a commander, a flicker): only the one that is still there counts.
        Some(Target::Object(id))
    }

    fn due(&self, n: &Value) -> bool {
        let turn = n["turn"].as_u64().unwrap_or(0) as u32;
        let mut st = text(n, "step");
        let kind = text(n, "do");
        if st.is_empty() && turn > 0 && kind != "attack" && kind != "block" {
            st = "main1";
        }
        self.t() == 1 + turn && (kind == "block" || st.is_empty() || Some(self.step()) == step_of(st))
    }

    fn at_check(&self) -> bool {
        let quiet = self.g.state.stack.is_empty();
        let (t, step) = (self.t(), self.step());
        let later = t > 1 + self.last;
        let c = text(&self.s, "check_at");
        if let Some(q) = c.strip_prefix("turn:") {
            let mut q = q.split(':');
            let at = 1 + q.next().and_then(|n| n.parse::<u32>().ok()).unwrap_or(0);
            let st = q.next().and_then(step_of).unwrap_or(Step::PrecombatMain);
            return t > at || t == at && step as u8 >= st as u8 && quiet;
        }
        match c {
            "after_script" => later || self.todo.is_empty() && quiet && t == 1 + self.last && (!self.attacks || step as u8 > Step::EndOfCombat as u8),
            "end_of_turn" => later || quiet && step == Step::End,
            "next_turn" => t > 1 && (quiet && step as u8 >= Step::Upkeep as u8 || step as u8 > Step::Upkeep as u8),
            "next_main" => t > 1 && quiet && step == Step::PrecombatMain,
            _ => {
                let n: u8 = c.strip_prefix("end_of_seat:").and_then(|n| n.parse().ok()).unwrap_or(0);
                later && quiet && self.g.state.turn.active == PlayerId(n) && step == Step::End || t > 6
            }
        }
    }

    fn look(&mut self, r: &Request) {
        for id in self.g.state.battlefield().to_vec() {
            if self.g.state.obj(id).token && self.seen.insert(id) {
                self.made.push(format!("{}:{}", self.g.state.obj(id).controller.0, self.nm(id).trim_end_matches(" Token")));
            }
        }
        while let Some(n) = self.todo.first() {
            let turn = 1 + n["turn"].as_u64().unwrap_or(0) as u32;
            if text(n, "do") == "block" && (self.t() > turn || self.t() == turn && self.step() as u8 >= Step::CombatDamage as u8) {
                self.begin();
            } else {
                break;
            }
        }
        if matches!(r.kind, RequestKind::Priority { .. }) && self.at_check() {
            self.ending = true;
        }
    }

    fn describe(&self, o: &ActionOption) -> String {
        describe(self.g.cards, &self.g.state, &self.g.log, o).to_string()
    }

    /// The offered play the script's step means, by how well its words fit.
    fn wanted(&self, n: &Value, options: &[ActionOption]) -> Option<usize> {
        let kind = match text(n, "do") {
            "cast" => ActionKind::CastSpell,
            "play_land" => ActionKind::PlayLand,
            _ => ActionKind::ActivateAbility,
        };
        let card = front(text(n, "card"));
        let how = text(n, "how").to_lowercase();
        let from = text(n, "from");
        let ability = text(n, "ability").to_lowercase().replace('−', "-");
        let mut best: Option<(i32, usize)> = None;
        for (i, o) in options.iter().enumerate() {
            let Some(src) = o.source else { continue };
            if o.kind != kind || !self.printed(src).contains(&card) && !(text(n, "do") == "turn_up" && front(self.g.cards.get(self.g.state.obj(src).card).name) == card) {
                continue;
            }
            let zone = self.g.state.obj(src).zone;
            let z = if zone.is(ZoneKind::Command) { "command" } else if zone.is(ZoneKind::Graveyard) { "graveyard" } else if zone.is(ZoneKind::Exile) { "exile" } else if zone.is(ZoneKind::Library) { "library" } else { "hand" };
            if !from.is_empty() && from != z {
                continue;
            }
            let d = self.describe(o).to_lowercase().replace('−', "-");
            let mut score = 0;
            if kind == ActionKind::ActivateAbility {
                if text(n, "do") == "turn_up" {
                    if d.contains("face up") || d.contains("morph") { score += 50 } else { continue }
                } else if d.starts_with(&ability) {
                    score += 60;
                } else if d.contains(&ability) {
                    score += 40;
                } else {
                    let words: Vec<&str> = ability.split(|c: char| !c.is_alphanumeric()).filter(|w| w.len() > 2).collect();
                    let hit = words.iter().filter(|w| d.contains(**w)).count() as i32;
                    if hit == 0 {
                        continue;
                    }
                    score += hit * 10 - words.len() as i32;
                }
                if text(n, "do") == "activate" && !zone.is(ZoneKind::Battlefield) && !zone.is(ZoneKind::Hand) {
                    score -= 1;
                }
            } else {
                let def = self.g.cards.get(self.g.state.obj(src).card);
                let faced = match o.index {
                    WAY_ADVENTURE | WAY_OMEN | WAY_BACK_FACE | WAY_SPLIT_LEFT | WAY_SPLIT_RIGHT => {
                        let f = match o.index {
                            WAY_BACK_FACE => def.back.map(|b| b.name),
                            WAY_SPLIT_LEFT => def.split.map(|s| s.0.name),
                            WAY_SPLIT_RIGHT => def.split.map(|s| s.1.name),
                            _ => def.inset_faces().map(|(_, f)| f.name).next(),
                        };
                        f.is_some_and(|f| front(f) == card)
                    }
                    _ => front(def.name) == card,
                };
                score += if faced { 100 } else if o.index == WAY_ADVENTURE && how.contains("adventure") { 100 } else { -100 };
                let plain = o.index == 0 && o.paid_by.is_none() || matches!(o.index, WAY_ADVENTURE | WAY_OMEN | WAY_BACK_FACE | WAY_SPLIT_LEFT | WAY_SPLIT_RIGHT);
                let special = ["without paying", "overload", "flashback", "escape", "face down", "evoke", "bestow", "exile"].iter().find(|w| how.contains(**w));
                match special {
                    Some(w) => {
                        let fits = d.contains(w) || *w == "overload" && o.index == WAY_OVERLOAD || *w == "bestow" && o.index == WAY_BESTOW || *w == "face down" && (o.index == WAY_FACE_DOWN || d.contains("morph"));
                        score += if fits { 30 } else if plain { 0 } else { 5 };
                    }
                    None => score += if plain { 20 } else { 0 },
                }
            }
            if best.is_none_or(|b| score > b.0) {
                best = Some((score, i));
            }
        }
        best.filter(|b| b.0 > -50).map(|b| b.1)
    }

    fn act(&mut self, r: &Request, options: &[ActionOption]) -> Answer {
        while let Some(n) = self.todo.first().cloned() {
            let kind = text(&n, "do").to_string();
            let response = text(&n, "in_response_to").to_string();
            let stack = &self.g.state.stack;
            let timely = if response.is_empty() {
                stack.is_empty()
            } else {
                stack.last().is_some_and(|top| {
                    let trigger = response.strip_prefix("trigger:");
                    let name = front(trigger.unwrap_or(&response));
                    trigger.is_some() == (top.kind != StackKind::Spell) && self.printed(top.object).contains(&name)
                })
            };
            let refused = n["refused"].as_bool().unwrap_or(false);
            if n["seat"].as_u64().unwrap_or(0) as u8 != r.player.0 || !timely || !self.due(&n) || kind == "attack" || kind == "block" {
                return Answer::Pass;
            }
            let here = format!("{}|{}|{:?}|{}|{}", self.todo.len(), self.t(), self.step(), self.g.state.stack.len(), response);
            if !self.tried.contains(&here)
                && let Some(i) = self.wanted(&n, options)
            {
                let o = &options[i];
                if self.trace {
                    eprintln!("[t{} {:?}] {} -> {} ({})", self.t(), self.step(), text(&n, "card"), self.describe(o), o.index);
                }
                self.tried.insert(here);
                // Played on a copy first: what can't be paid for is taken back there.
                // "Pay with the three Mountains": the engine's own payer takes any land.
                self.search = strs(&n["choices"]).iter().any(|w| w.starts_with("pay with the"));
                let mut good = self.goes(r, i, &n);
                if !good {
                    self.search = true;
                    good = self.goes(r, i, &n);
                }
                if !good {
                    if refused {
                        self.todo.remove(0);
                        continue;
                    }
                    self.notes.push(format!("couldn't be finished: {} {}", kind, text(&n, "card")));
                    return Answer::Pass;
                }
                if refused {
                    self.notes.push(format!("allowed: {}", text(&n, "card")));
                }
                self.begin();
                return Answer::Act(self.action(o));
            }
            if refused {
                self.todo.remove(0);
                continue;
            }
            let t = format!("not offered: {} {}", kind, text(&n, "card"));
            if self.notes.last() != Some(&t) {
                if self.trace {
                    eprintln!("{t}");
                    for o in options {
                        eprintln!("      {:?} {} {} | {}", o.kind, o.index, o.source.map_or(String::new(), |s| self.nm(s)), self.describe(o));
                    }
                }
                self.notes.push(t);
            }
            return Answer::Pass;
        }
        Answer::Pass
    }

    /// Whether the play can be made and paid for, tried on a copy of the game.
    fn goes(&self, r: &Request, i: usize, n: &Value) -> bool {
        let RequestKind::Priority { options } = &r.kind else { return false };
        let mut c = self.copy();
        c.todo.insert(0, n.clone());
        c.begin();
        let a = Answer::Act(c.action(&options[i]));
        let log = c.g.log.len();
        let piled = c.g.state.stack.len();
        if let Err(e) = c.g.answer(r.id, r.player, a.clone()) {
            if c.trace {
                eprintln!("   refused {e:?} {a:?} {:?}", options[i]);
            }
            return false;
        }
        for _ in 0..400 {
            let Some(q) = c.g.pending().cloned() else { return true };
            // Announced and paid for: the question is one of the stack's or a new priority.
            if matches!(q.kind, RequestKind::Priority { .. }) {
                if c.trace && c.cancelled {
                    eprintln!("   nothing happened: cancelled {} log {} {log}", c.cancelled, c.g.log.len());
                }
                if c.trace {
                    eprintln!("   after {:?} log {log} {} stack {piled} {} {:?}", options[i], c.g.log.len(), c.g.state.stack.len(), q.player);
                }
                return !c.cancelled && (c.g.log.len() > log || c.g.state.stack.len() != piled);
            }
            if c.give(&q).is_err() || c.cancelled {
                if c.trace {
                    eprintln!("   not given {:?}", c.notes);
                }
                return false;
            }
        }
        false
    }
    fn copy(&self) -> Script {
        Script { g: self.g.fork_for_search(), s: self.s.clone(), ids: self.ids.clone(), todo: Vec::new(), now: self.now.clone(), used: self.used.clone(), targets: self.targets.clone(), notes: Vec::new(), last: 0, attacks: false, made: Vec::new(), seen: HashSet::new(), ending: false, cancelled: false, tried: HashSet::new(), trace: std::env::var("DEEP").is_ok(), refusals: 0, search: self.search, plan: Vec::new() }
    }

    /// An option made whole: a mana ability asks its color and sacrifice with the activation itself.
    fn action(&mut self, o: &ActionOption) -> Action {
        let mut a = Action::of(o);
        if !o.color_choices.is_empty() {
            let w = self.words().join(" ").to_lowercase();
            let all: Vec<Color> = o.color_choices.iter().collect();
            let c = COLORS.iter().find(|(n, c)| w.contains(n) && all.contains(c)).map(|x| x.1).unwrap_or(all[0]);
            a.color = Some(c);
            if o.mana == Some(Mana::C) {
                a.mana = None;
            }
        }
        if o.targets_required > 0 {
            a.targets = self.pick_targets(&o.target_candidates, o.targets_required as usize, o.targets_required as usize);
        }
        a
    }

    fn target_name(&self, t: &Target) -> String {
        match *t {
            Target::Object(id) => self.nm(id),
            Target::Player(p) => {
                for w in ["at", "to", "targets", "chooses", "choose", "pays"] {
                    if self.says(&format!("{w} seat {}", p.0)) {
                        return format!("seat {}", p.0);
                    }
                }
                String::new()
            }
            Target::Ability(serial) => self.g.state.stack.iter().find(|i| i.serial == serial).map_or(String::new(), |i| self.nm(i.object)),
            Target::None => String::new(),
        }
    }
    fn pick_targets(&mut self, candidates: &[Target], least: usize, most: usize) -> Vec<Target> {
        if self.targets.is_empty() && self.says("same target") {
            self.targets = strs(&self.now["targets"]);
        }
        let mut pick: Vec<Target> = Vec::new();
        let mut left = Vec::new();
        for t in std::mem::take(&mut self.targets) {
            match self.find(&t) {
                Some(x) if pick.len() < most && candidates.contains(&x) && !pick.contains(&x) => pick.push(x),
                _ => left.push(t),
            }
        }
        self.targets = left;
        if pick.len() < most {
            let names: Vec<String> = candidates.iter().map(|t| self.target_name(t)).collect();
            for i in self.ranked(&names, most) {
                if pick.len() < most && !pick.contains(&candidates[i]) {
                    pick.push(candidates[i]);
                }
            }
        }
        if pick.is_empty() && least == 0 && most > 0 && strs(&self.now["targets"]).is_empty() && !self.says(": no") && !candidates.is_empty() {
            pick.push(candidates[0]);
        }
        for &c in candidates {
            if pick.len() < least && !pick.contains(&c) {
                pick.push(c);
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
        let l = t.to_lowercase();
        let pay = l.contains("pay") || l.contains("unless");
        if self.says("never") || self.says("keep it in hand") {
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
    fn number(&self) -> Option<u32> {
        let w = self.words().join(" ").to_lowercase();
        let names = ["zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten"];
        let mut w = w;
        for n in 0..4 {
            w = w.replace(&format!("seat {n}"), "");
        }
        w.split(|c: char| !c.is_ascii_alphanumeric()).find_map(|x| x.parse().ok().or_else(|| names.iter().position(|n| *n == x).map(|n| n as u32)))
    }

    /// A way to pay the whole cost, found by trying each offered step on a copy.
    fn ways(&self, r: &Request, budget: &mut usize) -> Option<Vec<Action>> {
        let options = match &r.kind {
            RequestKind::PayCosts { options, .. } | RequestKind::UnlessPays { options, .. } => options,
            _ => return None,
        };
        let how = self.how();
        let rank = |k: ActionKind| match k {
            ActionKind::ExileToPay => if how.contains("delve") { 0 } else { 5 },
            ActionKind::TapToPay => if how.contains("convoke") { 0 } else { 5 },
            ActionKind::ConfirmCasting => 1,
            ActionKind::AssignMana => 2,
            _ => 3,
        };
        let mut seen = HashSet::new();
        let mut order: Vec<&ActionOption> = options.iter().filter(|o| !matches!(o.kind, ActionKind::CancelCasting | ActionKind::DeclineCost)).collect();
        order.sort_by_key(|o| (rank(o.kind), !o.source.is_some_and(|s| self.says(&self.nm(s)))));
        for o in order {
            let colors: Vec<Option<Color>> = if o.color_choices.is_empty() { vec![None] } else { o.color_choices.iter().map(Some).collect() };
            for color in colors {
                let key = format!("{:?} {} {} {:?} {:?}", o.kind, o.source.map_or(String::new(), |s| self.nm(s)), self.describe(o), o.mana, color);
                if !seen.insert(key) || *budget == 0 {
                    continue;
                }
                *budget -= 1;
                let mut c = self.copy();
                c.search = false;
                c.trace = false;
                let mut a = c.action(o);
                if color.is_some() {
                    a.color = color;
                }
                if c.g.answer(r.id, r.player, Answer::Act(a.clone())).is_err() {
                    continue;
                }
                let mut left = 60;
                let rest = loop {
                    left -= 1;
                    let Some(q) = c.g.pending().cloned() else { break Some(vec![]) };
                    match &q.kind {
                        RequestKind::PayCosts { .. } | RequestKind::UnlessPays { .. } => break c.ways(&q, budget),
                        RequestKind::Priority { .. } => break Some(vec![]),
                        _ => {}
                    }
                    if left == 0 || c.give(&q).is_err() || c.cancelled {
                        break None;
                    }
                };
                if let Some(mut rest) = rest {
                    rest.insert(0, a);
                    return Some(rest);
                }
            }
        }
        None
    }

    /// The payment: convoke and delve where the script says so, then the engine's own payer.
    fn pay(&mut self, r: &Request) -> Answer {
        if self.search {
            if self.plan.is_empty() {
                let mut budget = 4000;
                if let Some(mut p) = self.ways(r, &mut budget) {
                    p.reverse();
                    self.plan = p;
                }
            }
            if let Some(a) = self.plan.pop() {
                return Answer::Act(a);
            }
        }
        let how = self.how();
        if let RequestKind::PayCosts { options, announcing, remaining, mana_abilities, .. } = &r.kind {
            if !announcing && !remaining.is_zero() {
                for (word, kind, index) in [("convoke", ActionKind::TapToPay, PAY_CONVOKE), ("delve", ActionKind::ExileToPay, PAY_DELVE)] {
                    if how.contains(word) {
                        if let Some(o) = options.iter().find(|o| o.kind == kind && o.index == index) {
                            return Answer::Act(Action::of(o));
                        }
                        if *mana_abilities
                            && let Some(o) = options.iter().find(|o| o.kind == ActionKind::ConfirmCasting)
                        {
                            return Answer::Act(Action::of(o));
                        }
                    }
                }
            }
        }
        let x = if how.contains("twice") { 2 } else if how.contains("kick") { 1 } else { self.x() };
        if let Some(a) = pay::pay(&self.g, r, Some(x)) {
            return a;
        }
        if let RequestKind::PayCosts { options, announcing: true, .. } = &r.kind
            && let Some(o) = options.iter().find(|o| o.kind == ActionKind::ConfirmCasting)
        {
            return Answer::Act(Action::of(o));
        }
        if let Some(a) = pay::step(&self.g, r) {
            return a;
        }
        self.cancelled = true;
        let options = match &r.kind {
            RequestKind::PayCosts { options, .. } | RequestKind::UnlessPays { options, .. } => options,
            _ => return Answer::Cancel,
        };
        options.iter().find(|o| matches!(o.kind, ActionKind::CancelCasting | ActionKind::DeclineCost)).map_or(Answer::Cancel, |o| Answer::Act(Action::of(o)))
    }

    fn pick_cards(&mut self, r: &Request, cards: &[ObjectId], least: usize, most: usize, search: bool) -> Vec<ObjectId> {
        let mut want: Vec<ObjectId> = Vec::new();
        let mut left = Vec::new();
        for t in std::mem::take(&mut self.targets) {
            match self.find(&t) {
                Some(Target::Object(x)) if want.len() < most && cards.contains(&x) => want.push(x),
                _ => left.push(t),
            }
        }
        self.targets = left;
        if want.is_empty() {
            let names: Vec<String> = cards.iter().map(|&c| self.nm(c)).collect();
            want = self.ranked(&names, most).into_iter().map(|i| cards[i]).collect();
        }
        if want.is_empty() && !self.says(": no") && (least == 0 || search) {
            if search {
                for t in &self.todo {
                    if let Some(&c) = cards.iter().find(|&&c| self.printed(c).contains(&front(text(t, "card")))) {
                        want = vec![c];
                    }
                }
                want.extend(cards.iter().copied());
                want.truncate(cards.len().min(60));
            }
        }
        // Kept while the question's own rule takes them, then filled up to what it needs.
        let mut kept: Vec<ObjectId> = Vec::new();
        let mut complete = false;
        let fits = |g: &Game, kept: &[ObjectId]| selection_verdict(g, r, kept);
        for pass in 0..2 {
            for &c in if pass == 0 { &want[..] } else { cards } {
                if kept.contains(&c) || kept.len() >= most || pass == 1 && complete {
                    continue;
                }
                if let Some((all, v)) = fits(&self.g, &kept)
                    && all.iter().position(|&x| x == c).is_some_and(|i| v.addable.get(i))
                {
                    kept.push(c);
                    if search && pass == 0 && self.words().is_empty() && most > 1 {
                        continue;
                    }
                }
                complete = fits(&self.g, &kept).is_none_or(|(_, v)| v.complete);
            }
            complete = fits(&self.g, &kept).is_none_or(|(_, v)| v.complete);
        }
        kept
    }

    fn decide(&mut self, r: &Request) -> Answer {
        match &r.kind {
            RequestKind::Priority { options } => self.act(r, options),
            RequestKind::PayCosts { .. } => self.pay(r),
            RequestKind::UnlessPays { options, question, .. } => {
                if self.agree(&format!("pay {}", question.ask)) {
                    let was = self.cancelled;
                    let a = self.pay(r);
                    self.cancelled = was;
                    a
                } else {
                    options.iter().find(|o| o.kind == ActionKind::DeclineCost).map_or(Answer::Cancel, |o| Answer::Act(Action::of(o)))
                }
            }
            RequestKind::ChooseCostPayment { choices, .. } => {
                let mut at = 0;
                let mut bs = 0;
                for (i, c) in choices.iter().enumerate() {
                    let named = self.targets.iter().filter_map(|t| self.find(t)).any(|t| matches!(t, Target::Object(o) if c.objects.contains(&o)));
                    let s = self.overlap(&c.label) + 5 * named as usize + c.objects.iter().map(|&o| self.overlap(&self.nm(o))).sum::<usize>();
                    if s > bs {
                        (at, bs) = (i, s);
                    }
                }
                if choices.is_empty() { Answer::Cancel } else { Answer::CostPayment(at) }
            }
            RequestKind::ActivateManaAbility { options, .. } => {
                let o = options[0].clone();
                Answer::Act(self.action(&o))
            }
            RequestKind::ChooseCards { cards, rule, purpose, .. } => {
                let most = rule.count.most().map_or(cards.len(), |n| n as usize);
                let least = match rule.count {
                    Count::Exactly(n) => n as usize,
                    Count::AsManyAsCan(n) => (n as usize).min(cards.len()),
                    _ => 0,
                };
                let mut took = self.pick_cards(r, cards, least, most, false);
                if took.is_empty() && least == 0 && matches!(rule.count, Count::UpTo(_)) && !self.says(": no") && *purpose != Purpose::Discard && !r.kind.is_cost() {
                    took = self.pick_cards(r, cards, 1, 1, true);
                }
                Answer::Cards(took)
            }
            RequestKind::SearchLibrary { library, rule, .. } => {
                let most = rule.count.most().map_or(library.len(), |n| n as usize);
                Answer::Cards(self.pick_cards(r, library, 0, most, true))
            }
            RequestKind::ChooseTarget { candidates, least, count, .. } => Answer::Targets(self.pick_targets(candidates, *least as usize, *count as usize)),
            RequestKind::ChooseDividedTargets { candidates, total, max_targets, .. } => {
                let t = self.pick_targets(candidates, 1, (*max_targets as usize).min(*total as usize));
                let n = t.len() as u32;
                Answer::Divided(t.iter().enumerate().map(|(i, &t)| (t, total / n + u32::from((i as u32) < total % n))).collect())
            }
            RequestKind::ChooseModes { modes, eligible, count, at_most, affordable, repeat, .. } => {
                let labels: Vec<String> = modes.iter().map(|m| label_text(m).to_string()).collect();
                let how = self.how();
                let mut order: Vec<u8> = eligible.clone();
                order.sort_by_key(|&i| std::cmp::Reverse(self.overlap(&labels[i as usize])));
                let n = if how == "both modes" || *at_most == 2 && self.says("for both") { 2 } else { (*count).max(1) } as usize;
                let n = n.min((*at_most).max(*count) as usize);
                let mut pick: Vec<u8> = Vec::new();
                for i in order {
                    let wanted = self.overlap(&labels[i as usize]) > 0;
                    if pick.len() < n && (pick.len() < *count as usize || wanted || how == "both modes" || self.says("for both")) {
                        pick.push(i);
                    }
                }
                let _ = (affordable, repeat);
                pick.sort();
                Answer::Modes(pick)
            }
            RequestKind::ChooseColors { choices, count, .. } => {
                let w = self.words().join(" ").to_lowercase();
                let all: Vec<Color> = choices.iter().collect();
                let c = COLORS.iter().find(|(n, c)| w.contains(n) && all.contains(c)).map(|x| x.1).unwrap_or(all[0]);
                Answer::Colors(vec![c; *count as usize])
            }
            RequestKind::ChooseName { suggestion, kind, .. } => {
                let w = self.words().join(" ").to_lowercase();
                let mut best: Option<usize> = None;
                for i in 0..self.g.cards.cards.len() {
                    let n = self.g.cards.cards[i].name;
                    if n.len() > 3 && w.contains(&n.to_lowercase()) && deck_card(self.g.cards, i) && best.is_none_or(|b| self.g.cards.cards[b].name.len() < n.len()) {
                        best = Some(i);
                    }
                }
                Answer::Name(best.map(|i| CardId(i as u16)).or_else(|| default_name(self.g.cards, *kind, *suggestion)))
            }
            RequestKind::ChooseSubtype { choices, .. } => {
                let w = self.words().join(" ").to_lowercase();
                Answer::Subtype(choices.iter().copied().find(|c| w.contains(&format!("{c:?}").to_lowercase())).unwrap_or(choices[0]))
            }
            RequestKind::ChooseNumber { least, most, heading, .. } => {
                let n = if self.x() > 0 { self.x() } else { self.number().unwrap_or(if heading.to_lowercase().contains("draw") { *most } else { *least }) };
                Answer::Announce(n.clamp(*least, *most))
            }
            RequestKind::May { purpose, .. } => {
                let t = format!("{purpose:?}");
                if self.agree(&t) { Answer::Yes } else { Answer::No }
            }
            RequestKind::ChoosePlayer { candidates, .. } => {
                let c: Vec<Target> = candidates.iter().map(|&p| Target::Player(p)).collect();
                match self.pick_targets(&c, 1, 1).first() {
                    Some(Target::Player(p)) => Answer::Player(*p),
                    _ => Answer::Player(candidates[0]),
                }
            }
            RequestKind::TapToReduce { cards, up_to, .. } => {
                let names: Vec<String> = cards.iter().map(|&c| self.nm(c)).collect();
                let mut p: Vec<ObjectId> = self.ranked(&names, cards.len()).into_iter().map(|i| cards[i]).collect();
                if p.is_empty() && !up_to {
                    p = cards.clone();
                }
                Answer::Cards(p)
            }
            RequestKind::RemoveCounters { pools, total, .. } => {
                let mut left = *total;
                let mut taken = Vec::new();
                for p in pools {
                    let n = p.count.min(left);
                    if n > 0 {
                        taken.push((p.object, p.kind, n));
                        left -= n;
                    }
                }
                Answer::Counters(taken)
            }
            RequestKind::DeclareAttackers { requirements, .. } => {
                let mine = self.todo.first().is_some_and(|n| text(n, "do") == "attack" && n["seat"].as_u64().unwrap_or(0) as u8 == r.player.0 && self.due(n));
                if !mine {
                    return Answer::Attack(requirements.suggested.clone());
                }
                self.begin();
                let mut out: Vec<(ObjectId, Target)> = Vec::new();
                for a in self.now["attackers"].as_array().cloned().unwrap_or_default() {
                    let to = self.find(text(&a, "defender"));
                    let id = text(&a, "id");
                    let who = match id.strip_prefix("name:") {
                        Some(n) => self.g.state.battlefield().iter().copied().find(|&c| self.g.state.obj(c).controller == r.player && front(&self.nm(c)) == front(n) && !out.iter().any(|o| o.0 == c)).map(Target::Object),
                        None => self.find(id),
                    };
                    match (who, to) {
                        (Some(Target::Object(c)), Some(t)) => out.push((c, t)),
                        _ => self.notes.push(format!("no attacker {id}")),
                    }
                }
                Answer::Attack(out)
            }
            RequestKind::DeclareBlockers { requirements, allowed, .. } => {
                let mut out = Vec::new();
                let at = self.todo.iter().position(|n| text(n, "do") == "block" && n["seat"].as_u64().unwrap_or(0) as u8 == r.player.0 && self.due(n));
                let Some(at) = at else { return Answer::Block(if requirements.most > 0 { requirements.suggested.clone() } else { out }) };
                let n = self.todo.remove(at);
                for b in n["blocks"].as_array().cloned().unwrap_or_default() {
                    match (self.find(text(&b, "blocker")), self.find(text(&b, "attacker"))) {
                        (Some(Target::Object(w)), Some(Target::Object(a))) if allowed.contains(&(w, a)) => out.push((w, a)),
                        _ if n["refused"].as_bool() != Some(true) => self.notes.push("block not offered".into()),
                        _ => {}
                    }
                }
                Answer::Block(out)
            }
            RequestKind::AssignCombatDamage { divisions } => {
                if self.says("the rest to the player") {
                    let mut out = Vec::new();
                    for d in divisions {
                        let mut left = d.damage;
                        for &c in &d.creatures {
                            out.push((d.source, Some(c), 1));
                            left -= 1;
                        }
                        out.push((d.source, None, left));
                    }
                    return Answer::Shares(out);
                }
                Answer::Shares(DamageDivision::suggested_shares(divisions))
            }
            RequestKind::DiscardToHandSize { count, hand } => {
                let names: Vec<String> = hand.iter().map(|&c| self.nm(c)).collect();
                let mut p: Vec<ObjectId> = self.ranked(&names, *count as usize).into_iter().map(|i| hand[i]).collect();
                for &c in hand {
                    if p.len() < *count as usize && !p.contains(&c) {
                        p.push(c);
                    }
                }
                Answer::Cards(p)
            }
            RequestKind::Mulligan { .. } => Answer::No,
            RequestKind::ChooseStartingPlayer { candidates } => Answer::Player(candidates[0]),
            RequestKind::DistributeCards { cards, destinations, .. } => {
                let kinds: Vec<String> = destinations.iter().map(|d| format!("{:?}", d.kind).to_lowercase()).collect();
                let mut placements: Vec<Vec<ObjectId>> = vec![Vec::new(); destinations.len()];
                let mut rest = Vec::new();
                for &c in cards {
                    let n = front(&self.nm(c));
                    let to = self.words().iter().find_map(|w| {
                        let w = w.to_lowercase();
                        if !w.contains(&n) {
                            return None;
                        }
                        let after = &w[w.find(&n).unwrap_or(0)..];
                        ["graveyard", "bottom", "top", "hand", "exile"].iter().filter_map(|z| after.find(z).map(|a| (a, *z))).min().map(|x| x.1)
                    });
                    match to.and_then(|z| kinds.iter().position(|k| k.contains(z))) {
                        Some(i) if placements[i].len() < destinations[i].max as usize && destinations[i].eligible.contains(&c) => placements[i].push(c),
                        _ => rest.push(c),
                    }
                }
                for min in [true, false] {
                    for (i, d) in destinations.iter().enumerate() {
                        let up_to = if min { d.min } else { d.max } as usize;
                        while placements[i].len() < up_to {
                            let Some(at) = rest.iter().position(|c| d.eligible.contains(c)) else { break };
                            placements[i].push(rest.remove(at));
                        }
                    }
                }
                Answer::Placements { placements, shuffle: false }
            }
            RequestKind::OrderTriggers { sources, .. } => Answer::Order((0..sources.len() as u32).collect()),
            RequestKind::ChooseReplacement { hints, .. } => {
                let best = (0..hints.len()).max_by_key(|&i| (self.overlap(&hints[i]), std::cmp::Reverse(i))).unwrap_or(0);
                Answer::Index(best as u8)
            }
            RequestKind::OrderReplacementOccurrences { .. } => Answer::CostPayment(0),
        }
    }

    fn give(&mut self, r: &Request) -> Result<(), String> {
        let a = self.decide(r);
        if self.trace && !matches!(r.kind, RequestKind::Priority { .. }) {
            let q: String = format!("{:?}", r.kind).chars().take(420).collect();
            eprintln!("   seat {} {q}\n       -> {a:?}", r.player.0);
        }
        let asked = r.id;
        if let Err(e) = self.g.answer(asked, r.player, a.clone()) {
            self.refusals += 1;
            let q: String = format!("{:?}", r.kind).chars().take(60).collect();
            self.notes.push(format!("refused answer {} to {q}: {e:?}", format!("{a:?}").chars().take(120).collect::<String>()));
            if self.refusals > 6 {
                return Err(format!("refused {e:?}"));
            }
            let mut random = 0usize;
            let _ = &mut random;
            let b = match &r.kind {
                RequestKind::Priority { .. } => Answer::Pass,
                RequestKind::May { .. } => Answer::No,
                RequestKind::DeclareAttackers { requirements, .. } => Answer::Attack(requirements.suggested.clone()),
                RequestKind::DeclareBlockers { requirements, .. } => Answer::Block(requirements.suggested.clone()),
                RequestKind::ChooseModes { eligible, count, .. } => Answer::Modes(eligible.iter().copied().take(*count as usize).collect()),
                _ if r.may_cancel => {
                    self.cancelled = true;
                    Answer::Cancel
                }
                RequestKind::ChooseCards { .. } | RequestKind::SearchLibrary { .. } | RequestKind::TapToReduce { .. } => Answer::Cards(first_choices(&self.g, r).into_iter().take(1).collect()),
                _ => return Err(format!("refused {e:?}")),
            };
            return self.g.answer(asked, r.player, b).map_err(|e| format!("{e:?}"));
        }
        Ok(())
    }

    fn play(&mut self, limit: Instant) -> String {
        for _ in 0..20000 {
            if self.g.is_over() {
                return "over".into();
            }
            let Some(r) = self.g.pending().cloned() else { return "no question".into() };
            self.look(&r);
            if self.ending {
                return String::new();
            }
            if Instant::now() > limit {
                return "time limit".into();
            }
            if self.t() > 25 {
                return "too late".into();
            }
            if let Err(e) = self.give(&r) {
                return format!("error {e}");
            }
        }
        "too many questions".into()
    }

    fn board(&self, seconds: f64) -> Value {
        let s = &self.g.state;
        let names = |ids: Vec<ObjectId>| -> Vec<String> { ids.into_iter().map(|i| self.nm(i)).collect() };
        let seats: Vec<Value> = (0..s.players.len())
            .map(|i| {
                let p = PlayerId(i as u8);
                let field: Vec<Value> = s
                    .battlefield()
                    .iter()
                    .copied()
                    .filter(|&id| s.obj(id).controller == p)
                    .map(|id| {
                        let c = self.g.chars(id);
                        let creature = c.types.has(CardType::Creature);
                        let counters: Vec<String> = CounterKind::ALL.into_iter().filter(|&k| s.obj(id).counters(k) > 0).map(|k| format!("{} x {}", k.name(), s.obj(id).counters(k))).collect();
                        json!({"name": self.nm(id), "counters": format!("[{}]", counters.join(", ")), "token": s.obj(id).token, "tapped": s.obj(id).tapped, "creature": creature,
                            "power": if creature { c.power.unwrap_or(0) } else { 0 }, "toughness": if creature { c.toughness.unwrap_or(0) } else { 0 }})
                    })
                    .collect();
                let command: Vec<ObjectId> = s.zone(Zone::COMMAND).iter().copied().filter(|&c| s.obj(c).owner == p && s.obj(c).commander).collect();
                let won = matches!(s.outcome, Outcome::Won(w) if w != p);
                json!({"in_game": s.in_game(p) && !won, "life": s.player(p).life, "castable": self.castable(p), "hand": names(s.zone(Zone::hand(p)).to_vec()),
                    "library": names(s.library_cards(p).collect()), "graveyard": names(s.graveyard_cards(p).collect()), "exile": names(s.zone(Zone::exile(p)).to_vec()),
                    "command": names(command), "battlefield": field})
            })
            .collect();
        json!({"id": self.s["id"], "seed": 1, "active": s.turn.active.0, "seconds": seconds, "seats": seats})
    }

    /// What the seat could cast now, each tried and paid for on a copy.
    fn castable(&self, p: PlayerId) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        if self.g.is_over() || !self.g.state.in_game(p) {
            return out;
        }
        let mut c = self.copy();
        c.now = json!({"choices": []});
        for _ in 0..5 {
            let Some(r) = c.g.pending().cloned() else { return out };
            let RequestKind::Priority { options } = &r.kind else { return out };
            if r.player != p {
                if c.g.answer(r.id, r.player, Answer::Pass).is_err() {
                    return out;
                }
                continue;
            }
            for (i, o) in options.iter().enumerate() {
                if o.kind == ActionKind::CastSpell
                    && let Some(src) = o.source
                {
                    let n = self.nm(src);
                    if !out.contains(&n) && c.goes(&r, i, &json!({"choices": [], "do": "cast", "card": n})) {
                        out.push(n);
                    }
                }
            }
            break;
        }
        out.sort();
        out
    }
}

fn step_of(s: &str) -> Option<Step> {
    Some(match s {
        "upkeep" => Step::Upkeep,
        "draw" => Step::Draw,
        "main1" => Step::PrecombatMain,
        "combat_begin" => Step::BeginCombat,
        "attackers" => Step::DeclareAttackers,
        "blockers" => Step::DeclareBlockers,
        "damage" => Step::CombatDamage,
        "main2" => Step::PostcombatMain,
        "end" => Step::End,
        _ => return None,
    })
}

fn load(s: &Value) -> Result<(Game, HashMap<String, ObjectId>), String> {
    let players = s["players"].as_array().cloned().unwrap_or_default();
    let mut missing: Vec<String> = Vec::new();
    // Two cards of ours only fill places and are never played: the spare commander and the basic land of a pile of nothing.
    let mut id = |n: &str| match deck_id(n) {
        Ok(i) => i,
        Err(_) => {
            missing.push(n.to_string());
            CardId(0)
        }
    };
    let mut pos = Position::default();
    let mut decks = Vec::new();
    let mut commanders: Vec<Vec<CardId>> = Vec::new();
    for (seat, p) in players.iter().enumerate() {
        pos.life.push(p["life"].as_i64().unwrap_or(40) as i32);
        let mut lib: Vec<CardId> = strs(&p["library"]).iter().map(|n| id(n)).collect();
        lib.insert(0, id("Island"));
        decks.push(lib);
        for (k, to) in [("hand", &mut pos.hand), ("graveyard", &mut pos.graveyard), ("exile", &mut pos.exile)] {
            to.push(strs(&p[k]).iter().map(|n| id(n)).collect());
        }
        let coms = strs(&p["commanders"]);
        commanders.push(coms.iter().map(|n| id(n)).collect());
        for (n, b) in p["battlefield"].as_array().cloned().unwrap_or_default().iter().enumerate() {
            let name = text(b, "name");
            let token = !b["token"].is_null();
            let card = if token {
                match token_id(name) {
                    Some(t) => t,
                    None => {
                        id(&format!("{name} (token)"));
                        CardId(0)
                    }
                }
            } else {
                id(name)
            };
            let mut counters = Vec::new();
            for (k, v) in b["counters"].as_object().cloned().unwrap_or_default() {
                match kind_of(&k) {
                    Some(kind) => counters.push((kind, v.as_i64().unwrap_or(0) as i32)),
                    None => {
                        id(&format!("{k} counters"));
                    }
                }
            }
            let owner = b["owner"].as_u64().unwrap_or(seat as u64) as u8;
            pos.field.push(Permanent {
                card,
                key: b["id"].as_str().map_or(format!("#{seat}.{n}"), String::from),
                owner,
                controller: seat as u8,
                token,
                tapped: b["tapped"].as_bool().unwrap_or(false),
                sick: b["sick"].as_bool().unwrap_or(false),
                counters,
                attached_to: text(b, "attached_to").to_string(),
                commander: coms.iter().any(|c| c == name) && !strs(&p["command"]).iter().any(|c| c == name),
            });
        }
        for (n, v) in p["commander_casts"].as_object().cloned().unwrap_or_default() {
            pos.casts.push((seat as u8, id(&n), v.as_u64().unwrap_or(0) as u32));
        }
        for d in p["commander_damage"].as_array().cloned().unwrap_or_default() {
            pos.damage.push((d["from"].as_u64().unwrap_or(0) as u8, id(text(&d, "card")), seat as u8, d["damage"].as_u64().unwrap_or(0) as u32));
        }
    }
    if !missing.is_empty() {
        missing.sort();
        missing.dedup();
        return Err(format!("not loadable: no {}", missing.join("; ")));
    }
    let no_hand = SeatVariant { starting_hand_size: Some(0), ..SeatVariant::default() };
    // The other three get their extra card at their own draw step, so theirs goes now.
    for d in decks.iter_mut().skip(1) {
        d.remove(0);
    }
    let setup = Setup { decks, commander: true, commanders, seed: 7, variant: vec![no_hand; players.len()], ..Setup::default() };
    BOARD.with(|b| *b.borrow_mut() = Some(pos));
    let mut g = Game::new(cards(), &setup);
    g.run();
    // Upkeep and draw of the first turn, with an empty table.
    for _ in 0..60 {
        if BOARD.with(|b| b.borrow().is_none()) {
            break;
        }
        let Some(r) = g.pending().cloned() else { return Err("no first question".into()) };
        g.answer(r.id, r.player, Answer::Pass).map_err(|e| format!("{e:?}"))?;
    }
    let ids = IDS.with(|i| i.borrow().iter().cloned().collect());
    Ok((g, ids))
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let all: Vec<Value> = serde_json::from_slice(&std::fs::read(&a[1]).expect("file")).expect("json");
    let only = a.get(2).cloned().unwrap_or_default();
    std::panic::set_hook(Box::new(move |i| {
        if std::env::var("STACK").is_ok() {
            eprintln!("{i}\n{}", std::backtrace::Backtrace::force_capture());
        }
    }));
    for s in &all {
        let id = text(s, "id").to_string();
        if !only.is_empty() && only != id {
            continue;
        }
        let s = s.clone();
        let trace = !only.is_empty();
        let out = std::thread::Builder::new()
            .stack_size(256 << 20)
            .spawn(move || -> Result<String, String> {
                let id = text(&s, "id").to_string();
                let (g, ids) = load(&s)?;
                let todo = s["script"].as_array().cloned().unwrap_or_default();
                let last = todo.iter().map(|t| t["turn"].as_u64().unwrap_or(0) as u32).max().unwrap_or(0);
                let attacks = todo.iter().any(|t| text(t, "do") == "attack");
                let seen = g.state.battlefield().iter().copied().collect();
                let mut k = Script { g, s, ids, todo, now: json!({}), used: HashMap::new(), targets: Vec::new(), notes: Vec::new(), last, attacks, made: Vec::new(), seen, ending: false, cancelled: false, tried: HashSet::new(), trace, refusals: 0, search: false, plan: Vec::new() };
                let t0 = Instant::now();
                let why = k.play(t0 + Duration::from_secs(40));
                if !why.is_empty() {
                    k.notes.push(format!("ended before the check: {why}"));
                }
                for t in &k.todo {
                    k.notes.push(format!("not played: {} {}", text(t, "do"), text(t, "card")));
                }
                let mut out = format!("TOKENS\t{id}\t1\t{}\nBOARD\t{}", k.made.join(","), k.board(t0.elapsed().as_secs_f64()));
                for n in &k.notes {
                    out += &format!("\nNOTE\t{id}\t1\t{}", n.replace('\n', " "));
                }
                Ok(out)
            })
            .expect("thread")
            .join();
        match out {
            Ok(Ok(o)) => println!("{o}"),
            Ok(Err(e)) => println!("ERROR\t{id}\t{e}"),
            Err(p) => println!("ERROR\t{id}\tpanic {}", p.downcast_ref::<String>().cloned().or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default().replace('\n', " ")),
        }
    }
}
