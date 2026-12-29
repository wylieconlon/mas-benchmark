//! Benchmark loader (added, not part of gaussian): loads the prepared positions, follows their
//! scripts or lets the default player decide, and prints the board.
//! `gx-kit CARDS.tsv positions.json rules PART OF [id]` and `... ai SEEDS PART OF [id]`.
gx_alloc::install!(root);

use gx_core::control::{DecisionKind, Topic};
use gx_core::legal::operand::{Action, Ref, decode, target};
use gx_core::legal::{arg_of, class, class_of};
use gx_front::json::{Value, parse};
use gx_scenario::dsl::Zone;
use gx_scenario::run::engine::raw::{RawAsk, RawBots, RawSearch};
use gx_scenario::run::engine::{GameRead, ObjectRead, Printed};
use gx_scenario::run::{CoreEngine, Engine};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::fmt::Write as _;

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
    v.get(k).and_then(Value::str).unwrap_or("").to_string()
}
fn i(v: &Value, k: &str) -> Option<i64> {
    v.get(k).and_then(Value::int)
}
fn b(v: &Value, k: &str) -> bool {
    matches!(v.get(k), Some(Value::Bool(true)))
}
fn arr<'a>(v: &'a Value, k: &str) -> &'a [Value] {
    v.get(k).and_then(Value::arr).unwrap_or(&[])
}
fn strs(v: &Value, k: &str) -> Vec<String> {
    arr(v, k).iter().filter_map(|x| x.str().map(str::to_string)).collect()
}
fn q(t: &str) -> String {
    let mut o = String::from("\"");
    for c in t.chars() {
        match c {
            '"' | '\\' => {
                o.push('\\');
                o.push(c)
            }
            c if (c as u32) < 32 => o.push(' '),
            c => o.push(c),
        }
    }
    o + "\""
}
fn list(v: impl IntoIterator<Item = String>) -> String {
    format!("[{}]", v.into_iter().collect::<Vec<_>>().join(","))
}
fn cpu() -> f64 {
    std::fs::read_to_string("/proc/self/schedstat").ok().and_then(|t| t.split(' ').next().and_then(|x| x.parse::<f64>().ok())).unwrap_or(0.0) / 1e9
}

/// Plain creatures that stand for the tokens the positions start with; they are printed under the token's name.
const TOKENS: [(&str, &str, &str); 3] = [
    ("Soldier", "39780477-01ba-40c6-8fe6-2178efb10b92", "Eager Cadet"),
    ("Zombie", "fea95888-e16a-4209-9cd4-623f7f4d2f67", "Walking Corpse"),
    ("Saproling", "f88db161-3d00-4f45-b2a4-cbdc4f8e5312", "Willow Elf"),
];

fn id_text(h: &Value) -> String {
    h.str().map(str::to_string).or(h.int().map(|n| n.to_string())).unwrap_or_default().to_lowercase()
}

/// The position as the engine's own scenario text.
fn text(cards: &Cards, p: &Value) -> Result<(String, Vec<String>), String> {
    let mut defs: Vec<String> = vec![];
    let mut set = String::new();
    let mut late = String::new();
    let mut def = |n: &str| {
        if !defs.iter().any(|d| d == n) {
            defs.push(n.to_string())
        }
    };
    for (k, pl) in arr(p, "players").iter().enumerate() {
        let me = k + 1;
        let _ = writeln!(set, "life p{me} {}", i(pl, "life").unwrap_or(40));
        if let Some(n) = i(pl, "poison").filter(|&n| n > 0) {
            let _ = writeln!(set, "poison p{me} {n}");
        }
        if let Some(n) = i(pl, "lands_played").filter(|&n| n > 0) {
            let _ = writeln!(set, "lands-played p{me} {n}");
        }
        let cmd = strs(pl, "command");
        let mut mine = strs(pl, "commanders");
        for c in &mine {
            def(c);
            if cmd.contains(c) {
                let _ = writeln!(set, "commander p{me} {}", q(c));
            }
        }
        mine.retain(|c| !cmd.contains(c));
        for z in ["library", "hand", "graveyard", "exile"] {
            for n in strs(pl, z) {
                def(&n);
                let own = mine.iter().position(|c| *c == n);
                let _ = writeln!(set, "card p{me} {z} {}{}", q(&n), if own.is_some() { " commander" } else { "" });
                if let Some(x) = own {
                    mine.remove(x);
                }
            }
        }
        for x in arr(pl, "battlefield") {
            let n = s(x, "name");
            let token = matches!(x.get("token"), Some(Value::Obj(_)));
            let name = if token { format!("Token {n}") } else { n.clone() };
            def(&name);
            let owner = i(x, "owner").map_or(me, |o| o as usize + 1);
            let mut l = format!("card p{owner} battlefield {}", q(&name));
            if let Some(h) = x.get("id") {
                let _ = write!(l, " as @i{}", id_text(h));
            }
            for (key, w) in [("tapped", " tapped"), ("sick", " sick")] {
                if b(x, key) {
                    l += w;
                }
            }
            if token {
                l += " token";
            }
            let held = arr(pl, "battlefield").iter().any(|y| {
                y.get("attached_to").is_some() && y.get("attached_to").map(id_text) == x.get("id").map(id_text)
                    && cards.get(&s(y, "name")).is_some_and(|c| c.faces.iter().any(|f| f.1.contains("You control enchanted")))
            });
            if owner != me && !held {
                let _ = write!(l, " controller p{me}");
            }
            if let Some(c) = x.get("counters").and_then(Value::obj) {
                for (kind, n) in c {
                    let _ = write!(l, " counter {kind} {}", n.int().unwrap_or(0));
                }
            }
            if let Some(c) = mine.iter().position(|c| *c == n) {
                l += " commander";
                mine.remove(c);
            }
            if let Some(h) = x.get("attached_to") {
                let _ = writeln!(late, "{l} attached @i{}", id_text(h));
            } else {
                let _ = writeln!(set, "{l}");
            }
        }
    }
    let active = i(p, "active").unwrap_or(0) + 1;
    let mut t = String::from("scenario kit\ncites 117.1\nsource cr-rule 117.1\nseats 4\nformat commander\nbudget 1000000\n");
    for d in &defs {
        let id = match TOKENS.iter().find(|t| *d == format!("Token {}", t.0)) {
            Some(t) => t.1.to_string(),
            None => cards.get(d).ok_or_else(|| format!("no card {d}"))?.id.clone(),
        };
        let _ = writeln!(t, "def {} oracle {id}", q(d));
    }
    let _ = write!(t, "\n[setup]\n{set}{late}turn p{active} main1 number {}\npriority p{active}\n", i(p, "turn").unwrap_or(21));
    Ok((t, defs))
}

/// One object, with the names a script may call it by.
#[derive(Clone)]
struct Obj {
    r: ObjectRead,
    zone: Zone,
    seat: Option<u8>,
    card: String,
    face: u8,
    source: Option<u16>,
}

struct Kit<'a> {
    e: CoreEngine,
    cards: &'a Cards,
    defs: Vec<String>,
    objs: Vec<Obj>,
    g: GameRead,
    // The script.
    todo: VecDeque<Value>,
    now: Value,
    standing: Vec<String>,
    used: HashMap<String, u32>,
    targets: Vec<String>,
    played: HashSet<String>,
    start: u32,
    last: u32,
    check: String,
    attacks: bool,
    notes: Vec<String>,
    trace: bool,
    picks: (String, Vec<u32>),
    made: Vec<String>,
    seen: HashSet<(usize, u16)>,
    order: Vec<u32>,
    /// The creatures already declared in the declaration under way.
    declared: Vec<u16>,
    declaring: Option<DecisionKind>,
}

fn step_word(t: &str) -> &'static str {
    match t {
        "upkeep" => "upkeep",
        "draw" => "draw",
        "main1" => "main1",
        "combat_begin" => "begin-combat",
        "attackers" => "attackers",
        "blockers" => "blockers",
        "damage" => "damage",
        "main2" => "main2",
        "end" => "end",
        o => panic!("step {o}"),
    }
}
fn rank(step: &str) -> usize {
    gx_scenario::dsl::STEPS.iter().position(|x| *x == step).unwrap_or(0)
}

impl Kit<'_> {
    fn look(&mut self) -> Result<(), String> {
        let g = self.e.read().ok_or("no game")?.map_err(|e| format!("read {e:?}"))?;
        let slots: Vec<(u16, u8, u16, u16)> = self
            .e
            .inspect(|r, _| r.slots.iter().map(|s| (s.card, s.face, s.incarnation, s.stack_source as u16)).collect())
            .ok_or("no game")?;
        self.objs.clear();
        for (z, seat, v) in &g.zones {
            for o in v {
                let (card, face, inc, src) = slots.get(o.slot).copied().unwrap_or_default();
                let name = usize::from(card).checked_sub(1).and_then(|k| self.defs.get(k)).cloned().unwrap_or_else(|| o.name.clone().unwrap_or_default());
                let name = name.strip_prefix("Token ").map(str::to_string).unwrap_or(name);
                let mut o = o.clone();
                if o.token() && let Some(t) = TOKENS.iter().find(|t| o.name.as_deref() == Some(t.2)) {
                    o.name = Some(t.0.to_string());
                }
                if *z == Zone::Battlefield && o.token() && self.seen.insert((o.slot, inc)) {
                    self.made.push(format!("{}:{}", o.owner, o.name.clone().unwrap_or_default().trim_end_matches(" Token")));
                }
                self.objs.push(Obj { source: o.stack_ability.then_some(src), r: o, zone: *z, seat: *seat, card: name, face });
            }
        }
        self.g = g;
        Ok(())
    }
    fn at(&self, slot: u16) -> Option<&Obj> {
        self.objs.iter().find(|o| o.r.slot == usize::from(slot))
    }
    fn faces(&self, o: &Obj) -> &[(String, String)] {
        self.cards.get(&o.card).map_or(&[], |c| &c.faces)
    }
    /// The name shown now.
    fn name(&self, slot: u16) -> String {
        let Some(o) = self.at(slot) else { return format!("slot {slot}") };
        if o.r.stack_ability {
            return o.source.map(|x| self.name(x)).unwrap_or_default();
        }
        if o.zone == Zone::Battlefield { o.r.name.clone().unwrap_or_default() } else { o.card.clone() }
    }
    fn called(&self, o: &Obj, n: &str) -> bool {
        same(&o.card, n) || o.r.name.as_deref().is_some_and(|x| same(x, n)) || self.faces(o).iter().any(|f| same(&f.0, n))
    }
    fn stack(&self) -> Vec<&Obj> {
        self.objs.iter().filter(|o| o.zone == Zone::Stack).collect()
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
        let t = i(n, "turn").unwrap_or(0) as u32;
        let st = s(n, "step");
        let st = if !st.is_empty() {
            Some(step_word(&st))
        } else if t > 0 && !matches!(s(n, "do").as_str(), "attack" | "block") {
            Some("main1")
        } else {
            None
        };
        self.g.turn == self.start + t && st.is_none_or(|x| x == self.g.step)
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
                if before == 0 {
                    break;
                }
            }
        }
        out
    }
    fn find(&mut self, w: &str) -> Option<Ref> {
        let me = i(&self.now, "seat").unwrap_or(0) as u8;
        let on = |k: &Self, z: Zone, f: &dyn Fn(&Obj) -> bool, n: &str| k.objs.iter().find(|o| o.zone == z && f(o) && !o.r.stack_ability && k.called(o, n)).map(|o| Ref::Object(o.r.slot as u16));
        match w.split_once(':') {
            Some(("seat", x)) => x.parse().ok().map(Ref::Seat),
            Some(("name", n)) => on(self, Zone::Battlefield, &|o| o.r.controller == me, n).or_else(|| on(self, Zone::Battlefield, &|_| true, n)),
            Some(("spell", n)) => on(self, Zone::Stack, &|_| true, n),
            Some(("graveyard", r)) => {
                let (x, n) = r.split_once(':')?;
                let x: u8 = x.parse().ok()?;
                on(self, Zone::Graveyard, &|o| o.r.owner == x, n)
            }
            _ => {
                let h = format!("i{}", w.trim_start_matches("id:").to_lowercase());
                self.objs.iter().find(|o| o.r.handles.contains(&h)).map(|o| Ref::Object(o.r.slot as u16))
            }
        }
    }
    fn at_check(&self) -> bool {
        let g = &self.g;
        let later = g.turn > self.start + self.last;
        let quiet = self.stack().is_empty();
        let here = rank(g.step);
        match self.check.as_str() {
            c if c.starts_with("turn:") => {
                let mut p = c.split(':').skip(1);
                let t = self.start + p.next().and_then(|x| x.parse::<u32>().ok()).unwrap_or(0);
                let st = rank(p.next().map_or("main1", step_word));
                g.turn > t || g.turn == t && here >= st && quiet
            }
            "after_script" => later || self.todo.is_empty() && quiet && g.turn == self.start + self.last && (!self.attacks || here > rank("end-combat")),
            "end_of_turn" => later || quiet && g.step == "end",
            "next_turn" => g.turn > self.start && (quiet && here >= rank("upkeep") || here > rank("upkeep")),
            "next_main" => g.turn > self.start && quiet && g.step == "main1",
            o => {
                let x: u8 = o.strip_prefix("end_of_seat:").and_then(|x| x.parse().ok()).unwrap_or(9);
                later && quiet && g.active == x && g.step == "end" || g.turn > self.start + 5
            }
        }
    }
    /// The Oracle text of the ability `index` of `slot`, by the printed line it came from.
    fn ability(&mut self, slot: u16, index: u8) -> String {
        let Some(o) = self.at(slot).cloned() else { return String::new() };
        let face = usize::from(o.face).min(self.faces(&o).len().saturating_sub(1));
        let lines: Vec<String> = self.faces(&o).get(face).map(|f| f.1.split('\n').map(str::to_string).collect()).unwrap_or_default();
        self.e.bind_slot("kit-tmp", usize::from(slot));
        let mut best = None;
        for (n, l) in lines.iter().enumerate() {
            match self.e.printed_ability("kit-tmp", n, None) {
                Printed::Activated(k) if k <= index => best = Some(l.clone()),
                Printed::Past(k) if k == index => best = Some(l.clone()),
                _ => {}
            }
        }
        best.unwrap_or_default()
    }
    fn show(&mut self, a: &RawAsk, code: u32) -> String {
        match decode(code) {
            Action::PlayLand { slot, face } => format!("land {}/{face}", self.name(slot)),
            Action::Cast { slot, face, mode } => format!("cast {} face {face} mode {mode}", self.name(slot)),
            Action::Activate { slot, ability } => format!("use {} [{ability}] {}", self.name(slot), self.ability(slot, ability)),
            Action::Mana { slot, ability } => format!("mana {} [{ability}]", self.name(slot)),
            Action::Attack { slot, target: t } => format!("attack {} at {}", self.name(slot), self.called_ref(t)),
            Action::Choose { n } => match self.object(a, n) {
                Some(r) => format!("{n}={}", self.called_ref(r)),
                None => format!("{n}"),
            },
            o => format!("{o:?}"),
        }
    }
    fn called_ref(&self, r: Ref) -> String {
        match r {
            Ref::Seat(x) => format!("seat {x}"),
            Ref::Object(x) => self.name(x),
        }
    }
    /// What a `CHOOSE` operand names, when it names an object or a seat.
    fn object(&self, a: &RawAsk, n: u32) -> Option<Ref> {
        use gx_core::control::choose::kind;
        let only01 = a.codes.iter().all(|&c| class_of(c) != class::CHOOSE || arg_of(c) < 2);
        match a.topic {
            Topic::Target => Some(target(n)),
            Topic::Library => Some(Ref::Object(n as u16)),
            Topic::Mana => Some(Ref::Object(gx_core::control::cast::convoke::decode(n).0)),
            Topic::StateBased if only01 => None,
            Topic::Hand | Topic::Permanent | Topic::StateBased => Some(target(n)),
            Topic::Replacement | Topic::YesNo => None,
            Topic::Plain | Topic::Announce => match a.ckind {
                Some(kind::HAND | kind::PERMANENT | kind::OBJECT | kind::SET | kind::PLAYER) => Some(target(n)),
                Some(kind::LIBRARY) => Some(Ref::Object(n as u16)),
                Some(kind::TYPE) if a.codes.first().is_some_and(|&c| !(1..16).contains(&arg_of(c))) => (n >= 16).then(|| target(n)),
                None if n >= 16 && a.asked.is_empty() => Some(target(n)),
                None if a.asked == "gift" && n > 0 => Some(Ref::Seat(n as u8 - 1)),
                _ => None,
            },
        }
    }
    fn priority(&mut self, a: &RawAsk) -> usize {
        loop {
            let Some(n) = self.todo.front().cloned() else { return 0 };
            let stack = self.stack();
            let timely = match n.get("in_response_to").and_then(Value::str) {
                Some(x) => stack.first().is_some_and(|t| {
                    let trig = x.starts_with("trigger:");
                    let w = x.trim_start_matches("trigger:");
                    trig == t.r.stack_ability && (if trig { same(&self.name(t.r.slot as u16), w) } else { self.called(t, w) })
                }),
                None => stack.is_empty(),
            };
            let what = s(&n, "do");
            if i(&n, "seat") != Some(i64::from(a.seat)) || !timely || !self.due(&n) || matches!(what.as_str(), "attack" | "block") {
                return 0;
            }
            let name = s(&n, "card");
            let zone = Zone::parse(&s(&n, "from"));
            self.now = n.clone();
            let how = self.how();
            let ab = s(&n, "ability").replace('\u{2212}', "-").to_lowercase();
            let mut best: Option<(i32, usize)> = None;
            let mut seen = 0;
            for (k, &c) in a.codes.iter().enumerate() {
                let act = decode(c);
                let slot = match act {
                    Action::PlayLand { slot, .. } | Action::TurnFaceUp { slot } | Action::Suspend { slot } | Action::Foretell { slot } | Action::Plot { slot } | Action::Mana { slot, .. } | Action::Cast { slot, .. } | Action::Activate { slot, .. } => slot,
                    _ => continue,
                };
                let Some(o) = self.at(slot).cloned() else { continue };
                if !self.called(&o, &name) || zone.is_some_and(|z| z != o.zone) {
                    continue;
                }
                let layout = self.cards.get(&o.card).map_or("", |c| c.layout.as_str()).to_string();
                let face_ok = |f: u8| {
                    let fs = self.faces(&o);
                    let f = usize::from(f);
                    // Split cards number the whole card 0 and the halves 1 and 2.
                    let f = if layout == "split" { f.saturating_sub(1) } else { f };
                    fs.get(f).is_some_and(|x| same(&x.0, &name)) || (f == 0 && same(&o.card, &name))
                };
                let sc = match (act, what.as_str()) {
                    (Action::PlayLand { face, .. }, "play_land") => if face_ok(face) { 2 } else { -500 },
                    (Action::Cast { face, mode, .. }, "cast") => {
                        let down = mode == 6;
                        let mut sc = if down != how.starts_with("face down") { -500 } else { 10 };
                        if !down && !face_ok(face) && how != "adventure" && how != "bestow" { sc -= 200 }
                        if how == "adventure" && mode != 3 { sc -= 200 }
                        if how == "flashback" && mode != 8 { sc -= 150 }
                        if how == "escape" && mode != 25 { sc -= 150 }
                        if how == "bestow" { sc += 20 * i32::from(face) }
                        if how.is_empty() && mode != 0 { sc -= 5 }
                        sc
                    }
                    (Action::TurnFaceUp { .. }, "turn_up") => 1,
                    (Action::Suspend { .. }, "activate") if ab.contains("suspend") => 80,
                    (Action::Foretell { .. }, "activate") if ab.contains("foretell") => 80,
                    (Action::Plot { .. }, "activate") if ab.contains("plot") => 80,
                    (Action::Activate { ability, .. } | Action::Mana { ability, .. }, "activate") => {
                        seen += 1;
                        let t = self.ability(slot, ability).replace('\u{2212}', "-").to_lowercase();
                        let mut sc = -i32::from(ability);
                        if matches!(act, Action::Mana { .. }) { sc -= 30 }
                        if !ab.is_empty() && t.contains(&ab) { sc += 100 }
                        // "Add one mana of any color" is listed once a color, in WUBRG order.
                        if let (Action::Mana { ability, .. }, true) = (act, t.contains("any color")) {
                            let w = ["white", "blue", "black", "red", "green"];
                            if w.get(usize::from(ability)).is_some_and(|w| strs(&n, "choices").iter().any(|c| c.to_lowercase() == *w)) { sc += 40 }
                        }
                        for x in ab.split(|c: char| !c.is_alphanumeric()).filter(|x| x.len() > 3) {
                            if t.contains(x) { sc += 6 }
                        }
                        if let Some((l, _)) = ab.split_once(':') && l.len() < 5 && t.starts_with(&format!("{l}:")) { sc += 60 }
                        if self.trace { eprintln!("   ability {ability}: {sc} {t}") }
                        sc
                    }
                    _ => continue,
                };
                if best.is_none_or(|(b, _)| sc > b) {
                    best = Some((sc, k))
                }
            }
            if seen > 1 && best.is_some() {
                let t = best.map(|(_, k)| self.show(a, a.codes[k])).unwrap_or_default();
                self.notes.push(format!("{seen} abilities of {name}, took {t}"));
            }
            match best {
                Some((sc, k)) if sc > -120 => {
                    self.begin();
                    return k;
                }
                _ if b(&n, "refused") => {
                    self.todo.pop_front();
                    continue;
                }
                x => {
                    let t = format!("not offered: {what} {name} ({})", x.map(|(sc, k)| format!("{sc} {}", self.show(a, a.codes[k]))).unwrap_or_default());
                    if !self.notes.contains(&t) {
                        self.notes.push(t)
                    }
                    return 0;
                }
            }
        }
    }
    /// The script's answer to a question that is not priority; `None` leaves it to the default player.
    fn answer(&mut self, a: &RawAsk) -> Option<usize> {
        let done = a.codes.iter().position(|&c| c == (class::DONE as u32) << 24);
        let pos = |n: u32| a.codes.iter().position(|&c| class_of(c) == class::CHOOSE && arg_of(c) == n);
        let how = self.how();
        // A declaration ends by itself when no creature is left, so one that is offered again starts a new one.
        let again = a.codes.iter().any(|&c| matches!(decode(c), Action::Attack { slot, .. } | Action::Block { slot, .. } if self.declared.contains(&slot)));
        if self.declaring != Some(a.kind) || again {
            self.declared.clear();
        }
        self.declaring = Some(a.kind);
        match a.kind {
            DecisionKind::DeclareAttackers => {
                if self.declared.is_empty() && self.todo.front().is_some_and(|n| s(n, "do") == "attack" && i(n, "seat") == Some(i64::from(a.seat)) && self.due(n)) {
                    self.begin();
                    self.order.clear();
                    for x in arr(&self.now.clone(), "attackers") {
                        let to = self.find(&s(x, "defender"));
                        let id = s(x, "id");
                        let one = id.strip_prefix("name:").map(str::to_string);
                        let exact = self.find(&id);
                        let hit = a.codes.iter().copied().find(|&c| match decode(c) {
                            Action::Attack { slot, target: t } => {
                                Some(t) == to
                                    && !self.order.iter().any(|&o| matches!(decode(o), Action::Attack { slot: x, .. } if x == slot))
                                    && match &one {
                                        Some(n) => same(&self.name(slot), n),
                                        None => exact == Some(Ref::Object(slot)),
                                    }
                            }
                            _ => false,
                        });
                        match hit {
                            Some(c) => self.order.push(c),
                            None => self.notes.push(format!("no attacker {id}")),
                        }
                    }
                }
                let k = a.codes.iter().position(|c| self.order.contains(c));
                if let Some(k) = k {
                    let c = a.codes[k];
                    self.order.retain(|x| *x != c);
                    if let Action::Attack { slot, .. } = decode(c) {
                        self.declared.push(slot);
                    }
                    return Some(k);
                }
                self.declared.clear();
                done.or(Some(0))
            }
            DecisionKind::DeclareBlockers => {
                if self.declared.is_empty() && self.todo.front().is_some_and(|n| s(n, "do") == "block" && i(n, "seat") == Some(i64::from(a.seat)) && self.due(n)) {
                    self.begin();
                    let rows = self.e.raw_attackers();
                    self.order.clear();
                    for x in arr(&self.now.clone(), "blocks") {
                        let (Some(Ref::Object(bl)), Some(Ref::Object(at))) = (self.find(&s(x, "blocker")), self.find(&s(x, "attacker"))) else { continue };
                        let hit = a.codes.iter().copied().find(|&c| matches!(decode(c), Action::Block { slot, attacker_row } if slot == bl && rows.contains(&(attacker_row, at))));
                        match hit {
                            Some(c) => self.order.push(c),
                            None => self.notes.push(format!("cannot block with {}", s(x, "blocker"))),
                        }
                    }
                }
                if let Some(c) = self.order.first().copied()
                    && let Some(k) = a.codes.iter().position(|&x| x == c)
                {
                    self.order.remove(0);
                    if let Action::Block { slot, .. } = decode(c) {
                        self.declared.push(slot);
                    }
                    return Some(k);
                }
                self.declared.clear();
                done.or(Some(0))
            }
            DecisionKind::TriggerOrder => {
                let names: Vec<String> = a.codes.iter().map(|&c| self.show(a, c)).collect();
                self.ranked(&names, 1).first().copied().or(Some(0))
            }
            DecisionKind::Mulligan => Some(0),
            DecisionKind::Priority => Some(self.priority(a)),
            DecisionKind::Choose => {
                let key = format!("{} {:?} {:?} {:?} {:?}", a.frame, a.topic, a.ckind, a.source, a.seat);
                if self.picks.0 != key {
                    self.picks = (key, vec![]);
                }
                let k = self.choose(a, &how, done, &pos);
                if let Some(k) = k {
                    self.picks.1.push(a.codes[k]);
                    if self.picks.1.len() > 60 {
                        self.notes.push("a question without an end".into());
                        return None;
                    }
                }
                k
            }
        }
    }
    fn choose(&mut self, a: &RawAsk, how: &str, done: Option<usize>, pos: &dyn Fn(u32) -> Option<usize>) -> Option<usize> {
        use gx_core::control::choose::kind;
        // The creature-type kind also asks for the permanent to copy or to enchant.
        let types = a.ckind == Some(kind::TYPE) && a.codes.first().is_some_and(|&c| (1..16).contains(&arg_of(c)));
        let mut names: Vec<String> = vec![];
        for &c in &a.codes {
            let n = arg_of(c);
            names.push(if class_of(c) != class::CHOOSE {
                String::new()
            } else if types {
                self.e.raw_subtype(n as u16)
            } else {
                self.object(a, n).map(|r| self.called_ref(r)).unwrap_or_default()
            });
        }
        let taken = self.picks.1.len();
        let mine = a.source.map(|x| self.name(x)).unwrap_or_default();
        match a.asked {
            "x" => {
                let x = i(&self.now, "x").unwrap_or(0) as u32;
                return pos(x).or(Some(a.codes.len() - 1));
            }
            "kick" => return pos(u32::from(how.contains("kick") || self.says(": yes") && self.says("kick"))),
            "kicks" => return pos(if how.contains("twice") { 2 } else { u32::from(how.contains("kick")) }),
            "gift" => return pos(0),
            "mana" if a.topic == Topic::Mana && !names.iter().any(|n| !n.is_empty()) => {
                return done.or_else(|| a.codes.iter().position(|&c| class_of(c) == class::DONE)).or(None);
            }
            _ => {}
        }
        if a.asked == "mode" || a.ckind == Some(kind::MODAL) || a.ckind == Some(kind::OPTION) {
            let src = a.source.and_then(|x| self.at(x)).cloned();
            let texts: Vec<String> = src
                .map(|o| {
                    let o = if o.r.stack_ability { o.source.and_then(|x| self.at(x)).cloned().unwrap_or(o) } else { o };
                    self.faces(&o).iter().flat_map(|f| f.1.split('\n').filter(|l| l.starts_with('•')).map(str::to_lowercase).collect::<Vec<_>>()).collect()
                })
                .unwrap_or_default();
            let say: Vec<String> = strs(&self.now, "choices").into_iter().chain([how.to_string()]).flat_map(|c| c.to_lowercase().split(' ').map(|x| x.trim_matches(|c: char| !c.is_alphanumeric()).to_string()).collect::<Vec<_>>()).filter(|w| w.len() > 3).collect();
            let mut best: Vec<(i32, usize)> = a
                .codes
                .iter()
                .enumerate()
                .filter(|(_, c)| class_of(**c) == class::CHOOSE)
                .map(|(k, &c)| {
                    let t = texts.get(arg_of(c) as usize).cloned().unwrap_or_default();
                    (-(say.iter().filter(|w| t.contains(*w)).count() as i32), k)
                })
                .collect();
            best.sort_unstable();
            if a.asked == "mode" || a.ckind == Some(kind::MODAL) {
                if taken > 0 && how != "both modes" && done.is_some() {
                    return done;
                }
                return best.first().map(|x| x.1).or(done);
            }
            if best.first().is_some_and(|x| x.0 < 0) {
                return best.first().map(|x| x.1);
            }
        }
        // Option 0 pays, reveals or takes the counter; option 1 does not.
        if a.ckind == Some(kind::WORD) {
            return pos(u32::from(self.says(": no") || self.says("never") || self.says("haste")));
        }
        if a.ckind == Some(kind::OPTION) && self.says("two") && pos(2).is_some() {
            return pos(2);
        }
        if a.ckind == Some(kind::COLOUR) {
            let w = ["white", "blue", "black", "red", "green"];
            return (0..5).find(|&k| self.says(w[k])).and_then(|k| pos(k as u32));
        }
        // An alternative cost, or yes and no.
        if a.topic == Topic::Announce && a.asked.is_empty() && a.ckind.is_none() && names.iter().all(String::is_empty) && a.codes.len() == 2 {
            let alt = ["evoke", "overload", "without", "exile ", "bestow", "face down"].iter().any(|w| how.starts_with(w)) || self.says("phyrexian");
            return pos(u32::from(alt));
        }
        if names.iter().any(|n| !n.is_empty()) {
            if a.topic == Topic::Target {
                if self.says("same target") && done.is_some() {
                    return done;
                }
                if self.targets.is_empty() && taken == 0 && self.played.contains(&front(&mine)) {
                    self.targets = strs(&self.now, "targets");
                }
                for t in self.targets.clone() {
                    let Some(x) = self.find(&t) else { continue };
                    if let Some(k) = a.codes.iter().position(|&c| class_of(c) == class::CHOOSE && target(arg_of(c)) == x) {
                        if let Some(p) = self.targets.iter().position(|y| *y == t) {
                            self.targets.remove(p);
                        }
                        return Some(k);
                    }
                }
            }
            let few = self.words().iter().any(|w| names.iter().any(|n| w.to_lowercase().contains(&front(n)) && !n.is_empty()));
            let _ = few;
            if a.topic != Topic::Target && self.says("top") && (a.frame.contains("Scry") || a.frame.contains("Surveil")) {
                return done;
            }
            let fresh: Vec<String> = self.words().into_iter().filter(|w| !self.used.contains_key(w)).collect();
            let many = self.words().iter().any(|w| { let l = w.to_lowercase(); ["both", "three", "two", "seven", " and "].iter().any(|x| l.contains(x)) });
            if (!fresh.is_empty() || many || taken == 0) && let Some(&k) = self.ranked(&names, 1).first() {
                return Some(k);
            }
            if a.topic == Topic::Mana {
                // Creatures or cards that help to pay.
                if how.contains("convoke") || how.contains("delve") || self.says("exile seven") || self.says("tap ") {
                    return a.codes.iter().position(|&c| class_of(c) == class::CHOOSE).or(done);
                }
                return done;
            }
            if self.says(": no") && done.is_some() && taken == 0 && !self.says("pay") {
                return done;
            }
            if taken > 0 && done.is_some() {
                return done;
            }
            return None;
        }
        // Yes or no.
        if let (Some(no), Some(yes)) = (pos(0), pos(1))
            && a.codes.iter().filter(|&&c| class_of(c) != class::MANA).count() <= 3
        {
            let pay = a.ckind == Some(kind::PAY);
            let pick = if self.says("never") || self.says("keep it in hand") {
                no
            } else if pay {
                if self.says(": yes") && !(self.says("pay") && self.says(": no")) { yes } else { no }
            } else if self.says(": yes") {
                yes
            } else if self.says(": no") && !self.says("pay") {
                no
            } else {
                yes
            };
            return Some(pick);
        }
        None
    }
    fn board(&mut self, id: &str, seed: u64, secs: f64) -> String {
        let mut cast: Vec<BTreeSet<String>> = vec![BTreeSet::new(); 4];
        for (x, set) in cast.iter_mut().enumerate() {
            *set = self.castable(x as u8);
        }
        let mut seats = vec![];
        let winners = self.e.raw_winners().filter(|w| *w != 0);
        for x in 0..4u8 {
            let zone = |z: Zone| list(self.objs.iter().filter(|o| o.zone == z && o.seat.unwrap_or(o.r.owner) == x && !o.r.token()).map(|o| q(&o.card)));
            let field = list(self.objs.iter().filter(|o| o.zone == Zone::Battlefield && o.r.controller == x && !o.r.phased_out()).map(|o| {
                let c: Vec<String> = o.r.counters.iter().map(|(k, n)| format!("{} x {n}", match k.as_str() { "+1/+1" => "P1P1".into(), "-1/-1" => "M1M1".into(), k => k.to_uppercase() })).collect();
                format!("{{\"name\":{},\"counters\":\"[{}]\",\"token\":{},\"tapped\":{},\"creature\":{},\"power\":{},\"toughness\":{}}}", q(o.r.name.as_deref().unwrap_or("")), c.join(", "), o.r.token(), o.r.tapped(), o.r.types & (1 << 3) != 0, o.r.power, o.r.toughness)
            }));
            let st = &self.g.seats[usize::from(x)];
            seats.push(format!("{{\"in_game\":{},\"life\":{},\"castable\":{},\"hand\":{},\"library\":{},\"graveyard\":{},\"exile\":{},\"command\":{},\"battlefield\":{field}}}", !st.left && winners.is_none_or(|w| w & (1 << x) != 0), st.life, list(cast[usize::from(x)].iter().map(|n| q(n))), zone(Zone::Hand), zone(Zone::Library), zone(Zone::Graveyard), zone(Zone::Exile), zone(Zone::Command)));
        }
        format!("{{\"id\":{},\"seed\":{seed},\"active\":{},\"seconds\":{secs:.3},\"seats\":[{}]}}", q(id), self.g.active, seats.join(","))
    }
    /// What a seat could cast now: the listed casts when it is asked for priority.
    fn castable(&mut self, x: u8) -> BTreeSet<String> {
        let Ok(Some(a)) = self.e.raw_ask() else { return BTreeSet::new() };
        if a.kind != DecisionKind::Priority || a.seat != x {
            return BTreeSet::new();
        }
        a.codes.iter().filter_map(|&c| match decode(c) { Action::Cast { slot, .. } => self.at(slot).map(|o| o.card.clone()), _ => None }).collect()
    }
}

fn run(cards: &Cards, p: &Value, ai: bool, seed: u64, trace: bool, limit: f64) -> Result<(), String> {
    let id = s(p, "id");
    let (t, defs) = text(cards, p)?;
    let sc = gx_scenario::dsl::parse(&t).map_err(|e| format!("scenario text line {}: {}", e.line, e.msg))?;
    let mut e = CoreEngine::with_rng_fallback(seed);
    e.setup(&sc).map_err(|e| format!("{:?}", e.item))?;
    e.enable_autopay();
    for (x, pl) in arr(p, "players").iter().enumerate() {
        let of = |x: usize, n: &str| strs(&arr(p, "players")[x], "commanders").iter().position(|c| c == n).unwrap_or(0);
        if let Some(c) = pl.get("commander_casts").and_then(Value::obj) {
            for (n, k) in c {
                e.raw_commander(x, of(x, n), k.int().unwrap_or(0) as u8);
            }
        }
        for h in arr(pl, "commander_damage") {
            let from = i(h, "from").unwrap_or(0) as usize;
            e.raw_damage(x, from, of(from, &s(h, "card")), i(h, "damage").unwrap_or(0) as u16);
        }
    }
    let todo: VecDeque<Value> = arr(p, "script").iter().cloned().collect();
    let scripted = !todo.is_empty();
    let mut k = Kit {
        e, cards, defs, objs: vec![], g: GameRead::default(), now: Value::Null, standing: strs(p, "choices"), used: HashMap::new(), targets: vec![], played: HashSet::new(),
        start: i(p, "turn").unwrap_or(21) as u32, last: todo.iter().map(|t| i(t, "turn").unwrap_or(0) as u32).max().unwrap_or(0), check: s(p, "check_at"),
        attacks: todo.iter().any(|t| s(t, "do") == "attack"), todo, notes: vec![], trace, picks: (String::new(), vec![]), made: vec![], seen: HashSet::new(), order: vec![], declared: vec![], declaring: None,
    };
    k.look()?;
    k.made.clear();
    let mut bots: RawBots = k.e.raw_bots(seed).ok_or("no game")?;
    // SEARCH=N: gaussian's search seat with N simulations a decision, in place of its rule-based player.
    let sims: u32 = std::env::var("SEARCH").ok().and_then(|x| x.parse().ok()).unwrap_or(0);
    let mut search: [RawSearch; 4] = core::array::from_fn(|_| RawSearch::new(sims, seed));
    let t0 = cpu();
    let mut over = "";
    for n in 0.. {
        let ask = match k.e.raw_ask() {
            Ok(Some(a)) => a,
            Ok(None) => {
                k.look()?;
                over = "the game ended";
                break;
            }
            Err(e) => {
                k.notes.push(format!("engine stopped: {e:?}"));
                break;
            }
        };
        k.look()?;
        if ask.kind == DecisionKind::Priority {
            while k.todo.front().is_some_and(|n| s(n, "do") == "block" && (k.g.turn == k.start + i(n, "turn").unwrap_or(0) as u32 && rank(k.g.step) >= rank("blockers") || k.g.turn > k.start + i(n, "turn").unwrap_or(0) as u32)) {
                k.begin();
            }
            if k.at_check() {
                break;
            }
        }
        if n > 6000 || cpu() - t0 > limit {
            k.notes.push(format!("stopped after {n} decisions"));
            break;
        }
        let mine = ai
            && match ask.kind {
                DecisionKind::Priority | DecisionKind::DeclareBlockers => ask.seat == 0 || !scripted,
                DecisionKind::DeclareAttackers => ask.seat == 0 || !scripted,
                _ => ask.seat == 0 || !scripted || !ask.source.is_some_and(|x| { let n = k.name(x); k.played.contains(&front(&n)) }),
            };
        let mut why = "script";
        let idx = if mine { None } else { k.answer(&ask) };
        let idx = match idx {
            Some(x) => x,
            None => {
                why = "player";
                let own = k.e.raw_bot(&mut bots, &ask).map_err(|e| format!("player: {e:?}"))?;
                let found = if sims > 0 { k.e.raw_search(&mut search[usize::from(ask.seat)], &bots, &ask).map_err(|e| format!("search: {e:?}"))? } else { None };
                usize::from(found.unwrap_or(own))
            }
        };
        search[usize::from(ask.seat)].answered(&ask);
        if trace && (ask.kind != DecisionKind::Priority || class_of(ask.codes[idx]) != class::PASS) {
            let src = ask.source.map(|x| k.name(x)).unwrap_or_default();
            let opts: Vec<String> = ask.codes.iter().take(14).map(|&c| k.show(&ask, c)).collect();
            let got = k.show(&ask, ask.codes[idx]);
            eprintln!("t{} {} seat {} {:?} {:?} {} ck {:?} {} src {src} {:?}\n     {opts:?}\n     {why} -> {got}", k.g.turn, k.g.step, ask.seat, ask.kind, ask.topic, ask.asked, ask.ckind, ask.frame, ask.bounds);
        }
        if let Err(e) = k.e.raw_answer(&ask, idx as u16) {
            let t = k.show(&ask, ask.codes[idx]);
            k.notes.push(format!("engine refused {t}: {e:?}"));
            k.look()?;
            break;
        }
    }
    if !over.is_empty() && !matches!(k.g.seats.iter().filter(|x| !x.left).count(), 1) {
        k.notes.push(over.into());
    }
    for n in k.todo.clone() {
        k.notes.push(format!("not played: {} {}", s(&n, "do"), s(&n, "card")));
    }
    let secs = cpu() - t0;
    let bd = k.board(&id, seed, secs);
    println!("TOKENS\t{id}\t{seed}\t{}", k.made.join(","));
    println!("BOARD\t{bd}");
    let mut once = BTreeMap::new();
    for n in &k.notes {
        if once.insert(n.clone(), ()).is_none() {
            println!("NOTE\t{id}\t{seed}\t{n}");
        }
    }
    Ok(())
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let un = |t: &str| t.replace("\\n", "\n").replace("\\\\", "\\");
    let cards: Cards = std::fs::read_to_string(&a[1])
        .expect("cards")
        .lines()
        .map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            (f[0].to_string(), Card { id: f[1].into(), layout: f[2].into(), faces: f[3..].chunks(2).map(|c| (c[0].to_string(), un(c.get(1).unwrap_or(&"")))).collect() })
        })
        .collect();
    let v = parse(&std::fs::read(&a[2]).expect("positions")).expect("json");
    let ai = a[3] == "ai";
    let at = if ai { 5 } else { 4 };
    let seeds: u64 = if ai { a[4].parse().unwrap() } else { 1 };
    let (part, of): (usize, usize) = (a[at].parse().unwrap(), a[at + 1].parse().unwrap());
    let only = a.get(at + 2);
    for (n, p) in v.arr().unwrap_or(&[]).iter().enumerate() {
        let id = s(p, "id");
        if n % of != part || only.is_some_and(|o| *o != id) {
            continue;
        }
        for seed in 1..=seeds {
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(&cards, p, ai, seed, only.is_some(), if std::env::var_os("SEARCH").is_some() { 120.0 } else { 30.0 })));
            match r {
                Ok(Ok(())) => {}
                Ok(Err(e)) => println!("ERROR\t{id}\t{e}"),
                Err(_) => println!("ERROR\t{id}\tpanic"),
            }
        }
    }
}
