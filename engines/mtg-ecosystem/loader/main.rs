//! Benchmark loader (added, not part of mtg-ecosystem): loads the prepared positions, follows
//! their scripts or lets the project's own bot decide, and prints the board.
//! `mtg-kit subset CATALOG.json IDS.txt OUT.json` keeps the wanted cards of the compiled catalog;
//! `mtg-kit CARDS.tsv SUBSET.json positions.json rules PART OF [id]`, `... ai SEEDS PART OF [id]`.
use mtg_contracts::kir::CounterKind;
use mtg_contracts::{Catalog, Quantity};
use mtg_core::mana_advice::{PaymentAdvice, payment_advice};
use mtg_core::testkit::*;
use mtg_core::{
    BoardCard, BoardCommander, BoardExile, BoardHandle, BoardHost, BoardPermanent, BoardPermanentKind, BoardPlayer, BoardStart, BoardToken, Observation, Prepared, QueryResult, QueryValue,
    board_catalog,
};
use mtg_sim::policy::{Policy, PolicyMemory};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};

mod rec;

struct Card {
    id: String,
    layout: String,
    faces: Vec<(String, String)>,
}
type Cards = HashMap<String, Card>;

fn front(n: &str) -> String {
    n.split(" // ").next().unwrap_or("").trim_end_matches(" Token").to_lowercase()
}
fn same(a: &str, b: &str) -> bool {
    !a.is_empty() && front(a) == front(b)
}
fn s(v: &Value, k: &str) -> String {
    v[k].as_str().unwrap_or("").to_string()
}
fn i(v: &Value, k: &str) -> Option<i64> {
    v[k].as_i64()
}
fn b(v: &Value, k: &str) -> bool {
    v[k] == true
}
fn arr<'a>(v: &'a Value, k: &str) -> &'a [Value] {
    v[k].as_array().map_or(&[], Vec::as_slice)
}
fn strs(v: &Value, k: &str) -> Vec<String> {
    arr(v, k).iter().filter_map(|x| x.as_str().map(str::to_string)).collect()
}
fn color_word(c: mtg_contracts::Color) -> &'static str {
    use mtg_contracts::Color::*;
    match c {
        W => "White",
        U => "Blue",
        B => "Black",
        R => "Red",
        G => "Green",
        C => "Colorless",
    }
}
fn id_text(h: &Value) -> String {
    h.as_str().map(str::to_string).unwrap_or_else(|| h.to_string()).to_lowercase()
}
fn num(q: &Quantity) -> i64 {
    q.to_string().parse().unwrap_or(0)
}
fn cpu() -> f64 {
    std::fs::read_to_string("/proc/thread-self/schedstat").ok().and_then(|t| t.split(' ').next().and_then(|x| x.parse::<f64>().ok())).unwrap_or(0.0) / 1e9
}

#[derive(Clone, Debug)]
struct Obj {
    id: ObjectId,
    zone: Zone,
    owner: u8,
    ctrl: u8,
    /// The printed name, both faces.
    card: String,
    /// The name shown now.
    name: String,
    token: bool,
    tapped: bool,
    phased: bool,
    creature: bool,
    pt: (i64, i64),
    counters: Vec<String>,
}

fn counter(kind: &str) -> CounterKind {
    match kind.to_lowercase().as_str() {
        "+1/+1" => CounterKind::PlusOnePlusOne,
        "-1/-1" => CounterKind::MinusOneMinusOne,
        "loyalty" => CounterKind::Loyalty,
        "lore" => CounterKind::Lore,
        "stun" => CounterKind::Stun,
        "time" => CounterKind::Time,
        n => CounterKind::Named { name: n.into() },
    }
}
fn counter_name(k: &CounterKind) -> String {
    match k {
        CounterKind::PlusOnePlusOne => "P1P1".into(),
        CounterKind::MinusOneMinusOne => "M1M1".into(),
        CounterKind::Named { name } => name.to_uppercase(),
        CounterKind::Keyword { keyword } => format!("{keyword:?}").to_uppercase(),
        k => format!("{k:?}").to_uppercase(),
    }
}

struct Kit<'a> {
    g: Game,
    cat: &'a Catalog,
    cards: &'a Cards,
    names: HashMap<&'a str, &'a str>,
    memory: PolicyMemory,
    ids: HashMap<u32, String>,
    /// Pay with the engine's own payment advice before asking its bot (never for the player's runs).
    advised: bool,
    objs: Vec<Obj>,
    todo: VecDeque<Value>,
    now: Value,
    standing: Vec<String>,
    used: HashMap<String, u32>,
    targets: Vec<String>,
    played: HashSet<String>,
    start: u64,
    last: u64,
    check: String,
    attacks: bool,
    notes: Vec<String>,
    trace: bool,
    made: Vec<String>,
    seen: HashSet<(u32, u32)>,
}

fn step_word(t: &str) -> TurnStep {
    match t {
        "upkeep" => TurnStep::Upkeep,
        "draw" => TurnStep::Draw,
        "main1" => TurnStep::PrecombatMain,
        "combat_begin" => TurnStep::BeginningCombat,
        "attackers" => TurnStep::DeclareAttackers,
        "blockers" => TurnStep::DeclareBlockers,
        "damage" => TurnStep::CombatDamage,
        "main2" => TurnStep::PostcombatMain,
        "end" => TurnStep::End,
        o => panic!("step {o}"),
    }
}

impl Kit<'_> {
    fn turn(&self) -> u64 {
        self.g.state.rules.turn.number
    }
    fn step(&self) -> TurnStep {
        self.g.state.rules.turn.step
    }
    fn active(&self) -> u8 {
        self.g.state.rules.turn_owner.0
    }
    fn look(&mut self) {
        self.objs.clear();
        let r = &self.g.state.rules;
        let mut order: Vec<ObjectId> = vec![];
        for p in 0..4u8 {
            for c in r.libraries.get(&PlayerId(p)).into_iter().flatten() {
                if let Some(o) = r.objects.get(c) {
                    order.push(o.id)
                }
            }
        }
        let known: HashSet<u32> = order.iter().map(|o| o.card.0).collect();
        order.extend(r.objects.values().filter(|o| !known.contains(&o.id.card.0)).map(|o| o.id));
        for id in order {
            let Some(o) = r.objects.get(&id.card) else { continue };
            let token = r.tokens.contains_key(&id.card);
            let owner = r.cards.get(&id.card).map_or(o.default_controller.0, |c| c.owner.0);
            let printed = r.cards.get(&id.card).and_then(|c| self.names.get(c.oracle_id.as_str())).map(|n| n.to_string());
            let shown = self.g.copiable_definition(id).map(|d| d.name.clone()).unwrap_or_default();
            let ch = if o.zone == Zone::Battlefield { self.g.characteristics(id).ok() } else { None };
            let creature = ch.as_ref().is_some_and(|c| c.kind == CardKind::Creature || c.additional_types.contains(&CardKind::Creature));
            let x = Obj {
                id,
                zone: o.zone,
                owner,
                ctrl: o.controller.0,
                card: printed.unwrap_or(shown.clone()),
                name: if token { front_case(&shown) } else { shown },
                token,
                tapped: o.tapped,
                phased: o.phased_out.is_some(),
                creature,
                pt: ch.map_or((0, 0), |c| (c.power.as_ref().map_or(0, num), c.toughness.as_ref().map_or(0, num))),
                counters: o.counter_kinds().map(|k| format!("{} x {}", counter_name(&k), num(&o.counter_count(&k)))).collect(),
            };
            if token && x.zone == Zone::Battlefield && self.seen.insert((id.card.0, id.incarnation)) {
                self.made.push(format!("{}:{}", x.owner, front_case(&x.name)));
            }
            self.objs.push(x);
        }
    }
    fn at(&self, id: ObjectId) -> Option<&Obj> {
        self.objs.iter().find(|o| o.id.card == id.card)
    }
    fn faces(&self, o: &Obj) -> &[(String, String)] {
        self.cards.get(&o.card).map_or(&[], |c| &c.faces)
    }
    fn name(&self, id: ObjectId) -> String {
        self.at(id).map_or(format!("{id:?}"), |o| if o.zone == Zone::Battlefield { o.name.clone() } else { o.card.clone() })
    }
    fn called(&self, o: &Obj, n: &str) -> bool {
        same(&o.card, n) || same(&o.name, n) || self.faces(o).iter().any(|f| same(&f.0, n))
    }
    /// The stack, top first: (id, source, ability, trigger).
    fn stack(&self) -> Vec<(StackId, Option<ObjectId>, bool, bool)> {
        self.g.state.rules.stack.iter().rev().map(|e| (e.id, e.source, !e.kind.is_spell(), matches!(e.kind, StackKind::Triggered { .. }))).collect()
    }
    fn quiet(&self) -> bool {
        self.g.state.rules.stack.is_empty() && self.g.state.rules.pending_triggers.is_empty()
    }
    fn words(&self) -> Vec<String> {
        strs(&self.now, "choices").into_iter().chain(self.standing.iter().cloned()).collect()
    }
    fn says(&self, t: &str) -> bool {
        self.words().iter().any(|c| c.to_lowercase().contains(&t.to_lowercase()))
    }
    fn how(&self) -> String {
        s(&self.now, "how").to_lowercase()
    }
    fn due(&self, n: &Value) -> bool {
        let t = i(n, "turn").unwrap_or(0) as u64;
        let st = s(n, "step");
        let st = if !st.is_empty() {
            Some(step_word(&st))
        } else if t > 0 && !matches!(s(n, "do").as_str(), "attack" | "block") {
            Some(TurnStep::PrecombatMain)
        } else {
            None
        };
        self.turn() == self.start + t && st.is_none_or(|x| x == self.step())
    }
    fn begin(&mut self) {
        let Some(n) = self.todo.pop_front() else { return };
        self.now = n;
        self.used.clear();
        let c = s(&self.now, "card");
        if !c.is_empty() {
            self.played.insert(front(&c));
        }
        self.targets = strs(&self.now, "targets");
    }
    /// Options in the order the script's choices name them, choices not used yet first.
    fn ranked(&mut self, names: &[String], max: usize) -> Vec<usize> {
        let mut w = self.words();
        w.sort_by_key(|c| *self.used.get(c).unwrap_or(&0));
        let mut out: Vec<usize> = vec![];
        for c in w {
            let l = c.to_lowercase();
            let l = l.split_once(" targets ").map_or(&*l, |x| x.1);    // "seat 1 targets seat 0": not the one who aims
            let many = ["both", "three", "two", "seven"].iter().any(|x| l.contains(x));
            let mut hit: Vec<(usize, usize)> = vec![];
            for (k, n) in names.iter().enumerate() {
                let n = front(n);
                if n.is_empty() {
                    continue;
                }
                let at = l
                    .match_indices(&n)
                    .map(|x| x.0)
                    .find(|&k| k == 0 || !l.as_bytes()[k - 1].is_ascii_alphabetic())
                    .or_else(|| n.split(',').next().filter(|x| n.contains(',') && !x.is_empty()).and_then(|x| l.find(x)));
                if let Some(at) = at
                    && !out.contains(&k)
                    && (many || !hit.iter().any(|h| h.0 == at))
                {
                    hit.push((at, k))
                }
            }
            hit.sort_unstable();
            let before = out.len();
            for (_, k) in hit {
                if out.len() < max {
                    out.push(k)
                }
            }
            if out.len() > before {
                *self.used.entry(c).or_insert(0) += 1;
                if before == 0 && !many {
                    break;
                }
            }
        }
        out
    }
    fn find(&self, w: &str) -> Option<Candidate<Rules>> {
        let me = i(&self.now, "seat").unwrap_or(0) as u8;
        let obj = |o: &Obj| Candidate::Object { object: o.id };
        let on = |z: &dyn Fn(&Obj) -> bool, n: &str| self.objs.iter().find(|o| z(o) && self.called(o, n)).map(obj);
        match w.split_once(':') {
            Some(("seat", x)) => x.parse().ok().map(|x| Candidate::Player { player: PlayerId(x) }),
            Some(("name", n)) => on(&|o| o.zone == Zone::Battlefield && o.ctrl == me, n).or_else(|| on(&|o| o.zone == Zone::Battlefield, n)),
            Some(("spell", n)) => self.stack().iter().find(|e| !e.2 && e.1.and_then(|x| self.at(x)).is_some_and(|o| self.called(o, n))).map(|e| Candidate::Stack { stack: e.0 }),
            Some(("graveyard", r)) => {
                let (x, n) = r.split_once(':')?;
                let x: u8 = x.parse().ok()?;
                on(&|o| o.zone == Zone::Graveyard { owner: PlayerId(x) }, n)
            }
            _ => {
                let h = w.trim_start_matches("id:").to_lowercase();
                let c = self.ids.iter().find(|(_, x)| **x == h)?.0;
                self.objs.iter().find(|o| o.id.card.0 == *c).map(obj)
            }
        }
    }
    fn at_check(&self) -> bool {
        let (turn, here) = (self.turn(), self.step());
        let later = turn > self.start + self.last;
        let quiet = self.quiet();
        match self.check.as_str() {
            c if c.starts_with("turn:") => {
                let mut p = c.split(':').skip(1);
                let t = self.start + p.next().and_then(|x| x.parse::<u64>().ok()).unwrap_or(0);
                let st = p.next().map_or(TurnStep::PrecombatMain, step_word);
                turn > t || turn == t && here >= st && quiet
            }
            "after_script" => later || self.todo.is_empty() && quiet && turn == self.start + self.last && (!self.attacks || here > TurnStep::EndCombat),
            "end_of_turn" => later || quiet && here == TurnStep::End,
            "next_turn" => turn > self.start && (quiet && here >= TurnStep::Upkeep || here > TurnStep::Upkeep),
            "next_main" => turn > self.start && quiet && here == TurnStep::PrecombatMain,
            o => {
                let x: u8 = o.strip_prefix("end_of_seat:").and_then(|x| x.parse().ok()).unwrap_or(9);
                later && quiet && self.active() == x && here == TurnStep::End || turn > self.start + 5
            }
        }
    }
    /// The Oracle text of a permanent's `index`th activated ability: its lines with a cost, mana abilities left out.
    fn ability(&self, id: ObjectId, index: u32, mana: bool) -> String {
        let Some(o) = self.at(id) else { return String::new() };
        let face = self.faces(o).iter().find(|f| same(&f.0, &o.name)).or(self.faces(o).first()).cloned().unwrap_or_default();
        let kw = ["equip", "cycling", "crew", "level up", "fortify", "reconfigure", "outlast", "ninjutsu", "unearth", "station", "basic landcycling", "islandcycling", "swampcycling", "plainscycling", "mountaincycling", "forestcycling", "monstrosity", "adapt", "transmute", "scavenge", "embalm", "eternalize", "encore"];
        let v: Vec<&str> = face
            .1
            .split('\n')
            .filter(|l| {
                let low = l.to_lowercase();
                let is = l.split_once(':').is_some_and(|(c, _)| !c.contains('"') && !c.starts_with("When") && !c.contains('.') && (c.contains('{') || c.contains("Sacrifice") || c.contains("Pay") || c.contains("Remove") || c.contains("Discard") || c.contains("Exile") || c.contains("Tap") || c.contains("Return") || c.trim_start_matches(['+', '\u{2212}', '-']).parse::<i32>().is_ok() || c.ends_with('X')))
                    || kw.iter().any(|k| low.starts_with(k));
                let adds = l.split_once(": ").is_some_and(|(c, t)| t.starts_with("Add ") && !c.trim_start_matches(['+', '\u{2212}', '-']).parse::<i32>().is_ok());
                is && adds == mana
            })
            .collect();
        v.get(index as usize).map(|x| x.to_string()).unwrap_or_default()
    }
    fn show(&self, c: &Candidate<Rules>) -> String {
        match c {
            Candidate::Object { object } => self.name(*object),
            Candidate::Player { player } => format!("seat {}", player.0),
            Candidate::Stack { stack } => self.stack().iter().find(|e| e.0 == *stack).and_then(|e| e.1).map_or("stack".into(), |o| self.name(o)),
            Candidate::Trigger { trigger } => self.g.state.rules.pending_triggers.iter().map(|t| format!("{t:?}")).find(|t| t.contains(&format!("{trigger:?}"))).map_or(format!("{trigger:?}"), |t| self.objs.iter().find(|o| t.contains(&format!("{:?}", o.id))).map_or(format!("{trigger:?}"), |o| self.name(o.id))),
            Candidate::Color { color } => color_word(*color).into(),
            Candidate::CreatureType { kind } => kind.name().into(),
            Candidate::LandType { kind } => kind.name().into(),
            Candidate::CardType { kind } => format!("{kind:?}"),
            Candidate::CounterKind { counter } => counter_name(counter),
            Candidate::CastOption { label, instead, mana, .. } => format!("{label}{}{}", if *instead { " (instead)" } else { "" }, if mana.is_none() { " no mana" } else { "" }),
            Candidate::Modes { chosen_modes } => format!("modes {chosen_modes:?}"),
            Candidate::Flag { flag } => format!("{flag:?}"),
            Candidate::Replacement { choice: ReplacementOption::Effect { source: Some(o), .. } } => self.name(*o),
            Candidate::Action { action } => match action {
                Action::Cast { card } => format!("cast {}", self.name(*card)),
                Action::PlayLand { object, .. } => format!("land {}", self.name(*object)),
                Action::ActivateMana { object } => format!("mana {}", self.name(*object)),
                Action::ActivateAbility { object, ability } => format!("use {} {}", self.name(*object), ability.printed_index().map_or("granted".into(), |k| format!("[{k}] {}", self.ability(*object, k, false)))),
                Action::Pass => "pass".into(),
                a => format!("{a:?}"),
            },
            o => format!("{o:?}"),
        }
    }
    fn observation(&self, seat: PlayerId) -> Result<Observation, String> {
        match self.g.observe(seat, Budget::unlimited()) {
            QueryResult::Complete(QueryValue::Observation(o)) => Ok(o),
            QueryResult::Rejected(e) => Err(format!("view: {e:?}")),
            _ => Err("no view".into()),
        }
    }
    fn bot(&mut self, d: &Decision<Rules>) -> Result<Answer, String> {
        let o = self.observation(d.player)?;
        if self.advised && let Some(a) = pay(self.cat, &o) && d.check(&a).is_ok() {
            return Ok(a);
        }
        self.memory.choose_with_game(self.cat, Policy::Develop, &o, &self.g)
    }
    /// The next source for a payment: the ones the script names, or for a mana ability's own cost any other.
    fn tap(&self, d: &Decision<Rules>, named: bool) -> Option<Answer> {
        let Shape::Pay { cost, pool, step: PayStep::Produce { sources, .. }, .. } = &d.shape else { return None };
        let have: i64 = pool.0.iter().map(|m| num(&m.amount)).sum();
        if have >= num(&cost.generic) + cost.colored.len() as i64 {
            return Some(Answer::Pay { pay: PayAnswer::Finish { undo_on_failure: true } });
        }
        let card = s(&self.now, "card");
        let words = self.words().join(" ").to_lowercase();
        let ok = |x: &&ManaSource| match &d.candidates[x.candidate as usize] {
            Candidate::Action { action: Action::ActivateMana { object } } => {
                let n = self.name(*object);
                if named { words.contains(&front(&n)) } else { !same(&n, &card) }
            }
            _ => false,
        };
        let x = sources.iter().find(ok)?;
        let want = cost.colored.first();
        let k = x.options.iter().position(|o| o.outputs.iter().any(|m| want.is_some_and(|c| m.contains(c)))).unwrap_or(0);
        let out = x.options[k].outputs.iter().position(|m| want.is_some_and(|c| m.contains(c))).unwrap_or(0);
        Some(Answer::Pay { pay: PayAnswer::Activate { source: x.candidate, option: Some(k as u32), output: Some(out as u32), takes: vec![] } })
    }
    /// Whether the engine's advice can pay what this answer leads to.
    fn payable(&self, d: &Decision<Rules>, k: u32) -> bool {
        let mut g = self.g.fork();
        if g.respond(d.player, d.id, Answer::Pick { picks: vec![vec![k]] }).is_err() {
            return false;
        }
        let Advance::AwaitingDecision(_) = g.advance(Budget::unlimited()) else { return false };
        matches!(g.observe(d.player, Budget::unlimited()), QueryResult::Complete(QueryValue::Observation(o)) if pay(self.cat, &o).is_some())
    }
    /// Whether a cast the engine offers can be finished: tried on a copy of the game, paid with
    /// the engine's own payment advice (the engine offers casts before it looks at the mana).
    fn can(&self, seat: PlayerId, k: usize, d: &Decision<Rules>, card: ObjectId) -> bool {
        let mut g = self.g.fork();
        if g.respond(seat, d.id, Answer::Pick { picks: vec![vec![k as u32]] }).is_err() {
            return false;
        }
        let mut memory = PolicyMemory::default();
        for _ in 0..80 {
            let d = match g.advance(Budget::unlimited()) {
                Advance::AwaitingDecision(d) => d,
                Advance::Suspended { .. } => continue,
                _ => return false,
            };
            if d.reason == Reason::Priority {
                return g.state.rules.stack.iter().any(|e| e.source.is_some_and(|s| s.card == card.card));
            }
            let QueryResult::Complete(QueryValue::Observation(o)) = g.observe(d.player, Budget::unlimited()) else { return false };
            let a = pay(self.cat, &o).filter(|a| d.check(a).is_ok());
            let a = match a.map_or_else(|| memory.choose_with_game(self.cat, Policy::Develop, &o, &g), Ok) {
                Ok(a) => a,
                Err(_) => return false,
            };
            if g.respond(d.player, d.id, a).is_err() {
                return false;
            }
        }
        false
    }
    fn priority(&mut self, d: &Decision<Rules>) -> Answer {
        let seat = d.player.0;
        loop {
            let Some(n) = self.todo.front().cloned() else { return d.pass() };
            let stack = self.stack();
            let timely = match n["in_response_to"].as_str() {
                Some(x) => stack.first().is_some_and(|t| {
                    let trig = x.starts_with("trigger:");
                    let w = x.trim_start_matches("trigger:");
                    trig == t.2 && t.1.and_then(|o| self.at(o)).is_some_and(|o| self.called(o, w))
                }),
                None => self.quiet(),
            };
            let what = s(&n, "do");
            if i(&n, "seat") != Some(i64::from(seat)) || !timely || !self.due(&n) || matches!(what.as_str(), "attack" | "block") {
                return d.pass();
            }
            let name = s(&n, "card");
            let from = s(&n, "from");
            let me = PlayerId(seat);
            self.now = n.clone();
            let how = self.how();
            let ab = s(&n, "ability").replace('\u{2212}', "-").to_lowercase();
            let mut best: Option<(i32, usize)> = None;
            let mut seen = 0;
            for (k, c) in d.candidates.iter().enumerate() {
                let Candidate::Action { action } = c else { continue };
                let id = match action {
                    Action::PlayLand { object, .. } | Action::PlayLandBackFace { object, .. } | Action::TurnFaceUp { object, .. } | Action::ActivateMana { object } | Action::ActivateAbility { object, .. } => *object,
                    Action::Cast { card } | Action::CastBackFace { card } | Action::CastFused { card } | Action::CastGranted { card, .. } | Action::CastFaceDown { card, .. } | Action::ExileFromHand { card } => *card,
                    Action::UnlockDoor { permanent, .. } => *permanent,
                    Action::Pass => continue,
                };
                let Some(o) = self.at(id).cloned() else { continue };
                let zone_ok = match from.as_str() {
                    "" => true,
                    "hand" => o.zone == Zone::Hand { owner: me },
                    "graveyard" => matches!(o.zone, Zone::Graveyard { .. }),
                    "exile" => o.zone == Zone::Exile,
                    "library" => matches!(o.zone, Zone::Library { .. }),
                    "command" => matches!(o.zone, Zone::Command { .. }),
                    _ => true,
                };
                if !self.called(&o, &name) || !zone_ok {
                    continue;
                }
                let faces = self.faces(&o).to_vec();
                let back = faces.len() > 1 && same(&faces[1].0, &name) && !same(&faces[0].0, &name);
                let sc = match (action, what.as_str()) {
                    (Action::PlayLand { .. }, "play_land") => 5 - 100 * i32::from(back),
                    (Action::PlayLandBackFace { .. }, "play_land") => if back { 6 } else { -500 },
                    (Action::CastFaceDown { .. }, "cast") => if how.starts_with("face down") { 20 } else { -500 },
                    (_, "cast") if how.starts_with("face down") => continue,
                    (Action::Cast { .. }, "cast") => 10 - 100 * i32::from(back || how == "adventure"),
                    (Action::CastBackFace { .. }, "cast") => if back || how == "adventure" { 12 } else { -500 },
                    (Action::CastFused { .. }, "cast") => -90,
                    (Action::CastGranted { face, .. }, "cast") => (if how.contains("without") { 15 } else { 8 }) - 100 * i32::from((format!("{face:?}") == "Back") != back),
                    (Action::TurnFaceUp { .. }, "turn_up") => 5,
                    (Action::ExileFromHand { .. }, "activate") => 1,
                    (Action::UnlockDoor { .. }, "activate") => 1,
                    (Action::ActivateAbility { .. } | Action::ActivateMana { .. }, "activate") => {
                        seen += 1;
                        let (t, k) = match action {
                            Action::ActivateAbility { ability, .. } => ability.printed_index().map_or((String::new(), 9), |k| (self.ability(id, k, false), k as i32)),
                            _ => (self.ability(id, 0, true), 20),
                        };
                        let t = t.replace('\u{2212}', "-").to_lowercase();
                        let mut sc = -k;
                        if !ab.is_empty() && t.contains(&ab) { sc += 100 }
                        for x in ab.split(|c: char| !c.is_alphanumeric()).filter(|x| x.len() > 3) {
                            if t.contains(x) { sc += 6 }
                        }
                        if let Some((l, _)) = ab.split_once(':') && l.len() < 5 && t.starts_with(&format!("{l}:")) { sc += 60 }
                        if self.trace { eprintln!("   ability {k}: {sc} {t}") }
                        sc
                    }
                    _ => continue,
                };
                if best.is_none_or(|(b, _)| sc > b) {
                    best = Some((sc, k))
                }
            }
            if seen > 1 && let Some((_, k)) = best {
                self.notes.push(format!("{seen} abilities of {name}, took {}", self.show(&d.candidates[k])));
            }
            match best {
                Some((sc, k)) if sc > -80 => {
                    self.begin();
                    if let Ok(o) = self.observation(d.player) {
                        self.memory.external_priority(&o.view);
                    }
                    return Answer::Pick { picks: vec![vec![k as u32]] };
                }
                _ if b(&n, "refused") => {
                    self.todo.pop_front();
                    continue;
                }
                _ => {
                    let t = format!("not offered: {what} {name}");
                    if !self.notes.contains(&t) {
                        self.notes.push(t)
                    }
                    return d.pass();
                }
            }
        }
    }
    fn declare(&mut self, d: &Decision<Rules>) -> Answer {
        let attack = d.reason == Reason::Attackers;
        let Shape::Declare(p) = &d.shape else { return Answer::Pick { picks: vec![] } };
        let mut picks: Vec<Vec<u32>> = vec![vec![]; p.rows.len()];
        let what = if attack { "attack" } else { "block" };
        if self.todo.front().is_some_and(|n| s(n, "do") == what && i(n, "seat") == Some(i64::from(d.player.0)) && self.due(n)) {
            self.begin();
            for x in arr(&self.now.clone(), if attack { "attackers" } else { "blocks" }) {
                let (from, to) = if attack { (s(x, "id"), s(x, "defender")) } else { (s(x, "blocker"), s(x, "attacker")) };
                let to = self.find(&to).and_then(|c| d.index(&c));
                let row = p.rows.iter().position(|r| {
                    let c = &d.candidates[r.subject as usize];
                    picks[p.rows.iter().position(|q| std::ptr::eq(q, r)).unwrap()].is_empty()
                        && match from.strip_prefix("name:") {
                            Some(n) => same(&self.show(c), n),
                            None => self.find(&from).as_ref() == Some(c),
                        }
                });
                match (row, to) {
                    (Some(r), Some(t)) if p.rows[r].allowed.contains(&t) => picks[r].push(t),
                    _ => self.notes.push(format!("cannot {what} with {from}")),
                }
            }
        }
        Answer::Pick { picks }
    }
    /// The script's answer; `None` leaves the question to the bot.
    fn answer(&mut self, d: &Decision<Rules>) -> Option<Answer> {
        let how = self.how();
        let pick = |v: Vec<Vec<u32>>| Some(Answer::Pick { picks: v });
        let flag = |f: Flag| d.pick_one(&Candidate::Flag { flag: f }).ok();
        let yes = if self.says("never") || self.says("keep it in hand") { false } else if self.says(": yes") { true } else { !self.says(": no") };
        match (&d.reason, &d.shape) {
            (Reason::Priority, _) => Some(self.priority(d)),
            (Reason::Attackers | Reason::Blockers, _) => Some(self.declare(d)),
            (Reason::AnnounceX, Shape::Number { min, max }) => {
                let x = i(&self.now, "x").unwrap_or(0).max(num(min)).min(max.as_ref().map_or(i64::MAX, num));
                Some(Answer::Number { value: Quantity::from(x) })
            }
            (Reason::ManaAbility { .. }, Shape::Pick { slots, .. }) if !s(&self.now, "ability").is_empty() && slots.len() == 1 => {
                let ab = s(&self.now, "ability").to_lowercase();
                let src = self.objs.iter().find(|o| self.called(o, &s(&self.now, "card")) && o.zone == Zone::Battlefield).map(|o| o.id)?;
                let hit = slots[0].allowed.iter().copied().find(|&k| match &d.candidates[k as usize] {
                    Candidate::ManaAbility { ability } => format!("{ability:?}").split(|c: char| !c.is_ascii_digit()).find_map(|x| x.parse::<u32>().ok()).is_some_and(|n| format!("{ability:?}").contains("Printed") && self.ability(src, n, true).to_lowercase().contains(&ab)),
                    _ => false,
                })?;
                pick(vec![vec![hit]])
            }
            (Reason::Mana { .. }, _) if self.says("pay with") => self.tap(d, true),
            (Reason::Mana { source: Some(_), .. }, _) if self.advised && !s(&self.now, "ability").is_empty() => self.tap(d, false),
            (Reason::Mana { .. } | Reason::SpendMana { .. } | Reason::ManaAbility { .. } | Reason::ManaCostChoices | Reason::OrderCosts, _) => None,
            (Reason::OpeningHand { .. }, _) => flag(Flag::Keep),
            (Reason::CommanderReturn { .. }, _) => flag(if yes { Flag::CommandZone } else { Flag::Destination }),
            (Reason::Targets { .. }, Shape::Pick { slots, .. }) => {
                if self.targets.is_empty() {
                    let mine = self.stack().first().and_then(|e| e.1).map(|o| self.name(o)).unwrap_or_default();
                    if self.played.contains(&front(&mine)) {
                        self.targets = strs(&self.now, "targets");
                    }
                }
                let mut left = self.targets.clone();
                let mut picks: Vec<Vec<u32>> = vec![vec![]; slots.len()];
                let mut any = false;
                for (k, slot) in slots.iter().enumerate() {
                    while picks[k].len() < slot.max as usize {
                        let hit = left.iter().position(|t| self.find(t).and_then(|c| d.index(&c)).is_some_and(|c| slot.allowed.contains(&c) && !picks[k].contains(&c)));
                        let Some(h) = hit else { break };
                        let t = left.remove(h);
                        picks[k].push(d.index(&self.find(&t)?)?);
                        any = true;
                    }
                }
                self.targets = left;
                if any {
                    return pick(picks);
                }
                let names: Vec<String> = d.candidates.iter().map(|c| self.show(c)).collect();
                self.fill(d, slots, &names, yes)
            }
            (Reason::ChooseModes, _) => {
                let src = self.stack().first().and_then(|e| e.1).and_then(|o| self.at(o)).cloned();
                let texts: Vec<String> = src.map(|o| self.faces(&o).iter().flat_map(|f| f.1.split('\n').filter(|l| l.starts_with('•')).map(str::to_lowercase).collect::<Vec<_>>()).collect()).unwrap_or_default();
                let say: Vec<String> = strs(&self.now, "choices").into_iter().chain([how.clone()]).flat_map(|c| c.to_lowercase().split(' ').map(|x| x.trim_matches(|c: char| !c.is_alphanumeric()).to_string()).collect::<Vec<_>>()).filter(|w| w.len() > 3).collect();
                let score = |m: u8| say.iter().filter(|w| texts.get(usize::from(m)).is_some_and(|t| t.contains(*w))).count() as i32;
                let all = d.mode_answers();
                let both = how == "both modes";
                all.into_iter().max_by_key(|(m, _)| if both { m.len() as i32 * 100 } else { m.iter().map(|x| score(*x)).sum::<i32>() * 10 - m.len() as i32 }).map(|x| x.1)
            }
            (Reason::AdditionalCosts, Shape::Pick { slots, .. }) => {
                let twice = how.contains("twice");
                let mut picks = vec![];
                for slot in slots {
                    let ranked = slot.allowed.iter().copied().max_by_key(|&k| match &d.candidates[k as usize] {
                        Candidate::CastOption { label, instead, mana, .. } => {
                            let l = label.to_lowercase();
                            let first = l.split([' ', '\u{2014}']).next().unwrap_or("").to_string();
                            if !first.is_empty() && (how.contains(&first) || how.contains("kick") && l.contains("kick")) {
                                3
                            } else if *instead && (how.starts_with("without") && mana.is_none() || how.starts_with("exile")) {
                                2
                            } else {
                                -i32::from(*instead)
                            }
                        }
                        c => i32::from(self.words().iter().any(|w| w.to_lowercase().contains(&front(&self.show(c))))),
                    });
                    let good = ranked.is_some_and(|k| match &d.candidates[k as usize] {
                        Candidate::CastOption { label, instead, mana, .. } => {
                            let l = label.to_lowercase();
                            let first = l.split([' ', '\u{2014}']).next().unwrap_or("").to_string();
                            !first.is_empty() && (how.contains(&first) || how.contains("kick") && l.contains("kick")) || *instead && (how.starts_with("without") && mana.is_none() || how.starts_with("exile"))
                        }
                        _ => false,
                    });
                    picks.push(match ranked {
                        Some(k) if good => vec![k; if twice { slot.max.min(2) as usize } else { 1 }],
                        Some(k) if slot.min > 0 => vec![k],
                        _ => vec![],
                    });
                }
                pick(picks)
            }
            (Reason::OptionalAttackCosts, Shape::Pick { slots, .. }) if !self.says("pay") && !self.says(": yes") => pick(slots.iter().map(|_| vec![]).collect()),
            (_, Shape::Number { min, max }) => {
                let w = self.words().join(" ").to_lowercase();
                let w = ["seat 0", "seat 1", "seat 2", "seat 3"].iter().fold(w, |w, x| w.replace(x, ""));
                let n = w.split(|c: char| !c.is_ascii_digit()).find_map(|x| x.parse::<i64>().ok()).or_else(|| ["zero", "one", "two", "three", "four", "five", "six", "seven"].iter().position(|x| w.contains(x)).map(|x| x as i64));
                n.map(|n| Answer::Number { value: Quantity::from(n.max(num(min)).min(max.as_ref().map_or(i64::MAX, num))) })
            }
            (_, Shape::Order { items, min, max }) => {
                let names: Vec<String> = items.iter().map(|&k| self.show(&d.candidates[k as usize])).collect();
                let mut r = self.ranked(&names, *max as usize);
                for k in 0..items.len() {
                    if !r.contains(&k) && r.len() < *max as usize && (r.len() < *min as usize || min == max) {
                        r.push(k)
                    }
                }
                Some(Answer::Order { order: r.iter().map(|&k| items[k]).collect() })
            }
            (_, Shape::Distribute { buckets, total, .. })
                if buckets.iter().any(|x| matches!(&d.candidates[x.candidate as usize], Candidate::Color { color } if self.says(color_word(*color)))) =>
            {
                let named = |x: &Bucket| matches!(&d.candidates[x.candidate as usize], Candidate::Color { color } if self.says(color_word(*color)));
                Some(Answer::Distribute { amounts: buckets.iter().map(|x| if named(x) { total.clone().min(x.max.clone()) } else { x.min.clone() }).collect() })
            }
            (_, Shape::Distribute { default_amounts, .. } | Shape::CombatDistribute { default_amounts, .. }) => Some(Answer::Distribute { amounts: default_amounts.clone() }),
            (_, Shape::Pick { slots, .. }) => {
                if d.candidates.iter().all(|c| matches!(c, Candidate::Flag { .. })) {
                    // "pay ...: no" is about someone else's trigger, never the player's own.
                    let own = self.stack().first().and_then(|e| e.1).and_then(|o| self.at(o)).is_some_and(|o| o.ctrl == d.player.0);
                    let pay = self.says("pay") && self.says(": no") && !self.says(": yes");
                    let yes = yes || pay && own;
                    return flag(if yes && (!pay || own) { Flag::Accept } else { Flag::Decline });
                }
                if matches!(d.reason, Reason::LibraryPartition { .. }) && self.says("top") {
                    return pick(slots.iter().map(|_| vec![]).collect());
                }
                let names: Vec<String> = d.candidates.iter().map(|c| self.show(c)).collect();
                self.fill(d, slots, &names, yes)
            }
            _ => None,
        }
    }
    fn fill(&mut self, d: &Decision<Rules>, slots: &[Slot], names: &[String], yes: bool) -> Option<Answer> {
        let mut picks = vec![];
        let mut any = false;
        let mut gone: Vec<u32> = vec![];
        for slot in slots {
            let open: Vec<u32> = slot.allowed.iter().copied().filter(|k| !gone.contains(k)).collect();
            let sub: Vec<String> = open.iter().map(|&k| names[k as usize].clone()).collect();
            let r = self.ranked(&sub, slot.max as usize);
            any |= !r.is_empty();
            let v: Vec<u32> = r.iter().map(|&k| open[k]).collect();
            gone.extend(&v);
            picks.push(v);
        }
        let a = Answer::Pick { picks };
        if any && d.check(&a).is_ok() {
            return Some(a);
        }
        // "Decline" beside the things to accept: cast this card, or pay this cost.
        if !any && yes && slots.len() == 1 && d.index(&Candidate::Flag { flag: Flag::Decline }).is_some() {
            let real: Vec<u32> = slots[0].allowed.iter().copied().filter(|&k| !matches!(d.candidates[k as usize], Candidate::Flag { .. })).collect();
            let costs = real.iter().all(|&k| matches!(d.candidates[k as usize], Candidate::CostOutcome { .. }));
            if let Some(k) = real.iter().copied().find(|&k| !costs || self.payable(d, k)) {
                return Some(Answer::Pick { picks: vec![vec![k]] });
            }
        }
        if !any && let Some(k) = d.index(&Candidate::Flag { flag: if yes { Flag::Accept } else { Flag::Decline } }) {
            return Some(Answer::Pick { picks: vec![vec![k]] });
        }
        if yes && self.says(": yes") {
            let all = Answer::Pick { picks: slots.iter().map(|x| x.allowed.iter().copied().take(x.max as usize).collect()).collect() };
            if d.check(&all).is_ok() {
                return Some(all);
            }
        }
        if !yes {
            let none = Answer::Pick { picks: slots.iter().map(|_| vec![]).collect() };
            if d.check(&none).is_ok() {
                return Some(none);
            }
        }
        None
    }
    fn board(&mut self, id: &str, seed: u64, secs: f64, winner: Option<u8>, cast: &(u8, BTreeSet<String>)) -> Value {
        let seats: Vec<Value> = (0..4u8)
            .map(|x| {
                let me = PlayerId(x);
                let zone = |z: Zone| -> Vec<String> { self.objs.iter().filter(|o| o.zone == z && o.owner == x && !o.token).map(|o| o.card.clone()).collect() };
                let p = &self.g.state.rules.players[usize::from(x)];
                let live = p.status == PlayerStatus::Live;
                json!({
                    "in_game": live && winner.is_none_or(|w| w == x), "life": num(&p.life),
                    "castable": if cast.0 == x { cast.1.iter().cloned().collect::<Vec<_>>() } else { vec![] },
                    "hand": zone(Zone::Hand { owner: me }), "library": zone(Zone::Library { owner: me }), "graveyard": zone(Zone::Graveyard { owner: me }),
                    "exile": zone(Zone::Exile), "command": zone(Zone::Command { owner: me }),
                    "battlefield": self.objs.iter().filter(|o| o.zone == Zone::Battlefield && o.ctrl == x && !o.phased).map(|o| json!({"name": o.name, "counters": format!("[{}]", o.counters.join(", ")), "token": o.token, "tapped": o.tapped, "creature": o.creature, "power": o.pt.0, "toughness": o.pt.1})).collect::<Vec<_>>()
                })
            })
            .collect();
        json!({"id": id, "seed": seed, "active": self.active(), "seconds": secs, "seats": seats})
    }
}
/// The next step of the engine's own payment advice.
fn pay(cat: &Catalog, o: &Observation) -> Option<Answer> {
    let d = o.decision.as_ref()?;
    if !matches!(d.shape, Shape::Pay { .. }) {
        return None;
    }
    match payment_advice(cat, o)? {
        PaymentAdvice::Answer { answer, .. } => Some(answer),
        PaymentAdvice::Plan { activations, taps, .. } => match activations.into_iter().next() {
            Some(a) => {
                let source = d.index(&Candidate::Action { action: Action::ActivateMana { object: a.source } })?;
                Some(Answer::Pay { pay: PayAnswer::Activate { source, option: Some(a.option), output: a.output, takes: vec![] } })
            }
            None if !taps.is_empty() => Some(Answer::Pay { pay: PayAnswer::Tap { picks: taps } }),
            None => None,
        },
    }
}
fn front_case(n: &str) -> String {
    n.split(" // ").next().unwrap_or("").trim_end_matches(" Token").to_string()
}

fn run(cards: &Cards, cat: &Catalog, p: &Value, ai: bool, seed: u64, trace: bool, limit: f64) -> Result<(), String> {
    let id = s(p, "id");
    let have: HashSet<&str> = cat.definitions.iter().map(|d| d.oracle_id.as_str()).collect();
    let mut bytes = [7u8; 32];
    bytes[..8].copy_from_slice(&(seed * 7919).to_le_bytes());
    let active = PlayerId(i(p, "active").unwrap_or(0) as u8);
    let start = i(p, "turn").unwrap_or(21) as u64;
    let mut lacking = BTreeSet::new();
    let mut next = 0u32;
    // Every card's handle is its number; a permanent's own id in the position is kept beside it.
    let mut ids: HashMap<u32, String> = HashMap::new();
    let mut owned: HashMap<(u8, String), BoardHandle> = HashMap::new();
    let mut order: Vec<Vec<(String, u32)>> = vec![vec![]; 4];
    let mut players: Vec<BoardPlayer> = vec![];
    let mut battlefield: Vec<BoardPermanent> = vec![];
    let mut hosts: Vec<(usize, String)> = vec![];
    let mut token_ids: Vec<u32> = vec![];
    let hand = |n: u32| BoardHandle(format!("{n:05}"));
    let find = |n: &str| cards.get(n).map(|c| c.id.clone()).ok_or(format!("no card {n}"));
    for (k, pl) in arr(p, "players").iter().enumerate() {
        let me = k as u8;
        let mut one = BoardPlayer { life: Quantity::from(i(pl, "life").unwrap_or(40)), starting_life: Quantity::from(40), ..Default::default() };
        if let Some(n) = i(pl, "poison").filter(|&n| n > 0) {
            one.counters.insert(mtg_contracts::kir::PlayerCounterKind::Poison, Quantity::from(n));
        }
        for z in ["command", "library", "hand", "graveyard", "exile"] {
            for n in strs(pl, z) {
                let oracle = find(&n)?;
                if !have.contains(oracle.as_str()) {
                    lacking.insert(n.clone());
                }
                next += 1;
                owned.entry((me, n)).or_insert(hand(next));
                order[k].push((oracle.clone(), next));
                let c = BoardCard { handle: hand(next), oracle_id: oracle, counters: vec![], exiled: (z == "exile").then_some(BoardExile::FaceUp), unexplained: vec![] };
                match z {
                    "command" => &mut one.command,
                    "library" => &mut one.library,
                    "hand" => &mut one.hand,
                    "graveyard" => &mut one.graveyard,
                    _ => &mut one.exile,
                }
                .push(c);
            }
        }
        for x in arr(pl, "battlefield") {
            let n = s(x, "name");
            next += 1;
            let owner = i(x, "owner").map_or(me, |o| o as u8);
            let kind = if x["token"].is_object() {
                let t = &x["token"];
                token_ids.push(next);
                BoardPermanentKind::Token(Box::new(BoardToken {
                    name: n.clone(),
                    legendary: false,
                    snow: false,
                    world: false,
                    types: vec![CardKind::Creature],
                    subtypes: s(t, "types").split(' ').skip(1).map(str::to_string).collect(),
                    colors: s(t, "colors").chars().map(|c| serde_json::from_value(json!(c.to_string())).unwrap()).collect(),
                    power: i(t, "power").map(Quantity::from),
                    toughness: i(t, "toughness").map(Quantity::from),
                    keywords: Some(vec![]),
                    text: Some(String::new()),
                    makers: vec![],
                }))
            } else {
                let oracle = find(&n)?;
                if !have.contains(oracle.as_str()) {
                    lacking.insert(n.clone());
                }
                order[usize::from(owner)].push((oracle.clone(), next));
                BoardPermanentKind::Card { oracle_id: oracle }
            };
            if !x["id"].is_null() {
                ids.insert(next, id_text(&x["id"]));
            }
            if !x["attached_to"].is_null() {
                hosts.push((battlefield.len(), id_text(&x["attached_to"])));
            }
            owned.entry((me, n)).or_insert(hand(next));
            let sick = b(x, "sick");
            battlefield.push(BoardPermanent {
                handle: hand(next),
                kind,
                owner: PlayerId(owner),
                controller: PlayerId(me),
                entered_this_turn: sick,
                ready: !sick,
                tapped: b(x, "tapped"),
                damage: Quantity::from(0),
                counters: x["counters"].as_object().map_or(vec![], |c| c.iter().map(|(k, n)| (k.to_lowercase(), Quantity::from(n.as_i64().unwrap_or(0)))).collect()),
                attached_to: None,
                marks: Default::default(),
                unknown_marks: vec![],
                back_face: false,
                face_down: None,
                phased_out: false,
                remembered: vec![],
                nothing_chosen: false,
                no_effect_running: false,
                dealt_damage: false,
                world_order: None,
                links: vec![],
                nothing_exiled: false,
                merged: vec![],
                unexplained: vec![],
            });
        }
        players.push(one);
    }
    if !lacking.is_empty() {
        return Err(format!("not supported: {}", lacking.into_iter().collect::<Vec<_>>().join("; ")));
    }
    for (at, host) in hosts {
        let h = *ids.iter().find(|(_, h)| **h == host).ok_or("no host")?.0;
        battlefield[at].attached_to = Some(BoardHost::Permanent(hand(h)));
    }
    let mut first: HashSet<String> = HashSet::new();
    for (k, pl) in arr(p, "players").iter().enumerate() {
        for n in strs(pl, "commanders") {
            let Some(h) = owned.get(&(k as u8, n.clone())) else { continue };
            first.insert(h.0.clone());
            let damage = arr(p, "players").iter().enumerate().flat_map(|(x, q)| arr(q, "commander_damage").iter().map(move |d| (x, d)));
            players[k].commanders.push(BoardCommander {
                card: h.clone(),
                casts: Quantity::from(pl["commander_casts"][&n].as_i64().unwrap_or(0)),
                damage: damage.filter(|(_, d)| i(d, "from") == Some(k as i64) && s(d, "card") == n).map(|(x, d)| (PlayerId(x as u8), Quantity::from(i(d, "damage").unwrap_or(0)))).collect(),
            });
        }
    }
    // The engine numbers each player's cards commanders first, then by Oracle ID and handle, and tokens apart.
    let mut to: HashMap<u32, u32> = token_ids.iter().enumerate().map(|(n, h)| (*h, (1u32 << 31) + n as u32)).collect();
    let mut seats: Seats<BoardPlayer> = Seating::of(4)?.seats(|_| BoardPlayer::default());
    for (k, x) in players.into_iter().enumerate() {
        seats[k] = x;
    }
    let board = BoardStart {
        seats, active, turn: start, round: start.div_ceil(4), step: TurnStep::PrecombatMain,
        lands_played: i(&p["players"][usize::from(active.0)], "lands_played").unwrap_or(0) as u32,
        day_night: None, battlefield, unexplained: vec![],
    };
    let own = board_catalog(cat, &board)?;
    let ready = Prepared::admit_board(own, board, bytes, None).map_err(|e| format!("board refused: {e}"))?;
    let g = Game::with_trace(ready, TraceMode::Off);
    for (k, list) in order.iter_mut().enumerate() {
        list.sort_by_key(|(o, h)| (!first.contains(&hand(*h).0), o.clone(), hand(*h).0));
        let mut mine: Vec<&CardSetup> = g.config().cards.iter().filter(|c| usize::from(c.owner.0) == k).collect();
        mine.sort_by_key(|c| c.id);
        for ((o, h), c) in list.iter().zip(mine) {
            assert_eq!(*o, c.oracle_id, "card numbers");
            to.insert(*h, c.id.0);
        }
    }
    let ids: HashMap<u32, String> = ids.into_iter().map(|(h, x)| (to[&h], x)).collect();
    let todo: VecDeque<Value> = arr(p, "script").iter().cloned().collect();
    let scripted = !todo.is_empty();
    let names: HashMap<&str, &str> = cards.iter().map(|(n, c)| (c.id.as_str(), n.as_str())).collect();
    let mut k = Kit {
        g, cat, cards, names, memory: PolicyMemory::default(), ids, advised: !ai, objs: vec![], now: Value::Null, standing: strs(p, "choices"), used: HashMap::new(), targets: vec![], played: HashSet::new(),
        start, last: todo.iter().map(|t| i(t, "turn").unwrap_or(0) as u64).max().unwrap_or(0), check: s(p, "check_at"),
        attacks: todo.iter().any(|t| s(t, "do") == "attack"), todo, notes: vec![], trace, made: vec![], seen: HashSet::new(),
    };
    let t0 = cpu();
    let mut winner = None;
    let mut cast = (9, BTreeSet::new());
    for n in 0.. {
        let d = match k.g.advance(Budget::unlimited()) {
            Advance::AwaitingDecision(d) => d,
            Advance::Suspended { .. } => continue,
            Advance::Finished { winner: w } => {
                winner = Some(w.0);
                break;
            }
            Advance::Draw => {
                k.notes.push("the game was drawn".into());
                break;
            }
            Advance::Fault(e) => {
                k.notes.push(format!("engine stopped: {e}"));
                break;
            }
        };
        k.look();
        if d.reason == Reason::Priority {
            while k.todo.front().is_some_and(|n| s(n, "do") == "block" && (k.turn() == k.start + i(n, "turn").unwrap_or(0) as u64 && k.step() >= TurnStep::DeclareBlockers || k.turn() > k.start + i(n, "turn").unwrap_or(0) as u64)) {
                k.begin();
            }
            if k.at_check() {
                cast = (d.player.0, d.candidates.iter().enumerate().filter_map(|(n, c)| match c {
                    Candidate::Action { action: Action::Cast { card } | Action::CastBackFace { card } | Action::CastFused { card } | Action::CastGranted { card, .. } | Action::CastFaceDown { card, .. } } => k.at(*card).filter(|_| k.can(d.player, n, &d, *card)).map(|o| o.card.clone()),
                    _ => None,
                }).collect());
                break;
            }
        }
        if n > 6000 || cpu() - t0 > limit {
            k.notes.push(format!("stopped after {n} decisions"));
            break;
        }
        let seat = d.player.0;
        let src = k.stack().first().and_then(|e| e.1).map(|o| front(&k.name(o)));
        let mine = ai
            && match d.reason {
                Reason::Priority | Reason::Attackers | Reason::Blockers => seat == 0 || !scripted,
                _ => seat == 0 || !scripted || !src.is_some_and(|n| k.played.contains(&n)),
            };
        let mut why = "script";
        let mut a = if mine { None } else { k.answer(&d) };
        if let Some(x) = &a
            && let Err(e) = d.check(x)
        {
            k.notes.push(format!("script answer refused: {e}"));
            a = None;
        }
        let a = match a {
            Some(a) => a,
            None => {
                why = "bot";
                match k.bot(&d) {
                    Ok(a) => a,
                    Err(e) => {
                        k.notes.push(format!("bot stopped: {e}"));
                        break;
                    }
                }
            }
        };
        if trace {
            let pass = d.reason == Reason::Priority && a == d.pass();
            if pass && seat == 0 && d.candidates.len() > 1 {
                eprintln!("t{} {:?} seat 0 passed: {:?}", k.turn(), k.step(), d.candidates.iter().map(|c| k.show(c)).filter(|x| x != "pass" && !x.starts_with("mana ")).collect::<Vec<_>>());
            }
            if !pass {
                let opts: Vec<String> = d.candidates.iter().take(14).map(|c| k.show(c)).collect();
                let shape = format!("{:?}", d.shape);
                eprintln!("t{} {:?} seat {seat} {:?}\n     {opts:?}\n     {}\n     {why} -> {a:?}", k.turn(), k.step(), d.reason, shape.chars().take(260).collect::<String>());
            }
        }
        if let Err(e) = k.g.respond(d.player, d.id, a.clone()) {
            k.notes.push(format!("engine refused {a:?}: {e}"));
            if why == "script" {
                let ok = k.bot(&d).and_then(|a| k.g.respond(d.player, d.id, a));
                if ok.is_ok() {
                    continue;
                }
            }
            break;
        }
    }
    k.look();
    for n in k.todo.clone() {
        k.notes.push(format!("not played: {} {}", s(&n, "do"), s(&n, "card")));
    }
    let secs = cpu() - t0;
    let bd = k.board(&id, seed, secs, winner, &cast);
    println!("TOKENS\t{id}\t{seed}\t{}", k.made.join(","));
    println!("BOARD\t{bd}");
    let mut once = BTreeMap::new();
    for n in &k.notes {
        if once.insert(n.clone(), ()).is_none() {
            println!("NOTE\t{id}\t{seed}\t{}", n.replace(['\n', '\t'], " "));
        }
    }
    Ok(())
}

fn main() {
    std::thread::Builder::new().stack_size(256 << 20).spawn(go).unwrap().join().unwrap()
}
fn go() {
    let a: Vec<String> = std::env::args().collect();
    if a[1] == "subset" {
        let want: HashSet<String> = std::fs::read_to_string(&a[3]).unwrap().lines().map(str::to_string).collect();
        let mut v: Value = serde_json::from_slice(&std::fs::read(&a[2]).unwrap()).unwrap();
        let d = v["definitions"].as_array_mut().unwrap();
        d.retain(|x| x["oracle_id"].as_str().is_some_and(|i| want.contains(i)));
        println!("{} cards", d.len());
        std::fs::write(&a[4], serde_json::to_vec(&v).unwrap()).unwrap();
        return;
    }
    let shift = usize::from(a[1] == "record");
    let un = |t: &str| t.replace("\\n", "\n").replace("\\\\", "\\");
    let cards: Cards = std::fs::read_to_string(&a[1 + shift])
        .expect("cards")
        .lines()
        .map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            (f[0].to_string(), Card { id: f[1].into(), layout: f[2].into(), faces: f[3..].chunks(2).map(|c| (c[0].to_string(), un(c.get(1).unwrap_or(&"")))).collect() })
        })
        .collect();
    if a[1] == "record" {
        if let Err(e) = rec::record(&a[3..], &cards) {
            println!("{}", json!({"end": format!("not started: {e}")}));
        }
        return;
    }
    let v: Value = serde_json::from_slice(&std::fs::read(&a[3]).expect("positions")).expect("json");
    let ai = a[4] == "ai";
    let at = if ai { 6 } else { 5 };
    let seeds: u64 = if ai { a[5].parse().unwrap() } else { 1 };
    let (part, of): (usize, usize) = (a[at].parse().unwrap(), a[at + 1].parse().unwrap());
    let only = a.get(at + 2).cloned();
    let list: Vec<&Value> = v.as_array().unwrap().iter().enumerate().filter(|(n, p)| n % of == part && only.as_ref().is_none_or(|o| *o == s(p, "id"))).map(|x| x.1).collect();
    // Only the cards these positions name.
    let mut need: HashSet<&str> = HashSet::new();
    for p in &list {
        for pl in arr(p, "players") {
            for z in ["library", "hand", "graveyard", "exile", "command", "commanders"] {
                need.extend(strs(pl, z).iter().filter_map(|n| cards.get(n)).map(|c| c.id.as_str()));
            }
            need.extend(arr(pl, "battlefield").iter().filter_map(|x| cards.get(&s(x, "name"))).map(|c| c.id.as_str()));
        }
    }
    let mut cat: Catalog = serde_json::from_slice(&std::fs::read(&a[2]).expect("catalog")).expect("catalog");
    cat.definitions.retain(|d| need.contains(d.oracle_id.as_str()));
    for p in list {
        for seed in 1..=seeds {
            let id = s(p, "id");
            match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(&cards, &cat, p, ai, seed, only.is_some(), 30.0))) {
                Ok(Ok(())) => {}
                Ok(Err(e)) => println!("ERROR\t{id}\t{e}"),
                Err(e) => println!("ERROR\t{id}\tpanic {}", e.downcast_ref::<String>().cloned().or(e.downcast_ref::<&str>().map(|x| x.to_string())).unwrap_or_default().replace(['\n', '\t'], " ").chars().take(300).collect::<String>()),
            }
        }
    }
}
