//! Benchmark recorder (added, not part of mtg-ecosystem): plays one full four-player game with the project's own bot, then
//! plays it again from its answers with the engine's own event stream on, and writes that in the penalty format. The first
//! play records nothing and the second one only follows it (the end state must be the same), so recording can't change a game.
//! `mtg-kit record CARDS.tsv BULKDIR DECKS.json XCARDS.txt SEED LIMIT OUT.lines` prints one line about how the game ended.
use super::*;
use mtg_contracts::KeywordAbility;
use mtg_sim::play::{DECISION_LIMIT, TURN_LIMIT, seed_for};

type By = (Option<String>, Option<u8>);
fn oid(o: ObjectId) -> u64 {
    u64::from(o.card.0) * 1000 + u64::from(o.incarnation)
}
fn put(m: &mut Value, name: &str, seat: &str, by: &By) {
    if let Some(n) = &by.0 {
        m[name] = json!(n);
    }
    if let Some(s) = by.1 {
        m[seat] = json!(s);
    }
}
fn zone_word(z: Zone) -> &'static str {
    match z {
        Zone::Battlefield => "battlefield",
        Zone::Hand { .. } => "hand",
        Zone::Graveyard { .. } => "graveyard",
        Zone::Library { .. } => "library",
        Zone::Exile => "exile",
        Zone::Command { .. } => "command",
        _ => "stack",
    }
}

#[derive(Default)]
struct Rec {
    out: Vec<Value>,
    /// Name and controller of every card number seen.
    seen: HashMap<u32, By>,
    /// Lines waiting for the next moment the game can be looked at.
    want_state: Vec<usize>,
    casts: Vec<(usize, StackId)>,
    from: HashMap<u32, &'static str>,
    /// Spells whose "who could answer" list is still open.
    open: Vec<(StackId, usize, u8)>,
    playable: Option<(u8, Vec<Value>)>,
    main_end: Option<usize>,
    turn: u64,
    attacked: bool,
    could_attack: Vec<Value>,
    attack_state: Option<Value>,
    to: Vec<u8>,
    could_block: BTreeMap<u8, Vec<Value>>,
    blocks: BTreeMap<u8, Vec<Value>>,
    blocked: bool,
    hurt: BTreeMap<ObjectId, By>,
    shrunk: BTreeMap<ObjectId, By>,
    hit: [By; 4],
    empty: [By; 4],
    poison: [By; 4],
    command: [By; 4],
    life: [i64; 4],
    left: [bool; 4],
    active: u8,
    attackers: Vec<Value>,
    /// The name of every spell cast, by its place on the stack.
    spell: BTreeMap<StackId, String>,
    has_x: HashSet<String>,
    lost: u32,
}

impl Rec {
    fn who(&self, o: ObjectId) -> By {
        self.seen.get(&o.card.0).cloned().unwrap_or_default()
    }
    fn cause(&self, c: &BatchCause) -> By {
        match c {
            BatchCause::Instruction { source, player, .. } | BatchCause::InstructionDraw { source, player, .. } => (source.and_then(|s| self.who(s).0), Some(player.0)),
            BatchCause::AbilityActivation { source, player, .. } | BatchCause::ManaActivation { source, player, .. } | BatchCause::Casting { source, player, .. } | BatchCause::SpellCompletion { source, player, .. } | BatchCause::LandPlay { source, player, .. } => (self.who(*source).0, Some(player.0)),
            BatchCause::TriggeredMana { source, controller, .. } => (self.who(*source).0, Some(controller.0)),
            BatchCause::SpecialAction { player, object, .. } | BatchCause::RevealAsDrawn { player, object, .. } => (self.who(*object).0, Some(player.0)),
            BatchCause::Payment { stack_id, player } => (self.spell.get(stack_id).cloned(), Some(player.0)),
            _ => (None, None),
        }
    }
    fn state(k: &Kit) -> Value {
        const KW: [&str; 8] = ["flying", "reach", "menace", "trample", "deathtouch", "double strike", "indestructible", "hexproof"];
        let r = &k.g.state.rules;
        Value::Array((0..4u8).filter(|s| r.players[usize::from(*s)].status == PlayerStatus::Live).map(|s| {
            let me = PlayerId(s);
            let board: Vec<Value> = k.objs.iter().filter(|o| o.zone == Zone::Battlefield && o.ctrl == s && !o.phased).map(|o| {
                let kws: Vec<&str> = KW.into_iter().filter(|w| KeywordAbility::ALL.iter().any(|a| a.name().eq_ignore_ascii_case(w) && k.g.has_keyword(o.id, *a))).collect();
                let mut v = json!({"id": oid(o.id), "name": front_case(&o.name), "tapped": o.tapped, "keywords": kws});
                if o.creature {
                    v["power"] = json!(o.pt.0);
                    v["toughness"] = json!(o.pt.1);
                }
                v
            }).collect();
            let hand: Vec<String> = k.objs.iter().filter(|o| o.zone == Zone::Hand { owner: me }).map(|o| front_case(&o.card)).collect();
            json!({"seat": s, "life": num(&r.players[usize::from(s)].life), "hand": hand, "library": k.objs.iter().filter(|o| o.zone == Zone::Library { owner: me }).count(), "board": board})
        }).collect())
    }
    fn end_attack(&mut self) {
        if self.attacked || self.turn == 0 || self.left[usize::from(self.active)] {
            return;
        }
        self.attacked = true;
        let mut v = json!({"e": "attack", "seat": self.active, "attackers": std::mem::take(&mut self.attackers), "could_attack": std::mem::take(&mut self.could_attack)});
        match self.attack_state.take() {
            Some(s) => v["state"] = s,
            None => self.want_state.push(self.out.len()),
        }
        self.out.push(v);
    }
    fn end_blocks(&mut self) {
        if std::mem::replace(&mut self.blocked, true) {
            return;
        }
        let mut seats: Vec<u8> = self.to.iter().copied().chain(self.could_block.keys().copied()).filter(|s| !self.left[usize::from(*s)]).collect();
        seats.sort_unstable();
        seats.dedup();
        for s in seats {
            let (b, c) = (self.blocks.remove(&s).unwrap_or_default(), self.could_block.remove(&s).unwrap_or_default());
            self.out.push(json!({"e": "block", "seat": s, "blocks": b, "could_block": c}));
        }
    }
    fn close(&mut self, live: &dyn Fn(StackId) -> bool) {
        self.open.retain(|o| live(o.0));
    }
    fn event(&mut self, e: &Event) {
        match e {
            Event::SpellCast { stack_id } => {
                self.casts.push((self.out.len(), *stack_id));
                self.out.push(json!({"e": "cast", "seat": Value::Null}));
            }
            Event::AbilityActivated { stack_id, source, player, ability } => {
                self.casts.push((self.out.len(), *stack_id));
                self.out.push(json!({"e": "activate", "seat": player.0, "id": oid(*source), "name": self.who(*source).0, "ability": format!("{ability:?}")}));
            }
            Event::CastReversed { stack_id, .. } => {
                if let Some(i) = self.casts.iter().position(|c| c.1 == *stack_id) {
                    let (at, _) = self.casts.remove(i);
                    self.out[at] = Value::Null;
                }
            }
            _ => {}
        }
    }
    fn batch(&mut self, b: &CommittedBatch) {
        let by = self.cause(&b.cause);
        let paying = matches!(b.cause, BatchCause::Payment { .. } | BatchCause::Casting { .. } | BatchCause::AbilityActivation { .. } | BatchCause::ManaActivation { .. });
        for o in &b.occurrences {
            let a = &o.actual;
            let before = |id: ObjectId| o.before.objects.iter().chain(&b.before.objects).find(|x| x.object == id);
            if let Some(t) = &a.turn {
                self.turned(t);
            }
            if !a.attacks.is_empty() {
                self.attackers = a.attacks.iter().map(|(x, p, w)| match w {
                    Some(w) => json!({"id": oid(*x), "name": self.who(*x).0, "to": p.0, "planeswalker": oid(*w)}),
                    None => json!({"id": oid(*x), "name": self.who(*x).0, "to": p.0}),
                }).collect();
                self.to = a.attacks.iter().map(|x| x.1.0).collect();
                self.blocked = false;
                self.end_attack();
            }
            if let ProposedEvent::DeclareBlockers { player, .. } = &o.proposed {
                self.blocks.entry(player.0).or_default().extend(a.blocks.iter().map(|(x, y)| json!({"blocker": oid(*x), "attacker": oid(*y)})));
            }
            if let Some(s) = &a.damage {
                self.end_blocks();
                let combat = matches!(&o.proposed, ProposedEvent::Damage { group } if matches!(group.kind, DamageKind::Combat));
                for h in &s.hits {
                    let n = num(&h.amount);
                    if n == 0 {
                        continue;
                    }
                    let from = (self.who(h.source.object).0, Some(h.controller.0));
                    let to = match h.recipient {
                        DamageRecipient::Player { player } => {
                            self.hit[usize::from(player.0)] = from.clone();
                            json!({"player": player.0})
                        }
                        DamageRecipient::Permanent { object } => {
                            self.hurt.insert(object, from.clone());
                            let mut m = json!({"id": oid(object)});
                            put(&mut m, "name", "seat", &(self.who(object).0, before(object).map(|x| x.controller.0).or(self.who(object).1)));
                            m
                        }
                    };
                    let mut m = json!({"e": "damage", "id": oid(h.source.object)});
                    put(&mut m, "name", "seat", &from);
                    m["to"] = to;
                    m["amount"] = json!(n);
                    m["combat"] = json!(combat);
                    self.out.push(m);
                }
                for r in &s.results {
                    let DamageRecipient::Player { player } = r.recipient else { continue };
                    let lost = num(&r.previous) - num(&r.current);
                    self.life[usize::from(player.0)] = num(&r.current);
                    // One line a source, as long as the hits add up to the life lost.
                    let hits: Vec<(By, i64)> = s.hits.iter().filter(|h| h.recipient == r.recipient).map(|h| ((self.who(h.source.object).0, Some(h.controller.0)), num(&h.amount))).filter(|x| x.1 > 0).collect();
                    if lost != 0 && hits.iter().map(|h| h.1).sum::<i64>() == lost {
                        for (by, n) in hits {
                            let mut m = json!({"e": "life", "seat": player.0, "amount": -n, "paid": false});
                            put(&mut m, "name", "by_seat", &by);
                            self.out.push(m);
                        }
                    } else if lost != 0 {
                        self.out.push(json!({"e": "life", "seat": player.0, "amount": -lost, "paid": false}));
                    }
                }
                for g in &s.life_gains {
                    let n = num(&g.current) - num(&g.previous);
                    self.life[usize::from(g.player.0)] = num(&g.current);
                    if n != 0 {
                        let mut m = json!({"e": "life", "seat": g.player.0, "amount": n, "paid": false});
                        put(&mut m, "name", "by_seat", &(self.who(g.source).0, self.who(g.source).1));
                        self.out.push(m);
                    }
                }
                for c in &s.commander_damage {
                    if num(&c.current) >= 21 {
                        self.command[usize::from(c.recipient.0)] = self.seen.get(&c.commander.0).cloned().unwrap_or_default();
                    }
                }
            }
            if let Some(l) = &a.life {
                let (n, p) = (num(&l.current) - num(&l.previous), usize::from(l.player.0));
                self.life[p] = num(&l.current);
                let by = (l.source.and_then(|x| self.who(x).0).or(by.0.clone()), by.1.or(l.source.and_then(|x| self.who(x).1)));
                if n < 0 {
                    self.hit[p] = by.clone();
                }
                if n != 0 {
                    let mut m = json!({"e": "life", "seat": l.player.0, "amount": n, "paid": n < 0 && paying});
                    put(&mut m, "name", "by_seat", &by);
                    self.out.push(m);
                }
            }
            match &o.proposed {
                ProposedEvent::DrawAttempt { player, .. } | ProposedEvent::DrawInstruction { player, .. } => self.empty[usize::from(player.0)] = by.clone(),
                ProposedEvent::GivePlayerCounters { player, .. } => self.poison[usize::from(player.0)] = by.clone(),
                ProposedEvent::PutCounters { object, counters } if counters.iter().any(|c| c.counter == CounterKind::MinusOneMinusOne) => {
                    self.shrunk.insert(*object, by.clone());
                }
                _ => {}
            }
            if let Some(s) = &a.stack
                && let ProposedEvent::CounterStackObject { target, .. } = &o.proposed
                && s.spell
            {
                let name = s.source.and_then(|x| self.who(x).0).or(self.spell.get(target).cloned());
                let mut m = json!({"e": "countered", "name": name});
                if let Some(x) = s.source {
                    m["id"] = json!(oid(x));
                }
                put(&mut m, "by_name", "by_seat", &by);
                self.out.push(m);
            }
            for v in a.moves() {
                if v.destination == Zone::Stack || matches!(b.cause, BatchCause::Casting { .. }) {
                    self.from.insert(v.previous.card.0, zone_word(v.from));
                }
                if let BatchCause::LandPlay { player, source, .. } = &b.cause
                    && v.destination == Zone::Battlefield
                    && v.previous.card == source.card
                {
                    self.out.push(json!({"e": "land", "seat": player.0, "id": oid(v.successor), "name": self.who(v.previous).0}));
                }
                if let Some(ZoneAction::Discard { player, .. }) = &a.action {
                    let why = if matches!(b.cause, BatchCause::Cleanup) { "hand size" } else if paying { "cost" } else { "effect" };
                    let mut m = json!({"e": "discard", "seat": player.0, "id": oid(v.previous), "name": self.who(v.previous).0, "why": why});
                    if why != "hand size" {
                        put(&mut m, "by_name", "by_seat", &by);
                    }
                    self.out.push(m);
                }
                if v.from != Zone::Battlefield || v.destination == Zone::Battlefield || matches!(b.cause, BatchCause::Departure { .. }) {
                    continue;
                }
                let was = before(v.previous);
                let creature = was.map(|x| x.characteristics.kind == CardKind::Creature || x.characteristics.additional_types.contains(&CardKind::Creature));
                let (why, by) = match (&a.action, &o.proposed) {
                    (Some(ZoneAction::Sacrifice { .. }), _) => ("sacrifice", by.clone()),
                    (_, ProposedEvent::StateBasedGraveyard { reason: CreatureLossReason::ZeroToughness, .. }) => ("toughness", self.shrunk.get(&v.previous).cloned().unwrap_or_default()),
                    (_, ProposedEvent::StateBasedGraveyard { .. }) => ("damage", self.hurt.get(&v.previous).cloned().unwrap_or_default()),
                    (_, ProposedEvent::DestroyPermanent { .. }) if matches!(b.cause, BatchCause::StateBased | BatchCause::DeathtouchCheck) => ("damage", self.hurt.get(&v.previous).cloned().unwrap_or_default()),
                    (_, ProposedEvent::DestroyPermanent { .. }) => ("destroy", by.clone()),
                    _ if matches!(b.cause, BatchCause::StateBased) => ("other", (None, None)),
                    _ if v.destination == Zone::Exile => ("exile", by.clone()),
                    _ if matches!(v.destination, Zone::Hand { .. }) => ("bounce", by.clone()),
                    _ => ("other", by.clone()),
                };
                let seat = was.map(|x| x.controller.0).or(self.who(v.previous).1);
                let mut m = json!({"e": "leave", "id": oid(v.previous), "name": self.who(v.previous).0, "seat": seat, "to": zone_word(v.destination), "why": why});
                if let Some(c) = creature {
                    m["creature"] = json!(c);
                }
                put(&mut m, "by_name", "by_seat", &by);
                self.out.push(m);
            }
            if let (Some(p), Some(why)) = (a.player, a.loss) {
                let s = usize::from(p.0);
                let (why, by) = match why {
                    PlayerLossReason::Life => ("life", self.hit[s].clone()),
                    PlayerLossReason::FailedDraw => ("library", self.empty[s].clone()),
                    PlayerLossReason::Poison => ("poison", self.poison[s].clone()),
                    PlayerLossReason::CommanderDamage => ("commander damage", self.command[s].clone()),
                    PlayerLossReason::Effect => ("card", by.clone()),
                    PlayerLossReason::Conceded => ("conceded", (None, None)),
                };
                let mut m = json!({"e": "lose", "seat": p.0, "why": why, "life": self.life[s]});
                put(&mut m, "by_name", "by_seat", &by);
                self.out.push(m);
                self.left[s] = true;
            }
        }
    }
    fn turned(&mut self, t: &TurnChange) {
        let (was, now) = (&t.previous, &t.current);
        let owner = t.previous_owner.0;
        if matches!(was.step, TurnStep::PrecombatMain | TurnStep::PostcombatMain) && (was.step != now.step || was.number != now.number) && !self.left[usize::from(owner)] && self.turn > 0 {
            if let Some(i) = self.main_end.take() {
                self.out[i] = Value::Null;
            }
            let mut m = json!({"e": "main_end", "seat": owner, "lands_played": was.lands_played});
            if let Some((s, p)) = &self.playable && *s == owner {
                m["playable"] = json!(p);
            }
            self.main_end = Some(self.out.len());
            self.out.push(m);
        }
        if was.step == TurnStep::DeclareBlockers {
            self.end_blocks();
        }
        if was.number != now.number || matches!(now.step, TurnStep::DeclareBlockers | TurnStep::PostcombatMain | TurnStep::EndCombat) {
            self.end_attack();
        }
        if was.number != now.number || self.turn == 0 {
            self.end_blocks();
            self.turn = now.number;
            self.active = t.owner.0;
            self.new_turn();
        }
    }
    fn new_turn(&mut self) {
        (self.attacked, self.blocked) = (false, true);
        (self.main_end, self.playable, self.attack_state) = (None, None, None);
        self.could_attack.clear();
        self.attackers.clear();
        self.to.clear();
        self.could_block.clear();
        self.blocks.clear();
        self.hurt.clear();
        self.shrunk.clear();
        self.want_state.push(self.out.len());
        self.out.push(json!({"e": "turn", "n": self.turn, "seat": self.active}));
    }
    /// The game waits: fill in what needs a look at it.
    fn look(&mut self, k: &Kit) {
        for o in &k.objs {
            let name = if o.token { &o.name } else { &o.card };
            self.seen.insert(o.id.card.0, (Some(front_case(name)), Some(if o.zone == Zone::Battlefield { o.ctrl } else { o.owner })));
        }
        if self.turn == 0 && k.step() >= TurnStep::Upkeep && k.turn() > 0 {
            self.turn = k.turn();
            self.active = k.active();
            self.new_turn();
        }
        if !self.want_state.is_empty() {
            let s = Self::state(k);
            for i in self.want_state.drain(..) {
                self.out[i]["state"] = s.clone();
            }
        }
        for (at, id) in std::mem::take(&mut self.casts) {
            let Some(e) = k.g.state.rules.stack.iter().find(|e| e.id == id) else {
                self.lost += 1;
                continue;
            };
            let targets: Vec<Value> = e.targets.iter().map(|p| match &p.target {
                AnnouncedTarget::Player { player } => json!({"player": player.0}),
                AnnouncedTarget::Object { object, .. } => {
                    let mut m = json!({"id": oid(*object)});
                    put(&mut m, "name", "seat", &self.who(*object));
                    m
                }
                AnnouncedTarget::Stack { stack, .. } => match k.g.state.rules.stack.iter().find(|x| x.id == *stack) {
                    Some(x) => {
                        let mut m = json!({"stack": true});
                        if let Some(o) = x.source {
                            m["id"] = json!(oid(o));
                            put(&mut m, "name", "seat", &(self.who(o).0, Some(x.controller.0)));
                        }
                        m
                    }
                    None => json!({"stack": true}),
                },
            }).collect();
            let v = &mut self.out[at];
            if v["e"] == "cast" {
                v["seat"] = json!(e.controller.0);
                if let Some(o) = e.source {
                    v["id"] = json!(oid(o));
                    let n = self.seen.get(&o.card.0).and_then(|x| x.0.clone());
                    v["name"] = json!(n);
                    if let Some(f) = self.from.get(&o.card.0) {
                        v["from"] = json!(f);
                    }
                    if let Some(n) = n {
                        if self.has_x.contains(&n) && let Some(x) = &e.declaration.x {
                            v["x"] = json!(num(x));
                        }
                        self.spell.insert(id, n);
                    }
                }
                v["could_respond"] = json!({});
                self.open.push((id, at, e.controller.0));
            } else if let StackKind::Activated { ability, .. } = &e.kind
                && let Some(n) = ability.printed_index()
                && let Some(o) = e.source
                && k.ability(o, n, false).to_lowercase().starts_with("equip")
            {
                v["equip"] = json!(true);
            }
            v["targets"] = Value::Array(targets);
        }
        let stack = &k.g.state.rules.stack;
        self.close(&|id| stack.iter().any(|e| e.id == id));
    }
    fn asked(&mut self, k: &Kit, d: &Decision<Rules>) {
        let seat = d.player.0;
        let object = |i: u32| match &d.candidates[i as usize] {
            Candidate::Object { object } => Some(*object),
            _ => None,
        };
        match (&d.reason, &d.shape) {
            (Reason::Attackers, Shape::Declare(p)) if self.attack_state.is_none() => {
                self.could_attack = p.rows.iter().filter_map(|r| {
                    let to: Vec<u8> = r.allowed.iter().filter_map(|&i| if let Candidate::Player { player } = &d.candidates[i as usize] { Some(player.0) } else { None }).collect();
                    object(r.subject).map(|o| json!({"id": oid(o), "to": to}))
                }).collect();
                self.attack_state = Some(Self::state(k));
            }
            (Reason::Blockers, Shape::Declare(p)) if !self.could_block.contains_key(&seat) => {
                let l = p.rows.iter().filter_map(|r| {
                    let o = object(r.subject)?;
                    let x = k.at(o)?;
                    let a: Vec<u64> = r.allowed.iter().filter_map(|&i| object(i)).map(oid).collect();
                    Some(json!({"id": oid(o), "name": front_case(&x.name), "power": x.pt.0, "toughness": x.pt.1, "attackers": a}))
                }).collect();
                self.could_block.insert(seat, l);
            }
            (Reason::Priority, _) => {
                let top = k.g.state.rules.stack.last().map(|e| e.id);
                if top.is_none() && seat == k.active() && matches!(k.step(), TurnStep::PrecombatMain | TurnStep::PostcombatMain) && k.quiet() {
                    let mut seen: Vec<(ObjectId, &str)> = vec![];
                    let mut l = vec![];
                    for (i, c) in d.candidates.iter().enumerate() {
                        let Candidate::Action { action } = c else { continue };
                        let (o, kind) = match action {
                            Action::PlayLand { object, .. } | Action::PlayLandBackFace { object, .. } => (*object, "land"),
                            Action::Cast { card } | Action::CastBackFace { card } | Action::CastFused { card } | Action::CastGranted { card, .. } | Action::CastFaceDown { card, .. } => (*card, if k.at(*card).is_some_and(|o| matches!(o.zone, Zone::Command { .. })) { "commander" } else { "spell" }),
                            Action::ActivateAbility { object, ability } if ability.printed_index().is_some_and(|n| k.ability(*object, n, false).to_lowercase().starts_with("equip")) => (*object, "equip"),
                            _ => continue,
                        };
                        if seen.contains(&(o, kind)) || kind != "land" && !k.can(d.player, i, d, o) {
                            continue;
                        }
                        seen.push((o, kind));
                        let Some(x) = k.at(o) else { continue };
                        let n = front_case(&x.card);
                        l.push(json!({"name": n, "kind": kind, "id": oid(o), "x": matches!(kind, "spell" | "commander") && self.has_x.contains(&n), "from": zone_word(x.zone)}));
                    }
                    self.playable = Some((seat, l));
                } else if let Some(t) = top
                    && let Some(&(_, at, _)) = self.open.iter().find(|o| o.0 == t && o.2 != seat)
                    && self.out[at]["could_respond"].get(seat.to_string()).is_none()
                {
                    let mut l: BTreeSet<String> = BTreeSet::new();
                    for (i, c) in d.candidates.iter().enumerate() {
                        let Candidate::Action { action: Action::Cast { card } | Action::CastBackFace { card } | Action::CastFused { card } | Action::CastGranted { card, .. } | Action::CastFaceDown { card, .. } } = c else { continue };
                        let Some(x) = k.at(*card) else { continue };
                        let n = front_case(&x.card);
                        if !l.contains(&n) && k.can(d.player, i, d, *card) {
                            l.insert(n);
                        }
                    }
                    self.out[at]["could_respond"][seat.to_string()] = json!(l);
                }
            }
            _ => {}
        }
    }
}

/// One step of the engine; a crash inside it gives its message instead.
fn step(g: &mut Game) -> Result<Advance, String> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| g.advance(Budget::unlimited())))
        .map_err(|e| e.downcast_ref::<String>().cloned().or(e.downcast_ref::<&str>().map(|x| x.to_string())).unwrap_or_default())
}

pub fn record(a: &[String], cards: &Cards) -> Result<(), String> {
    // The catalog was compiled by this same source tree's release build, whose id its manifest gives.
    let made: Value = serde_json::from_slice(&std::fs::read(format!("{}/manifest.json", a[0])).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    let bulk = mtg_contracts::bulk_catalog::BulkArtifact::load(std::path::Path::new(&a[0]), Some(&a[6]), made["producer_build_id"].as_str().unwrap_or("")).map_err(|e| format!("bulk: {e}"))?;
    let v: Value = serde_json::from_slice(&std::fs::read(&a[1]).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    let rows: Vec<Vec<DynamicDeckEntry>> = serde_json::from_value(v["decks"].clone()).map_err(|e| e.to_string())?;
    let mut decks: Seats<Vec<DynamicDeckEntry>> = Seating::of(4)?.seats(|_| vec![]);
    for (k, d) in rows.into_iter().enumerate() {
        decks[k] = d;
    }
    let (seed, limit): (u32, f64) = (a[3].parse().unwrap(), a[4].parse().unwrap());
    let template = DynamicPodTemplate::admit(&bulk, mtg_contracts::format::FormatId::of_fixed_profiles(), &decks).map_err(|e| format!("decks refused: {e}"))?;
    let ready = template.prepare(PlayerId(0), seed_for("bench-pods-v1", seed), 0).map_err(|e| format!("pod refused: {e}"))?.prepared;
    let cat: &Catalog = template.catalog().catalog();
    let mut g = Game::with_trace(ready.clone(), TraceMode::Off);
    let mut bot = PolicyMemory::default();
    let t0 = cpu();
    let mut answers: Vec<Answer> = vec![];
    let (mut end, mut winner) = (String::new(), None);
    while end.is_empty() {
        let next = match step(&mut g) {
            Ok(n) => n,
            Err(e) => { end = format!("crash: {e}"); break }
        };
        let d = match next {
            Advance::AwaitingDecision(d) => d,
            Advance::Suspended { .. } => continue,
            Advance::Finished { winner: w } => {
                winner = Some(w.0);
                end = "finished".into();
                break;
            }
            Advance::Draw => { end = "draw".into(); break }
            Advance::Fault(e) => { end = format!("engine error: {e}"); break }
        };
        if cpu() - t0 > limit {
            end = "time".into();
        } else if answers.len() >= DECISION_LIMIT || g.turn().number > TURN_LIMIT {
            end = "the engine's own limit on decisions or turns".into();
        } else {
            let o = match g.observe(d.player, Budget::unlimited()) {
                QueryResult::Complete(QueryValue::Observation(o)) => o,
                _ => { end = "engine error: no view".into(); break }
            };
            let r = bot.choose_with_game(cat, Policy::Develop, &o, &g).and_then(|x| g.respond(d.player, d.id, x.clone()).map(|()| x));
            match r {
                Ok(x) => answers.push(x),
                Err(e) => end = format!("player error: {e}"),
            }
        }
    }
    let secs = cpu() - t0;
    let life: Vec<i64> = (0..4).map(|s| num(&g.state.rules.players[s].life)).collect();
    let (turns, digest) = (g.turn().number, g.state_digest()?);

    // The same game again, with the engine's event stream.
    let names: HashMap<&str, &str> = cards.iter().map(|(n, c)| (c.id.as_str(), n.as_str())).collect();
    let mut k = Kit {
        g: Game::with_trace(ready, TraceMode::Stream), cat, cards, names, memory: PolicyMemory::default(), ids: HashMap::new(), advised: true, objs: vec![], now: Value::Null, standing: vec![], used: HashMap::new(), targets: vec![],
        played: HashSet::new(), start: 0, last: 0, check: String::new(), attacks: false, todo: VecDeque::new(), notes: vec![], trace: false, made: vec![], seen: HashSet::new(),
    };
    let has_x: HashSet<String> = std::fs::read_to_string(&a[2]).map_err(|e| e.to_string())?.lines().map(str::to_string).collect();
    let mut r = Rec { has_x, life: [40; 4], blocked: true, ..Default::default() };
    k.look();
    r.look(&k);
    let total = answers.len();
    let mut answers = answers.into_iter();
    loop {
        let next = step(&mut k.g);
        let mut rows = vec![];
        k.g.drain_trace(&mut |x| rows.push(x.clone()));
        for x in &rows {
            match &x.record {
                EvidenceRecord::Event { event } => r.event(event),
                EvidenceRecord::Batch { batch } => r.batch(batch),
            }
        }
        k.look();
        r.look(&k);
        let d = match next {
            Ok(Advance::AwaitingDecision(d)) => d,
            Ok(Advance::Suspended { .. }) => continue,
            _ => break,
        };
        let Some(x) = answers.next() else { break };
        r.asked(&k, &d);
        k.g.respond(d.player, d.id, x)?;
    }
    r.end_attack();
    r.end_blocks();
    k.look();
    r.look(&k);
    let same = k.g.state_digest()? == digest && answers.len() == 0;
    let commanders: Vec<Vec<String>> = (0..4u8).map(|s| k.g.config().commanders.iter().filter(|c| k.g.config().cards.iter().any(|x| x.id == **c && x.owner.0 == s)).filter_map(|c| r.seen.get(&c.0)?.0.clone()).collect()).collect();
    let text: Vec<String> = r.out.iter().filter(|v| !v.is_null()).map(Value::to_string).collect();
    std::fs::write(&a[5], text.join("\n") + "\n").map_err(|e| e.to_string())?;
    println!("{}", json!({"end": end, "winner": winner, "seconds": secs, "turns": turns, "decisions": total, "life": life, "commanders": commanders, "same_without_recorder": same, "casts_not_read": r.lost}));
    Ok(())
}
