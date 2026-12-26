//! Loads the benchmark's prepared positions into baylee, follows their scripts and prints the board.
//! `bl-scen CARDS rules positions.json [id]` (with an id it also prints every question and answer)
//! `bl-scen CARDS ai|quick positions.json SEEDS PART OF LIMIT [id]`: baylee's own Expert decides (quick: without look-ahead)
//! `bl-scen CARDS games|quickgames tables.json PART OF LIMIT [table|all] [DIR]`: with DIR each game is recorded there (rec.rs)
use baylee_ai::AIProfile;
use baylee_cards_dsl::effect::CounterKind;
use baylee_cards_dsl::{AbilityDef, CardDef, Coverage};
use baylee_cards_pool as _;
use baylee_client_core::manaplan::{Step as Tapping, Tap};
use baylee_core::card_metadata::{DeckChoices, RulesMetadata};
use baylee_core::ids::{Defender, ObjectId, PlayerId, PrintRef, TargetRef};
use baylee_core::mana::{ManaColor, ManaCost};
use baylee_core::preset::{
    DeckEntry, Finish, FormatId, GamePreset, HouseRules, PrintInfo, ScenarioSetup, ScenarioStartStep, SeatCapabilities, SeatController,
    SeatGraveyard, SeatSpec,
};
use baylee_engine::choice::{
    ArrangePlace, CastModeDesc, CastModeKind, ChoicePrompt, LegalActions, NumberPrompt, Pending, PlayerAction, TURN_FACE_UP, TargetPrompt,
    YesNoPrompt, timeout_answer,
};
use baylee_engine::event::Cause;
use baylee_engine::object::{ObjectKind, Status};
use baylee_engine::state::{Commander, GameState};
use baylee_engine::turn::{Phase, Step};
use baylee_engine::zone::{Zone, ZoneLocation as Loc, ZonePosition};
use baylee_gamehost::HostForesight;
/// A new table has loop detection off.
type Session = baylee_gamehost::Session<baylee_engine::engine::NoLoopDetection>;
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;

mod rec;

type Texts = HashMap<String, Vec<Vec<String>>>;
thread_local! { static TEXTS: RefCell<Texts> = RefCell::default(); }

fn front(n: &str) -> String { n.split(" // ").next().unwrap().to_lowercase() }
fn same(a: &str, b: &str) -> bool { front(a) == front(b) }
fn strs(v: &Value) -> Vec<String> { v.as_array().into_iter().flatten().map(|x| x.as_str().unwrap().to_string()).collect() }
fn seat(i: usize) -> PlayerId { PlayerId::new(i as u8) }
fn cpu() -> f64 { std::fs::read_to_string("/proc/self/schedstat").unwrap().split(' ').next().unwrap().parse::<f64>().unwrap() / 1e9 }

fn card(n: &str) -> Result<&'static CardDef, String> {
    let i = baylee_cards::decks::by_name(n).or_else(|| baylee_cards::decks::by_name(n.split(" // ").next().unwrap()));
    let d = i.and_then(baylee_cards::by_index).ok_or(format!("missing card: {n}"))?;
    if matches!(d.coverage, Coverage::Implemented | Coverage::Generated) { Ok(d) } else { Err(format!("missing card: {n} ({:?})", d.coverage)) }
}
fn entry(d: &CardDef) -> DeckEntry { DeckEntry { card: d.index, print: PrintRef::new(0), rule_print: None, choices: DeckChoices::default() } }
fn entries(v: &[String]) -> Result<Vec<DeckEntry>, String> { v.iter().map(|n| card(n).map(entry)).collect() }

fn preset(seed: u64, starting: u8, scenario: Option<ScenarioSetup>, seats: Vec<SeatSpec>) -> GamePreset {
    GamePreset {
        rules: RulesMetadata::default(),
        format: FormatId::Commander,
        seed,
        house_rules: HouseRules { starting_player: scenario.is_some().then_some(starting), scenario, ..HouseRules::new_table() },
        modifiers: vec![],
        prints: vec![PrintInfo { scryfall_id: uuid::Uuid::nil(), lang: "EN".into(), finish: Finish::Normal }],
        seats,
    }
}
fn spec(controller: SeatController) -> SeatSpec {
    SeatSpec {
        controller,
        capabilities: SeatCapabilities { dev_commands: true, see_hidden: false },
        deck: vec![],
        sideboard: vec![],
        commanders: vec![],
        starting_life: None,
        starting_hand: None,
        starting_battlefield: vec![],
        emblems: vec![],
        team: None,
    }
}

fn def_of(s: &GameState, id: ObjectId) -> Option<&'static CardDef> { s.object(id).and_then(|o| o.card).and_then(|c| baylee_cards::by_index(c.index)) }
fn now_name(s: &GameState, id: ObjectId) -> String { baylee_engine::bench::name(s, id) }
/// The whole card's name, whatever side is up.
fn whole(s: &GameState, id: ObjectId) -> String { def_of(s, id).map_or_else(|| now_name(s, id), |d| d.name().to_string()) }
fn called(s: &GameState, id: ObjectId, n: &str) -> bool { same(&now_name(s, id), n) || def_of(s, id).is_some_and(|d| same(d.name(), n) || d.faces.iter().any(|f| same(f.name, n))) }
fn list(s: &GameState, z: Loc) -> Vec<ObjectId> { s.zones.list(z).iter().copied().collect() }

/// What a prepared position needs beyond the preset, applied to the state.
#[derive(Clone)]
struct Place { s: Value, short: Rc<RefCell<HashMap<String, ObjectId>>>, ids: Rc<RefCell<Vec<(ObjectId, Value, usize)>>> }

impl Place {
    fn first(&self, g: &mut GameState) {
        let seats = self.s["players"].as_array().unwrap().clone();
        // The preset lists what each seat owns, in this order.
        let mut field = list(g, Loc::Battlefield).into_iter();
        for owner in 0..seats.len() {
            for (i, p) in seats.iter().enumerate() {
                for b in p["battlefield"].as_array().into_iter().flatten() {
                    if b["token"].is_null() && b["owner"].as_u64().unwrap_or(i as u64) as usize == owner {
                        self.ids.borrow_mut().push((field.next().expect("a permanent for each line"), b.clone(), i));
                    }
                }
            }
        }
        for (i, p) in seats.iter().enumerate() {
            let me = seat(i);
            let k = p["exile"].as_array().map_or(0, Vec::len);
            if p["library"].as_array().is_some_and(Vec::is_empty) { for id in list(g, Loc::Library(me)) { g.move_object(id, Loc::OutsideGame(me), ZonePosition::Top, Cause::Setup).unwrap(); } }
            let yard = list(g, Loc::Graveyard(me));
            for id in &yard[yard.len() - k..] { g.move_object(*id, Loc::Exile(me), ZonePosition::Top, Cause::Setup).unwrap(); }
            for b in p["battlefield"].as_array().into_iter().flatten().filter(|b| !b["token"].is_null()) {
                let t = &b["token"];
                let size = |v: Option<i16>| Some(i64::from(v.unwrap_or(0)));
                let color = match t["colors"].as_str().unwrap() { "W" => baylee_cards_dsl::Color::White, "B" => baylee_cards_dsl::Color::Black, "G" => baylee_cards_dsl::Color::Green, c => panic!("token colour {c}") };
                let def = (0..u16::MAX).map_while(baylee_cards::tokens::by_token_id)
                    .find(|d| d.name == b["name"].as_str().unwrap() && d.abilities.is_empty() && d.keywords.is_empty() && d.colors.contains(color) && size(d.power) == t["power"].as_i64() && size(d.toughness) == t["toughness"].as_i64())
                    .unwrap_or_else(|| panic!("no token {b}"));
                let id = baylee_engine::bench::token(g, me, def);
                self.ids.borrow_mut().push((id, b.clone(), i));
            }
        }
        for (id, b, i) in self.ids.borrow().iter() {
            let o = g.object_mut(*id).unwrap();
            o.controller = seat(*i);
            // Taken by an Aura in the same position: it goes back when the Aura does.
            let taken = b["id"].is_string() && self.ids.borrow().iter().any(|x| x.1["attached_to"] == b["id"]);
            o.base_controller = if taken { o.owner } else { seat(*i) };
            if let Some(k) = b["id"].as_str() { self.short.borrow_mut().insert(k.to_string(), *id); }
        }
        for (id, b, _) in self.ids.borrow().iter() {
            if let Some(k) = b["attached_to"].as_str() { let to = self.short.borrow()[k]; g.object_mut(*id).unwrap().attached_to = Some(to); }
        }
        for (i, p) in seats.iter().enumerate() {
            for c in strs(&p["commanders"]) {
                if g.commanders[i].iter().any(|k| called(g, k.object, &c)) { continue }
                let me = seat(i);
                let all: Vec<ObjectId> = [Loc::Battlefield, Loc::Graveyard(me), Loc::Exile(me), Loc::Hand(me), Loc::Library(me)].into_iter().flat_map(|z| list(g, z)).collect();
                let id = all.into_iter().find(|&o| g.object(o).unwrap().owner == me && called(g, o, &c)).unwrap_or_else(|| panic!("no commander {c}"));
                g.commanders[i].push(Commander { object: id, casts: 0, answered: 0 });
            }
        }
        for (i, p) in seats.iter().enumerate() {
            for (n, k) in p["commander_casts"].as_object().into_iter().flatten() {
                let at = g.commanders[i].iter().position(|c| called(g, c.object, n)).unwrap();
                let k = k.as_u64().unwrap();
                g.commanders[i][at].casts = k as _;
                g.commander_casts[i] += k as u32;
            }
            for h in p["commander_damage"].as_array().into_iter().flatten() {
                let from = h["from"].as_u64().unwrap() as usize;
                let id = g.commanders[from].iter().map(|c| c.object).find(|&o| called(g, o, h["card"].as_str().unwrap())).unwrap();
                g.players[i].commander_damage.push((id, h["damage"].as_u64().unwrap() as u16));
            }
            g.players[i].turns_started = 5;
        }
        g.turn.number = self.s["turn"].as_u64().unwrap() as u32;
        self.again(g);
    }
    /// Sets exactly what as-enters effects and their answers may have changed.
    fn again(&self, g: &mut GameState) {
        for (id, b, _) in self.ids.borrow().iter() {
            g.timestamp += 1;
            let now = g.timestamp;
            let Some(o) = g.object_mut(*id) else { continue };
            if b["tapped"] == true { o.status.insert(Status::TAPPED) } else { o.status.remove(Status::TAPPED) }
            o.controlled_since = if b["sick"] == true { now } else { 0 };
            let old: Vec<CounterKind> = o.counters.iter().map(|x| x.0).collect();
            for k in old { o.counters.set(k, 0) }
            for (k, n) in b["counters"].as_object().into_iter().flatten() {
                let kind = CounterKind::from_setup_name(k).unwrap_or_else(|| if k == "ice" { baylee_cards_dsl::counters::ICE } else { panic!("no counter kind {k}") });
                o.counters.set(kind, n.as_u64().unwrap() as u16);
            }
        }
        for (i, p) in self.s["players"].as_array().unwrap().iter().enumerate() {
            let q = &mut g.players[i];
            q.life = p["life"].as_i64().unwrap() as i32;
            q.lands_played_this_turn = p["lands_played"].as_u64().unwrap_or(0) as _;
            q.poison = p["poison"].as_u64().unwrap_or(0) as _;
        }
        g.invalidate_projections();
        g.refresh_characteristics();
    }
}

fn step_of(s: &str) -> u8 {
    match s { "upkeep" => 1, "draw" => 2, "main1" => 3, "combat_begin" => 4, "attackers" => 5, "blockers" => 6, "damage" => 7, "main2" => 10, "end" => 11, o => panic!("step {o}") }
}
fn step_now(s: &GameState) -> u8 {
    match s.turn.step {
        Step::Untap => 0, Step::Upkeep => 1, Step::Draw => 2,
        Step::Main => if s.turn.phase == Phase::SecondMain { 10 } else { 3 },
        Step::CombatBegin => 4, Step::DeclareAttackers => 5, Step::DeclareBlockers => 6, Step::CombatDamageFirst | Step::CombatDamage => 7, Step::CombatEnd => 8,
        Step::End => 11, Step::Cleanup => 12,
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum It { Object(ObjectId), Player(PlayerId) }

/// One line of the script on its way: mana first, then the play itself.
struct Intent { act: PlayerAction, way: Option<CastModeKind>, taps: VecDeque<Tapping> }

struct Script {
    used: HashMap<String, u32>, start: u32, last: u32, standing: Vec<String>, todo: VecDeque<Value>, now: Value, targets: Vec<String>,
    short: HashMap<String, ObjectId>, check: String, attacks: bool, notes: Vec<String>, trace: bool,
    intent: Option<Intent>, way: Option<CastModeKind>, color: VecDeque<ManaColor>, no_attack: bool,
}

fn oracle(name: &str, face: usize) -> Vec<String> { TEXTS.with(|t| t.borrow().get(&front(name)).and_then(|f| f.get(face).or(f.first())).cloned().unwrap_or_default()) }

/// The printed line of an ability, as baylee's own table finds it, and its cost.
fn ability_text(s: &GameState, id: ObjectId, index: u32) -> String {
    if index == TURN_FACE_UP { return "turn face up".into() }
    let Some(o) = s.object(id) else { return String::new() };
    if let Some(t) = o.token { return baylee_cards::tokens::ability_text(baylee_cards::tokens::token_id(t), index).unwrap_or("").to_lowercase() }
    let Some(d) = def_of(s, id) else { return String::new() };
    let face = o.face_index as usize;
    // A copy has the abilities of what it copies.
    let shown = now_name(s, id);
    let d = if d.faces.iter().any(|f| f.name == shown) { d } else { baylee_cards::decks::by_name(&shown).and_then(baylee_cards::by_index).unwrap_or(d) };
    let line = baylee_cards::lines::ability_line(d.index, face, index).and_then(|l| oracle(d.name(), face).get(l.line as usize).cloned());
    let def = d.abilities_for_face(face).get(index as usize).map_or(format!("ability {index}"), |a| match a { AbilityDef::Activated { cost, .. } | AbilityDef::ActivatedConditional { cost, .. } => format!("{cost:?}"), a => format!("{a:?}").chars().take(60).collect() });
    format!("{} | {}", line.unwrap_or_default().replace('\u{2212}', "-").to_lowercase(), def.to_lowercase())
}

fn way_text(s: &GameState, id: ObjectId, k: CastModeKind) -> String {
    let mut t = format!("{k:?}").to_lowercase();
    let Some(d) = def_of(s, id).or_else(|| baylee_cards::decks::by_name(&now_name(s, id)).and_then(baylee_cards::by_index)) else { return t };
    let line = |l: Option<baylee_cards::lines::AbilityLine>| l.and_then(|l| oracle(d.name(), 0).get(l.line as usize).cloned()).unwrap_or_default().to_lowercase();
    let mode = |i: usize| { let l = line(baylee_cards::lines::mode_line(d.index, 0, i)); if l.is_empty() { baylee_cards::lines::inline_mode_words(d.index, 0, i).unwrap_or("").to_lowercase() } else { l } };
    match k {
        CastModeKind::Alternative(i) => t += &format!(" | {}", line(baylee_cards::lines::alternative_line(d.index, 0, i))),
        CastModeKind::Mode(i) => t += &format!(" | {}", mode(i)),
        CastModeKind::Modes(m) => for i in 0..8 { if m & (1 << i) != 0 { t += &format!(" | {}", mode(i)) } },
        CastModeKind::Face(i) | CastModeKind::PlayLandFace(i) => t += &format!(" | {}", d.faces.get(i).map_or("", |f| f.name).to_lowercase()),
        _ => {}
    }
    t
}

/// The way of casting the script's `how` or the other side's name means, if it means one.
fn pick_way<'a>(g: &GameState, id: ObjectId, ways: &'a [CastModeDesc], how: &str, name: &str) -> Option<&'a CastModeDesc> {
    let key = how.split([',', ' ']).next().unwrap_or("");
    let fits = |w: &&CastModeDesc| match key {
        "" | "delve" | "convoke" => false,
        "face" => w.kind == CastModeKind::Disguise,
        "without" | "exile" | "evoke" => matches!(w.kind, CastModeKind::Alternative(_)),
        "both" => matches!(w.kind, CastModeKind::Modes(m) if m.count_ones() > 1),
        "kicked" => w.kind == CastModeKind::Kicked,
        "adventure" => matches!(w.kind, CastModeKind::Face(i) if i > 0),
        k => way_text(g, id, w.kind).contains(k),
    };
    if let Some(w) = ways.iter().find(fits) { return Some(w) }
    if let Some(i) = def_of(g, id).and_then(|d| d.faces.iter().position(|f| same(f.name, name))).filter(|i| *i > 0) {
        if let Some(w) = ways.iter().find(|w| matches!(w.kind, CastModeKind::Face(k) | CastModeKind::PlayLandFace(k) if k == i)) { return Some(w) }
    }
    // Cast from elsewhere than the hand: the one way there is.
    if key.is_empty() && ways.len() == 1 && !matches!(ways[0].kind, CastModeKind::Mode(_) | CastModeKind::Modes(_)) && g.object(id).is_some_and(|o| !matches!(o.zone, Zone::Hand | Zone::Command)) { return Some(&ways[0]) }
    None
}

impl Script {
    fn words(&self) -> Vec<String> { strs(&self.now["choices"]).into_iter().chain(self.standing.iter().cloned()).collect() }
    fn says(&self, t: &str) -> bool { self.words().iter().any(|c| c.to_lowercase().contains(&t.to_lowercase())) }
    fn how(&self) -> String { self.now["how"].as_str().unwrap_or("").to_lowercase() }
    fn note(&mut self, t: String) { if !self.notes.contains(&t) { if self.trace { eprintln!("NOTE {t}") } self.notes.push(t) } }
    fn due(&self, s: &GameState, n: &Value) -> bool {
        let later = n["turn"].as_u64().unwrap_or(0) as u32;
        let step = n["step"].as_str().or(if later > 0 && !matches!(n["do"].as_str(), Some("attack" | "block")) { Some("main1") } else { None });
        s.turn.number == self.start + later && step.is_none_or(|w| step_of(w) == step_now(s))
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
    fn begin(&mut self) { self.now = self.todo.pop_front().unwrap(); self.used.clear(); self.intent = None; self.way = None; self.targets = strs(&self.now["targets"]); }
    fn find(&self, g: &GameState, w: &str) -> Option<It> {
        let me = seat(self.now["seat"].as_u64().unwrap_or(0) as usize);
        let on = |z: Loc, mine: bool, n: &str| list(g, z).into_iter().find(|&o| (!mine || g.object(o).unwrap().controller == me) && called(g, o, n)).map(It::Object);
        match w.split_once(':') {
            Some(("seat", s)) => Some(It::Player(seat(s.parse().unwrap()))),
            Some(("name", n)) => on(Loc::Battlefield, true, n).or_else(|| on(Loc::Battlefield, false, n)),
            Some(("spell", n)) => on(Loc::Stack, false, n),
            Some(("graveyard", r)) => { let (s, n) = r.split_once(':').unwrap(); on(Loc::Graveyard(seat(s.parse().unwrap())), false, n) }
            _ => self.short.get(w.trim_start_matches("id:")).map(|o| It::Object(*o)),
        }
    }
    fn at_check(&self, g: &GameState) -> bool {
        let (turn, t, at) = (self.start, g.turn.number, step_now(g));
        let later = t > turn + self.last;
        let quiet = list(g, Loc::Stack).is_empty();
        match self.check.as_str() {
            c if c.starts_with("turn:") => { let mut p = c.split(':').skip(1); let want = turn + p.next().unwrap().parse::<u32>().unwrap(); let st = p.next().map_or(3, step_of); t > want || t == want && at >= st && quiet }
            "after_script" => later || self.todo.is_empty() && self.intent.is_none() && quiet && t == turn + self.last && (!self.attacks || at > 8),
            "end_of_turn" => later || quiet && at == 11,
            "next_turn" => t > turn && (quiet && at >= 1 || at > 1),
            "next_main" => t > turn && quiet && at == 3,
            o => { let s: u8 = o.strip_prefix("end_of_seat:").unwrap().parse().unwrap(); later && quiet && g.turn.active.get() == s && at == 11 || t > turn + 5 }
        }
    }
}

struct Run { s: Session, sc: Script, ai: bool, seen: HashSet<ObjectId>, made: Vec<String> }

impl Run {
    fn g(&mut self) -> &GameState { self.s.bench_engine().state() }
    fn names(&mut self, v: &[ObjectId]) -> Vec<String> {
        let g = self.g();
        v.iter().map(|&o| if g.object(o).is_some_and(|o| o.zone == Zone::Battlefield) { now_name(g, o) } else { whole(g, o) }).collect()
    }
    fn plan_spell(&mut self, p: PlayerId, legal: &LegalActions, id: ObjectId, way: CastModeKind, cost: ManaCost) -> Option<Vec<Tapping>> {
        let view = self.s.observe_view(p);
        let pool = view.seat(p)?.mana_pool;
        baylee_ai::plan_for_spell(&cost, &pool, &view, legal, id, way).map(|p| p.steps)
    }
    fn plan_use(&mut self, p: PlayerId, legal: &LegalActions, id: ObjectId, ability: Option<u32>, cost: ManaCost) -> Option<Vec<Tapping>> {
        let view = self.s.observe_view(p);
        let pool = view.seat(p)?.mana_pool;
        match ability {
            Some(k) => { let own = baylee_ai::ability_taps_its_source(&view, id, k); baylee_ai::seat_plan_for_ability(&cost, &pool, &view, legal, id, k, own) }
            None => baylee_ai::seat_plan_for_activation(&cost, &pool, &view, legal, id, false),
        }.map(|p| p.steps)
    }
    fn price(&mut self, p: PlayerId, legal: &LegalActions, c: ObjectId) -> ManaCost {
        let view = self.s.observe_view(p);
        let printed = def_of(self.g(), c).map_or(ManaCost::ZERO, |d| d.faces[0].mana_cost);
        let g = self.g();
        let tax = if g.object(c).is_some_and(|o| o.zone == Zone::Command) { g.commanders[p.get() as usize].iter().find(|k| k.object == c).map_or(0, |k| 2 * u32::from(k.casts)) } else { 0 };
        let printed = printed.with_more_generic(tax);
        baylee_ai::spell_price(&view, c, None, legal, CastModeKind::Normal, printed)
    }
    fn tap(&mut self, t: &Tapping) -> PlayerAction {
        self.sc.color = [t.color, t.second].into_iter().flatten().collect();
        match t.tap { Tap::Intrinsic => PlayerAction::ActivateManaAbility { source: t.source }, Tap::Ability(i) => PlayerAction::ActivateAbility { source: t.source, ability_index: i } }
    }
    fn house(&mut self, p: PlayerId, q: &Pending) -> PlayerAction { self.s.house_action(p).or_else(|| timeout_answer(q)).unwrap_or(PlayerAction::PassPriority) }

    /// The next step of the script's line, or nothing.
    fn priority(&mut self, p: PlayerId, q: &Pending, legal: &LegalActions) -> PlayerAction {
        if let Some(owed) = self.s.bench_engine().payment_window() {
            let a = self.house(p, q);
            let pool = self.g().players[p.get() as usize].mana_pool.clone();
            if a == PlayerAction::PassPriority && matches!(&owed.1, baylee_core::mana::ManaPayment::Fixed(c) if !baylee_engine::mana_pay::can_pay(&pool, c)) { let c = self.sc.now["card"].clone(); self.sc.note(format!("its own payer left a payment: {c} {:?}", owed.1));
                // The rules are asked about, not its payer: tap what is left.
                if !self.ai && owed.0 == p && self.sc.now["refused"] != true { if let Some(&source) = legal.mana_abilities.first() { return PlayerAction::ActivateManaAbility { source } }
                    if let Some(x) = legal.abilities.iter().find(|x| self.s.bench_engine().state().object(x.0).unwrap().characteristics().types.contains(baylee_core::types::TypeSet::LAND)) { return PlayerAction::ActivateAbility { source: x.0, ability_index: x.1 } } }
            }
            return a;
        }
        if let Some(i) = &mut self.sc.intent {
            if let Some(t) = i.taps.pop_front() { return self.tap(&t) }
            return i.act.clone();
        }
        loop {
            let Some(n) = self.sc.todo.front().cloned() else { return PlayerAction::PassPriority };
            let g = self.s.bench_engine().state();
            let top = list(g, Loc::Stack).last().copied();
            let timely = match n["in_response_to"].as_str() {
                Some(x) => top.is_some_and(|t| called(g, t, x.trim_start_matches("trigger:")) && x.starts_with("trigger:") == (g.object(t).unwrap().kind == ObjectKind::AbilityOnStack)),
                None => top.is_none(),
            };
            let what = n["do"].as_str().unwrap().to_string();
            if n["seat"].as_u64() != Some(u64::from(p.get())) || !timely || !self.sc.due(g, &n) || matches!(what.as_str(), "attack" | "block") { return PlayerAction::PassPriority }
            let name = n["card"].as_str().unwrap().to_string();
            self.sc.now = n.clone();
            let how = self.sc.how();
            let x = n["x"].as_u64().unwrap_or(0) as u32;
            let zone = match n["from"].as_str() { Some("graveyard") => Some(Zone::Graveyard), Some("exile") => Some(Zone::Exile), Some("command") => Some(Zone::Command), Some("hand") => Some(Zone::Hand), Some("library") => Some(Zone::Library), _ => None };
            let good: HashSet<ObjectId> = legal.lands.iter().chain(&legal.castable).chain(&legal.payable).chain(&legal.mana_abilities).chain(&legal.suspendable)
                .copied().chain(legal.cast_ways.iter().map(|w| w.0)).chain(legal.abilities.iter().map(|w| w.0)).chain(legal.unpaid_abilities.iter().map(|w| w.0)).chain(legal.unpaid_suspend.iter().map(|w| w.0))
                .filter(|&o| called(g, o, &name) && zone.is_none_or(|z| g.object(o).unwrap().zone == z)).collect();
            let mut found: Option<Intent> = None;
            match what.as_str() {
                "play_land" => if let Some(&c) = legal.lands.iter().find(|o| good.contains(o)) { found = Some(Intent { act: PlayerAction::PlayLand { card: c }, way: None, taps: VecDeque::new() }) },
                "cast" => if let Some(&c) = legal.castable.iter().chain(&legal.payable).chain(legal.cast_ways.iter().map(|w| &w.0)).find(|o| good.contains(o)) {
                    let ways: Vec<CastModeDesc> = legal.cast_ways.iter().filter(|w| w.0 == c).map(|w| w.1.clone()).collect();
                    if self.sc.trace { for w in &ways { eprintln!("   way {} {:?}", way_text(g, c, w.kind), w.cost) } eprintln!("   castable {} payable {}", legal.castable.contains(&c), legal.payable.contains(&c)) }
                    let best = pick_way(g, c, &ways, &how, &name).map(|w| (w.kind, w.cost));
                    let mut taps = VecDeque::new();
                    let pay_with = self.sc.words().iter().find(|w| w.starts_with("pay with")).map(|w| w.to_lowercase());
                    if let Some(w) = pay_with {
                        for o in list(g, Loc::Battlefield) {
                            let ob = g.object(o).unwrap();
                            if ob.controller == p && !ob.status.contains(Status::TAPPED) && w.contains(&front(&now_name(g, o))) {
                                let color = def_of(g, c).and_then(|d| [ManaColor::White, ManaColor::Blue, ManaColor::Black, ManaColor::Red, ManaColor::Green].into_iter().find(|k| format!("{:?}", d.faces[0].mana_cost).contains(match k { ManaColor::White => "{W}", ManaColor::Blue => "{U}", ManaColor::Black => "{B}", ManaColor::Red => "{R}", _ => "{G}" })));
                                if legal.mana_abilities.contains(&o) { taps.push_back(Tapping { source: o, tap: Tap::Intrinsic, color: None, second: None }) }
                                else if let Some(a) = legal.abilities.iter().find(|a| a.0 == o) { taps.push_back(Tapping { source: o, tap: Tap::Ability(a.1), color, second: None }) }
                            }
                        }
                    } else {
                        let price = match best { Some(b) => Some(b), None if n["x"].is_u64() => Some((CastModeKind::Normal, self.price(p, legal, c))), None => None };
                        if let Some((k, cost)) = price {
                            let cost = if cost.has_variable() { cost.with_x(x) } else { cost };
                            if !cost.is_empty() { match self.plan_spell(p, legal, c, k, cost) { Some(t) => taps = t.into(), None => self.sc.note(format!("no plan pays {cost:?} for {name}")) } }
                        }
                    }
                    found = Some(Intent { act: PlayerAction::CastSpell { card: c }, way: best.map(|b| b.0), taps });
                },
                "turn_up" | "activate" => {
                    let ab = n["ability"].as_str().unwrap_or("").replace('\u{2212}', "-").to_lowercase();
                    let suspend = legal.suspendable.iter().map(|c| (*c, None)).chain(legal.unpaid_suspend.iter().map(|c| (c.0, Some(c.1)))).find(|c| good.contains(&c.0));
                    let mut best: Option<(i32, ObjectId, u32, Option<ManaCost>)> = None;
                    let mut seen = 0;
                    for (o, k, cost) in legal.abilities.iter().map(|a| (a.0, a.1, None)).chain(legal.unpaid_abilities.iter().map(|a| (a.0, a.1, Some(a.2)))) {
                        let turning = k == TURN_FACE_UP;
                        if turning != (what == "turn_up") || !turning && !good.contains(&o) { continue }
                        let t = ability_text(g, o, k);
                        seen += 1;
                        let mut sc = -(k.min(50) as i32);
                        if !ab.is_empty() && t.contains(ab.trim()) { sc += 100 }
                        if !ab.is_empty() && t.starts_with(ab.trim()) { sc += 20 }
                        for x in ab.split(|c: char| !c.is_alphanumeric()).filter(|x| x.len() > 3) { if t.contains(x) { sc += 6 } }
                        if let Some((l, _)) = ab.split_once(':') { if l.len() < 5 && t.starts_with(&format!("{l}:")) { sc += 60 } }
                        if self.sc.trace { eprintln!("   ability {k} of {} {cost:?} score {sc}: {}", now_name(g, o), t.chars().take(200).collect::<String>()) }
                        if best.as_ref().is_none_or(|b| sc > b.0) { best = Some((sc, o, k, cost)) }
                    }
                    let picked = if ab.contains("suspend") { suspend.map(|(c, cost)| (PlayerAction::Suspend { card: c }, c, None, cost)) }
                        else if let Some((_, o, k, cost)) = best {
                            if seen > 1 { let t = ability_text(g, o, k); self.sc.note(format!("{seen} abilities of {name}, took {}", t.chars().take(80).collect::<String>())) }
                            Some((PlayerAction::ActivateAbility { source: o, ability_index: k }, o, Some(k), cost))
                        } else { legal.mana_abilities.iter().find(|o| good.contains(o)).map(|&o| (PlayerAction::ActivateManaAbility { source: o }, o, None, None)) };
                    if let Some((act, o, k, cost)) = picked {
                        let mut taps = VecDeque::new();
                        if let Some(c) = cost {
                            let c = if c.has_variable() { c.with_x(x) } else { c };
                            match self.plan_use(p, legal, o, k, c) { Some(t) => taps = t.into(), None => self.sc.note(format!("no plan pays {c:?} for {name}")) }
                        }
                        found = Some(Intent { act, way: None, taps });
                    }
                }
                o => panic!("script {o}"),
            }
            match found {
                Some(mut i) => { let a = match i.taps.pop_front() { Some(t) => self.tap(&t), None => i.act.clone() }; self.sc.intent = Some(i); return a }
                None if n["refused"] == true => { self.sc.begin(); continue }
                None => { self.sc.note(format!("not offered: {what} {name}")); return PlayerAction::PassPriority }
            }
        }
    }

    fn answer(&mut self, p: PlayerId, q: &Pending) -> PlayerAction {
        let how = self.sc.how();
        match q {
            Pending::Priority { legal, .. } => return self.priority(p, q, legal),
            Pending::Mulligan { .. } => return PlayerAction::MulliganKeep,
            Pending::ChooseAttackers { attackers, defenders, .. } => {
                let g = self.s.bench_engine().state();
                let mut out: Vec<(ObjectId, Defender)> = vec![];
                if self.sc.todo.front().is_some_and(|n| n["do"] == "attack" && n["seat"] == json!(p.get()) && self.sc.due(g, n)) {
                    self.sc.begin();
                    for a in self.sc.now["attackers"].as_array().unwrap().clone() {
                        let to = match self.sc.find(g, a["defender"].as_str().unwrap()) { Some(It::Player(p)) => Defender::Player(p), Some(It::Object(o)) => Defender::Planeswalker(o), None => { self.sc.note(format!("no defender {a}")); continue } };
                        let id = a["id"].as_str().unwrap();
                        let one = id.strip_prefix("name:");
                        let exact = self.sc.find(g, id);
                        let hit = attackers.iter().copied().find(|o| !out.iter().any(|x| x.0 == *o) && match one { Some(n) => called(g, *o, n), None => exact == Some(It::Object(*o)) });
                        match hit { Some(o) if defenders.contains(&to) => out.push((o, to)), h => self.sc.note(format!("no attacker {id} ({})", h.is_some())) }
                    }
                }
                self.sc.color.clear();
                return PlayerAction::DeclareAttackers { attackers: out };
            }
            Pending::ChooseBlockers { .. } => {
                let g = self.s.bench_engine().state();
                if let Some(at) = self.sc.todo.iter().position(|n| n["do"] == "block" && n["seat"] == json!(p.get()) && self.sc.due(g, n)) {
                    let n = self.sc.todo.remove(at).unwrap();
                    self.sc.todo.push_front(n);
                    self.sc.begin();
                    let b = self.sc.now["blocks"].as_array().unwrap().iter().filter_map(|x| match (self.sc.find(g, x["blocker"].as_str().unwrap()), self.sc.find(g, x["attacker"].as_str().unwrap())) { (Some(It::Object(b)), Some(It::Object(a))) => Some((b, a)), _ => None }).collect();
                    return PlayerAction::DeclareBlockers { blockers: b };
                }
                if !self.ai { return PlayerAction::DeclareBlockers { blockers: vec![] } }
            }
            _ => {}
        }
        if let Pending::ChooseColor { options, .. } = q {
            if let Some(c) = self.sc.color.pop_front().filter(|c| options.contains(c)) { return PlayerAction::ChooseColor(c) }
        }
        // In its own plays the engine's player answers for the others too, unless the script's line is what is being asked about.
        let own = self.ai && !(self.sc.now["seat"].as_u64() == Some(u64::from(p.get())) && (!self.sc.words().is_empty() || !self.sc.targets.is_empty() || !how.is_empty() || self.sc.now["x"].is_u64()));
        if own || self.s.bench_engine().payment_window().is_some() { return self.house(p, q) }
        match q {
            Pending::ChooseColor { options, .. } => if let Some(c) = options.iter().find(|c| self.sc.says(&format!("{c:?}"))) { return PlayerAction::ChooseColor(*c) },
            Pending::ChooseSubtype { options, .. } => {
                let words: Vec<String> = self.sc.words().iter().flat_map(|w| w.to_lowercase().split(' ').map(String::from).collect::<Vec<_>>()).collect();
                if let Some(t) = options.iter().find(|t| baylee_core::generated::subtypes::name(**t).is_some_and(|n| words.contains(&n.to_lowercase()))) { return PlayerAction::ChooseSubtype(*t) }
            }
            Pending::ChooseNumber { min, max, reason, .. } => {
                let want = match reason {
                    NumberPrompt::X if self.sc.now["x"].is_u64() => { let x = self.sc.now["x"].as_u64().unwrap() as u32; if x > *max { self.sc.note(format!("X at most {max}")) } Some(x) }
                    NumberPrompt::Multikicker { .. } => Some(if how.contains("twice") { 2 } else { u32::from(how.contains("kick")) }),
                    NumberPrompt::CombatDamage { .. } if self.sc.says("assign 1 to the blocker") => Some(1),
                    _ => None,
                };
                if let Some(w) = want { return PlayerAction::ChooseNumber(w.clamp(*min, *max)) }
            }
            Pending::ChooseCastMode { object, options, .. } => {
                let g = self.s.bench_engine().state();
                if self.sc.trace { for o in options { eprintln!("      mode {} {} {:?}", o.index, way_text(g, *object, o.kind), o.cost) } }
                let name = self.sc.now["card"].as_str().unwrap_or("").to_string();
                if let Some(o) = self.sc.way.and_then(|w| options.iter().find(|o| o.kind == w)) { return PlayerAction::ChooseMode(o.index as usize) }
                if let Some(o) = pick_way(g, *object, options, &how, &name) { return PlayerAction::ChooseMode(o.index as usize) }
                // A choice of modes: the one the script's words fit best.
                let words: Vec<String> = strs(&self.sc.now["choices"]).iter().flat_map(|c| c.to_lowercase().split(' ').map(|x| x.trim_matches(|c: char| !c.is_alphanumeric()).to_string()).collect::<Vec<_>>()).filter(|w| w.len() > 3).collect();
                let score = |o: &CastModeDesc| { let t = way_text(g, *object, o.kind); words.iter().filter(|w| t.contains(*w)).count() };
                let best = options.iter().rev().max_by_key(|o| score(o));
                let plain = options.iter().find(|o| o.kind == CastModeKind::Normal);
                if let Some(o) = best.filter(|o| score(o) > 0).or(plain) { return PlayerAction::ChooseMode(o.index as usize) }
            }
            Pending::ChooseTargets { options, player_options, min, max, reason, .. } => {
                let (min, max) = (*min as usize, *max as usize);
                let give = |v: &[It]| PlayerAction::ChooseTargets { objects: v.iter().filter_map(|x| if let It::Object(o) = x { Some(*o) } else { None }).collect(), players: v.iter().filter_map(|x| if let It::Player(p) = x { Some(*p) } else { None }).collect() };
                if let TargetPrompt::Retarget { .. } = reason { if self.sc.says("same target") { return give(&[]) } }
                let mut names = self.names(options);
                names.extend(player_options.iter().map(|q| if ["at", "to", "targets"].iter().any(|w| self.sc.says(&format!("{w} seat {}", q.get()))) { format!("seat {}", q.get()) } else { String::new() }));
                let all: Vec<It> = options.iter().map(|o| It::Object(*o)).chain(player_options.iter().map(|p| It::Player(*p))).collect();
                if matches!(reason, TargetPrompt::Convoke) { return give(if how.contains("convoke") { &all[..max.min(all.len())] } else { &[] }) }
                let mut pick: Vec<It> = vec![];
                for t in self.sc.targets.clone() {
                    let Some(x) = self.sc.find(self.s.bench_engine().state(), &t) else { continue };
                    if all.contains(&x) && !pick.contains(&x) && pick.len() < max { pick.push(x); self.sc.targets.retain(|y| *y != t) }
                }
                if pick.len() < max { for i in self.sc.ranked(&names, max) { if pick.len() < max && !pick.contains(&all[i]) { pick.push(all[i]) } } }
                if pick.is_empty() { return if min == 0 && !strs(&self.sc.now["targets"]).is_empty() { give(&[]) } else { self.house(p, q) } }
                for x in &all { if pick.len() < min && !pick.contains(x) { pick.push(*x) } }
                return give(&pick);
            }
            Pending::ChoosePlayer { options, .. } => if let Some(It::Player(o)) = self.sc.targets.first().cloned().and_then(|t| self.sc.find(self.s.bench_engine().state(), &t)).filter(|x| matches!(x, It::Player(o) if options.contains(o))) { self.sc.targets.remove(0); return PlayerAction::ChoosePlayer(o) } else if let Some(o) = options.iter().find(|o| self.sc.says(&format!("seat {}", o.get()))) { return PlayerAction::ChoosePlayer(*o) },
            Pending::LegendChoice { options, .. } => {
                let old = |o: &&ObjectId| self.sc.short.values().any(|x| x == *o);
                let keep = if self.sc.says("original") { options.iter().find(old) } else { None };
                return PlayerAction::ChooseObjects { objects: vec![*keep.unwrap_or(&options[0])] };
            }
            Pending::DiscardChoice { count, .. } => {
                let hand = list(self.g(), Loc::Hand(p));
                let names = self.names(&hand);
                let mut v = self.sc.ranked(&names, *count as usize);
                if v.is_empty() { return self.house(p, q) }
                for i in 0..hand.len() { if v.len() < *count as usize && !v.contains(&i) { v.push(i) } }
                return PlayerAction::ChooseObjects { objects: v.into_iter().map(|i| hand[i]).collect() };
            }
            Pending::ChooseCards { options, min, max, prompt, .. } => {
                let (min, max) = (*min as usize, (*max as usize).min(options.len()));
                let give = |v: &[ObjectId]| PlayerAction::ChooseObjects { objects: v.to_vec() };
                match prompt {
                    ChoicePrompt::Delve => return give(if how.contains("delve") || self.sc.says("exile seven") { &options[..max] } else { &[] }),
                    ChoicePrompt::CastFaceDown { .. } => return give(if how.contains("face down") { &options[..max.min(1)] } else { &[] }),
                    _ => {}
                }
                let names = self.names(options);
                let mut v = self.sc.ranked(&names, max);
                // "evoke, exiling Wrath of God" names a card too.
                if v.is_empty() { v = names.iter().enumerate().filter(|(_, n)| how.contains(&front(n))).map(|x| x.0).take(max.min(1)).collect() }
                if v.is_empty() {
                    if (self.sc.says("never") || self.sc.says(": no")) && min == 0 { return give(&[]) }
                    if matches!(prompt, ChoicePrompt::SearchLibrary | ChoicePrompt::SearchLibraryOrGraveyard) && !options.is_empty() {
                        let next = (0..names.len()).find(|&i| self.sc.todo.iter().any(|t| t["card"].as_str().is_some_and(|c| same(c, &names[i]))));
                        return give(&[options[next.unwrap_or(0)]]);
                    }
                    return self.house(p, q);
                }
                for i in 0..options.len() { if v.len() < min && !v.contains(&i) { v.push(i) } }
                return PlayerAction::ChooseObjects { objects: v.into_iter().map(|i| options[i]).collect() };
            }
            Pending::Arrange { cards, piles, .. } => {
                let names = self.names(cards);
                let r = self.sc.ranked(&names, cards.len());
                let mut out: Vec<Vec<ObjectId>> = piles.iter().map(|_| vec![]).collect();
                let at = |w: ArrangePlace| piles.iter().position(|p| p.place == w);
                let order: Vec<usize> = r.iter().copied().chain((0..cards.len()).filter(|i| !r.contains(i))).collect();
                for i in order {
                    let of = |k: &str| r.contains(&i) && self.sc.words().iter().any(|w| { let w = w.to_lowercase(); w.contains(&front(&names[i])) && w.contains(k) });
                    let top = at(ArrangePlace::LibraryTop).unwrap_or(0);
                    let to = if of("bottom") { at(ArrangePlace::LibraryBottom) } else if of("graveyard") { at(ArrangePlace::Graveyard) } else if self.sc.says("one card on top") && !out[top].is_empty() { at(ArrangePlace::LibraryBottom) } else { None };
                    out[to.unwrap_or(top)].push(cards[i]);
                }
                if out.iter().zip(piles).all(|(o, p)| o.len() >= p.min as usize && o.len() <= p.max as usize) { return PlayerAction::Arrange { piles: out } }
            }
            Pending::ChoosePile { .. } => return PlayerAction::ChooseMode(0),
            Pending::YesNo { prompt, .. } => {
                use YesNoPrompt as Y;
                let sc = &self.sc;
                let word = format!("{prompt:?}").to_lowercase().split(|c: char| !c.is_alphabetic()).next().unwrap().to_string();
                return PlayerAction::YesNo(match prompt {
                    Y::Kicker | Y::KickerOption { .. } => how.contains("kick"),
                    Y::Buyback { .. } | Y::Offspring { .. } | Y::Casualty { .. } | Y::Gift { .. } | Y::Bargain | Y::Conspire | Y::Assist => how.contains(&word) || sc.says(&word),
                    Y::PayLifeOrEnterTapped { .. } | Y::PayTax { .. } | Y::PayMana { .. } | Y::PayManaAndLife { .. } | Y::PayPact { .. } | Y::PayLife { .. } | Y::PayWaterbend { .. } | Y::PayEnergy { .. } =>
                        (sc.says(": yes") || sc.says("pay life") || how.contains("life")) && !(sc.says("pay") && sc.says(": no")),
                    _ => if sc.says("never") || sc.says("keep it in hand") { false } else { sc.says(": yes") || !sc.says(": no") || sc.says("pay") },
                });
            }
            _ => {}
        }
        self.house(p, q)
    }

    fn show(&mut self, a: &PlayerAction) -> String {
        let g = self.g();
        let n = |o: &ObjectId| whole(g, *o);
        let l = |v: &[ObjectId]| v.iter().map(n).collect::<Vec<_>>();
        match a {
            PlayerAction::CastSpell { card } => format!("cast {}", n(card)),
            PlayerAction::PlayLand { card } => format!("play {}", n(card)),
            PlayerAction::ActivateManaAbility { source } => format!("tap {}", n(source)),
            PlayerAction::ActivateAbility { source, ability_index } => format!("use {} [{ability_index}]", n(source)),
            PlayerAction::ChooseObjects { objects } => format!("choose {:?}", l(objects)),
            PlayerAction::ChooseTargets { objects, players } => format!("target {:?} {players:?}", l(objects)),
            PlayerAction::Arrange { piles } => format!("arrange {:?}", piles.iter().map(|p| l(p)).collect::<Vec<_>>()),
            PlayerAction::DeclareAttackers { attackers } => format!("attack {:?}", attackers.iter().map(|a| (n(&a.0), a.1)).collect::<Vec<_>>()),
            PlayerAction::DeclareBlockers { blockers } => format!("block {:?}", blockers.iter().map(|a| (n(&a.0), n(&a.1))).collect::<Vec<_>>()),
            o => format!("{o:?}"),
        }
    }
    fn ask(&mut self, q: &Pending) -> String {
        let g = self.g();
        let l = |v: &[ObjectId]| v.iter().map(|o| whole(g, *o)).collect::<Vec<_>>();
        match q {
            Pending::Priority { .. } => format!("priority t{} step {}", g.turn.number, step_now(g)),
            Pending::ChooseCards { options, min, max, prompt, .. } => format!("cards {min}..{max} {prompt:?} {:?}", l(options)),
            Pending::ChooseTargets { options, player_options, min, max, reason, .. } => format!("targets {min}..{max} {reason:?} {:?} {player_options:?}", l(options)),
            Pending::Arrange { cards, piles, prompt, .. } => format!("arrange {prompt:?} {:?} {piles:?}", l(cards)),
            q => format!("{q:?}").chars().take(300).collect(),
        }
    }
    fn tokens(&mut self) {
        let g = self.s.bench_engine().state();
        for o in list(g, Loc::Battlefield) {
            let ob = g.object(o).unwrap();
            if ob.card.is_none() && self.seen.insert(o) { self.made.push(format!("{}:{}", ob.controller.get(), now_name(g, o))) }
        }
    }
    /// Plays until the check; says why it stopped.
    fn play(&mut self, limit: f64, place: &Place) -> &'static str {
        let t0 = cpu();
        let mut set = false;
        let mut refused = 0;
        loop {
            if cpu() - t0 > limit { return "time" }
            let e = self.s.bench_engine();
            let q = e.pending().clone();
            if let Pending::GameOver(_) = q { return "over" }
            if matches!(q, Pending::Priority { .. }) && e.payment_window().is_none() {
                if !set {
                    set = true;
                    let waiting: Vec<String> = list(e.state(), Loc::Stack).iter().map(|&o| now_name(e.state(), o)).collect();
                    place.again(e.dev_state_mut(seat(0)).unwrap());
                    e.refresh_offer();
                    if !waiting.is_empty() { self.sc.note(format!("on the stack at the start: {waiting:?}")) }
                    continue;
                }
                self.tokens();
                let g = self.s.bench_engine().state();
                while self.sc.todo.front().is_some_and(|n| n["do"] == "block" && g.turn.number > self.sc.start + n["turn"].as_u64().unwrap_or(0) as u32) { self.sc.begin(); }
                if self.sc.at_check(g) { return "check" }
            }
            if self.s.needs_pump() {
                let asked = if self.sc.trace { self.ask(&q) } else { String::new() };
                self.s.pump_at_most(1);
                let said = baylee_engine::bench::SAID.with(|s| s.take());
                if self.sc.trace { for (p, a) in said { let t = self.show(&a); if t != "PassPriority" { eprintln!("  AI {} {asked}\n     => {t}", p.get()) } } }
                continue;
            }
            let Some(p) = (0..4).map(seat).find(|p| self.s.bench_engine().pending_for(*p).is_some()) else { return "nobody asked" };
            let asked = q.asked().unwrap_or(p);
            let a = if std::mem::take(&mut self.sc.no_attack) { timeout_answer(&q).unwrap_or(PlayerAction::PassPriority) } else { match refused { 0 => self.answer(asked, &q), 1 => self.house(p, &q), _ => timeout_answer(&q).unwrap_or(PlayerAction::PassPriority) } };
            if self.sc.trace && a != PlayerAction::PassPriority { let (x, y) = (self.ask(&q), self.show(&a)); eprintln!("  seat {} {x}\n     -> {y}", p.get()) }
            let playing = matches!(q, Pending::Priority { .. }) && self.sc.intent.as_ref().is_some_and(|i| i.taps.is_empty() && i.act == a);
            let shown = self.show(&a);
            match self.s.act_slice(p, a, 0) {
                Ok(_) => {
                    refused = 0;
                    if playing { let way = self.sc.intent.take().and_then(|i| i.way); self.sc.begin(); self.sc.way = way }
                }
                Err(e) => {
                    refused += 1;
                    if self.sc.now["refused"] == true && matches!(q, Pending::ChooseAttackers { .. } | Pending::ChooseBlockers { .. }) { self.sc.no_attack = true; refused = 0 } else if playing && self.sc.now["refused"] == true { self.sc.begin(); refused = 0 } else { self.sc.note(format!("refused {shown}: {}", e.chars().take(160).collect::<String>())); self.sc.intent = None }
                    if refused > 3 { return "stuck" }
                }
            }
            self.tokens();
        }
    }
}

fn load(s: &Value, seed: u64, ai: Option<AIProfile>, trace: bool) -> Result<(Run, Place), String> {
    let players = s["players"].as_array().unwrap();
    let scripted = s["script"].as_array().is_some_and(|a| !a.is_empty());
    let mut specs: Vec<SeatSpec> = (0..players.len()).map(|i| spec(match ai { Some(p) if i == 0 || !scripted => SeatController::Ai(p), _ => SeatController::Open })).collect();
    let mut yards = vec![];
    for (i, p) in players.iter().enumerate() {
        specs[i].deck = entries(&strs(&p["library"]))?;
        // Its own player may not start without a library, so the table gets one card that `Place` takes out of the game again.
        if specs[i].deck.is_empty() && !matches!(specs[i].controller, SeatController::Open) { specs[i].deck = entries(&["Wastes".to_string()])? }
        specs[i].commanders = entries(&strs(&p["command"]))?;
        specs[i].starting_hand = Some(entries(&strs(&p["hand"]))?);
        specs[i].starting_life = Some(p["life"].as_i64().unwrap().max(1) as i32);
        let mut cards = entries(&strs(&p["graveyard"]))?;
        cards.extend(entries(&strs(&p["exile"]))?);
        yards.push(SeatGraveyard { seat: i, cards });
    }
    for owner in 0..players.len() {
        for (i, p) in players.iter().enumerate() {
            for b in p["battlefield"].as_array().into_iter().flatten() {
                if b["token"].is_null() && b["owner"].as_u64().unwrap_or(i as u64) as usize == owner { specs[owner].starting_battlefield.push(entry(card(b["name"].as_str().unwrap())?)) }
            }
        }
    }
    let scenario = ScenarioSetup { ordered_libraries: true, skip_mulligans: true, start_step: Some(ScenarioStartStep::FirstMain), starting_graveyards: yards, ..Default::default() };
    let pre = preset(seed, s["active"].as_u64().unwrap() as u8, Some(scenario), specs);
    pre.validate().map_err(|e| format!("preset: {e:?}"))?;
    let place = Place { s: s.clone(), short: Rc::default(), ids: Rc::default() };
    let first = place.clone();
    baylee_engine::bench::LOAD.with(|l| *l.borrow_mut() = Some(Box::new(move |g| first.first(g))));
    let mut sess = Session::with_detection(&pre).ok_or("no session")?;
    sess.describe(format!("bench-{}-{seed}", s["id"]), ["a", "b", "c", "d"].map(String::from).to_vec());
    sess.discard_frames();
    let todo: VecDeque<Value> = s["script"].as_array().into_iter().flatten().cloned().collect();
    let sc = Script {
        used: HashMap::new(), start: s["turn"].as_u64().unwrap() as u32, last: todo.iter().map(|t| t["turn"].as_u64().unwrap_or(0) as u32).max().unwrap_or(0), standing: strs(&s["choices"]),
        attacks: todo.iter().any(|t| t["do"] == "attack"), todo, now: Value::Null, targets: vec![], short: place.short.borrow().clone(), check: s["check_at"].as_str().unwrap().into(), notes: vec![], trace, intent: None, way: None, color: VecDeque::new(), no_attack: false,
    };
    let seen = place.ids.borrow().iter().map(|x| x.0).collect();
    Ok((Run { s: sess, sc, ai: ai.is_some(), seen, made: vec![] }, place))
}

fn counter_name(k: CounterKind) -> String {
    match k { CounterKind::Plus { power, toughness } => format!("P{power}P{toughness}"), CounterKind::Minus { power, toughness } => format!("M{power}M{toughness}"), k if k == baylee_cards_dsl::counters::ICE => "ICE".into(), k if k == baylee_cards_dsl::counters::AGE => "AGE".into(), k if k == baylee_cards_dsl::counters::BURDEN => "BURDEN".into(), k => format!("{k:?}").to_uppercase() }
}

fn board(r: &mut Run, id: &str, seed: u64, seconds: f64) -> Value {
    let seats: Vec<Value> = (0..4).map(|i| {
        let me = seat(i);
        let won = match r.s.bench_engine().pending() { Pending::GameOver(e) => e.winner, _ => None };
        let lost = r.g().players[i].has_lost() || won.is_some_and(|w| w != baylee_engine::win::Victor::Player(me));
        let mut castable: BTreeSet<String> = BTreeSet::new();
        if !lost {
            let legal = r.s.bench_engine().compute_legal(me);
            for o in &legal.castable { castable.insert(whole(r.g(), *o)); }
            let mut offers: Vec<(ObjectId, CastModeKind, ManaCost)> = legal.cast_ways.iter().map(|w| (w.0, w.1.kind, w.1.cost)).collect();
            for o in &legal.payable { let c = r.price(me, &legal, *o); offers.push((*o, CastModeKind::Normal, c)) }
            for (o, k, c) in offers {
                let c = if c.has_variable() { c.with_x(0) } else { c };
                if r.plan_spell(me, &legal, o, k, c).is_some() { castable.insert(whole(r.g(), o)); }
            }
        }
        let g = r.g();
        let names = |z: Loc| list(g, z).iter().map(|&o| whole(g, o)).collect::<Vec<_>>();
        let field: Vec<Value> = list(g, Loc::Battlefield).into_iter().filter(|&o| { let c = g.object(o).unwrap(); c.controller == me && !c.status.contains(Status::PHASED_OUT) }).map(|o| {
            let c = g.object(o).unwrap();
            let ch = c.characteristics();
            let counters: Vec<String> = c.counters.iter().map(|(k, n)| format!("{} x {n}", counter_name(k))).collect();
            json!({"name": now_name(g, o), "counters": format!("[{}]", counters.join(", ")), "token": c.card.is_none(), "tapped": c.status.contains(Status::TAPPED), "creature": ch.types.contains(baylee_core::types::TypeSet::CREATURE), "power": ch.power.unwrap_or(0), "toughness": ch.toughness.unwrap_or(0)})
        }).collect();
        let mut library = names(Loc::Library(me));
        library.reverse();
        let command: Vec<String> = list(g, Loc::Command(me)).into_iter().filter(|o| g.commanders[i].iter().any(|c| c.object == *o)).map(|o| whole(g, o)).collect();
        json!({"in_game": !lost, "life": g.players[i].life, "castable": castable, "hand": names(Loc::Hand(me)), "library": library, "graveyard": names(Loc::Graveyard(me)), "exile": (0..4).flat_map(|k| list(g, Loc::Exile(seat(k)))).filter(|&o| g.object(o).unwrap().owner == me).map(|o| whole(g, o)).collect::<Vec<_>>(), "command": command, "battlefield": field})
    }).collect();
    let active = r.g().turn.active.get();
    json!({"id": id, "seed": seed, "active": active, "seconds": seconds, "seats": seats})
}

/// Look-ahead as its own local tables allow it (`baylee-engine-local`), but without asking for a person at the table.
fn foresee(s: &mut Session) {
    fn clock() -> std::time::Duration { std::time::Duration::from_secs_f64(cpu()) }
    s.set_foresight(true);
    s.set_foresight_host(HostForesight { percent: 100, ceiling: AIProfile::EXPERT_WORK, wall: Some(baylee_gamehost::WallGuard { clock, limit: std::time::Duration::from_secs(3) }), permits: None, yields: true, needs_a_person: false });
}

/// Answers given so far in the game being played, for the watch below.
static STEP: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// The limit is only checked between answers. When one answer never ends, name the table and the answer and stop (exit 3);
/// playing that table again with STOP_AT set to that answer writes the record up to it, since games repeat exactly.
fn games(file: &str, look: bool, part: usize, of: usize, limit: f64, only: Option<&String>, out: Option<&String>) {
    let v: Value = serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
    for (i, t) in v["tables"].as_array().unwrap().iter().enumerate().filter(|(i, t)| i % of == part && only.is_none_or(|o| t["table"] == o.as_str())) {
        let path = out.map(|d| format!("{d}/{}.jsonl", t["table"].as_str().unwrap()));
        if path.as_ref().is_some_and(|p| std::path::Path::new(p).exists()) { continue }
        let mut missing = vec![];
        let mut specs = vec![];
        for d in strs(&t["seats"]) {
            let deck = &v["decks"][d.as_str()];
            let cs = strs(&deck["commanders"]);
            let mut p = spec(SeatController::Ai(AIProfile::EXPERT));
            let mut get = |n: &str| match card(n) { Ok(c) => Some(entry(c)), Err(e) => { missing.push(e.trim_start_matches("missing card: ").to_string()); None } };
            for c in deck["cards"].as_array().unwrap() { let n = c[0].as_str().unwrap(); if cs.iter().any(|x| x == n) { continue } if let Some(e) = get(n) { for _ in 0..c[1].as_u64().unwrap() { p.deck.push(e.clone()) } } }
            p.commanders = cs.iter().filter_map(|c| get(c)).collect();
            specs.push(p);
        }
        let i = t["index"].as_u64().map_or(i, |x| x as usize);
        let rec = RefCell::new(rec::Rec::new());
        let start = cpu();
        let stop_at: u64 = std::env::var("STOP_AT").ok().and_then(|x| x.parse().ok()).unwrap_or(u64::MAX);
        let over = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (done, name) = (over.clone(), t["table"].to_string());
        std::thread::spawn(move || while !done.load(std::sync::atomic::Ordering::Relaxed) {
            std::thread::sleep(std::time::Duration::from_millis(500));
            if cpu() - start > limit * 1.5 && !done.load(std::sync::atomic::Ordering::Relaxed) { println!("STUCK {name} {}", STEP.load(std::sync::atomic::Ordering::Relaxed)); std::process::exit(3) }
        });
        let seen = RefCell::new((0u32, vec![], 0u64, 0u64));
        let looked = RefCell::new(Value::Null);
        let r = catch_unwind(AssertUnwindSafe(|| {
            let pre = preset(1000 + i as u64, 0, None, specs);
            if let Err(e) = pre.validate() { return format!("preset {e:?}") }
            let Some(mut s) = Session::with_detection(&pre) else { return "no session".into() };
            s.describe(format!("bench-game-{i}"), ["a", "b", "c", "d"].map(String::from).to_vec());
            s.discard_frames();
            if look { foresee(&mut s) }
            let mut stack: HashSet<ObjectId> = HashSet::new();
            loop {
                let g = s.bench_engine().state();
                let now: HashSet<ObjectId> = list(g, Loc::Stack).into_iter().filter(|&o| g.object(o).unwrap().kind == ObjectKind::Spell).collect();
                let mut m = seen.borrow_mut();
                *m = (g.turn.number, g.players.iter().map(|p| p.life).collect(), m.2 + 1, m.3 + now.difference(&stack).count() as u64);
                stack = now;
                STEP.store(m.2, std::sync::atomic::Ordering::Relaxed);
                if m.2 >= stop_at { return "stuck".into() }
                let f = s.foresight_stats();
                *looked.borrow_mut() = json!({"asked": f.asked, "searched": f.searched, "replaced": f.replaced, "gave_up_on_time": f.walled, "refused": f.refused, "slowest_ms": f.slowest_micros / 1000, "most_work": f.most_work, "refusals": f.refusals});
                if m.0 > 400 { return "turns".into() }
                if let Pending::GameOver(_) = s.bench_engine().pending() { return "finished".into() }
                if cpu() - start - rec.borrow().cpu > limit { return "time".into() }
                if out.is_some() { rec.borrow_mut().before(&mut s) }
                s.pump_at_most(1);
                if out.is_some() { rec.borrow_mut().after(&mut s) }
            }
        }));
        over.store(true, std::sync::atomic::Ordering::Relaxed);
        let (turns, life, decisions, casts) = seen.borrow().clone();
        let mut rec = rec.into_inner();
        let seconds = cpu() - start - rec.cpu;
        let mode = if look { "expert" } else { "expert without look-ahead" };
        let end = r.unwrap_or("panic".into());
        let winner = json!(rec.winner);
        if let Some(p) = path {
            rec.finish();
            let players: Vec<Value> = strs(&t["seats"]).iter().enumerate().map(|(i, d)| json!({"seat": i, "commanders": v["decks"][d.as_str()]["commanders"]})).collect();
            missing.sort(); missing.dedup();
            let reason = match end.as_str() { "finished" => (if rec.rows.iter().filter(|x| x["e"] == "lose").count() == 3 { "last player standing" } else if rec.winner.is_none() { "a draw" } else { "a card won the game" }).to_string(), "time" => format!("{limit} CPU seconds"), "turns" => "400 turns".into(), "panic" => "the engine crashed".into(), e => e.into() };
            let (end, reason) = if end == "stuck" { ("time".to_string(), "stuck inside one decision".to_string()) } else { (end.clone(), reason) };
            let mut lines = vec![json!({"e": "game", "engine": "baylee", "setting": mode, "version": "bb667ba", "table": t["table"], "seed": 1000 + i, "players": players, "cards_missing": missing})];
            lines.append(&mut rec.rows);
            lines.push(json!({"e": "end", "end": end, "winner": winner, "reason": reason, "seconds": (seconds * 100.0).round() / 100.0}));
            std::fs::write(&p, lines.iter().map(|l| format!("{l}\n")).collect::<String>()).unwrap();
        }
        println!("{}", json!({"table": t["table"], "kind": t["kind"], "mode": mode, "end": end, "winner_seat": winner, "seconds": seconds, "recorder_seconds": rec.cpu, "decisions": decisions, "casts": casts, "turns": turns, "life": life, "look_ahead": looked.into_inner(), "missing": missing}));
    }
}

/// Keep or mulligan: its own player is asked by the engine's own mulligan window, before anything else happens.
fn hand(s: &Value, seed: u64) -> Result<&'static str, String> {
    let mut specs: Vec<SeatSpec> = (0..4).map(|_| spec(SeatController::Ai(AIProfile::EXPERT))).collect();
    for (i, p) in s["players"].as_array().unwrap().iter().enumerate() {
        specs[i].deck = entries(&strs(&p["library"]))?;
        specs[i].commanders = entries(&strs(&p["command"]))?;
        specs[i].starting_hand = Some(entries(&strs(&p["hand"]))?);
    }
    let pre = preset(seed, 0, None, specs);
    pre.validate().map_err(|e| format!("preset: {e:?}"))?;
    let mut sess = Session::with_detection(&pre).ok_or("no session")?;
    sess.describe(format!("hand-{seed}"), ["a", "b", "c", "d"].map(String::from).to_vec());
    for _ in 0..50 {
        let who = match sess.bench_engine().pending() { Pending::Mulligan { player, .. } => *player, q => return Err(format!("not asked: {q:?}").chars().take(200).collect()) };
        if who == seat(0) {
            let mut held: Vec<String> = { let g = sess.bench_engine().state(); list(g, Loc::Hand(who)).iter().map(|&o| whole(g, o)).collect() };
            let mut want = strs(&s["players"][0]["hand"]);
            held.sort(); want.sort();
            if held != want { return Err(format!("another hand: {held:?}")) }
            return Ok(match sess.house_action(who) { Some(PlayerAction::MulliganKeep) => "keep", Some(PlayerAction::MulliganTake) => "mulligan", o => return Err(format!("{o:?}")) });
        }
        sess.pump_at_most(1);
    }
    Err("seat 0 was never asked".into())
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let cards: Vec<Value> = serde_json::from_str(&std::fs::read_to_string(&a[1]).unwrap()).unwrap();
    TEXTS.with(|t| for c in &cards {
        let line = |v: &Value| v["oracle_text"].as_str().unwrap_or("").split('\n').map(String::from).collect::<Vec<_>>();
        let faces = c["card_faces"].as_array().map_or(vec![line(c)], |f| f.iter().map(line).collect());
        t.borrow_mut().insert(front(c["name"].as_str().unwrap()), faces);
    });
    drop(cards);
    let num = |i: usize| a[i].parse::<usize>().unwrap();
    let mode = a[2].as_str();
    if mode == "games" || mode == "quickgames" { return games(&a[3], mode == "games", num(4), num(5), num(6) as f64, a.get(7).filter(|x| *x != "all"), a.get(8)) }
    let ai = mode != "rules" && mode != "hands";
    let (seeds, part, of, limit) = if ai { (num(4), num(5), num(6), num(7) as f64) } else { (1, 0, 1, 20.0) };
    let only = if ai { a.get(8) } else { a.get(4) };
    let all: Vec<Value> = serde_json::from_str(&std::fs::read_to_string(&a[3]).unwrap()).unwrap();
    if mode == "hands" {
        for s in &all { for seed in 1..=num(4) as u64 { match hand(s, seed) { Ok(x) => println!("HAND\t{}\t{seed}\t{x}", s["id"].as_str().unwrap()), Err(e) => println!("ERROR\t{}\t{e}", s["id"].as_str().unwrap()) } } }
        return
    }
    for (k, s) in all.iter().enumerate() {
        let id = s["id"].as_str().unwrap();
        if only.is_some_and(|o| o != id) || k % of != part { continue }
        for seed in 1..=seeds as u64 {
            let r = catch_unwind(AssertUnwindSafe(|| -> Result<(), String> {
                let t0 = cpu();
                let (mut r, place) = load(s, seed, ai.then_some(AIProfile::EXPERT), only.is_some())?;
                if mode == "ai" { foresee(&mut r.s) }
                let end = r.play(limit, &place);
                if end != "check" { r.sc.note(format!("ended before the check: {end}")) }
                for n in r.sc.todo.clone() { r.sc.notes.push(format!("not played: {} {}", n["do"], n["card"])) }
                r.tokens();
                let b = board(&mut r, id, seed, cpu() - t0);
                println!("TOKENS\t{id}\t{seed}\t{}", r.made.join(","));
                println!("BOARD\t{b}");
                for n in &r.sc.notes { println!("NOTE\t{id}\t{seed}\t{n}") }
                Ok(())
            }));
            match r { Ok(Ok(())) => {}, Ok(Err(e)) => println!("ERROR\t{id}\t{e}"), Err(_) => println!("ERROR\t{id}\tpanic") }
        }
    }
}
