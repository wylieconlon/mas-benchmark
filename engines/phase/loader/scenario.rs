//! Loads prepared positions and lets a computer player play from them.
//!
//! `scenario CARDS DIFFICULTY SEEDS file.json...` : every position is played once for each seed, and the board is printed as
//! `BOARD<tab>JSON`. The position goes in through the engine's own debug actions. A "choice" position is left to the computer
//! players until the end of the turn. A "rules" position follows its script with the engine's normal player actions, and stops
//! where `check_at` says: everyone else passes, and only what the script leaves open is chosen by the computer player. A play the
//! engine didn't offer, and a named choice it didn't ask for, is printed as `NOTE<tab>id<tab>seed<tab>text`.
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::path::Path;
use std::time::Instant;

use engine::database::card_db::CardDatabase;
use engine::database::ComboTable;
use engine::game::deck_loading::{load_and_hydrate_decks, resolve_deck_list, DeckList, PlayerDeckList};
use engine::game::engine::apply;
use engine::ai_support::legal_actions;
use engine::game::object_reads::Reader;
use engine::types::ability::{LibraryPosition, TargetRef};
use engine::types::actions::{DebugAction, GameAction};
use engine::types::attack_target::AttackTarget;
use engine::types::format::FormatConfig;
use engine::types::game_state::{CommanderDamageEntry, GameState, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::game::game_object::AttachTarget;
use engine::types::phase::Phase;
use engine::types::player::PlayerId;
use engine::types::zones::Zone;
use phase_ai::auto_play::run_ai_actions_bounded_headless;
use phase_ai::config::{create_config_for_players, Platform};
use phase_ai::AiSession;
use rand::rngs::StdRng;
use rand::SeedableRng;
use serde_json::{json, Value};

const PILES: [(&str, Zone); 4] = [("hand", Zone::Hand), ("graveyard", Zone::Graveyard), ("exile", Zone::Exile), ("library", Zone::Library)];

fn names(value: &Value) -> Vec<String> {
    value.as_array().into_iter().flatten().map(|name| name.as_str().unwrap().split(" // ").next().unwrap().to_string()).collect()
}

fn debug(state: &mut GameState, action: DebugAction) {
    apply(state, PlayerId(0), GameAction::Debug(action.clone())).unwrap_or_else(|error| panic!("{action:?}: {error}"));
}

fn load(db: &CardDatabase, position: &Value, seed: u64) -> (GameState, HashMap<String, ObjectId>) {
    let seats = position["players"].as_array().unwrap();
    let permanents = |seat: &Value| seat["battlefield"].as_array().unwrap().clone();
    let owner_of = |card: &Value, seat: usize| card["owner"].as_u64().map_or(seat, |owner| owner as usize);
    let mut decks: Vec<PlayerDeckList> = seats
        .iter()
        .enumerate()
        .map(|(number, seat)| {
            let commander = names(&seat["commanders"]);
            let mut cards: Vec<String> = PILES.iter().flat_map(|(pile, _)| names(&seat[*pile])).collect();
            for (at, other) in seats.iter().enumerate() {
                cards.extend(
                    permanents(other)
                        .iter()
                        .filter(|card| card["token"].is_null() && owner_of(card, at) == number)
                        .flat_map(|card| names(&json!([card["name"]]))),
                );
            }
            for name in &commander {
                if !names(&seat["command"]).contains(name) {
                    cards.remove(cards.iter().position(|card| card == name).expect("a commander is somewhere"));
                }
            }
            PlayerDeckList { main_deck: cards, commander, ..Default::default() }
        })
        .collect();
    let ai_decks = decks.split_off(2);
    let opponent = decks.pop().unwrap();
    let list = DeckList { player: decks.pop().unwrap(), opponent, ai_decks, ..Default::default() };
    for name in [&list.player, &list.opponent].into_iter().chain(&list.ai_decks).flat_map(|deck| deck.main_deck.iter().chain(&deck.commander)) {
        assert!(db.get_face_by_name(name).is_some(), "no card {name}");
    }
    let mut state = GameState::new(FormatConfig::commander(), seats.len() as u8, seed);
    load_and_hydrate_decks(&mut state, &resolve_deck_list(db, &ComboTable::default(), &list), Some(db));
    state.debug_mode = true;
    state.turn_number = position["turn"].as_u64().unwrap() as u32;
    let active_player = PlayerId(position["active"].as_u64().unwrap() as u8);
    debug(&mut state, DebugAction::SetPhase { phase: Phase::PreCombatMain, active_player });

    let mut placed: HashSet<ObjectId> = HashSet::new();
    let mut short: HashMap<String, ObjectId> = HashMap::new();
    let mut attach: Vec<(ObjectId, String)> = Vec::new();
    let mut taken: Vec<(ObjectId, PlayerId)> = Vec::new();
    let mut take = |state: &GameState, owner: PlayerId, name: &str| {
        let mut ids: Vec<ObjectId> =
            state.objects.values().filter(|o| o.owner == owner && o.name == name && !placed.contains(&o.id)).map(|o| o.id).collect();
        ids.sort();
        let id = *ids.first().unwrap_or_else(|| panic!("no {name} left"));
        placed.insert(id);
        id
    };
    for (seat, given) in seats.iter().enumerate() {
        let owner = PlayerId(seat as u8);
        debug(&mut state, DebugAction::SetLife { player_id: owner, life: given["life"].as_i64().unwrap() as i32 });
        for card in permanents(given) {
            let name = names(&json!([card["name"]])).remove(0);
            let count = |key: &str| card["counters"].get(key).and_then(Value::as_i64);
            let id = if card["token"].is_null() {
                let id = take(&state, PlayerId(owner_of(&card, seat) as u8), &name);
                debug(&mut state, DebugAction::MoveToZone { object_id: id, to_zone: Zone::Battlefield, library_position: None, simulate: false });
                if owner_of(&card, seat) != seat {
                    taken.push((id, owner));
                }
                id
            } else {
                let token = &card["token"];
                let types = token["types"].as_str().unwrap().split(' ').skip(1).collect::<Vec<_>>();
                let colors: Vec<&str> = token["colors"].as_str().unwrap().chars().map(|c| match c { 'W' => "White", 'U' => "Blue", 'B' => "Black", 'R' => "Red", _ => "Green" }).collect();
                let request = json!({"type": "Custom", "data": {"owner": seat, "characteristics": {"display_name": name, "power": token["power"], "toughness": token["toughness"],
                    "core_types": ["Creature"], "subtypes": types, "supertypes": [], "colors": colors, "keywords": []}}});
                let before: HashSet<ObjectId> = state.battlefield.iter().copied().collect();
                debug(&mut state, DebugAction::CreateToken { request: serde_json::from_value(request).expect("token"), count: 1, run_etb: false });
                *state.battlefield.iter().find(|id| !before.contains(id)).expect("the token")
            };
            for (kind, _) in card["counters"].as_object().into_iter().flatten().filter(|(kind, _)| *kind != "loyalty") {
                let have = state.objects[&id].counters(Reader::Bookkeeping).iter().find(|(have, _)| have.display_phrase() == *kind);
                let delta = count(kind).unwrap() as i32 - have.map_or(0, |(_, count)| *count as i32);
                let key = match kind.as_str() {
                    "+1/+1" => "P1P1",
                    "-1/-1" => "M1M1",
                    other => other,
                };
                let counter_type = serde_json::from_value(json!(key)).expect("counter");
                debug(&mut state, DebugAction::ModifyCounters { object_id: id, counter_type, delta });
            }
            if let Some(wanted) = count("loyalty") {
                let have = state.objects[&id].loyalty(Reader::Bookkeeping).unwrap_or(0) as i64;
                let counter_type = serde_json::from_value(json!("loyalty")).expect("counter");
                debug(&mut state, DebugAction::ModifyCounters { object_id: id, counter_type, delta: (wanted - have) as i32 });
            }
            debug(&mut state, DebugAction::SetSummoningSickness { object_id: id, sick: card["sick"] == true });
            debug(&mut state, DebugAction::SetTapped { object_id: id, tapped: card["tapped"] == true });
            if let Some(key) = card["id"].as_str() {
                short.insert(key.to_string(), id);
            }
            if let Some(host) = card["attached_to"].as_str() {
                attach.push((id, host.to_string()));
            }
        }
        for (pile, zone) in PILES {
            for name in names(&given[pile]) {
                let id = take(&state, owner, &name);
                debug(&mut state, DebugAction::MoveToZone { object_id: id, to_zone: zone, library_position: (zone == Zone::Library).then_some(LibraryPosition::Bottom), simulate: false });
            }
        }
    }
    for (object_id, host) in attach {
        debug(&mut state, DebugAction::Attach { object_id, target: AttachTarget::Object(short[&host]) });
    }
    debug(&mut state, DebugAction::SetPhase { phase: Phase::PreCombatMain, active_player });
    for (object_id, controller) in taken {
        // An aura that takes control has done it by now.
        if state.objects[&object_id].controller != controller {
            debug(&mut state, DebugAction::SetController { object_id, controller });
        }
    }
    for (seat, given) in seats.iter().enumerate() {
        let player = PlayerId(seat as u8);
        for (name, casts) in given["commander_casts"].as_object().into_iter().flatten() {
            let id = commander(&state, player, name);
            state.commander_cast_count.insert(id, casts.as_u64().unwrap() as u32);
            state.commander_cast_owners.insert(id, player);
        }
        for hit in given["commander_damage"].as_array().into_iter().flatten() {
            let id = commander(&state, PlayerId(hit["from"].as_u64().unwrap() as u8), hit["card"].as_str().unwrap());
            state.commander_damage.push(CommanderDamageEntry { player, commander: id, damage: hit["damage"].as_u64().unwrap() as u32 });
        }
    }
    debug(&mut state, DebugAction::SetPhase { phase: Phase::PreCombatMain, active_player });
    state.debug_mode = false;
    (state, short)
}

fn commander(state: &GameState, owner: PlayerId, name: &str) -> ObjectId {
    state.objects.values().find(|o| o.is_commander && o.owner == owner && same(&o.name, name)).expect("the commander").id
}

fn same(one: &str, other: &str) -> bool {
    let front = |name: &str| name.split(" // ").next().unwrap().to_lowercase();
    front(one) == front(other)
}

/// The cards the player with priority may cast, which the engine lists for nobody else.
fn castable(state: &GameState, player: PlayerId) -> Vec<String> {
    if !matches!(state.waiting_for, WaitingFor::Priority { player: asked, .. } if asked == player) {
        return Vec::new();
    }
    let casts = legal_actions(state).into_iter().filter_map(|action| match action {
        GameAction::CastSpell { object_id, .. } | GameAction::CastSpellForFree { object_id, .. } => Some(state.objects[&object_id].name.clone()),
        _ => None,
    });
    casts.collect()
}

fn board(state: &GameState, id: &str, seed: u64, seconds: f64) -> Value {
    let list = |ids: Vec<ObjectId>| ids.iter().map(|id| state.objects[id].name.clone()).collect::<Vec<_>>();
    let seats: Vec<Value> = state
        .players
        .iter()
        .map(|p| {
            let field: Vec<Value> = state
                .battlefield
                .iter()
                .map(|id| &state.objects[id])
                .filter(|o| o.controller == p.id)
                .map(|o| {
                    let creature = o.card_types.core_types.contains(&engine::types::card_type::CoreType::Creature);
                    let counters: Vec<String> =
                        o.counters(Reader::Bookkeeping).iter().map(|(kind, count)| format!("{} x {count}", kind.as_str())).collect();
                    json!({"name": o.name, "counters": format!("[{}]", counters.join(", ")), "token": o.is_token, "tapped": o.tapped, "creature": creature, "power": o.power(Reader::Bookkeeping).unwrap_or(0), "toughness": o.toughness(Reader::Bookkeeping).unwrap_or(0)})
                })
                .collect();
            let command: Vec<ObjectId> = state.command_zone.iter().copied().filter(|id| state.objects[id].owner == p.id).collect();
            let exile: Vec<ObjectId> = state.exile.iter().copied().filter(|id| state.objects[id].owner == p.id).collect();
            json!({"in_game": !p.is_eliminated, "life": p.life, "castable": castable(state, p.id), "hand": list(p.hand.iter().copied().collect()), "library": list(p.library.iter().copied().collect()),
                "graveyard": list(p.graveyard.iter().copied().collect()), "exile": list(exile), "command": list(command), "battlefield": field})
        })
        .collect();
    json!({"id": id, "seed": seed, "slow": false, "active": state.active_player.0, "seconds": seconds, "seats": seats})
}

/// A rules position's script.
struct Script {
    todo: VecDeque<Value>,
    /// The play being made, whose targets and named choices answer the engine's questions.
    now: Value,
    targets: Vec<String>,
    /// Answers that hold for the whole position, not for one play.
    standing: Vec<String>,
    /// Whether the engine asked for a target. It picks the only legal one itself.
    asked: bool,
    short: HashMap<String, ObjectId>,
    check_at: String,
    /// The turn the position starts in, and how many turns later the script's last action comes.
    first: u32,
    last: u32,
    attacks: bool,
    made: BTreeMap<ObjectId, (PlayerId, String)>,
    notes: Vec<String>,
}

impl Script {
    fn new(position: &Value, short: HashMap<String, ObjectId>) -> Self {
        let todo: VecDeque<Value> = position["script"].as_array().into_iter().flatten().cloned().collect();
        let attacks = todo.iter().any(|play| play["do"] == "attack");
        let check_at = position["check_at"].as_str().unwrap().to_string();
        Self { last: todo.iter().filter_map(|play| play["turn"].as_u64()).max().unwrap_or(0) as u32, first: 0, todo, now: Value::Null, targets: Vec::new(), standing: names_of(&position["choices"]), asked: false, short, check_at, attacks, made: BTreeMap::new(), notes: Vec::new() }
    }

    fn follow(&mut self, state: &mut GameState, mut own_choice: impl FnMut(&mut GameState, PlayerId) -> usize) {
        let (turn, there) = (state.turn_number, state.battlefield.iter().copied().collect::<HashSet<_>>());
        self.first = turn;
        let trace = std::env::var_os("TRACE").is_some();
        for _ in 0..4000 {
            for id in state.battlefield.iter().filter(|id| !there.contains(id)) {
                let o = &state.objects[id];
                if o.is_token {
                    self.made.entry(*id).or_insert_with(|| (o.controller, o.name.clone()));
                }
            }
            if matches!(state.waiting_for, WaitingFor::GameOver { .. }) || self.at_check(state, turn) {
                break;
            }
            let Some(player) = state.waiting_for.acting_player() else {
                self.notes.push(format!("nobody to act: {}", kind_of(&state.waiting_for)));
                break;
            };
            let priority = matches!(state.waiting_for, WaitingFor::Priority { .. });
            if trace {
                eprintln!("AT turn {} {:?} day/night {:?}", state.turn_number, state.phase, state.day_night);
            }
            let chosen = if priority { self.play(state, player) } else { self.answer(state, player) };
            if trace && !priority {
                eprintln!("ASK {} {} -> {}", player.0, kind_of(&state.waiting_for), chosen.as_ref().map_or("own choice".into(), |a| words(state, a)));
                if chosen.is_none() {
                    eprintln!("    {}", serde_json::to_string(&state.waiting_for).unwrap().chars().take(700).collect::<String>());
                    legal_actions(state).iter().take(8).for_each(|a| eprintln!("    or {}", words(state, a)));
                }
            } else if trace && !matches!(chosen, Some(GameAction::PassPriority)) {
                eprintln!("PLAY {} {}", player.0, words(state, chosen.as_ref().unwrap()));
            }
            let done = match chosen {
                Some(action) => match apply(state, player, action.clone()) {
                    Ok(_) => true,
                    Err(error) => {
                        self.notes.push(format!("refused {}: {error}", words(state, &action)));
                        false
                    }
                },
                None => false,
            };
            if !done && own_choice(state, player) == 0 {
                self.notes.push(format!("stuck at {}", kind_of(&state.waiting_for)));
                break;
            }
        }
        for play in &self.todo {
            self.notes.push(format!("not played: {} {}", play["do"].as_str().unwrap(), play["card"].as_str().unwrap_or_default()));
        }
        self.targets_used();
    }

    fn tokens(&self, _state: &GameState) -> Vec<String> {
        self.made.values().map(|(player, name)| format!("{}:{name}", player.0)).collect()
    }

    /// Whether the board should be compared with the answer now. A play the script couldn't make is given up after the turn.
    fn at_check(&self, state: &GameState, turn: u32) -> bool {
        let later = state.turn_number > turn + self.last;
        let quiet = state.stack.is_empty() && matches!(state.waiting_for, WaitingFor::Priority { .. });
        if let Some(rest) = self.check_at.strip_prefix("turn:") {
            let (after, step) = rest.split_once(':').unwrap();
            let at = turn + after.parse::<u32>().unwrap();
            return state.turn_number > at || state.turn_number == at && quiet && state.phase >= step_of(step);
        }
        match self.check_at.as_str() {
            "after_script" => later || self.todo.is_empty() && quiet && state.turn_number == turn + self.last && (!self.attacks || state.phase > Phase::EndCombat),
            "end_of_turn" => later || quiet && state.phase == Phase::End,
            "next_turn" => later && quiet && state.phase >= Phase::Upkeep,
            "next_main" => later && quiet && state.phase == Phase::PreCombatMain,
            other => {
                let seat: u8 = other.strip_prefix("end_of_seat:").unwrap().parse().unwrap();
                later && quiet && state.active_player == PlayerId(seat) && state.phase == Phase::End || state.turn_number > turn + 5
            }
        }
    }

    /// What `player` does with priority: the script's next play when it is theirs and its time has come, else pass.
    fn play(&mut self, state: &GameState, player: PlayerId) -> Option<GameAction> {
        let pass = Some(GameAction::PassPriority);
        let Some(next) = self.todo.front().cloned() else {
            return pass;
        };
        let on_top = state.stack.last().and_then(|entry| state.objects.get(&entry.id).or(state.objects.get(&entry.source_id))).map(|o| o.name.as_str());
        let in_time = match next["in_response_to"].as_str() {
            Some(spell) => on_top.is_some_and(|name| same(name, spell.trim_start_matches("trigger:"))),
            None => state.stack.is_empty(),
        };
        if next["seat"] != json!(player.0) || !in_time || !self.its_time(state, &next) || !matches!(next["do"].as_str(), Some("cast" | "activate" | "play_land" | "turn_up")) {
            return pass;
        }
        let legal = legal_actions(state);
        let card = next["card"].as_str().unwrap();
        let from = next["from"].as_str().map(str::to_lowercase);
        let called = |id: &ObjectId| {
            let o = &state.objects[id];
            (same(&o.name, card) || o.back_face.as_ref().is_some_and(|face| same(&face.name, card)))
                && from.as_ref().is_none_or(|from| format!("{:?}", o.zone).to_lowercase() == *from)
        };
        let offered: Vec<&GameAction> = legal
            .iter()
            .filter(|action| match (next["do"].as_str().unwrap(), action) {
                ("play_land", GameAction::PlayLand { object_id, .. }) => called(object_id),
                ("turn_up", GameAction::TurnFaceUp { object_id, .. }) => {
                    let o = &state.objects[object_id];
                    called(object_id) || o.back_face.as_ref().is_some_and(|face| same(&face.name, card))
                }
                ("cast", GameAction::PlayFaceDown { object_id, .. }) => next["how"] == "face down" && called(object_id),
                ("activate", GameAction::ActivateStation { spacecraft_id, .. }) => called(spacecraft_id),
                ("cast", GameAction::CastSpell { object_id, .. } | GameAction::CastSpellForFree { object_id, .. }) => next["how"] != "face down" && called(object_id),
                ("activate", GameAction::ActivateAbility { source_id, .. }) => called(source_id),
                ("activate", GameAction::Equip { equipment_id, .. }) => called(equipment_id),
                ("activate", GameAction::ActivateManaSource { selection }) => called(&selection.source.object_id),
                ("activate", GameAction::CrewVehicle { vehicle_id, .. }) => called(vehicle_id),
                _ => false,
            })
            .collect();
        let wanted = next["ability"].as_str().unwrap_or_default().to_lowercase().replace("\u{2212}", "-");
        let fits = |action: &&&GameAction| match action {
            GameAction::ActivateAbility { source_id, ability_index, .. } => state.objects[source_id]
                .abilities
                .get(*ability_index)
                .and_then(|ability| ability.description.as_ref())
                .is_some_and(|text| text.to_lowercase().replace("\u{2212}", "-").replace(['[', ']'], "").contains(&wanted)),
            _ => true,
        };
        // Mana abilities are legal at any time, but the engine doesn't list them as plays.
        let unlisted: Vec<GameAction> = state
            .battlefield
            .iter()
            .filter(|id| next["do"] == "activate" && called(id) && state.objects[id].controller == player)
            .flat_map(|id| {
                let abilities = state.objects[id].abilities.iter().enumerate().filter(|(_, ability)| engine::types::ability::is_mana_ability(ability));
                abilities.map(|(ability_index, _)| GameAction::ActivateAbility { source_id: *id, ability_index, payment_mode: Default::default() }).collect::<Vec<_>>()
            })
            .collect();
        // Neither does it list casting a card face down.
        let hidden: Vec<GameAction> = state.players[player.0 as usize]
            .hand
            .iter()
            .filter(|id| next["how"] == "face down" && called(id))
            .map(|id| GameAction::PlayFaceDown { object_id: *id, card_id: state.objects[id].card_id })
            .filter(|action| allowed(state, player, action.clone()))
            .collect();
        let offered: Vec<&GameAction> = offered.into_iter().chain(&unlisted).chain(&hidden).collect();
        let action = offered.iter().find(fits).or(offered.first()).map(|action| (*action).clone());
        if action.is_none() && next["refused"] == true {
            self.todo.pop_front(); // the rules forbid this play, and the engine agrees
            return pass;
        }
        if action.is_none() {
            let note = format!("not offered: {} {card}", next["do"].as_str().unwrap());
            if !self.notes.contains(&note) {
                if std::env::var_os("TRACE").is_some() {
                    legal.iter().for_each(|action| eprintln!("    offered {}", words(state, action)));
                }
                self.notes.push(note);
            }
            return pass;
        }
        if offered.len() > 1 && !wanted.is_empty() && !offered.iter().any(|action| fits(&action)) {
            self.notes.push(format!("took the first of {} abilities of {card}", offered.len()));
        }
        self.start();
        action
    }

    /// Whether the game has reached the turn and step the action names.
    fn its_time(&self, state: &GameState, play: &Value) -> bool {
        let turn = play["turn"].as_u64().unwrap_or(0) as u32;
        let step = play["step"].as_str().or((turn > 0).then_some("main1"));
        let fight = play["do"] == "attack" || play["do"] == "block";
        state.turn_number == self.first + turn && (fight || step.is_none_or(|step| state.phase == step_of(step)))
    }

    fn start(&mut self) {
        self.targets_used();
        self.now = self.todo.pop_front().unwrap();
        self.targets = names_of(&self.now["targets"]);
    }

    fn creature(&self, state: &GameState, wanted: &str) -> ObjectId {
        match self.find(state, wanted) {
            Some(TargetRef::Object(id)) => id,
            _ => panic!("no creature {wanted}"),
        }
    }

    fn targets_used(&mut self) {
        if !self.targets.is_empty() && std::mem::take(&mut self.asked) {
            self.notes.push(format!("targets left over: {:?}", self.targets));
        }
    }

    fn says(&self, text: &str) -> bool {
        self.choices().iter().any(|choice| choice.contains(&text.to_lowercase()))
    }

    fn choices(&self) -> Vec<String> {
        names_of(&self.now["choices"]).iter().chain(&self.standing).map(|choice| choice.to_lowercase()).collect()
    }

    fn find(&self, state: &GameState, wanted: &str) -> Option<TargetRef> {
        let on = |zone: Zone, owner: Option<u8>, name: &str| {
            let mut ids: Vec<ObjectId> = state
                .objects
                .values()
                .filter(|o| o.zone == zone && same(&o.name, name) && owner.is_none_or(|owner| o.owner == PlayerId(owner)))
                .map(|o| o.id)
                .collect();
            ids.sort();
            ids.first().map(|id| TargetRef::Object(*id))
        };
        match wanted.split_once(':') {
            Some(("seat", seat)) => Some(TargetRef::Player(PlayerId(seat.parse().unwrap()))),
            Some(("name", name)) => on(Zone::Battlefield, None, name),
            Some(("spell", name)) => on(Zone::Stack, None, name),
            Some(("graveyard", rest)) => {
                let (seat, name) = rest.split_once(':').unwrap();
                on(Zone::Graveyard, Some(seat.parse().unwrap()), name)
            }
            _ => self.short.get(wanted.trim_start_matches("id:")).map(|id| TargetRef::Object(*id)),
        }
    }

    /// The script's answer to a question, or `None` when it doesn't have one.
    fn answer(&mut self, state: &GameState, player: PlayerId) -> Option<GameAction> {
        let next = self.todo.front().filter(|play| play["seat"] == json!(player.0) && self.its_time(state, play)).cloned().unwrap_or_default();
        let attack = |script: &Self, to: &str| match script.find(state, to) {
            Some(TargetRef::Player(player)) => AttackTarget::Player(player),
            Some(TargetRef::Object(id)) => AttackTarget::Planeswalker(id),
            None => panic!("no defender {to}"),
        };
        match &state.waiting_for {
            WaitingFor::DeclareAttackers { .. } => {
                let mut attacks: Vec<(ObjectId, AttackTarget)> = Vec::new();
                if next["do"] == "attack" {
                    for one in next["attackers"].as_array().unwrap() {
                        let wanted = one["id"].as_str().unwrap();
                        // Several creatures of one name: the next one that isn't attacking yet.
                        let next = wanted.strip_prefix("name:").and_then(|name| {
                            state.battlefield.iter().copied().find(|id| {
                                let o = &state.objects[id];
                                same(&o.name, name) && o.controller == player && !o.tapped && !attacks.iter().any(|(there, _)| there == id)
                            })
                        });
                        attacks.push((next.unwrap_or_else(|| self.creature(state, wanted)), attack(self, one["defender"].as_str().unwrap())));
                    }
                    self.start();
                }
                if next["refused"] == true && !allowed(state, player, GameAction::DeclareAttackers { attacks: attacks.clone(), bands: Vec::new() }) {
                    attacks.clear();
                }
                if attacks.is_empty() && must_attack(state) {
                    return None;
                }
                return Some(GameAction::DeclareAttackers { attacks, bands: Vec::new() });
            }
            WaitingFor::DeclareBlockers { .. } => {
                let mut assignments = Vec::new();
                if next["do"] == "block" {
                    for one in next["blocks"].as_array().unwrap() {
                        assignments.push((self.creature(state, one["blocker"].as_str().unwrap()), self.creature(state, one["attacker"].as_str().unwrap())));
                    }
                    self.start();
                }
                if next["refused"] == true && !allowed(state, player, GameAction::DeclareBlockers { assignments: assignments.clone() }) {
                    assignments.clear();
                }
                return Some(GameAction::DeclareBlockers { assignments });
            }
            WaitingFor::ChooseXValue { .. } if self.now["x"].is_u64() => {
                return Some(GameAction::ChooseX { value: self.now["x"].as_u64().unwrap() as u32 });
            }
            _ => {}
        }
        let legal = legal_actions(state);
        self.asked |= legal.iter().any(|action| matches!(action, GameAction::ChooseTarget { .. } | GameAction::SelectTargets { .. }));
        // Targets, in the script's order.
        let aimed: Vec<Option<TargetRef>> = self.targets.iter().map(|target| self.find(state, target)).collect();
        let words_first = kind_of(&state.waiting_for) == "TriggerTargetSelection" && !self.choices().is_empty();
        for action in legal.iter().filter(|_| !words_first) {
            let hits: Vec<usize> = match action {
                GameAction::ChooseTarget { target: Some(target) } => aimed.iter().position(|aim| aim.as_ref() == Some(target)).into_iter().collect(),
                GameAction::SelectTargets { targets } if !targets.is_empty() => {
                    let hits: Vec<usize> =
                        targets.iter().filter_map(|target| aimed.iter().position(|aim| aim.as_ref() == Some(target))).collect();
                    if hits.len() == targets.len() { hits } else { Vec::new() }
                }
                _ => Vec::new(),
            };
            if !hits.is_empty() {
                let mut at = 0;
                self.targets.retain(|_| {
                    at += 1;
                    !hits.contains(&(at - 1))
                });
                return Some(action.clone());
            }
        }
        if self.says("same target") && legal.contains(&GameAction::KeepAllCopyTargets) {
            return Some(GameAction::KeepAllCopyTargets);
        }
        // A color the script names; "tap or untap" when it says untap; and a repeat stops before the library is empty.
        if kind_of(&state.waiting_for) == "ChooseManaColor" {
            for (word, color) in [("white", "\"White\""), ("blue", "\"Blue\""), ("black", "\"Black\""), ("red", "\"Red\""), ("green", "\"Green\"")] {
                let found = legal.iter().find(|a| self.choices().iter().any(|c| c == word) && serde_json::to_string(a).unwrap().contains(color));
                if found.is_some() {
                    return found.cloned();
                }
            }
        }
        if kind_of(&state.waiting_for) == "OptionalEffectChoice" && self.says("untap ") {
            let asked = serde_json::to_value(&state.waiting_for).unwrap()["data"]["description"].as_str().unwrap_or("").to_lowercase();
            if asked.contains("tap or untap") {
                return Some(GameAction::DecideOptionalEffect { accept: true });
            }
        }
        if kind_of(&state.waiting_for) == "RepeatDecision" && state.players[player.0 as usize].library.is_empty() {
            return Some(GameAction::DecideOptionalEffect { accept: false });
        }
        // Cards exiled to pay a cost when phase lists no way to pay it: the ones the script names, in its order.
        if kind_of(&state.waiting_for) == "PayCost" && !legal.iter().any(|a| matches!(a, GameAction::SelectCards { .. })) {
            let ask = serde_json::to_value(&state.waiting_for).unwrap()["data"].clone();
            let ids: Vec<ObjectId> = serde_json::from_value(ask["choices"].clone()).unwrap_or_default();
            let want = ask["count"].as_u64().unwrap_or(0) as usize;
            let mut cards: Vec<ObjectId> = Vec::new();
            for word in self.choices() {
                if let Some(id) = ids.iter().find(|id| !cards.contains(id) && state.objects[id].name.to_lowercase() == word) {
                    cards.push(*id);
                }
            }
            if want > 0 && cards.len() == want {
                return Some(GameAction::SelectCards { cards });
            }
        }
        // Yes and no. Nothing optional is paid unless the script says so.
        let no = self.says("never") || self.says(": no") && !self.says("pay");
        for action in &legal {
            match action {
                GameAction::PayUnlessCost { pay } if *pay == self.says(": yes") => return Some(action.clone()),
                GameAction::DecideOptionalEffect { accept } if (*accept && self.says(": yes")) || (!*accept && no) => return Some(action.clone()),
                _ => {}
            }
        }
        // A type, one of several outcomes, whether to use an "as this enters", and which cards surveil leaves on top.
        let kept = |cards: &[ObjectId]| match &state.waiting_for {
            WaitingFor::SurveilChoice { cards: seen, .. } => {
                let kept = seen.iter().filter(|id| !self.says(&format!("put {} into the graveyard", state.objects[id].name))).count();
                kept == cards.len() && cards.iter().all(|id| !self.says(&format!("put {} into the graveyard", state.objects[id].name)))
            }
            _ => false,
        };
        let way = serde_json::to_value(&state.waiting_for).unwrap()["data"].clone();
        let branches = &way["branches"];
        let named_way = legal.iter().find(|action| match action {
            GameAction::ChooseOption { choice } => self.choices().iter().any(|word| word.strip_prefix("choose ").unwrap_or(word) == choice.to_lowercase()),
            GameAction::ChooseBranch { index } => branches[*index]["description"].as_str().is_some_and(|text| !(text.eq_ignore_ascii_case("tap") && self.says("untap ")) && self.choices().iter().any(|c| c.replace("draws", "draw").contains(&text.to_lowercase().replace('2', "two")))),
            GameAction::ChooseReplacement { index } => way["kind"]["type"] == "OptionalBranch" && (*index == 0) == (self.says(": yes") || self.says("copy ")),
            GameAction::SelectCards { cards } => kept(cards),
            _ => false,
        });
        if let Some(action) = named_way {
            return Some(action.clone());
        }
        // The cards and players the script names. A cost is paid with the card named for it.
        let verbs = ["sacrifice ", "discard ", "exile ", "tap ", "return "];
        let costs: Vec<String> = self.choices().into_iter().filter(|choice| verbs.iter().any(|verb| choice.starts_with(verb))).collect();
        let paying = kind_of(&state.waiting_for) == "PayCost" && !costs.is_empty();
        let mut best: Option<(i32, &GameAction)> = None;
        for action in &legal {
            let refs = refs(action);
            let named = |target: &TargetRef| match target {
                TargetRef::Object(id) => state.objects.get(id).is_some_and(|o| {
                    let name = o.name.split(" // ").next().unwrap().to_lowercase();
                    let short = name.split(", ").next().unwrap();
                    if paying { costs.iter().any(|cost| cost.contains(&name)) } else { self.says(short) }
                }),
                TargetRef::Player(p) => ["at", "to", "targets"].iter().any(|word| self.says(&format!("{word} seat {}", p.0))),
            };
            let mut score = 1000 * refs.iter().map(|target| if named(target) { 1 } else { -1 }).sum::<i32>();
            // Among equally good answers: the most different names, then the one the script names first.
            let names: std::collections::BTreeSet<String> = refs.iter().filter_map(|t| match t { TargetRef::Object(id) => state.objects.get(id).map(|o| o.name.to_lowercase()), _ => None }).collect();
            if score > 0 {
                let first = self.choices().iter().position(|c| names.iter().any(|n| c.contains(n.as_str()))).unwrap_or(9).min(9) as i32;
                score += 10 * names.len() as i32 - first;
            }
            if score > 0 && best.is_none_or(|(most, _)| score > most) {
                best = Some((score, action));
            }
        }
        if let Some((_, action)) = best {
            return Some(action.clone());
        }
        // A search the script doesn't describe finds the card it plays next. Optional draws are taken.
        if let Some(card) = self.todo.front().and_then(|play| play["card"].as_str()).filter(|_| kind_of(&state.waiting_for) == "SearchChoice") {
            let found = legal.iter().find(|action| refs(action).iter().any(|target| matches!(target, TargetRef::Object(id) if same(&state.objects[id].name, card))));
            if found.is_some() {
                return found.cloned();
            }
        }
        if way["description"].as_str().is_some_and(|text| text.contains("you may draw")) {
            return Some(GameAction::DecideOptionalEffect { accept: true });
        }
        self.way_of_casting(state, &legal)
    }

    /// Whether the script names the land side of a two-sided card.
    fn back_side(&self, state: &GameState) -> bool {
        let card = self.now["card"].as_str().unwrap_or_default();
        state.objects.values().any(|o| o.back_face.as_ref().is_some_and(|face| same(&face.name, card)) && !same(&o.name, card))
    }

    /// The script's "how", for the questions the engine asks while a spell is cast.
    fn way_of_casting(&mut self, state: &GameState, legal: &[GameAction]) -> Option<GameAction> {
        let how = self.now["how"].as_str().unwrap_or_default().to_lowercase();
        let kicks = if how.contains("twice") { 2 } else { how.starts_with("kick") as u32 };
        let kicked = match &state.waiting_for {
            WaitingFor::OptionalCostChoice { times_kicked, .. } => *times_kicked,
            _ => 0,
        };
        let modes = |action: &&GameAction| match action {
            GameAction::SelectModes { indices } => indices.len(),
            _ => 0,
        };
        if how == "both modes" && legal.iter().any(|action| modes(&action) > 0) {
            return legal.iter().max_by_key(modes).cloned();
        }
        let way = serde_json::to_value(&state.waiting_for).unwrap()["data"]["modal"]["mode_descriptions"].clone();
        let fits = |action: &&GameAction| match action {
            GameAction::SelectModes { indices } => !how.is_empty() && indices.iter().all(|at| way[*at].as_str().is_some_and(|text| text.to_lowercase().contains(&how))),
            GameAction::ChooseAdventureFace { creature } => *creature != (how == "adventure"),
            GameAction::ChooseAlternativeCast { choice } => format!("{choice:?}").starts_with("Alt") == (how == "bestow" || how.starts_with("overload") || how.starts_with("evoke")),
            GameAction::ChooseModalFace { back_face } => *back_face == self.back_side(state),
            GameAction::DecideOptionalCost { index } => (*index == 0) == (kicked < kicks),
            GameAction::CascadeChoice { choice } => format!("{choice:?}").starts_with("Cast") != self.says("never"),
            _ => false,
        };
        legal.iter().find(fits).cloned()
    }
}

/// Whether the engine takes this attack or block. An attack that has to be paid for counts as refused when no mana is there.
fn allowed(state: &GameState, player: PlayerId, action: GameAction) -> bool {
    let mut copy = state.clone();
    apply(&mut copy, player, action).is_ok() && !legal_actions(&copy).iter().all(|action| matches!(action, GameAction::PayUnlessCost { pay: false }))
}

fn step_of(name: &str) -> Phase {
    match name {
        "upkeep" => Phase::Upkeep,
        "draw" => Phase::Draw,
        "main1" => Phase::PreCombatMain,
        "combat_begin" => Phase::BeginCombat,
        "attackers" => Phase::DeclareAttackers,
        "blockers" => Phase::DeclareBlockers,
        "damage" => Phase::CombatDamage,
        "main2" => Phase::PostCombatMain,
        "end" => Phase::End,
        other => panic!("no step {other}"),
    }
}

/// Whether the rules refuse staying home.
fn must_attack(state: &GameState) -> bool {
    let mut trial = state.clone();
    apply(&mut trial, state.active_player, GameAction::DeclareAttackers { attacks: Vec::new(), bands: Vec::new() }).is_err()
}

fn names_of(list: &Value) -> Vec<String> {
    list.as_array().into_iter().flatten().map(|name| name.as_str().unwrap().to_string()).collect()
}

fn kind_of(waiting: &WaitingFor) -> String {
    format!("{waiting:?}").split([' ', '(', '{']).next().unwrap().to_string()
}

/// The cards and players an answer picks.
fn refs(action: &GameAction) -> Vec<TargetRef> {
    let objects = |ids: &[ObjectId]| ids.iter().map(|id| TargetRef::Object(*id)).collect();
    match action {
        GameAction::ChooseTarget { target: Some(target) } => vec![target.clone()],
        GameAction::SelectTargets { targets } => targets.clone(),
        GameAction::SelectCards { cards } => objects(cards),
        GameAction::CrewVehicle { creature_ids, .. } => objects(creature_ids),
        GameAction::ChooseLegend { keep } => objects(&[*keep]),
        GameAction::RetargetSpell { new_targets } => new_targets.iter().flatten().cloned().collect(),
        _ => Vec::new(),
    }
}

/// An action with card names beside the numbers.
fn words(state: &GameState, action: &GameAction) -> String {
    let names: Vec<String> = refs(action)
        .iter()
        .map(|target| match target {
            TargetRef::Object(id) => state.objects.get(id).map_or("?".into(), |o| o.name.clone()),
            TargetRef::Player(player) => format!("seat {}", player.0),
        })
        .collect();
    format!("{} {names:?}", serde_json::to_string(action).unwrap().chars().take(260).collect::<String>())
}

fn run(args: &[String]) {
    let db = CardDatabase::from_export(&Path::new(&args[0]).join("card-data.json")).expect("cards");
    let difficulty = serde_json::from_value(json!(args[1])).expect("difficulty");
    let seeds: u64 = args[2].parse().unwrap();
    for file in &args[3..] {
        let position: Value = serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
        let id = position["id"].as_str().unwrap();
        for seed in 1..=seeds {
            let (mut state, short) = load(&db, &position, seed);
            if seed == 1 && std::env::var_os("SHOW").is_some() {
                println!("START\t{}", board(&state, id, 0, 0.0));
            }
            let start = Instant::now();
            let turn = state.turn_number;
            let players: HashSet<PlayerId> = state.players.iter().map(|p| p.id).collect();
            let config = create_config_for_players(difficulty, Platform::Native, 4).into_measurement(seed);
            let configs: HashMap<_, _> = players.iter().map(|p| (*p, config.clone())).collect();
            let mut rng = StdRng::seed_from_u64(seed);
            let session = AiSession::arc_from_game(&state);
            if position["kind"] == "hand" {
                // the four opening hands as they are, and the engine's own question about seat 0's
                state.waiting_for = WaitingFor::MulliganDecision {
                    pending: vec![engine::types::game_state::MulliganDecisionEntry { player: PlayerId(0), mulligan_count: 0, free_reveals_taken: 0, phase: Default::default() }],
                    free_first_mulligan: true,
                    declared: Vec::new(),
                };
                state.turn_number = 0;
                let was: Vec<ObjectId> = state.players[0].hand.iter().copied().collect();
                run_ai_actions_bounded_headless(&mut state, &HashSet::from([PlayerId(0)]), &configs, &mut rng, &session, 1);
                let now: Vec<ObjectId> = state.players[0].hand.iter().copied().collect();
                println!("HAND\t{id}\t{seed}\t{}", if was == now { "keep" } else { "mulligan" });
                continue;
            }
            if position["kind"] == "rules" {
                let mut script = Script::new(&position, short);
                script.follow(&mut state, |state, player| {
                    run_ai_actions_bounded_headless(state, &HashSet::from([player]), &configs, &mut rng, &session, 1).results.len()
                });
                println!("TOKENS\t{id}\t{seed}\t{}", script.tokens(&state).join(","));
                for note in &script.notes {
                    println!("NOTE\t{id}\t{seed}\t{note}");
                }
                println!("BOARD\t{}", board(&state, id, seed, start.elapsed().as_secs_f64()));
                continue;
            }
            let mut last = board(&state, id, seed, 0.0);
            let mut opponents = position["script"].as_array().is_some_and(|s| !s.is_empty()).then(|| Script { first: turn, ..Script::new(&position, short) });
            let there: HashSet<ObjectId> = state.battlefield.iter().copied().collect();
            let mut made: BTreeMap<ObjectId, String> = BTreeMap::new();
            // "turn:N:step": play on until then, else to the end of the turn
            let until = position["check_at"].as_str().and_then(|c| c.strip_prefix("turn:")).map(|c| c.split_once(':').unwrap()).map(|(n, step)| (turn + n.parse::<u32>().unwrap(), step_of(step)));
            for _ in 0..if until.is_some() { 6000 } else { 600 } {
                for id in state.battlefield.iter().filter(|id| !there.contains(id)) {
                    let o = &state.objects[id];
                    if o.is_token {
                        made.entry(*id).or_insert_with(|| format!("{}:{}", o.controller.0, o.name));
                    }
                }
                let over = match until {
                    Some((at, step)) => state.turn_number > at || state.turn_number == at && state.stack.is_empty() && matches!(state.waiting_for, WaitingFor::Priority { .. }) && state.phase >= step,
                    None => state.turn_number != turn,
                };
                if over || matches!(state.waiting_for, WaitingFor::GameOver { .. }) {
                    break;
                }
                last = board(&state, id, seed, start.elapsed().as_secs_f64());
                // the opponents of a scripted scenario do what its script says and nothing else; seat 0, and what the script leaves open, is phase's own player
                if let (Some(script), Some(player)) = (&mut opponents, state.waiting_for.acting_player().filter(|p| p.0 != 0)) {
                    let priority = matches!(state.waiting_for, WaitingFor::Priority { .. });
                    let chosen = if priority { script.play(&state, player) } else { script.answer(&state, player) };
                    if let Some(action) = chosen {
                        match apply(&mut state, player, action.clone()) {
                            Ok(_) => continue,
                            Err(error) => script.notes.push(format!("refused {}: {error}", words(&state, &action))),
                        }
                    }
                }
                let step = run_ai_actions_bounded_headless(&mut state, &players, &configs, &mut rng, &session, 1);
                if step.results.is_empty() {
                    eprintln!("{id} {seed}: stopped {:?}", step.stop);
                    break;
                }
            }
            println!("TOKENS\t{id}\t{seed}\t{}", made.values().cloned().collect::<Vec<_>>().join(","));
            if let Some(script) = &opponents {
                script.notes.iter().for_each(|note| println!("NOTE\t{id}\t{seed}\t{note}"));
                script.todo.iter().for_each(|play| println!("NOTE\t{id}\t{seed}\tnot played: {} {}", play["do"].as_str().unwrap(), play["card"].as_str().unwrap_or_default()));
            }
            if state.turn_number == turn || until.is_some() {
                last = board(&state, id, seed, start.elapsed().as_secs_f64());
            }
            println!("BOARD\t{last}");
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    std::thread::Builder::new().stack_size(256 << 20).spawn(move || run(&args)).unwrap().join().unwrap();
}
