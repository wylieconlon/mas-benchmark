//! Runs our prepared positions through scutemob: builds the board, follows the script, prints the result.
//! kit FILE.json [ONLY-ID]
use mtg_engine::cards::card_definition::CardDefinition;
use mtg_engine::*;
use mtg_simulator::*;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

const FIRST: u32 = 21;
type Local = LocalGame<StubProvider>;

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
fn seat(n: u64) -> PlayerId {
    PlayerId(n + 1)
}
fn seat_no(p: PlayerId) -> u64 {
    p.0 - 1
}
fn nm(g: &GameState, id: ObjectId) -> String {
    let Some(o) = g.objects().get(&id) else { return "?".into() };
    let n = calculate_characteristics(g, id).map_or(o.characteristics.name.clone(), |c| c.name);
    let n = if n.is_empty() { o.characteristics.name.clone() } else { n };
    n.trim_end_matches(" Token").to_string()
}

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
    tried: HashSet<String>,
    trace: bool,
}

const COLORS: [(&str, ManaColor); 5] = [("white", ManaColor::White), ("blue", ManaColor::Blue), ("black", ManaColor::Black), ("red", ManaColor::Red), ("green", ManaColor::Green)];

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
                let at = l.match_indices(n.as_str()).map(|(at, _)| at).find(|&at| at == 0 || !l.as_bytes()[at - 1].is_ascii_alphabetic());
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
    fn find(&self, g: &GameState, w: &str) -> Option<Target> {
        let field = |p: Option<u64>, n: &str| g.objects().iter().find(|(id, o)| o.zone == ZoneId::Battlefield && p.is_none_or(|p| o.controller == seat(p)) && front(&nm(g, **id)) == front(n)).map(|x| *x.0);
        if let Some((k, v)) = w.split_once(':') {
            match k {
                "seat" => return v.parse().ok().map(|n| Target::Player(seat(n))),
                "name" => {
                    let me = self.now["seat"].as_u64().unwrap_or(0);
                    return field(Some(me), v).or_else(|| field(None, v)).map(Target::Object);
                }
                "spell" => return g.objects().iter().filter(|(id, o)| o.zone == ZoneId::Stack && front(&nm(g, **id)) == front(v)).map(|x| Target::Object(*x.0)).last(),
                "graveyard" => {
                    let (p, n) = v.split_once(':')?;
                    let p = ZoneId::Graveyard(seat(p.parse().ok()?));
                    return g.objects().iter().find(|(id, o)| o.zone == p && front(&nm(g, **id)) == front(n)).map(|x| Target::Object(*x.0));
                }
                _ => {}
            }
        }
        Some(Target::Object(*self.ids.get(w.strip_prefix("id:").unwrap_or(w))?))
    }
    fn due(&self, g: &GameState, n: &Value) -> bool {
        let turn = n["turn"].as_u64().unwrap_or(0) as u32;
        let mut st = text(n, "step");
        let kind = text(n, "do");
        if st.is_empty() && turn > 0 && kind != "attack" && kind != "block" {
            st = "main1";
        }
        g.turn().turn_number == FIRST + turn && (kind == "block" || st.is_empty() || Some(g.turn().step) == step_of(st))
    }
    fn at_check(&self, g: &GameState) -> bool {
        let quiet = g.stack_objects().is_empty();
        let (t, step) = (g.turn().turn_number, rank(g.turn().step));
        let later = t > FIRST + self.last;
        let c = text(&self.s, "check_at");
        if let Some(q) = c.strip_prefix("turn:") {
            let mut q = q.split(':');
            let at = FIRST + q.next().and_then(|n| n.parse::<u32>().ok()).unwrap_or(0);
            let st = q.next().and_then(step_of).unwrap_or(Step::PreCombatMain);
            return t > at || t == at && step >= rank(st) && quiet;
        }
        match c {
            "after_script" => later || self.todo.is_empty() && quiet && t == FIRST + self.last && (!self.attacks || step > rank(Step::EndOfCombat)),
            "end_of_turn" => later || quiet && step == rank(Step::End),
            "next_turn" => t > FIRST && (quiet && step >= rank(Step::Upkeep) || step > rank(Step::Upkeep)),
            "next_main" => t > FIRST && quiet && step == rank(Step::PreCombatMain),
            _ => {
                let n: u64 = c.strip_prefix("end_of_seat:").and_then(|n| n.parse().ok()).unwrap_or(0);
                later && quiet && g.turn().active_player == seat(n) && step == rank(Step::End) || t > FIRST + 5
            }
        }
    }
    fn look(&mut self, g: &GameState) {
        for (id, o) in g.objects() {
            if o.zone == ZoneId::Battlefield && o.is_token && self.seen.insert(*id) {
                self.made.push(format!("{}:{}", seat_no(o.controller), nm(g, *id)));
            }
        }
        while let Some(n) = self.todo.first() {
            let turn = FIRST + n["turn"].as_u64().unwrap_or(0) as u32;
            if text(n, "do") == "block" && (g.turn().turn_number > turn || g.turn().turn_number == turn && rank(g.turn().step) > rank(Step::DeclareBlockers)) {
                self.begin();
            } else {
                break;
            }
        }
    }
    fn target_name(&self, g: &GameState, t: &Target) -> String {
        match *t {
            Target::Object(id) | Target::StackObject(id) => nm(g, id),
            Target::Player(p) => {
                let n = seat_no(p);
                if ["at", "to", "targets", "chooses", "choose", "pays"].iter().any(|w| self.says(&format!("{w} seat {n}"))) { format!("seat {n}") } else { String::new() }
            }
        }
    }
    fn pick(&mut self, g: &GameState, candidates: &[Target], most: usize) -> Vec<Target> {
        let mut pick: Vec<Target> = Vec::new();
        let mut left = Vec::new();
        for t in std::mem::take(&mut self.targets) {
            match self.find(g, &t) {
                Some(x) if pick.len() < most && candidates.contains(&x) && !pick.contains(&x) => pick.push(x),
                _ => left.push(t),
            }
        }
        self.targets = left;
        if pick.len() < most {
            let names: Vec<String> = candidates.iter().map(|t| self.target_name(g, t)).collect();
            for i in self.ranked(&names, most) {
                if pick.len() < most && !pick.contains(&candidates[i]) {
                    pick.push(candidates[i].clone());
                }
            }
        }
        pick
    }
    fn pick_ids(&mut self, g: &GameState, c: &[ObjectId], least: usize, most: usize) -> Vec<ObjectId> {
        let t: Vec<Target> = c.iter().map(|x| Target::Object(*x)).collect();
        let mut out: Vec<ObjectId> = self.pick(g, &t, most).into_iter().filter_map(|t| if let Target::Object(o) = t { Some(o) } else { None }).collect();
        for &x in c {
            if out.len() < least && !out.contains(&x) {
                out.push(x);
            }
        }
        out
    }
    fn agree(&self, pay: bool) -> bool {
        if self.says("never") || self.says("keep it in hand") {
            false
        } else if pay {
            self.says(": yes")
        } else {
            self.says(": yes") || !(self.says(": no") && !self.says("pay"))
        }
    }

    /// The offered play the script's step means.
    fn wanted(&self, g: &GameState, n: &Value, actions: &[LegalAction]) -> Vec<usize> {
        let kind = text(n, "do");
        let card = front(text(n, "card"));
        let how = text(n, "how").to_lowercase();
        let ability = plain(text(n, "ability"));
        let from = text(n, "from");
        let mut found: Vec<(i32, usize)> = Vec::new();
        for (i, a) in actions.iter().enumerate() {
            let mut score = 0;
            let src = match (kind, a) {
                ("cast", LegalAction::CastSpell { card, alt_cost, .. }) => {
                    let d = format!("{alt_cost:?}").to_lowercase();
                    let asked = ["overload", "flashback", "escape", "evoke", "bestow"].iter().find(|w| how.contains(**w));
                    score += match asked {
                        Some(w) if d.contains(w) => 30,
                        None if alt_cost.is_none() => 20,
                        _ => 0,
                    };
                    if how.contains("face down") {
                        score -= 50;
                    }
                    *card
                }
                ("cast", LegalAction::CastMorphFaceDown { card, .. }) if how.contains("face down") => *card,
                ("play_land", LegalAction::PlayLand { card }) => *card,
                ("activate", LegalAction::ActivateAbility { source, ability_index, .. }) => {
                    let d = calculate_characteristics(g, *source).and_then(|c| c.activated_abilities.get(*ability_index).map(|a| plain(&a.description))).unwrap_or_default();
                    score += overlap(&ability, &d);
                    *source
                }
                ("activate", LegalAction::TapForMana { source, chosen_color, .. }) => {
                    let w = self.now["choices"].to_string();
                    score += i32::from(chosen_color.is_some_and(|c| COLORS.iter().any(|x| x.1 == c && w.contains(x.0)))) - 5;
                    *source
                }
                ("activate", LegalAction::ActivateLoyaltyAbility { source, ability_index }) => {
                    let cost = ability.split(':').next().unwrap_or("").to_string();
                    let d = loyalty_text(g, *source, *ability_index);
                    if !cost.is_empty() && d == cost { score += 60 }
                    *source
                }
                ("turn_up", LegalAction::TurnFaceUp { permanent, .. }) => *permanent,
                _ => continue,
            };
            let o = &g.objects()[&src];
            let same = front(&o.characteristics.name) == card || front(&nm(g, src)) == card || o.card_id.as_ref().is_some_and(|c| g.card_registry().get(c.clone()).is_some_and(|d| front(&d.name) == card));
            let z = match o.zone {
                ZoneId::Command(_) => "command",
                ZoneId::Graveyard(_) => "graveyard",
                ZoneId::Exile => "exile",
                ZoneId::Library(_) => "library",
                _ => "hand",
            };
            if same && (from.is_empty() || from == z) {
                found.push((score, i));
            }
        }
        found.sort_by_key(|x| -x.0);
        found.into_iter().map(|x| x.1).collect()
    }

    /// The commands that could carry out the step, the likeliest first: targets asked for by name.
    fn command(&mut self, g: &GameState, me: PlayerId, a: &LegalAction) -> Result<Command, String> {
        let mut p = ActionParams { x_value: self.now["x"].as_u64().unwrap_or(0) as u32, ..Default::default() };
        let named = strs(&self.now["targets"]);
        p.targets = named.iter().filter_map(|t| self.find(g, t)).collect();
        if p.targets.len() < named.len() {
            return Err("a target is not there".into());
        }
        if !matches!(a, LegalAction::CastSpell { .. } | LegalAction::ActivateAbility { .. } | LegalAction::ActivateLoyaltyAbility { .. }) {
            p = ActionParams::default();
        }
        if let LegalAction::CastSpell { additional_costs, .. } = a {
            if let Some(s) = &additional_costs.sacrifice {
                let ids = self.pick_ids(g, &s.eligible, 1, 1);
                p.additional_costs.push(AdditionalCost::Sacrifice { ids, lki: vec![] });
            }
        }
        let how = self.how();
        let mut c = action_to_command_with_params(g, me, a, &p).map_err(|e| e.to_string())?;
        if let Command::CastSpell(d) = &mut c {
            if how.contains("delve") {
                d.delve_cards = g.objects().iter().filter(|(id, o)| o.zone == ZoneId::Graveyard(me) && **id != d.card).map(|x| *x.0).collect();
            }
            if how.contains("kicked") {
                d.kicker_times = if how.contains("twice") { 2 } else { 1 };
            }
        }
        Ok(c)
    }

    /// The step as commands the engine itself reads: its bot interface leaves out flashback, delve, cycling and more.
    fn direct(&mut self, g: &GameState, n: &Value, me: PlayerId) -> Vec<Command> {
        let kind = text(n, "do");
        let how = text(n, "how").to_lowercase();
        let ability = plain(text(n, "ability"));
        let card = front(text(n, "card"));
        let from = text(n, "from");
        let named = strs(&n["targets"]);
        let targets: Vec<Target> = named.iter().filter_map(|t| self.find(g, t)).collect();
        if targets.len() < named.len() {
            return vec![];
        }
        let mut out = Vec::new();
        let zones = match from {
            "graveyard" => vec![ZoneId::Graveyard(me)],
            "exile" => vec![ZoneId::Exile],
            "command" => vec![ZoneId::Command(me)],
            _ if how.contains("flashback") || how.contains("escape") => vec![ZoneId::Graveyard(me)],
            _ if kind == "cast" || kind == "play_land" => vec![ZoneId::Hand(me), ZoneId::Command(me), ZoneId::Graveyard(me), ZoneId::Exile],
            _ => vec![ZoneId::Battlefield, ZoneId::Hand(me), ZoneId::Graveyard(me)],
        };
        let x = n["x"].as_u64().unwrap_or(0) as u32;
        for z in zones {
            for (id, _) in g.objects().iter().filter(|(id, o)| o.zone == z && (z != ZoneId::Battlefield || o.controller == me) && front(&nm(g, **id)) == card) {
                let id = *id;
                match kind {
                    "play_land" => out.push(Command::PlayLand { player: me, card: id }),
                    "cast" => {
                        let alt = [("flashback", AltCostKind::Flashback), ("overload", AltCostKind::Overload), ("escape", AltCostKind::Escape), ("evoke", AltCostKind::Evoke), ("bestow", AltCostKind::Bestow), ("face down", AltCostKind::Morph)].into_iter().find(|w| how.contains(w.0)).map(|w| w.1);
                        let grave: Vec<ObjectId> = g.objects().iter().filter(|(i, o)| o.zone == ZoneId::Graveyard(me) && **i != id).map(|x| *x.0).collect();
                        let mut add = Vec::new();
                        if self.says("sacrifice") {
                            let mine: Vec<ObjectId> = g.objects().iter().filter(|(_, o)| o.zone == ZoneId::Battlefield && o.controller == me).map(|x| *x.0).collect();
                            let ids = self.pick_ids(g, &mine, 0, 1);
                            if !ids.is_empty() {
                                add.push(AdditionalCost::Sacrifice { ids, lki: vec![] });
                            }
                        }
                        let soldiers: Vec<ObjectId> = if how.contains("convoke") { g.objects().iter().filter(|(_, o)| o.zone == ZoneId::Battlefield && o.controller == me && o.is_token).map(|x| *x.0).collect() } else { vec![] };
                        let base = CastSpellData {
                            player: me, card: id, targets: targets.clone(), convoke_creatures: soldiers, improvise_artifacts: vec![],
                            delve_cards: if how.contains("delve") { grave } else { vec![] },
                            kicker_times: if how.contains("twice") { 2 } else { u32::from(how.contains("kick")) },
                            alt_cost: alt, prototype: false, modes_chosen: vec![], x_value: x, hybrid_choices: vec![],
                            phyrexian_life_payments: if self.says("pay life") { vec![true, true] } else { vec![] },
                            face_down_kind: how.contains("face down").then_some(FaceDownKind::Morph), additional_costs: add,
                        };
                        out.push(Command::CastSpell(Box::new(base)));
                    }
                    "activate" => {
                        if ability.starts_with("suspend") {
                            out.push(Command::SuspendCard { player: me, card: id });
                        } else if ability.contains("cycling") {
                            out.push(Command::CycleCard { player: me, card: id });
                        }
                        let texts: Vec<String> = calculate_characteristics(g, id).map(|c| c.activated_abilities.iter().map(|a| plain(&a.description)).collect()).unwrap_or_default();
                        let mut order: Vec<usize> = (0..texts.len()).collect();
                        order.sort_by_key(|i| -overlap(&ability, &texts[*i]));
                        for i in order {
                            out.push(Command::ActivateAbility { player: me, source: id, ability_index: i, targets: targets.clone(), discard_card: None, sacrifice_target: None, x_value: Some(x), modes_chosen: vec![], hybrid_choices: vec![], phyrexian_life_payments: vec![] });
                        }
                        out.push(Command::TapForMana { player: me, source: id, ability_index: 0, chosen_color: None, hybrid_choices: vec![], phyrexian_life_payments: vec![] });
                    }
                    "turn_up" => out.push(Command::TurnFaceUp { player: me, permanent: id, method: TurnFaceUpMethod::MorphCost, hybrid_choices: vec![], phyrexian_life_payments: vec![] }),
                    _ => {}
                }
            }
        }
        if kind == "turn_up" {
            for (id, _) in g.objects().iter().filter(|(_, o)| o.zone == ZoneId::Battlefield && o.controller == me && o.status.face_down) {
                out.push(Command::TurnFaceUp { player: me, permanent: *id, method: TurnFaceUpMethod::MorphCost, hybrid_choices: vec![], phyrexian_life_payments: vec![] });
            }
        }
        out
    }

    fn act(&mut self, l: &mut Local, d: &PendingDecision) -> Result<(), String> {
        while let Some(n) = self.todo.first().cloned() {
            let g = l.state().clone();
            let kind = text(&n, "do").to_string();
            let response = text(&n, "in_response_to").to_string();
            let timely = if response.is_empty() {
                g.stack_objects().is_empty()
            } else {
                g.stack_objects().last().is_some_and(|top| {
                    let trigger = response.strip_prefix("trigger:");
                    let (src, spell) = match &top.kind {
                        StackObjectKind::Spell { source_object } => (Some(*source_object), true),
                        StackObjectKind::TriggeredAbility { source_object, .. } | StackObjectKind::ActivatedAbility { source_object, .. } => (Some(*source_object), false),
                        _ => (None, false),
                    };
                    trigger.is_some() != spell && src.is_none_or(|s| front(&nm(&g, s)) == front(trigger.unwrap_or(&response)))
                })
            };
            let refused = n["refused"].as_bool().unwrap_or(false);
            if seat(n["seat"].as_u64().unwrap_or(0)) != d.player || !timely || !self.due(&g, &n) || kind == "attack" || kind == "block" {
                break;
            }
            let here = format!("{}|{}|{:?}|{}|{}", self.todo.len(), g.turn().turn_number, g.turn().step, g.stack_objects().len(), response);
            let fresh = !self.tried.contains(&here);
            let choices = if fresh { self.wanted(&g, &n, &d.actions) } else { vec![] };
            self.tried.insert(here);
            let before = (self.now.clone(), self.used.clone(), self.targets.clone());
            let mut why = String::new();
            for i in choices {
                self.now = n.clone();
                self.used.clear();
                self.targets = strs(&n["targets"]);
                match self.command(&g, d.player, &d.actions[i]) {
                    Ok(c) => {
                        // An automatic payment first, then the mana already there.
                        for tap in [true, false] {
                            match l.submit_command(c.clone(), d.player, tap) {
                                Ok(_) => {
                                    if self.trace {
                                        eprintln!("[t{} {:?}] {:?}", g.turn().turn_number, g.turn().step, c);
                                    }
                                    if refused {
                                        self.notes.push(format!("allowed: {}", text(&n, "card")));
                                    }
                                    self.targets.clear();
                                    self.todo.remove(0);
                                    return Ok(());
                                }
                                Err(e) => why = format!("{e:?}"),
                            }
                        }
                    }
                    Err(e) => why = e,
                }
            }
            if fresh {
                self.now = n.clone();
                self.used.clear();
                self.targets = strs(&n["targets"]);
                for c in self.direct(&g, &n, d.player) {
                    match pay(&g, &c, d.player) {
                        Ok(taps) => {
                            for t in taps {
                                l.submit_command(t, d.player, false).map_err(|e| format!("{e:?}"))?;
                            }
                            l.submit_command(c.clone(), d.player, false).map_err(|e| format!("{e:?}"))?;
                            if self.trace {
                                eprintln!("[t{} {:?}] direct {:?}", g.turn().turn_number, g.turn().step, c);
                            }
                            if refused {
                                self.notes.push(format!("allowed: {}", text(&n, "card")));
                            }
                            self.targets.clear();
                            self.todo.remove(0);
                            return Ok(());
                        }
                        Err(e) => why = format!("{e} {}", why.chars().take(150).collect::<String>()),
                    }
                }
            }
            (self.now, self.used, self.targets) = before;
            if refused {
                self.todo.remove(0);
                continue;
            }
            let t = format!("not possible: {kind} {} {why}", text(&n, "card"));
            if self.notes.last() != Some(&t) {
                if self.trace {
                    eprintln!("{t}");
                    d.actions.iter().for_each(|a| eprintln!("      {a:?}"));
                }
                self.notes.push(t);
            }
            break;
        }
        l.submit_command(Command::PassPriority { player: d.player }, d.player, false).map(|_| ()).map_err(|e| format!("pass refused {e:?}"))
    }

    fn answer(&mut self, l: &mut Local, d: &PendingDecision) -> Result<(), String> {
        let g = l.state().clone();
        self.look(&g);
        if self.trace && !g.pending_triggers().is_empty() {
            eprintln!("pending {}", format!("{:?}", g.pending_triggers()).chars().take(600).collect::<String>());
        }
        let first = d.actions.iter().find(|a| !matches!(a, LegalAction::Concede | LegalAction::PassPriority)).cloned();
        let yes_no = |keep: bool| d.actions.iter().find(|a| matches!(a, LegalAction::ReturnCommanderToCommandZone { .. }) != keep && matches!(a, LegalAction::ReturnCommanderToCommandZone { .. } | LegalAction::LeaveCommanderInZone { .. })).cloned();
        let (action, p) = match d.kind {
            DecisionKind::Priority => {
                // Upkeep costs are offered beside the ordinary plays.
                if let Some(a) = d.actions.iter().find(|a| matches!(a, LegalAction::PayEcho { pay, .. } | LegalAction::PayCumulativeUpkeep { pay, .. } | LegalAction::PayRecover { pay, .. } if *pay == self.agree(true))) {
                    (Some(a.clone()), ActionParams::default())
                } else {
                    return self.act(l, d);
                }
            }
            DecisionKind::DeclareAttackers => {
                let mine = self.todo.first().is_some_and(|n| text(n, "do") == "attack" && seat(n["seat"].as_u64().unwrap_or(0)) == d.player && self.due(&g, n));
                let mut out: Vec<(ObjectId, AttackTarget)> = Vec::new();
                if mine {
                    self.begin();
                    for a in self.now["attackers"].as_array().cloned().unwrap_or_default() {
                        let to = self.find(&g, text(&a, "defender"));
                        let id = text(&a, "id");
                        let who = match id.strip_prefix("name:") {
                            Some(n) => g.objects().iter().find(|(c, o)| o.zone == ZoneId::Battlefield && o.controller == d.player && front(&nm(&g, **c)) == front(n) && !out.iter().any(|x| x.0 == **c)).map(|x| *x.0),
                            None => self.ids.get(id).copied(),
                        };
                        match (who, to) {
                            (Some(c), Some(Target::Player(p))) => out.push((c, AttackTarget::Player(p))),
                            (Some(c), Some(Target::Object(o))) => out.push((c, AttackTarget::Planeswalker(o))),
                            _ => self.notes.push(format!("no attacker {id}")),
                        }
                    }
                }
                let exert: Vec<ObjectId> = out.iter().map(|x| x.0).filter(|c| self.says(&format!("exert {}", nm(&g, *c)))).collect();
                if exert.is_empty() && out.is_empty() {
                    return l.submit_command(Command::PassPriority { player: d.player }, d.player, false).map(|_| ()).or_else(|_| self.plain_attack(l, d, out, exert));
                }
                return self.plain_attack(l, d, out, exert);
            }
            DecisionKind::DeclareBlockers => {
                let at = self.todo.iter().position(|n| text(n, "do") == "block" && seat(n["seat"].as_u64().unwrap_or(0)) == d.player && self.due(&g, n));
                let mut out = Vec::new();
                if let Some(at) = at {
                    let n = self.todo.remove(at);
                    for b in n["blocks"].as_array().cloned().unwrap_or_default() {
                        match (self.find(&g, text(&b, "blocker")), self.find(&g, text(&b, "attacker"))) {
                            (Some(Target::Object(w)), Some(Target::Object(a))) => out.push((w, a)),
                            _ => self.notes.push("block not offered".into()),
                        }
                    }
                }
                let a = d.actions.iter().find(|a| matches!(a, LegalAction::DeclareBlockers { .. })).cloned();
                if a.is_none() {
                    return self.act(l, d);
                }
                (a, ActionParams { blockers: out, ..Default::default() })
            }
            DecisionKind::CommanderZoneChoice => (yes_no(self.says("keep it")), ActionParams::default()),
            _ => match first {
                Some(LegalAction::DiscardToHandSize { count, ref hand, .. }) => {
                    let c = self.pick_ids(&g, hand, count as usize, count as usize);
                    (first, ActionParams { discard_cards: c, ..Default::default() })
                }
                Some(LegalAction::ChooseTriggerTargets { ref slots, .. }) => {
                    let mut all = Vec::new();
                    for s in slots {
                        let c: Vec<Target> = s.candidates.iter().map(|t| t.target.clone()).collect();
                        let mut t = self.pick(&g, &c, 1);
                        if t.is_empty() && !c.is_empty() && !(s.optional && self.says(": no")) {
                            t.push(c[0].clone());
                        }
                        all.push(t);
                    }
                    (first, ActionParams { trigger_targets: all, ..Default::default() })
                }
                Some(LegalAction::AnswerEffectChoice { ref question, ref answer, .. }) => {
                    let a = self.effect(&g, question, answer);
                    (first, ActionParams { effect_choice_answer: Some(a), ..Default::default() })
                }
                other => (other, ActionParams::default()),
            },
        };
        let Some(action) = action else {
            return l.submit_command(Command::PassPriority { player: d.player }, d.player, false).map(|_| ()).map_err(|e| format!("{:?} {e:?}", d.kind));
        };
        if self.trace {
            eprintln!("   seat {} {} -> {}", seat_no(d.player), format!("{action:?}").chars().take(400).collect::<String>(), format!("{p:?}").chars().take(300).collect::<String>());
        }
        let i = d.actions.iter().position(|a| format!("{a:?}") == format!("{action:?}")).unwrap_or(0);
        match l.submit(d.seq, HumanChoice { action_index: i, params: p }) {
            Ok(_) => Ok(()),
            Err(e) => {
                self.notes.push(format!("refused answer {e:?}").chars().take(300).collect());
                l.submit(d.seq, HumanChoice { action_index: i, params: ActionParams::default() }).map(|_| ()).map_err(|e| format!("{e:?}"))
            }
        }
    }
    fn plain_attack(&mut self, l: &mut Local, d: &PendingDecision, out: Vec<(ObjectId, AttackTarget)>, exert: Vec<ObjectId>) -> Result<(), String> {
        let g = l.state().clone();
        let out_len = out.len();
        let p = ActionParams { attackers: out, ..Default::default() };
        let Some(a) = d.actions.iter().find(|a| matches!(a, LegalAction::DeclareAttackers { .. })) else { return Err("no attack offered".into()) };
        let mut c = action_to_command_with_params(&g, d.player, a, &p).map_err(|e| e.to_string())?;
        if let Command::DeclareAttackers { exert_choices, .. } = &mut c {
            *exert_choices = exert;
        }
        if self.trace {
            eprintln!("   {c:?}");
        }
        // An attack that costs mana is paid for by tapping lands first.
        if out_len > 0 && self.says(": yes") {
            if let Ok(taps) = pay(&g, &c, d.player) {
                for t in taps {
                    l.submit_command(t, d.player, false).map_err(|e| format!("{e:?}"))?;
                }
            }
        }
        match l.submit_command(c.clone(), d.player, false).or_else(|e| if self.says(": yes") { l.submit_command(c.clone(), d.player, true) } else { Err(e) }) {
            Ok(_) => Ok(()),
            Err(e) => {
                self.notes.push(format!("attack refused {e:?}").chars().take(300).collect());
                let c = action_to_command_with_params(&g, d.player, a, &ActionParams::default()).map_err(|e| e.to_string())?;
                l.submit_command(c, d.player, false).map(|_| ()).map_err(|e| format!("{e:?}"))
            }
        }
    }

    fn effect(&mut self, g: &GameState, q: &EffectChoiceQuestion, given: &EffectChoiceAnswer) -> EffectChoiceAnswer {
        let split = |me: &Script, cards: &[ObjectId], away: &str| {
            let gone = |c: &ObjectId| {
                let n = front(&nm(g, *c));
                me.words().iter().any(|w| w.to_lowercase().contains(&n) && w.contains(away))
            };
            let (a, b): (Vec<ObjectId>, Vec<ObjectId>) = cards.iter().copied().partition(|c| gone(c));
            (a, b)
        };
        match q {
            EffectChoiceQuestion::SearchLibrary { candidates, may_fail_to_find } => {
                let mut f = self.pick_ids(g, candidates, 0, 1);
                if f.is_empty() && !(*may_fail_to_find && self.says(": no")) {
                    f.extend(candidates.first());
                }
                EffectChoiceAnswer::SearchLibrary { found: f.first().copied() }
            }
            EffectChoiceQuestion::Scry { looked_at } => {
                let (bottom, top) = split(self, looked_at, "bottom");
                EffectChoiceAnswer::Scry { bottom, top }
            }
            EffectChoiceQuestion::Surveil { looked_at } => {
                let (graveyard, top) = split(self, looked_at, "graveyard");
                EffectChoiceAnswer::Surveil { graveyard, top }
            }
            EffectChoiceQuestion::Discard { hand, count } => EffectChoiceAnswer::Discard { chosen: self.pick_ids(g, hand, *count as usize, *count as usize) },
            EffectChoiceQuestion::ChooseObject { candidates, count, up_to } => {
                let n = (*count as usize).min(candidates.len());
                let least = if *up_to && self.says(": no") { 0 } else { n };
                EffectChoiceAnswer::ChooseObject { chosen: self.pick_ids(g, candidates, least, n) }
            }
            EffectChoiceQuestion::PayOptionalCost { .. } => EffectChoiceAnswer::PayOptionalCost { pay: self.agree(true) },
            #[allow(unreachable_patterns)]
            _ => given.clone(),
        }
    }
}

/// Which mana abilities make the command payable: tried on copies, few first.
fn pay(g: &GameState, c: &Command, me: PlayerId) -> Result<Vec<Command>, String> {
    let first = match process_command(g.clone(), c.clone()) {
        Ok(_) => return Ok(vec![]),
        Err(e) => format!("{e:?}"),
    };
    if !first.contains("Mana") {
        return Err(first);
    }
    let sources = |g: &GameState| -> Vec<(String, Command)> {
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for a in StubProvider.legal_actions(g, me) {
            let (src, mana) = match &a {
                LegalAction::TapForMana { source, .. } => (*source, true),
                LegalAction::ActivateAbility { source, .. } if g.objects().get(source).is_some_and(|o| o.zone == ZoneId::Battlefield) => (*source, calculate_characteristics(g, *source).is_some_and(|c| c.activated_abilities.iter().any(|a| a.description.contains("Add ")))),
                _ => continue,
            };
            let Ok(c) = action_to_command_with_params(g, me, &a, &ActionParams::default()) else { continue };
            if !mana {
                continue;
            }
            let key = format!("{} {:?}", nm(g, src), format!("{c:?}").replace(&format!("{src:?}"), ""));
            if seen.insert(key.clone()) {
                out.push((key, c));
            }
        }
        for (id, o) in g.objects().iter().filter(|(_, o)| o.zone == ZoneId::Battlefield && o.controller == me && !o.status.tapped) {
            let key = format!("{} tap", nm(g, *id));
            if calculate_characteristics(g, *id).is_some_and(|c| !c.mana_abilities.is_empty()) && !out.iter().any(|(_, c)| format!("{c:?}").contains(&format!("{id:?}"))) && seen.insert(key.clone()) {
                out.push((key, Command::TapForMana { player: me, source: *id, ability_index: 0, chosen_color: None, hybrid_choices: vec![], phyrexian_life_payments: vec![] }));
            }
            let _ = o;
        }
        out
    };
    let mut line: Vec<(GameState, Vec<Command>)> = vec![(g.clone(), vec![])];
    let mut tried = HashSet::new();
    let mut work = 0;
    for _ in 0..16 {
        let mut next = Vec::new();
        for (g, done) in &line {
            for (key, t) in sources(g) {
                let mut mark: Vec<String> = done.iter().map(|c| format!("{c:?}")).collect();
                mark.push(key);
                let Ok((n, _)) = process_command(g.clone(), t.clone()) else { continue };
                let p = &n.players()[&me].mana_pool;
                let left = sources(&n).iter().map(|x| x.0.clone()).collect::<Vec<_>>();
                if !tried.insert(format!("{p:?} {left:?} {}", n.objects().iter().filter(|(_, o)| o.zone == ZoneId::Battlefield && o.controller == me && !o.status.tapped).count())) {
                    continue;
                }
                work += 1;
                let mut d = done.clone();
                d.push(t);
                if process_command(n.clone(), c.clone()).is_ok() {
                    return Ok(d);
                }
                if work > 1500 {
                    return Err(first);
                }
                next.push((n, d));
            }
        }
        if next.is_empty() {
            break;
        }
        line = next;
    }
    Err(first)
}

fn overlap(want: &str, have: &str) -> i32 {
    if have.starts_with(want) {
        return 60;
    }
    if have.contains(want) {
        return 40;
    }
    want.split(|c: char| !c.is_alphanumeric()).filter(|w| w.len() > 2 && have.contains(w)).count() as i32 * 10
}
fn loyalty_text(g: &GameState, id: ObjectId, index: usize) -> String {
    let Some(d) = g.objects().get(&id).and_then(|o| o.card_id.clone()).and_then(|c| g.card_registry().get(c)) else { return String::new() };
    let costs: Vec<String> = d.abilities.iter().filter_map(|a| {
        let t = format!("{a:?}");
        let at = t.strip_prefix("LoyaltyAbility { cost: ")?.to_string();
        Some(at.split([')', ',']).next().unwrap_or("").to_string())
    }).collect();
    let c = costs.get(index).cloned().unwrap_or_default();
    let n = c.split('(').nth(1).unwrap_or("0").to_string();
    if c.starts_with("Plus") { format!("+{n}") } else if c.starts_with("Minus") { format!("-{n}") } else { "0".into() }
}
fn rank(s: Step) -> u32 {
    [Step::Untap, Step::Upkeep, Step::Draw, Step::PreCombatMain, Step::BeginningOfCombat, Step::DeclareAttackers, Step::DeclareBlockers, Step::FirstStrikeDamage, Step::CombatDamage, Step::EndOfCombat, Step::PostCombatMain, Step::End, Step::Cleanup]
        .iter()
        .position(|x| *x == s)
        .unwrap_or(99) as u32
}
fn step_of(s: &str) -> Option<Step> {
    Some(match s {
        "upkeep" => Step::Upkeep,
        "draw" => Step::Draw,
        "main1" => Step::PreCombatMain,
        "combat_begin" => Step::BeginningOfCombat,
        "attackers" => Step::DeclareAttackers,
        "blockers" => Step::DeclareBlockers,
        "damage" => Step::CombatDamage,
        "main2" => Step::PostCombatMain,
        "end" => Step::End,
        _ => return None,
    })
}

fn castable(l: &Local, p: PlayerId) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut g = l.state().clone();
    if !g.active_players().contains(&p) || g.active_players().len() < 2 {
        return out;
    }
    g.turn_mut().priority_holder = Some(p);
    let mine: Vec<ObjectId> = g.objects().iter().filter(|(_, o)| matches!(o.zone, ZoneId::Hand(q) | ZoneId::Command(q) if q == p)).map(|x| *x.0).collect();
    for id in mine {
        let n = nm(&g, id);
        if out.contains(&n) || g.objects()[&id].characteristics.card_types.contains(&CardType::Land) {
            continue;
        }
        let mut t: Vec<Vec<Target>> = vec![vec![]];
        t.extend(g.active_players().iter().map(|p| vec![Target::Player(*p)]));
        t.extend(g.objects().iter().filter(|(_, o)| matches!(o.zone, ZoneId::Battlefield | ZoneId::Stack)).map(|(id, _)| vec![Target::Object(*id)]));
        for targets in t {
            let c = Command::CastSpell(Box::new(CastSpellData { player: p, card: id, targets, convoke_creatures: vec![], improvise_artifacts: vec![], delve_cards: vec![], kicker_times: 0, alt_cost: None, prototype: false, modes_chosen: vec![], x_value: 0, hybrid_choices: vec![], phyrexian_life_payments: vec![], face_down_kind: None, additional_costs: vec![] }));
            if pay(&g, &c, p).is_ok() {
                out.push(n);
                break;
            }
        }
    }
    out.sort();
    out
}

fn board(l: &Local, id: &Value, seconds: f64) -> Value {
    let g = l.state();
    let names = |z: ZoneId| -> Vec<String> { g.zones().get(&z).map(|z| z.object_ids()).unwrap_or_default().into_iter().map(|i| nm(g, i)).collect() };
    let seats: Vec<Value> = (0..4u64)
        .map(|n| {
            let p = seat(n);
            let field: Vec<Value> = g.objects().iter().filter(|(_, o)| o.zone == ZoneId::Battlefield && o.controller == p && !o.status.phased_out).map(|(i, o)| {
                let c = calculate_characteristics(g, *i).unwrap_or(o.characteristics.clone());
                let creature = c.card_types.contains(&CardType::Creature);
                let counters: Vec<String> = o.counters.iter().filter(|c| *c.1 > 0).map(|(k, n)| format!("{} x {n}", counter_name(k))).collect();
                json!({"name": nm(g, *i), "counters": format!("[{}]", counters.join(", ")), "token": o.is_token, "tapped": o.status.tapped, "creature": creature,
                    "power": if creature { c.power.unwrap_or(0) } else { 0 }, "toughness": if creature { c.toughness.unwrap_or(0) } else { 0 }})
            }).collect();
            let mut library = names(ZoneId::Library(p));
            library.reverse();
            json!({"in_game": g.active_players().contains(&p), "life": g.players()[&p].life_total, "castable": castable(l, p), "hand": names(ZoneId::Hand(p)), "library": library, "graveyard": names(ZoneId::Graveyard(p)),
                "exile": g.objects().iter().filter(|(_, o)| o.zone == ZoneId::Exile && o.owner == p).map(|(i, _)| nm(g, *i)).collect::<Vec<_>>(), "command": names(ZoneId::Command(p)), "battlefield": field})
        })
        .collect();
    json!({"id": id, "seed": 1, "active": seat_no(g.turn().active_player), "seconds": seconds, "seats": seats})
}
fn counter_name(c: &CounterType) -> String {
    match c {
        CounterType::PlusOnePlusOne => "+1/+1".into(),
        CounterType::MinusOneMinusOne => "-1/-1".into(),
        CounterType::Custom(s) => s.to_lowercase(),
        c => format!("{c:?}").to_lowercase(),
    }
}

fn load(s: &Value, defs: &HashMap<String, CardDefinition>) -> Result<(Local, HashMap<String, ObjectId>), String> {
    let players = s["players"].as_array().cloned().unwrap_or_default();
    // Cards of ours that only fill places: a stand-in without text does.
    let filler = |n: &str| ["Atogatog", "Wastes", "Craw Wurm"].contains(&n);
    let by: HashMap<String, &CardDefinition> = defs.values().map(|d| (front(&d.name), d)).collect();
    let mut missing: Vec<String> = Vec::new();
    let mut spec = |owner: PlayerId, n: &str, z: ZoneId| -> ObjectSpec {
        if filler(n) && !by.contains_key(&front(n)) {
            return if n == "Wastes" { ObjectSpec::land(owner, n).with_mana_ability(ManaAbility::tap_for(ManaColor::Colorless)).in_zone(z) } else { ObjectSpec::creature(owner, n, 6, 4).with_colors(vec![Color::Green]).with_mana_cost(ManaCost { generic: 4, green: 2, ..Default::default() }).in_zone(z) };
        }
        match by.get(&front(n)) {
            Some(d) if d.completeness.is_complete() => enrich_spec_from_def(ObjectSpec::card(owner, &d.name).in_zone(z).with_card_id(d.card_id.clone()), defs),
            _ => {
                missing.push(n.to_string());
                ObjectSpec::card(owner, n).in_zone(z)
            }
        }
    };
    let mut b = GameStateBuilder::new().with_registry(CardRegistry::new(defs.values().cloned().collect::<Vec<_>>())).at_step(Step::PreCombatMain).active_player(seat(0)).turn_number(FIRST);
    for (i, p) in players.iter().enumerate() {
        b = b.add_player(seat(i as u64)).player_life(seat(i as u64), p["life"].as_i64().unwrap_or(40) as i32);
        for c in strs(&p["commanders"]) {
            if let Some(d) = by.get(&front(&c)) {
                b = b.player_commander(seat(i as u64), d.card_id.clone());
            }
        }
    }
    let mut marks: Vec<(String, Option<String>, bool, u64, u64)> = Vec::new();
    for (i, p) in players.iter().enumerate() {
        let me = seat(i as u64);
        for n in strs(&p["library"]).iter().rev() {
            b = b.object(spec(me, n, ZoneId::Library(me)));
        }
        for (k, z) in [("hand", ZoneId::Hand(me)), ("graveyard", ZoneId::Graveyard(me)), ("exile", ZoneId::Exile), ("command", ZoneId::Command(me))] {
            for n in strs(&p[k]) {
                b = b.object(spec(me, &n, z));
            }
        }
        for (k, m) in p["battlefield"].as_array().cloned().unwrap_or_default().iter().enumerate() {
            let owner = m["owner"].as_u64().unwrap_or(i as u64);
            let n = text(m, "name");
            let mut o = if m["token"].is_null() { spec(seat(owner), n, ZoneId::Battlefield) } else {
                ObjectSpec::creature(me, n, 1, 1).with_colors(vec![Color::White]).with_subtypes(vec![SubType(n.to_string())]).token()
            };
            o = o.controlled_by(me);
            if m["tapped"].as_bool().unwrap_or(false) {
                o = o.tapped();
            }
            for (k, v) in m["counters"].as_object().cloned().unwrap_or_default() {
                let Some(c) = parse_counter_type(&k).or(if k == "lore" { Some(CounterType::Lore) } else { None }) else { return Err(format!("not loadable: no {k} counters")) };
                o = o.with_counter(c, v.as_u64().unwrap_or(0) as u32);
            }
            b = b.object(o);
            marks.push((m["id"].as_str().map_or(format!("#{i}.{k}"), String::from), m["attached_to"].as_str().map(String::from), m["sick"].as_bool().unwrap_or(false), i as u64, owner));
        }
    }
    if !missing.is_empty() {
        missing.sort();
        missing.dedup();
        return Err(format!("not loadable: no {}", missing.join("; ")));
    }
    let mut g = b.build().map_err(|e| format!("not loadable: {e:?}"))?;
    let mut field: Vec<ObjectId> = g.objects().iter().filter(|(_, o)| o.zone == ZoneId::Battlefield).map(|x| *x.0).collect();
    field.sort();
    if field.len() != marks.len() {
        return Err(format!("not loadable: {} permanents of {}", field.len(), marks.len()));
    }
    let ids: HashMap<String, ObjectId> = marks.iter().zip(&field).map(|(m, id)| (m.0.clone(), *id)).collect();
    for ((_, to, sick, _, _), id) in marks.iter().zip(&field) {
        g.objects_mut().get_mut(id).unwrap().has_summoning_sickness = *sick;
        if let Some(to) = to.as_ref().and_then(|t| ids.get(t)) {
            g.objects_mut().get_mut(id).unwrap().attached_to = Some(*to);
            g.objects_mut().get_mut(to).unwrap().attachments.push_back(*id);
        }
    }
    register_commander_zone_replacements(&mut g);
    let registry = g.card_registry().clone();
    for id in &field {
        let (card, who) = { let o = &g.objects()[id]; (o.card_id.clone(), o.controller) };
        rules::replacement::register_permanent_replacement_abilities(&mut g, *id, who, card.as_ref(), &registry);
        rules::replacement::register_static_continuous_effects(&mut g, *id, card.as_ref(), &registry, false);
    }
    let more: u32 = g.additional_land_play_sources().iter().filter(|x| x.controller == seat(0)).map(|x| x.count).sum();
    g.players_mut().get_mut(&seat(0)).unwrap().land_plays_remaining = 1 + more;
    Ok((Local::resume(g, 7), ids))
}

fn run(s: Value, defs: &HashMap<String, CardDefinition>, trace: bool) -> Result<String, String> {
    let id = text(&s, "id").to_string();
    let (mut l, ids) = load(&s, defs)?;
    let todo = s["script"].as_array().cloned().unwrap_or_default();
    let last = todo.iter().map(|t| t["turn"].as_u64().unwrap_or(0) as u32).max().unwrap_or(0);
    let attacks = todo.iter().any(|t| text(t, "do") == "attack");
    let seen = l.state().objects().iter().filter(|(_, o)| o.zone == ZoneId::Battlefield).map(|x| *x.0).collect();
    let mut k = Script { s: s.clone(), ids, todo, now: json!({}), used: HashMap::new(), targets: vec![], notes: vec![], last, attacks, made: vec![], seen, tried: HashSet::new(), trace };
    let t0 = Instant::now();
    let mut why = "too many questions".to_string();
    for _ in 0..5000 {
        let d = match l.advance() {
            AdvanceOutcome::AwaitingHuman(d) => d,
            AdvanceOutcome::GameOver(_) => {
                why = "over".into();
                break;
            }
            AdvanceOutcome::Halted(h) => {
                why = format!("halted {h:?}");
                break;
            }
        };
        k.look(l.state());
        if trace {
            for (id, o) in l.state().objects().iter().filter(|(_, o)| o.zone == ZoneId::Battlefield && !o.characteristics.card_types.contains(&CardType::Land)) {
                eprint!("{} {:?} | ", o.characteristics.name, calculate_characteristics(l.state(), *id).map(|c| c.keywords));
            }
            eprintln!("  t{} {:?} seat {} {:?} stack {} pending {}", l.state().turn().turn_number, l.state().turn().step, d.player.0 - 1, d.kind, l.state().stack_objects().len(), l.state().pending_triggers().len());
        }
        if d.kind == DecisionKind::Priority && k.at_check(l.state()) {
            why.clear();
            break;
        }
        if t0.elapsed() > Duration::from_secs(40) {
            why = "time limit".into();
            break;
        }
        if let Err(e) = k.answer(&mut l, &d) {
            why = e;
            break;
        }
    }
    k.look(l.state());
    if !why.is_empty() {
        k.notes.push(format!("ended before the check: {why}"));
    }
    for t in k.todo.clone() {
        k.notes.push(format!("not played: {} {}", text(&t, "do"), text(&t, "card")));
    }
    let b = board(&l, &s["id"], t0.elapsed().as_secs_f64());
    let mut out = format!("TOKENS\t{id}\t1\t{}\nBOARD\t{b}", k.made.join(","));
    for n in &k.notes {
        out += &format!("\nNOTE\t{id}\t1\t{}", n.replace('\n', " "));
    }
    Ok(out)
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let all: Vec<Value> = serde_json::from_slice(&std::fs::read(&a[1]).expect("file")).expect("json");
    let only = a.get(2).cloned().unwrap_or_default();
    let defs: &'static HashMap<String, CardDefinition> = Box::leak(Box::new(all_cards().into_iter().map(|d| (d.name.clone(), d)).collect()));
    for s in &all {
        let id = text(s, "id").to_string();
        if !only.is_empty() && only != id {
            continue;
        }
        let (s, trace) = (s.clone(), !only.is_empty());
        match std::thread::Builder::new().stack_size(256 << 20).spawn(move || run(s, defs, trace)).expect("thread").join() {
            Ok(Ok(o)) => println!("{o}"),
            Ok(Err(e)) => println!("ERROR\t{id}\t{e}"),
            Err(p) => println!("ERROR\t{id}\tpanic {}", p.downcast_ref::<String>().cloned().or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default().replace('\n', " ")),
        }
    }
}
