//! Benchmark recorder (added, not part of gaussian): turns a game's own event rows into the penalty format.
//! It is fed while a finished game is played again from its saved answers, so it can't change how the game was played.
//! Each row is applied to a copy of the game, and what the row did is read from that copy just before and just after it.
use gx_core::control::combat as cb;
use gx_core::control::{Decision, DecisionKind, FrameKind, step::id as sid};
use gx_core::legal::operand::{Action, Ref, decode};
use gx_prog::spell::Timing;
use gx_state::event::emit::{combat_role, stack_word};
use gx_state::event::{Event, EventKind as K, push_ability};
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4::{Derived, Store};
use gx_state::store::{ObjRef, resolve};
use gx_state::zone::{self, Cause, status};
use gx_view::ce::part::Program;
use gx_view::chars::{self, kw};
use gx_view::derive::Buffer;
use std::collections::{BTreeMap, HashMap, HashSet};

pub fn q(t: &str) -> String {
    format!("\"{}\"", t.replace('\\', "\\\\").replace('"', "\\\""))
}
pub fn list(v: impl IntoIterator<Item = String>) -> String {
    format!("[{}]", v.into_iter().collect::<Vec<_>>().join(","))
}
const CREATURE: u16 = 1 << 3;

/// A source: its printed name and controller, as far as the engine says them.
type By = (Option<String>, Option<u8>);
/// What part of the game is running: an own copy of the engine's frame stack.
#[derive(Clone)]
struct Frame {
    kind: Option<FrameKind>,
    by: By,
    /// Toughness of every creature in play as a resolution began.
    tough: HashMap<u32, i16>,
}

pub struct Rec<'a> {
    names: &'a [String],
    has_x: &'a HashSet<String>,
    pub out: Vec<String>,
    frames: Vec<Frame>,
    /// Name and controller of every object seen, by its reference.
    seen: HashMap<u32, (String, u8)>,
    from: HashMap<u32, u8>,
    acts: Vec<(u32, u8)>,
    /// Spells whose "who could answer" list is still open: the object, its line, the answers by seat.
    open: Vec<(u32, usize, String, u8, BTreeMap<u8, Vec<String>>)>,
    // This turn.
    main_end: Option<usize>,
    main_said: bool,
    playable: Option<(u8, String)>,
    // This combat.
    attack: Option<(usize, u8, String, Vec<String>)>,
    could_attack: Option<String>,
    to: Vec<(u32, u8)>,
    blocks: Option<(usize, Vec<(u8, u32, u32)>)>,
    could_block: BTreeMap<u8, String>,
    hit: [By; 4],
    empty: [By; 4],
    poison: [By; 4],
    /// The last source that damaged an object.
    hurt: HashMap<u32, By>,
    /// Creatures that reached zero toughness while a resolution ran, and that resolution's source.
    shrunk: HashMap<u32, By>,
    /// Damage to seats in the event batch under way, so the life it takes isn't written twice.
    owed: [i64; 4],
    pub left: u8,
    pub turns: u32,
}

fn chs<'b>(g: &Store, d: &'b mut Derived, p: &dyn Program, x: &mut Scratch) -> gx_view::derive::View<'b> {
    chars::pull(g, d, &p, x).unwrap_or_else(|e| panic!("chars {e:?}"));
    d.view()
}
fn zone_word(z: u8) -> &'static str {
    match z {
        _ if z == zone::battlefield(4) => "battlefield",
        _ if z == zone::stack(4) => "stack",
        _ if z == zone::exile(4) => "exile",
        _ if z == zone::command(4) => "command",
        _ if (0..4).any(|s| z == zone::library(s)) => "library",
        _ if (0..4).any(|s| z == zone::hand(s)) => "hand",
        _ if (0..4).any(|s| z == zone::graveyard(s)) => "graveyard",
        _ => "none",
    }
}
fn refer(g: &Store, slot: u16) -> u32 {
    ObjRef { slot, incarnation: g.slots[usize::from(slot)].incarnation }.to_u32()
}
fn put_by(m: &mut String, name: &str, seat: &str, b: &By) {
    if let Some(n) = &b.0 {
        *m += &format!(",\"{name}\":{}", q(n));
    }
    if let Some(s) = b.1 {
        *m += &format!(",\"{seat}\":{s}");
    }
}

impl<'a> Rec<'a> {
    pub fn new(names: &'a [String], has_x: &'a HashSet<String>) -> Self {
        Rec {
            names, has_x, out: vec![], frames: vec![], seen: HashMap::new(), from: HashMap::new(), acts: vec![], open: vec![], main_end: None, main_said: false, playable: None, attack: None,
            could_attack: None, to: vec![], blocks: None, could_block: BTreeMap::new(), hit: Default::default(), empty: Default::default(), poison: Default::default(), hurt: HashMap::new(),
            shrunk: HashMap::new(), owed: [0; 4], left: 0, turns: 0,
        }
    }
    fn card(&self, c: u16) -> String {
        let n = usize::from(c).checked_sub(1).and_then(|i| self.names.get(i)).cloned().unwrap_or_default();
        n.split(" // ").next().unwrap_or("").to_string()
    }
    fn name(&self, g: &Store, slot: u16) -> String {
        self.card(g.slots[usize::from(slot)].card)
    }
    /// Name and controller of a reference, live or gone; a stack ability is its source.
    fn who(&self, g: &Store, d: &mut Derived, p: &dyn Program, x: &mut Scratch, r: u32) -> By {
        if r < 0x1_0000 {
            return (None, None);
        }
        if let Some(sl) = resolve(&g.slots, ObjRef::from_u32(r)) {
            let s = g.slots[usize::from(sl)];
            if s.zone == zone::stack(4) && s.stack_source != 0 {
                return (self.who(g, d, p, x, s.stack_source).0, Some(s.controller()));
            }
            let c = if s.zone == zone::battlefield(4) { chars::get(&chs(g, d, p, x), usize::from(sl)).map(|e| e.controller()) } else if s.zone == zone::stack(4) { Some(s.controller()) } else { Some(s.owner()) };
            return (Some(self.card(s.card)), c);
        }
        self.seen.get(&r).map_or((None, None), |(n, c)| (Some(n.clone()), Some(*c)))
    }
    fn note(&mut self, g: &Store, d: &mut Derived, p: &dyn Program, x: &mut Scratch, r: u32) {
        if let (Some(n), Some(c)) = self.who(g, d, p, x, r) {
            self.seen.insert(r, (n, c));
        }
    }
    fn state(&mut self, g: &Store, d: &mut Derived, p: &dyn Program, x: &mut Scratch) -> String {
        const KW: [(u64, &str); 8] = [(kw::FLYING, "flying"), (kw::REACH, "reach"), (kw::MENACE, "menace"), (kw::TRAMPLE, "trample"), (kw::DEATHTOUCH, "deathtouch"), (kw::DOUBLE_STRIKE, "double strike"), (kw::INDESTRUCTIBLE, "indestructible"), (kw::HEXPROOF, "hexproof")];
        let slots = g.zone_slots(zone::battlefield(4)).to_vec();
        let mut board = vec![vec![]; 4];
        let mut infos = vec![];
        {
            let v = chs(g, d, p, x);
            for sl in slots {
                let i = usize::from(sl);
                let (s, Some(e)) = (g.slots[i], chars::get(&v, i)) else { continue };
                if s.status & status::PHASED_OUT != 0 {
                    continue;
                }
                let r = refer(g, sl);
                let n = self.name(g, sl);
                let mut m = format!("{{\"id\":{r},\"name\":{},\"tapped\":{},\"keywords\":{}", q(&n), s.status & status::TAPPED != 0, list(KW.iter().filter(|k| chars::keywords(&e) & k.0 != 0).map(|k| q(k.1))));
                if chars::types(&e) & CREATURE != 0 {
                    m += &format!(",\"power\":{},\"toughness\":{}", chars::power(&v, i).unwrap_or(0), chars::toughness(&v, i).unwrap_or(0));
                }
                let c = e.controller();
                infos.push((r, n, c));
                if let Some(b) = board.get_mut(usize::from(c)) {
                    b.push(m + "}");
                }
            }
        }
        for (r, n, c) in infos {
            self.seen.insert(r, (n, c));
        }
        list((0..4usize).filter(|s| g.header.seat_fields[4] & (1 << s) == 0).map(|s| {
            let hand = list(g.zone_slots(zone::hand(s)).iter().map(|&h| q(&self.name(g, h))));
            format!("{{\"seat\":{s},\"life\":{},\"hand\":{hand},\"library\":{},\"board\":{}}}", g.seats[s].life, g.zone_slots(zone::library(s)).len(), list(board[s].iter().cloned()))
        }))
    }
    /// The running resolution, cast or activation nearest the top; nothing once a state check or a step is above it.
    fn running(&self) -> Option<&Frame> {
        for f in self.frames.iter().rev() {
            match f.kind {
                Some(FrameKind::Resolve | FrameKind::Cast | FrameKind::Activate) => return Some(f),
                Some(FrameKind::Choose | FrameKind::Replace) => {}
                _ => return None,
            }
        }
        None
    }
    fn cause(&self) -> By {
        self.running().map_or((None, None), |f| f.by.clone())
    }
    fn paying(&self) -> bool {
        matches!(self.running(), Some(Frame { kind: Some(FrameKind::Cast | FrameKind::Activate), .. }))
    }
    fn within(&self, k: FrameKind) -> bool {
        self.frames.iter().rev().find(|f| !matches!(f.kind, Some(FrameKind::Choose | FrameKind::Replace))).is_some_and(|f| f.kind == Some(k))
    }
    fn targets(&self, g: &Store, d: &mut Derived, p: &dyn Program, x: &mut Scratch, slot: u16) -> String {
        let Some((first, n)) = stack_word::run(g.slots[usize::from(slot)].targets_at) else { return "[]".into() };
        let refs: Vec<u32> = g.targets.get(first..first + n).unwrap_or(&[]).iter().map(|t| t.to_u32()).filter(|&t| t != stack_word::UNCHOSEN).collect();
        list(refs.into_iter().map(|t| {
            if t < 0x1_0000 {
                return format!("{{\"player\":{t}}}");
            }
            let mut m = format!("{{\"id\":{t}");
            put_by(&mut m, "name", "seat", &self.who(g, d, p, x, t));
            m + "}"
        }))
    }
    fn equips(p: &dyn Program, card: u16, face: u8, a: Option<gx_prog::spell::Ability<'_>>) -> bool {
        a.is_some_and(|a| !a.mana && a.effect.timing == Timing::Sorcery) && p.subtypes(card, face).iter().any(|&s| s != 0 && p.subtype_name(s) == Some("Equipment"))
    }
    fn end_attack(&mut self) {
        if let Some((at, seat, state, l)) = self.attack.take() {
            let could = self.could_attack.take().unwrap_or("[]".into());
            self.out[at] = format!("{{\"e\":\"attack\",\"seat\":{seat},\"attackers\":{},\"could_attack\":{could},\"state\":{state}}}", list(l));
        }
    }
    fn end_blocks(&mut self) {
        if let Some((at, b)) = self.blocks.take() {
            let mut seats: Vec<u8> = self.to.iter().map(|x| x.1).chain(self.could_block.keys().copied()).filter(|s| self.left & (1 << s) == 0).collect();
            seats.sort_unstable();
            seats.dedup();
            let l: Vec<String> = seats.iter().map(|s| {
                let mine = list(b.iter().filter(|x| x.0 == *s).map(|x| format!("{{\"blocker\":{},\"attacker\":{}}}", x.1, x.2)));
                format!("{{\"e\":\"block\",\"seat\":{s},\"blocks\":{mine},\"could_block\":{}}}", self.could_block.get(s).cloned().unwrap_or("[]".into()))
            }).collect();
            self.out[at] = l.join("\n");
        }
        self.could_block.clear();
    }
    fn end_main(&mut self, g: &Store) {
        let seat = g.turn_plan.active;
        if self.left & (1 << seat) != 0 {
            return;
        }
        if let Some(i) = self.main_end.take() {
            self.out[i] = String::new();
        }
        let mut m = format!("{{\"e\":\"main_end\",\"seat\":{seat}");
        if let Some((s, p)) = &self.playable && *s == seat {
            m += &format!(",\"playable\":{p}");
        }
        self.main_end = Some(self.out.len());
        self.out.push(m + &format!(",\"lands_played\":{}}}", g.seats[usize::from(seat)].lands_played));
        self.main_said = true;
    }
    fn close(&mut self, r: u32) {
        while let Some(i) = self.open.iter().position(|o| o.0 == r) {
            let (_, at, m, _, a) = self.open.remove(i);
            self.out[at] = format!("{m},\"could_respond\":{{{}}}}}", a.iter().map(|(s, l)| format!("\"{s}\":{}", list(l.iter().map(|n| q(n))))).collect::<Vec<_>>().join(","));
        }
    }

    /// A row of the game, called with the copy just before (`after` false) and just after it.
    pub fn row(&mut self, g: &mut Store, d: &mut Derived, p: &dyn Program, x: &mut Scratch, ev: &Event, after: bool) {
        let Some(k) = ev.event_kind() else { return };
        let seat = ev.seat();
        if !after {
            return self.before(g, d, p, x, ev, k);
        }
        match k {
            K::FramePush => {
                let kind = FrameKind::from_u8(ev.c() as u8);
                let at = usize::from(g.control.top);
                let b = |i: usize| g.frames.get(at + i).copied().unwrap_or(0);
                let obj = u32::from_le_bytes([b(8), b(9), b(10), b(11)]);
                let (mut by, mut tough) = ((None, None), HashMap::new());
                match kind {
                    Some(FrameKind::Resolve) => {
                        by = (self.who(g, d, p, x, obj).0, Some(b(14)));
                        let field = g.zone_slots(zone::battlefield(4)).to_vec();
                        let v = chs(g, d, p, x);
                        for s in field {
                            tough.insert(refer(g, s), chars::toughness(&v, usize::from(s)).unwrap_or(0));
                        }
                    }
                    Some(FrameKind::Cast | FrameKind::Activate) => by = (self.who(g, d, p, x, obj).0, Some(b(16))),
                    _ => {}
                }
                self.frames.push(Frame { kind, by, tough });
            }
            K::FramePop => {
                let f = self.frames.pop();
                match f {
                    Some(f) if f.kind == Some(FrameKind::Resolve) => {
                        let v = chs(g, d, p, x);
                        for (r, was) in f.tough {
                            if was > 0 && resolve(&g.slots, ObjRef::from_u32(r)).is_some_and(|s| chars::toughness(&v, usize::from(s)).unwrap_or(1) <= 0) {
                                self.shrunk.insert(r, f.by.clone());
                            }
                        }
                    }
                    Some(f) if f.kind == Some(FrameKind::Activate) => {
                        if let Some((r, s)) = self.acts.pop() && let Some(sl) = resolve(&g.slots, ObjRef::from_u32(r)) {
                            let o = g.slots[usize::from(sl)];
                            let src = ObjRef::from_u32(o.stack_source).slot;
                            let c = g.slots[usize::from(src)];
                            let live = resolve(&g.slots, ObjRef::from_u32(o.stack_source)).is_some();
                            let mut m = format!("{{\"e\":\"activate\",\"seat\":{s},\"id\":{}", o.stack_source);
                            if let Some(n) = self.who(g, d, p, x, o.stack_source).0 {
                                m += &format!(",\"name\":{}", q(&n));
                            }
                            let t = self.targets(g, d, p, x, sl);
                            let eq = live && Self::equips(p, c.card, c.face, p.ability_by_routine(o.stack_ability));
                            self.out.push(m + &format!(",\"ability\":{},\"targets\":{t},\"equip\":{eq}}}", o.stack_ability));
                        }
                    }
                    _ => {}
                }
            }
            K::TurnBegin => {
                self.turns = g.turn_plan.turn_no;
                self.main_end = None;
                self.main_said = false;
                self.playable = None;
                self.hurt.clear();
                self.shrunk.clear();
                let s = self.state(g, d, p, x);
                self.out.push(format!("{{\"e\":\"turn\",\"n\":{},\"seat\":{seat},\"extra\":{},\"state\":{s}}}", g.turn_plan.turn_no, ev.flags() & 1 != 0));
            }
            K::StepBegin => {
                let st = ev.c() as u8;
                if st == sid::ATTACKERS {
                    let s = self.state(g, d, p, x);
                    self.to.clear();
                    self.attack = Some((self.out.len(), g.turn_plan.active, s, vec![]));
                    self.out.push(String::new());
                } else if st == sid::BLOCKERS {
                    self.blocks = Some((self.out.len(), vec![]));
                    self.out.push(String::new());
                }
            }
            K::DeclareAttacker => {
                let t = ev.b;
                let to = if t < 0x1_0000 { Some(t as u8) } else { self.who(g, d, p, x, t).1 };
                if let Some(s) = to {
                    self.to.push((ev.a, s));
                }
                if ev.flags() & 1 == 0 {
                    let sl = ObjRef::from_u32(ev.a).slot;
                    let mut m = format!("{{\"id\":{},\"name\":{}", ev.a, q(&self.name(g, sl)));
                    {
                        let v = chs(g, d, p, x);
                        m += &format!(",\"power\":{},\"toughness\":{}", chars::power(&v, usize::from(sl)).unwrap_or(0), chars::toughness(&v, usize::from(sl)).unwrap_or(0));
                    }
                    if let Some(s) = to {
                        m += &format!(",\"to\":{s}");
                    }
                    if t >= 0x1_0000 {
                        m += &format!(",\"at\":{{\"id\":{t},\"name\":{}}}", q(&self.who(g, d, p, x, t).0.unwrap_or_default()));
                    }
                    if let Some(a) = &mut self.attack {
                        a.3.push(m + "}");
                    }
                }
            }
            K::DeclareBlocker if ev.flags() & 6 & 4 == 0 && ev.a != 0 => {
                let by = self.who(g, d, p, x, ev.a).1;
                if let (Some(b), Some(s)) = (&mut self.blocks, by) && ev.flags() & 2 == 0 {
                    b.1.push((s, ev.a, ev.b));
                }
            }
            K::PushSpell => {
                let r = refer(g, ObjRef::from_u32(ev.a).slot);
                self.note(g, d, p, x, r);
                if let Some(z) = self.from.remove(&ev.a) {
                    self.from.insert(r, z);
                }
            }
            K::PushAbility => {
                let r = refer(g, ObjRef::from_u32(ev.a).slot);
                self.note(g, d, p, x, r);
                if ev.flags() & push_ability::ACTIVATED_FLAG != 0 {
                    self.acts.push((r, seat));
                }
            }
            K::ControlChange => self.note(g, d, p, x, ev.a),
            K::ZoneMove => {
                let sl = ObjRef::from_u32(ev.a).slot;
                let r = refer(g, sl);
                if g.slots[usize::from(sl)].zone == zone::battlefield(4) {
                    self.note(g, d, p, x, r);
                    if ev.cause == Cause::Play as u8 {
                        let s = self.seen.get(&r).map_or(g.turn_plan.active, |x| x.1);
                        self.out.push(format!("{{\"e\":\"land\",\"seat\":{s},\"id\":{r},\"name\":{}}}", q(&self.name(g, sl))));
                    }
                }
            }
            K::CastCommitted => {
                let Some(sl) = resolve(&g.slots, ObjRef::from_u32(ev.a)) else { return };
                let s = g.slots[usize::from(sl)];
                if s.stack_source != 0 {
                    return;
                }
                let n = self.name(g, sl);
                let mut m = format!("{{\"e\":\"cast\",\"seat\":{},\"id\":{},\"name\":{},\"targets\":{}", s.controller(), ev.a, q(&n), self.targets(g, d, p, x, sl));
                if let Some(z) = self.from.remove(&ev.a) {
                    m += &format!(",\"from\":\"{}\"", zone_word(z));
                }
                if self.has_x.contains(&n) {
                    m += &format!(",\"x\":{}", s.cast_x);
                }
                self.close(ev.a);
                self.open.push((ev.a, self.out.len(), m.clone(), s.controller(), BTreeMap::new()));
                self.out.push(m + "}");
            }
            K::SeatLeaves => {}
            _ => {}
        }
    }

    fn before(&mut self, g: &mut Store, d: &mut Derived, p: &dyn Program, x: &mut Scratch, ev: &Event, k: K) {
        let seat = usize::from(ev.seat());
        match k {
            K::StepEnd => match ev.c() as u8 {
                sid::MAIN1 | sid::MAIN2 => self.end_main(g),
                sid::ATTACKERS => self.end_attack(),
                sid::BLOCKERS => self.end_blocks(),
                _ => {}
            },
            K::TurnBegin => {
                self.end_attack();
                self.end_blocks();
            }
            K::PushSpell => {
                let s = g.slots[usize::from(ObjRef::from_u32(ev.a).slot)];
                self.from.insert(ev.a, s.zone);
            }
            K::ZoneMove => self.moves(g, d, p, x, ev),
            K::PopStack => {
                self.close(ev.a);
            }
            K::Draw if (ev.a == 0 || ev.a == u32::MAX) && seat < 4 => self.empty[seat] = self.cause(),
            K::DamageDealt => {
                let by = self.who(g, d, p, x, ev.a);
                let to = if ev.b < 0x1_0000 {
                    if let Some(h) = self.hit.get_mut(ev.b as usize) {
                        *h = by.clone();
                        self.owed[ev.b as usize] += i64::from(ev.c());
                    }
                    format!("{{\"player\":{}}}", ev.b)
                } else {
                    self.hurt.insert(ev.b, by.clone());
                    let mut m = format!("{{\"id\":{}", ev.b);
                    put_by(&mut m, "name", "seat", &self.who(g, d, p, x, ev.b));
                    m + "}"
                };
                let mut m = format!("{{\"e\":\"damage\",\"id\":{}", ev.a);
                put_by(&mut m, "name", "seat", &by);
                self.out.push(m + &format!(",\"to\":{to},\"amount\":{},\"combat\":{}}}", ev.c(), ev.flags() & 1 != 0));
            }
            K::GainLife | K::LoseLife if seat < 4 => {
                let n = i64::from(ev.b as i32);
                let mut by = self.who(g, d, p, x, ev.a);
                if by.0.is_none() {
                    by = self.cause();
                }
                if k == K::LoseLife {
                    if self.owed[seat] >= n && n > 0 {
                        self.owed[seat] -= n;
                        return;
                    }
                    self.hit[seat] = by.clone();
                }
                if n != 0 {
                    let mut m = format!("{{\"e\":\"life\",\"seat\":{seat},\"amount\":{},\"paid\":{}", if k == K::LoseLife { -n } else { n }, k == K::LoseLife && self.paying());
                    put_by(&mut m, "name", "by_seat", &by);
                    self.out.push(m + "}");
                }
            }
            K::AddCounters if seat < 4 && ev.a < 0x1_0000 => self.poison[seat] = self.cause(),
            K::SeatLeaves => {
                for s in (0..4usize).filter(|s| ev.b & (1 << s) != 0) {
                    let flat: Vec<u8> = g.cmd_damage[s].iter().copied().collect();
                    let cmd = flat.iter().position(|&c| c >= 21);
                    let life = g.seats[s].life;
                    let (why, by) = if ev.cause == 1 {
                        ("card", (None, None))
                    } else if !self.within(FrameKind::Sba) {
                        ("card", self.cause())
                    } else if life <= 0 {
                        ("life", self.hit[s].clone())
                    } else if let Some(c) = cmd {
                        let card = g.seats[c / 2].commander;
                        let at = core::mem::offset_of!(gx_state::store::d13_multiplayer::SeatCmdr, cmd_card_0) + 2 * (c % 2);
                        ("commander damage", (Some(self.card(u16::from_le_bytes([card[at], card[at + 1]]))), Some((c / 2) as u8)))
                    } else if g.seats[s].poison >= 10 {
                        ("poison", self.poison[s].clone())
                    } else {
                        ("library", self.empty[s].clone())
                    };
                    let mut m = format!("{{\"e\":\"lose\",\"seat\":{s},\"why\":\"{why}\",\"life\":{life}");
                    put_by(&mut m, "by_name", "by_seat", &by);
                    self.out.push(m + "}");
                    self.left |= 1 << s;
                }
            }
            _ => {}
        }
        if !matches!(k, K::DamageDealt | K::LoseLife | K::MarkDamage | K::GainLife | K::AddCounters | K::Tally | K::RemoveCounters | K::ShieldUse) {
            self.owed = [0; 4];
        }
    }

    fn moves(&mut self, g: &mut Store, d: &mut Derived, p: &dyn Program, x: &mut Scratch, ev: &Event) {
        let sl = ObjRef::from_u32(ev.a).slot;
        let Some(cause) = Cause::from_u8(ev.cause) else { return };
        if cause == Cause::Create {
            return;
        }
        let s = g.slots[usize::from(sl)];
        let (to, _) = zone::unpack_dest(ev.c());
        self.close(ev.a);
        if s.zone == zone::stack(4) && cause == Cause::Counter {
            let mut m = format!("{{\"e\":\"countered\",\"id\":{},\"name\":{}", ev.a, q(&self.name(g, sl)));
            put_by(&mut m, "by_name", "by_seat", &self.cause());
            self.out.push(m + "}");
        }
        if cause == Cause::Discard || cause == Cause::Cost && (0..4).any(|h| s.zone == zone::hand(h)) && (0..4).any(|h| to == zone::graveyard(h)) {
            let why = if self.paying() { "cost" } else if self.running().is_none() && g.turn_plan.cursor == sid::CLEANUP { "hand size" } else { "effect" };
            let mut m = format!("{{\"e\":\"discard\",\"seat\":{},\"id\":{},\"name\":{},\"why\":\"{why}\"", s.owner(), ev.a, q(&self.name(g, sl)));
            if why != "hand size" {
                put_by(&mut m, "by_name", "by_seat", &self.cause());
            }
            self.out.push(m + "}");
        }
        if s.zone != zone::battlefield(4) || to == zone::battlefield(4) || cause == Cause::Leave || self.left & (1 << s.owner()) != 0 {
            return;
        }
        let (creature, tough, ctl, tough_known) = {
            let v = chs(g, d, p, x);
            let e = chars::get(&v, usize::from(sl));
            (e.is_some_and(|e| chars::types(&e) & CREATURE != 0), chars::toughness(&v, usize::from(sl)).unwrap_or(0), e.map_or(s.owner(), |e| e.controller()), e.is_some())
        };
        let sba = self.within(FrameKind::Sba);
        let hurt = self.hurt.get(&ev.a).cloned();
        let (why, by) = match cause {
            Cause::Sacrifice => ("sacrifice", self.cause()),
            _ if sba && creature && tough_known && tough <= 0 => ("toughness", self.shrunk.get(&ev.a).cloned().unwrap_or((None, None))),
            _ if sba && creature && hurt.is_some() && matches!(cause, Cause::Destroy) => ("damage", hurt.unwrap_or((None, None))),
            _ if sba => ("other", (None, None)),
            Cause::Destroy => ("destroy", self.cause()),
            _ if to == zone::exile(4) => ("exile", self.cause()),
            _ if (0..4).any(|h| to == zone::hand(h)) => ("bounce", self.cause()),
            _ => ("other", self.cause()),
        };
        let mut m = format!("{{\"e\":\"leave\",\"id\":{},\"name\":{},\"seat\":{ctl},\"to\":\"{}\",\"why\":\"{why}\",\"creature\":{creature}", ev.a, q(&self.name(g, sl)), zone_word(to));
        put_by(&mut m, "by_name", "by_seat", &by);
        self.out.push(m + "}");
    }

    /// A decision the game waits on. `can` says whether a listed cast or activation can really be paid and finished.
    pub fn asked(&mut self, g: &mut Store, d: &mut Derived, p: &dyn Program, x: &mut Scratch, dec: &Decision, codes: &[u32], can: &mut dyn FnMut(usize) -> bool) {
        let step = g.turn_plan.cursor;
        match dec.kind {
            DecisionKind::DeclareAttackers if self.could_attack.is_none() => {
                let mut l: Vec<(u32, Vec<u8>)> = vec![];
                for &c in codes {
                    if let Action::Attack { slot, target } = decode(c) {
                        let r = refer(g, slot);
                        let i = l.iter().position(|e| e.0 == r).unwrap_or_else(|| { l.push((r, vec![])); l.len() - 1 });
                        if let Ref::Seat(s) = target {
                            l[i].1.push(s);
                        }
                    }
                }
                self.could_attack = Some(list(l.iter().map(|(r, t)| format!("{{\"id\":{r},\"to\":{t:?}}}"))));
            }
            DecisionKind::DeclareBlockers if !self.could_block.contains_key(&dec.seat) => {
                let rows: Vec<u32> = (0..cb::n_rows(g)).map(|i| cb::row(g, i).map_or(0, |c| if c.flags & combat_role::MASK == combat_role::ATTACKER { c.obj } else { 0 })).collect();
                let mut l: Vec<(u16, Vec<u32>)> = vec![];
                for &c in codes {
                    if let Action::Block { slot, attacker_row } = decode(c) {
                        let i = l.iter().position(|e| e.0 == slot).unwrap_or_else(|| { l.push((slot, vec![])); l.len() - 1 });
                        l[i].1.push(rows.get(attacker_row as usize).copied().unwrap_or(0));
                    }
                }
                let v = chs(g, d, p, x);
                let t = list(l.iter().map(|(s, a)| format!("{{\"id\":{},\"name\":{},\"power\":{},\"toughness\":{},\"attackers\":{a:?}}}", refer(g, *s), q(&self.card(g.slots[usize::from(*s)].card)), chars::power(&v, usize::from(*s)).unwrap_or(0), chars::toughness(&v, usize::from(*s)).unwrap_or(0))));
                self.could_block.insert(dec.seat, t);
            }
            DecisionKind::Priority => {
                let top = g.zone_slots(zone::stack(4)).first().copied();
                match top {
                    None if dec.seat == g.turn_plan.active && (step == sid::MAIN1 || step == sid::MAIN2) => {
                        let mut seen: Vec<(u16, &str)> = vec![];
                        let mut l = vec![];
                        for (i, &c) in codes.iter().enumerate() {
                            let (slot, kind) = match decode(c) {
                                Action::PlayLand { slot, .. } => (slot, "land"),
                                Action::Cast { slot, .. } => (slot, if g.slots[usize::from(slot)].zone == zone::command(4) { "commander" } else { "spell" }),
                                Action::Activate { slot, ability } => {
                                    let s = g.slots[usize::from(slot)];
                                    if !Self::equips(p, s.card, s.face, p.ability(s.card, s.face, ability)) {
                                        continue;
                                    }
                                    (slot, "equip")
                                }
                                _ => continue,
                            };
                            if seen.contains(&(slot, kind)) || kind != "land" && !can(i) {
                                continue;
                            }
                            seen.push((slot, kind));
                            let n = self.name(g, slot);
                            l.push(format!("{{\"name\":{},\"kind\":\"{kind}\",\"id\":{},\"x\":{},\"from\":\"{}\"}}", q(&n), refer(g, slot), matches!(kind, "spell" | "commander") && self.has_x.contains(&n), zone_word(g.slots[usize::from(slot)].zone)));
                        }
                        self.playable = Some((dec.seat, list(l)));
                    }
                    Some(t) => {
                        let r = refer(g, t);
                        if let Some(o) = self.open.iter().position(|o| o.0 == r && o.3 != dec.seat && !o.4.contains_key(&dec.seat)) {
                            let mut l: Vec<String> = vec![];
                            for (i, &c) in codes.iter().enumerate() {
                                if let Action::Cast { slot, .. } = decode(c) {
                                    let n = self.name(g, slot);
                                    if !l.contains(&n) && can(i) {
                                        l.push(n);
                                    }
                                }
                            }
                            l.sort();
                            self.open[o].4.insert(dec.seat, l);
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
    /// Closes what is still open as the game stops.
    pub fn finish(&mut self) {
        self.end_attack();
        self.end_blocks();
        while let Some(r) = self.open.first().map(|o| o.0) {
            self.close(r);
        }
    }
}
