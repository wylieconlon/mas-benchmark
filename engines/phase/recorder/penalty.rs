//! A game as one list of events, for the benchmark's fixed-rule count of bad plays. The format is the
//! one in docs/games.md; the counting is done there.
//!
//! Turned on by `MAS_GAME=FILE`; `MAS_GAME_INFO` holds the JSON fields of the first line
//! that the engine doesn't know (table, seed, setting, version). Read-only: what a player could have
//! done is asked of the engine's own legal-action list, on the state after each action.
//!
//! A field the engine doesn't state is left out.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs::File;
use std::io::{BufWriter, Write};

use engine::ai_support::legal_actions;
use engine::game::combat::get_valid_block_targets_for_player;
use engine::game::filter::{matches_target_filter, FilterContext};
use engine::game::functioning_abilities::active_static_definitions;
use engine::game::game_object::GameObject;
use engine::game::object_reads::Reader;
use engine::types::ability::{AbilityTag, EffectKind, KeywordAction, ResolvedAbility, TargetFilter, TargetRef};
use engine::types::actions::GameAction;
use engine::types::card_type::CoreType;
use engine::types::events::{ActivatedAbilityKind, GameEvent, LossReason};
use engine::types::game_state::{GameState, StackEntryKind, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::keywords::Keyword;
use engine::types::mana::{ManaCost, ManaCostShard};
use engine::types::phase::Phase;
use engine::types::player::PlayerId;
use engine::types::statics::StaticMode;
use engine::types::zones::Zone;
use engine::game::combat::AttackTarget;
use phase_ai::auto_play::AiActionResult;
use serde_json::{json, Map, Value};

/// Name and controller of a source
type Who = (String, u8);

pub struct Game {
    out: BufWriter<File>,
    prev: GameState,
    lines: Vec<Value>,
    /// A cast in `lines` whose `could_respond` isn't known yet: its place and the spell
    asking: Option<(usize, ObjectId)>,
    /// Zone each card was in before it went on the stack
    from: HashMap<ObjectId, Zone>,
    x: HashMap<ObjectId, u32>,
    /// Stack entry -> its source
    stack_src: HashMap<ObjectId, ObjectId>,
    who: HashMap<ObjectId, Who>,
    /// What was resolving when the engine stopped for a choice
    mid_resolution: Option<ObjectId>,
    /// What the active player could still do when it last passed in its second main phase
    playable: Option<Value>,
    main_two: bool,
    /// Attacked players whose blocks haven't been written
    due: BTreeSet<u8>,
    /// Permanent -> what last damaged it this turn
    damaged: HashMap<ObjectId, ObjectId>,
    /// Player -> what last cost it life
    hurt: HashMap<u8, Who>,
    out_of_game: HashSet<u8>,
}

fn zone(z: Zone) -> Value {
    json!(format!("{z:?}").to_lowercase())
}

/// The printed name on the front of the card
fn name(o: &GameObject) -> String {
    match &o.back_face {
        Some(other) if o.transformed || o.modal_back_face => other.name.clone(),
        _ => o.name.clone(),
    }
}

fn pt(m: &mut Map<String, Value>, o: &GameObject) {
    if let Some(p) = o.power(Reader::Outside) {
        m.insert("power".into(), json!(p));
        m.insert("toughness".into(), json!(o.toughness(Reader::Outside).unwrap_or(0)));
    }
}

fn is_creature(o: &GameObject) -> bool {
    o.card_types.core_types.contains(&CoreType::Creature)
}

/// Creatures an active static ability says can't be blocked, by anything
fn unblockable(state: &GameState) -> HashSet<ObjectId> {
    let creatures: Vec<ObjectId> = state.battlefield.iter().copied().filter(|id| state.objects.get(id).is_some_and(is_creature)).collect();
    let mut out = HashSet::new();
    for o in state.battlefield.iter().filter_map(|id| state.objects.get(id)) {
        for d in active_static_definitions(state, o).filter(|d| d.mode == StaticMode::CantBeBlocked) {
            match &d.affected {
                None | Some(TargetFilter::SelfRef) => {
                    out.insert(o.id);
                }
                Some(f) => {
                    let context = FilterContext::from_source(state, o.id);
                    out.extend(creatures.iter().copied().filter(|c| matches_target_filter(state, *c, f, &context)));
                }
            }
        }
    }
    out
}

/// Every living player's life, hand, library count and permanents
fn table(state: &GameState) -> Value {
    let free = unblockable(state);
    let seats = state.players.iter().filter(|p| !p.is_eliminated).map(|p| {
        let board = state.battlefield.iter().filter_map(|id| state.objects.get(id)).filter(|o| o.controller == p.id).map(|o| {
            let mut m = Map::new();
            m.insert("id".into(), json!(o.id.0));
            m.insert("name".into(), json!(name(o)));
            pt(&mut m, o);
            m.insert("tapped".into(), json!(o.tapped));
            let mut words: Vec<&str> = [
                (Keyword::Flying, "flying"),
                (Keyword::Reach, "reach"),
                (Keyword::Menace, "menace"),
                (Keyword::Trample, "trample"),
                (Keyword::Deathtouch, "deathtouch"),
                (Keyword::Indestructible, "indestructible"),
                (Keyword::Hexproof, "hexproof"),
                (Keyword::DoubleStrike, "double strike"),
            ]
            .iter()
            .filter(|(k, _)| o.has_keyword(k))
            .map(|(_, w)| *w)
            .collect();
            if free.contains(&o.id) {
                words.push("can't be blocked");
            }
            m.insert("keywords".into(), json!(words));
            Value::Object(m)
        });
        let hand: Vec<String> = p.hand.iter().filter_map(|id| state.objects.get(id)).map(name).collect();
        json!({ "seat": p.id.0, "life": p.life, "hand": hand, "library": p.library.len(), "board": board.collect::<Vec<_>>() })
    });
    Value::Array(seats.collect())
}

/// The state as it would be if `player` were the one to act now
fn asked(state: &GameState, player: PlayerId) -> GameState {
    let mut window = state.clone();
    window.waiting_for = WaitingFor::Priority { player };
    window.priority_player = player;
    window
}

/// The card an action would cast
fn casts(action: &GameAction) -> Option<ObjectId> {
    match action {
        GameAction::CastSpell { object_id, .. } | GameAction::CastSpellForFree { object_id, .. } => Some(*object_id),
        _ => None,
    }
}

/// The lands, spells and equip abilities the engine lets the player with priority play and pay for
fn playable(state: &GameState) -> Value {
    let mut seen = BTreeMap::new();
    for a in legal_actions(state) {
        let (id, kind) = match &a {
            GameAction::PlayLand { object_id, .. } => (*object_id, "land"),
            GameAction::Equip { equipment_id, .. } => (*equipment_id, "equip"),
            GameAction::ActivateAbility { source_id, ability_index, .. } => {
                let tag = state.objects.get(source_id).and_then(|o| o.abilities.get(*ability_index)).and_then(|d| d.ability_tag);
                if tag != Some(AbilityTag::Equip) {
                    continue;
                }
                (*source_id, "equip")
            }
            _ => match casts(&a) {
                Some(id) if state.objects.get(&id).is_some_and(|o| o.is_commander && o.zone == Zone::Command) => (id, "commander"),
                Some(id) => (id, "spell"),
                None => continue,
            },
        };
        let Some(o) = state.objects.get(&id) else { continue };
        seen.entry((id.0, kind)).or_insert_with(|| {
            let mut m = Map::new();
            m.insert("name".into(), json!(name(o)));
            m.insert("kind".into(), json!(kind));
            if o.zone != Zone::Hand && kind != "commander" && kind != "equip" {
                m.insert("from".into(), zone(o.zone));
            }
            if kind != "equip" && has_x(&o.mana_cost) {
                m.insert("x".into(), json!(true));
            }
            Value::Object(m)
        });
    }
    json!(seen.into_values().collect::<Vec<_>>())
}

fn has_x(cost: &ManaCost) -> bool {
    matches!(cost, ManaCost::Cost { shards, .. } if shards.contains(&ManaCostShard::X))
}

/// Everything a spell or ability targets, its later parts included
fn targets_of(ability: &ResolvedAbility) -> Vec<TargetRef> {
    let mut out = Vec::new();
    let mut part = Some(ability);
    while let Some(a) = part {
        for t in &a.targets {
            if !out.contains(t) {
                out.push(t.clone());
            }
        }
        part = a.sub_ability.as_deref();
    }
    out
}

impl Game {
    pub fn open(state: &GameState) -> Option<Self> {
        let file = std::env::var("MAS_GAME").ok()?;
        let info = std::env::var("MAS_GAME_INFO").unwrap_or_else(|_| "{}".into());
        let mut first: Map<String, Value> = serde_json::from_str(&info).expect("MAS_GAME_INFO: a JSON object");
        let players = state.players.iter().map(|p| {
            let mut commanders: Vec<String> = state.objects.values().filter(|o| o.is_commander && o.owner == p.id).map(name).collect();
            commanders.sort();
            json!({ "seat": p.id.0, "commanders": commanders })
        });
        first.insert("e".into(), json!("game"));
        first.insert("players".into(), players.collect());
        let mut game = Game {
            out: BufWriter::new(File::create(file).expect("MAS_GAME: a file that can be written")),
            prev: state.clone(),
            lines: vec![Value::Object(first)],
            asking: None,
            from: HashMap::new(),
            x: HashMap::new(),
            stack_src: HashMap::new(),
            who: HashMap::new(),
            mid_resolution: None,
            playable: None,
            main_two: false,
            due: BTreeSet::new(),
            damaged: HashMap::new(),
            hurt: HashMap::new(),
            out_of_game: HashSet::new(),
        };
        if state.turn_number == 1 {
            game.lines.push(json!({ "e": "turn", "n": 1, "seat": state.active_player.0, "extra": false, "state": table(state) }));
        }
        Some(game)
    }

    fn learn(&mut self, state: &GameState, events: &[GameEvent]) {
        for o in state.objects.values() {
            self.who.insert(o.id, (name(o), o.controller.0));
        }
        for o in self.prev.objects.values().filter(|o| matches!(o.zone, Zone::Battlefield | Zone::Stack)) {
            self.who.insert(o.id, (name(o), o.controller.0));
        }
        for e in events {
            if let GameEvent::ZoneChanged { object_id, from: Some(Zone::Battlefield | Zone::Stack), record, .. } = e {
                let known = self.who.entry(*object_id).or_insert_with(|| (record.name.clone(), record.controller.0));
                known.1 = record.controller.0;
            }
        }
        for s in &state.stack {
            self.stack_src.insert(s.id, s.source_id);
            if !state.objects.contains_key(&s.source_id) {
                continue;
            }
            // a spell's caster and an ability's controller, whoever owns the card
            if s.id == s.source_id {
                if let Some(w) = self.who.get_mut(&s.source_id) {
                    w.1 = s.controller.0;
                }
            }
        }
    }

    fn by(&self, m: &mut Map<String, Value>, source: Option<ObjectId>) {
        if let Some((n, seat)) = source.and_then(|s| self.who.get(&s)) {
            m.insert("by_name".into(), json!(n));
            m.insert("by_seat".into(), json!(seat));
        }
    }

    fn thing(&self, id: ObjectId) -> Value {
        match self.who.get(&id) {
            Some((n, seat)) => json!({ "id": id.0, "name": n, "seat": seat }),
            None => json!({ "id": id.0 }),
        }
    }

    fn target(&self, t: &TargetRef) -> Value {
        match t {
            TargetRef::Object(id) => self.thing(*id),
            TargetRef::Player(p) => json!({ "player": p.0 }),
        }
    }

    /// What each event came from. phase names an effect's source right after the effect's own events
    /// (`EffectResolved`) and the whole spell or ability last (`StackResolved`); a pass of priority or a
    /// new step ends the stretch, so a turn's own draw is never put down to what resolved before it.
    fn causes(&self, events: &[GameEvent]) -> Vec<Option<ObjectId>> {
        let resolved = |e: &GameEvent| match e {
            GameEvent::EffectResolved { kind: EffectKind::Explore | EffectKind::Connive | EffectKind::Endure, .. } => None,
            GameEvent::EffectResolved { source_id, .. } => Some(*source_id),
            GameEvent::StackResolved { object_id, .. } => Some(self.stack_src.get(object_id).copied().unwrap_or(*object_id)),
            _ => None,
        };
        let mut causes = vec![None; events.len()];
        let mut start = 0;
        for end in 0..=events.len() {
            let boundary = end == events.len() || matches!(events[end], GameEvent::PriorityPassed { .. } | GameEvent::PhaseChanged { .. } | GameEvent::TurnStarted { .. });
            if !boundary {
                continue;
            }
            let mut last = events[start..end].iter().rev().find_map(resolved);
            if start == 0 {
                last = last.or(self.mid_resolution);
            }
            for i in (start..end).rev() {
                last = resolved(&events[i]).or(last);
                causes[i] = last;
            }
            start = end + 1;
        }
        causes
    }

    /// Events that paid for the spell, ability, mana or land named by the event that follows them, before anything resolves
    fn costs(events: &[GameEvent]) -> HashMap<usize, ObjectId> {
        let mut out = HashMap::new();
        let mut waiting = Vec::new();
        for (i, e) in events.iter().enumerate() {
            match e {
                GameEvent::PermanentSacrificed { .. } | GameEvent::LifeChanged { .. } | GameEvent::Discarded { .. } | GameEvent::ZoneChanged { from: Some(Zone::Battlefield), .. } => waiting.push(i),
                GameEvent::AbilityActivated { source_id: by, .. } | GameEvent::ManaAdded { source_id: by, .. } | GameEvent::SpellCast { object_id: by, .. } | GameEvent::LandPlayed { object_id: by, .. } => {
                    out.extend(waiting.drain(..).map(|at| (at, *by)));
                }
                GameEvent::EffectResolved { .. } | GameEvent::StackResolved { .. } | GameEvent::PriorityPassed { .. } | GameEvent::PhaseChanged { .. } => waiting.clear(),
                _ => {}
            }
        }
        out
    }

    fn blockers(&self, state: &GameState, pairs: &HashMap<ObjectId, Vec<ObjectId>>) -> Value {
        let sorted: BTreeMap<u64, &Vec<ObjectId>> = pairs.iter().map(|(b, a)| (b.0, a)).collect();
        let rows = sorted.into_iter().filter_map(|(b, attackers)| {
            let o = state.objects.get(&ObjectId(b))?;
            let mut m = Map::new();
            m.insert("id".into(), json!(b));
            m.insert("name".into(), json!(name(o)));
            pt(&mut m, o);
            let mut a: Vec<u64> = attackers.iter().map(|x| x.0).collect();
            a.sort_unstable();
            m.insert("attackers".into(), json!(a));
            Some(Value::Object(m))
        });
        Value::Array(rows.collect())
    }

    /// Attacked players the engine never asked for blocks
    fn unasked_blocks(&mut self) {
        for seat in std::mem::take(&mut self.due) {
            let mut m = Map::new();
            m.insert("e".into(), json!("block"));
            m.insert("seat".into(), json!(seat));
            m.insert("blocks".into(), json!([]));
            if self.prev.combat.is_some() {
                let pairs = get_valid_block_targets_for_player(&self.prev, PlayerId(seat));
                m.insert("could_block".into(), self.blockers(&self.prev, &pairs));
            }
            self.lines.push(Value::Object(m));
        }
    }

    fn main_end(&mut self) {
        if !std::mem::take(&mut self.main_two) {
            return;
        }
        let seat = self.prev.active_player;
        let mut m = Map::new();
        m.insert("e".into(), json!("main_end"));
        m.insert("seat".into(), json!(seat.0));
        if let Some(p) = self.playable.take() {
            m.insert("playable".into(), p);
        }
        m.insert("lands_played".into(), json!(self.prev.lands_played_this_turn));
        if !self.out_of_game.contains(&seat.0) {
            self.lines.push(Value::Object(m));
        }
    }

    pub fn observe(&mut self, results: &[AiActionResult]) {
        for r in results {
            self.one(&r.action, &r.state, &r.events);
            self.prev = r.state.clone();
        }
        let ready = self.asking.map_or(self.lines.len(), |(at, _)| at);
        for line in self.lines.drain(..ready) {
            writeln!(self.out, "{line}").expect("write the game");
        }
        if let Some((at, _)) = &mut self.asking {
            *at = 0;
        }
        self.out.flush().expect("write the game");
    }

    fn one(&mut self, action: &GameAction, now: &GameState, events: &[GameEvent]) {
        self.learn(now, events);
        let active = self.prev.active_player;
        if self.prev.phase == Phase::PostCombatMain {
            self.main_two = true;
            if matches!(action, GameAction::PassPriority) && matches!(self.prev.waiting_for, WaitingFor::Priority { player } if player == active) && self.prev.stack.is_empty() {
                self.playable = Some(playable(&self.prev));
            }
        }
        match (action, &self.prev.waiting_for) {
            (GameAction::DeclareAttackers { .. }, WaitingFor::DeclareAttackers { player, valid_attacker_ids, valid_attack_targets_by_attacker, .. }) => {
                let mut could = Vec::new();
                for id in valid_attacker_ids {
                    let mut m = Map::new();
                    m.insert("id".into(), json!(id.0));
                    if let Some(all) = valid_attack_targets_by_attacker {
                        let to: BTreeSet<u8> = all.get(id).into_iter().flatten().filter_map(|t| if let AttackTarget::Player(p) = t { Some(p.0) } else { None }).collect();
                        m.insert("to".into(), json!(to));
                    }
                    could.push(Value::Object(m));
                }
                let mut attackers = Vec::new();
                for a in now.combat.iter().flat_map(|c| &c.attackers) {
                    let Some(o) = now.objects.get(&a.object_id) else { continue };
                    let mut m = Map::new();
                    m.insert("id".into(), json!(o.id.0));
                    m.insert("name".into(), json!(name(o)));
                    pt(&mut m, o);
                    m.insert("to".into(), json!(a.defending_player.0));
                    if let AttackTarget::Planeswalker(at) | AttackTarget::Battle(at) = &a.attack_target {
                        m.insert("at".into(), self.thing(*at));
                    }
                    attackers.push(Value::Object(m));
                    self.due.insert(a.defending_player.0);
                }
                self.lines.push(json!({ "e": "attack", "seat": player.0, "attackers": attackers, "could_attack": could, "state": table(&self.prev) }));
            }
            (GameAction::DeclareBlockers { assignments }, WaitingFor::DeclareBlockers { player, valid_block_targets, .. }) => {
                let blocks: Vec<Value> = assignments.iter().map(|(b, a)| json!({ "blocker": b.0, "attacker": a.0 })).collect();
                self.due.remove(&player.0);
                self.lines.push(json!({ "e": "block", "seat": player.0, "blocks": blocks, "could_block": self.blockers(&self.prev, valid_block_targets) }));
            }
            _ => {}
        }

        let causes = self.causes(events);
        let costs = Self::costs(events);
        let sacrificed: HashMap<ObjectId, usize> = events.iter().enumerate().filter_map(|(i, e)| if let GameEvent::PermanentSacrificed { object_id, .. } = e { Some((*object_id, i)) } else { None }).collect();
        let destroyed: HashMap<ObjectId, Option<ObjectId>> = events.iter().filter_map(|e| if let GameEvent::CreatureDestroyed { object_id, source_id, .. } = e { Some((*object_id, *source_id)) } else { None }).collect();
        for (i, e) in events.iter().enumerate() {
            match e {
                GameEvent::TurnStarted { player_id, turn_number } => {
                    self.unasked_blocks();
                    self.main_end();
                    self.damaged.clear();
                    let extra = self.prev.extra_turns.len() > now.extra_turns.len() && self.prev.extra_turns.last().is_some_and(|t| t.player == *player_id);
                    self.lines.push(json!({ "e": "turn", "n": turn_number, "seat": player_id.0, "extra": extra, "state": table(now) }));
                }
                GameEvent::PhaseChanged { phase } => {
                    if matches!(phase, Phase::CombatDamage | Phase::EndCombat | Phase::PostCombatMain | Phase::End | Phase::Cleanup) {
                        self.unasked_blocks();
                    }
                    if matches!(phase, Phase::End | Phase::Cleanup) {
                        self.main_end();
                    }
                }
                GameEvent::LandPlayed { object_id, player_id, .. } => {
                    let n = self.who.get(object_id).map(|w| w.0.clone());
                    self.lines.push(json!({ "e": "land", "seat": player_id.0, "id": object_id.0, "name": n }));
                }
                GameEvent::XValueChosen { object_id, value, .. } => {
                    self.x.insert(*object_id, *value);
                }
                GameEvent::SpellCast { controller, object_id, .. } => {
                    let mut m = Map::new();
                    m.insert("e".into(), json!("cast"));
                    m.insert("seat".into(), json!(controller.0));
                    m.insert("id".into(), json!(object_id.0));
                    m.insert("name".into(), json!(self.who.get(object_id).map(|w| w.0.clone())));
                    let entry = now.stack.iter().find(|s| s.id == *object_id);
                    let ability = entry.map(|s| if let StackEntryKind::Spell { ability, .. } = &s.kind { ability.as_deref() } else { None });
                    let chosen = self.x.remove(object_id);
                    if now.objects.get(object_id).is_some_and(|o| has_x(&o.mana_cost)) {
                        if let Some(x) = chosen.or(ability.flatten().and_then(|a| a.chosen_x)) {
                            m.insert("x".into(), json!(x));
                        }
                    }
                    if let Some(a) = ability {
                        m.insert("targets".into(), a.map(targets_of).unwrap_or_default().iter().map(|t| self.target(t)).collect());
                    }
                    if let Some(z) = self.from.remove(object_id) {
                        m.insert("from".into(), zone(z));
                    }
                    if entry.is_some() {
                        self.settle(now);
                        self.asking = Some((self.lines.len(), *object_id));
                    }
                    self.lines.push(Value::Object(m));
                }
                GameEvent::AbilityActivated { player_id, source_id, kind, stack_entry, .. } if *kind != ActivatedAbilityKind::Mana => {
                    let mut m = Map::new();
                    m.insert("e".into(), json!("activate"));
                    m.insert("seat".into(), json!(player_id.0));
                    m.insert("id".into(), json!(source_id.0));
                    m.insert("name".into(), json!(self.who.get(source_id).map(|w| w.0.clone())));
                    let entry = now.stack.iter().rev().find(|s| stack_entry.map_or(s.source_id == *source_id, |id| s.id == id));
                    let mut equip = events.iter().any(|e| matches!(e, GameEvent::KeywordAbilityActivated { ability_tag: AbilityTag::Equip, source_id: s, .. } if s == source_id));
                    let targets = entry.and_then(|s| match &s.kind {
                        StackEntryKind::ActivatedAbility { ability, .. } => Some(targets_of(ability)),
                        StackEntryKind::KeywordAction { action: KeywordAction::Equip { target_creature, .. } } => {
                            equip = true;
                            Some(vec![TargetRef::Object(target_creature.object_id)])
                        }
                        StackEntryKind::KeywordAction { .. } => Some(Vec::new()),
                        _ => None,
                    });
                    if let Some(t) = targets {
                        m.insert("targets".into(), t.iter().map(|t| self.target(t)).collect());
                    }
                    if equip {
                        m.insert("equip".into(), json!(true));
                    }
                    self.lines.push(Value::Object(m));
                }
                GameEvent::SpellCountered { object_id, countered_by, countered_by_controller } => {
                    let mut m = Map::new();
                    m.insert("e".into(), json!("countered"));
                    m.insert("id".into(), json!(object_id.0));
                    m.insert("name".into(), json!(self.who.get(object_id).map(|w| w.0.clone())));
                    self.by(&mut m, Some(*countered_by));
                    m.insert("by_seat".into(), json!(countered_by_controller.0));
                    self.lines.push(Value::Object(m));
                }
                GameEvent::DamageDealt { source_id, target, amount, is_combat, .. } => {
                    if *is_combat {
                        self.unasked_blocks();
                    }
                    let source = self.who.get(source_id).cloned();
                    match target {
                        TargetRef::Player(p) => {
                            if let Some(w) = &source {
                                self.hurt.insert(p.0, w.clone());
                            }
                        }
                        TargetRef::Object(id) => {
                            self.damaged.insert(*id, *source_id);
                        }
                    }
                    let mut m = Map::new();
                    m.insert("e".into(), json!("damage"));
                    m.insert("id".into(), json!(source_id.0));
                    if let Some((n, seat)) = source {
                        m.insert("name".into(), json!(n));
                        m.insert("seat".into(), json!(seat));
                    }
                    m.insert("to".into(), self.target(target));
                    m.insert("amount".into(), json!(amount));
                    m.insert("combat".into(), json!(is_combat));
                    self.lines.push(Value::Object(m));
                }
                GameEvent::LifeChanged { player_id, amount, damage_source, .. } if damage_source.is_unreported() || *amount > 0 => {
                    let paid = costs.get(&i);
                    let source = damage_source.0.or(paid.copied()).or(causes[i]);
                    let mut m = Map::new();
                    m.insert("e".into(), json!("life"));
                    m.insert("seat".into(), json!(player_id.0));
                    m.insert("amount".into(), json!(amount));
                    if let Some(w) = source.and_then(|s| self.who.get(&s)) {
                        m.insert("name".into(), json!(w.0));
                        m.insert("by_seat".into(), json!(w.1));
                        if *amount < 0 {
                            self.hurt.insert(player_id.0, w.clone());
                        }
                    }
                    if paid.is_some() {
                        m.insert("paid".into(), json!(true));
                    }
                    self.lines.push(Value::Object(m));
                }
                GameEvent::ZoneChanged { object_id, from, to, record } => {
                    if let (Some(z), Zone::Stack) = (from, to) {
                        self.from.insert(*object_id, *z);
                    }
                    if *from != Some(Zone::Battlefield) || self.out_of_game.contains(&record.owner.0) || self.out_of_game.contains(&record.controller.0) {
                        continue;
                    }
                    let creature = record.core_types.contains(&CoreType::Creature);
                    let hit = self.damaged.remove(object_id).filter(|_| creature);
                    let (why, by) = match (sacrificed.get(object_id), to) {
                        (Some(at), _) => ("sacrifice", costs.get(at).copied().or(causes[i])),
                        (None, Zone::Exile) => ("exile", costs.get(&i).copied().or(causes[i])),
                        (None, Zone::Hand | Zone::Library) => ("bounce", costs.get(&i).copied().or(causes[i])),
                        (None, _) => match destroyed.get(object_id) {
                            Some(Some(by)) if hit.is_none() => ("destroy", Some(*by)),
                            Some(Some(by)) if causes[i] == Some(*by) => ("destroy", Some(*by)),
                            _ if hit.is_some() => ("damage", hit),
                            _ if creature && record.toughness.read(Reader::Outside).is_some_and(|t| t <= 0) => ("toughness", causes[i]),
                            Some(None) => ("destroy", causes[i]),
                            _ => ("other", causes[i]),
                        },
                    };
                    let mut m = Map::new();
                    m.insert("e".into(), json!("leave"));
                    m.insert("id".into(), json!(object_id.0));
                    m.insert("name".into(), json!(self.who.get(object_id).map_or(record.name.clone(), |w| w.0.clone())));
                    m.insert("seat".into(), json!(record.controller.0));
                    m.insert("to".into(), zone(*to));
                    m.insert("why".into(), json!(why));
                    self.by(&mut m, by);
                    self.lines.push(Value::Object(m));
                }
                GameEvent::Discarded { player_id, object_id, .. } => {
                    let why = match &self.prev.waiting_for {
                        WaitingFor::DiscardToHandSize { .. } => "hand size",
                        _ if costs.contains_key(&i) => "cost",
                        _ if causes[i].is_some() => "effect",
                        _ => "cost",
                    };
                    let n = self.who.get(object_id).map(|w| w.0.clone());
                    self.lines.push(json!({ "e": "discard", "seat": player_id.0, "name": n, "why": why }));
                }
                GameEvent::PlayerLost { player_id, reasons } => {
                    let seat = player_id.0;
                    let mut m = Map::new();
                    m.insert("e".into(), json!("lose"));
                    m.insert("seat".into(), json!(seat));
                    let has = |r: LossReason| reasons.contains(&r);
                    let why = if has(LossReason::LifeTotal) {
                        "life"
                    } else if has(LossReason::CommanderDamage) {
                        "commander damage"
                    } else if has(LossReason::Poison) {
                        "poison"
                    } else if has(LossReason::DrewFromEmptyLibrary) {
                        "library"
                    } else {
                        "card"
                    };
                    m.insert("why".into(), json!(why));
                    match why {
                        "life" | "commander damage" => {
                            if let Some((n, by)) = self.hurt.get(&seat) {
                                m.insert("by_name".into(), json!(n));
                                m.insert("by_seat".into(), json!(by));
                            }
                        }
                        "library" | "card" => self.by(&mut m, causes[i]),
                        _ => {}
                    }
                    if let Some(p) = now.players.iter().find(|p| p.id == *player_id) {
                        m.insert("life".into(), json!(p.life));
                    }
                    self.lines.push(Value::Object(m));
                    self.out_of_game.insert(seat);
                }
                _ => {}
            }
        }
        self.settle(now);
        let last = events.iter().rev().find_map(|e| match e {
            GameEvent::EffectResolved { source_id, .. } => Some(*source_id),
            GameEvent::StackResolved { object_id, .. } => Some(self.stack_src.get(object_id).copied().unwrap_or(*object_id)),
            _ => None,
        });
        self.mid_resolution = match &now.waiting_for {
            WaitingFor::Priority { .. } | WaitingFor::DeclareAttackers { .. } | WaitingFor::DeclareBlockers { .. } | WaitingFor::GameOver { .. } => None,
            _ => last.or(self.mid_resolution),
        };
    }

    /// `could_respond` of the last spell cast, at the first moment a player may act with it on the stack
    fn settle(&mut self, now: &GameState) {
        let Some((at, spell)) = self.asking else { return };
        let on_stack = now.stack.iter().find(|s| s.id == spell);
        let Some(entry) = on_stack else {
            self.asking = None;
            return;
        };
        if !matches!(now.waiting_for, WaitingFor::Priority { .. }) {
            return;
        }
        self.asking = None;
        let mut answers = Map::new();
        for p in now.players.iter().filter(|p| !p.is_eliminated && p.id != entry.controller) {
            let window = asked(now, p.id);
            let names: BTreeMap<u64, String> = legal_actions(&window).iter().filter_map(casts).filter_map(|id| Some((id.0, name(window.objects.get(&id)?)))).collect();
            answers.insert(p.id.0.to_string(), json!(names.into_values().collect::<Vec<_>>()));
        }
        if let Some(Value::Object(m)) = self.lines.get_mut(at) {
            m.insert("could_respond".into(), Value::Object(answers));
        }
    }

    /// The last line: a game that reached its end, or one the engine stopped in the middle
    pub fn finish(mut self, state: &GameState) {
        self.asking = None;
        let (end, winner) = match &state.waiting_for {
            WaitingFor::GameOver { winner } => ("finished", winner.map(|p| p.0)),
            _ => ("crash", None),
        };
        self.lines.push(json!({ "e": "end", "end": end, "winner": winner }));
        self.observe(&[]);
    }
}
