//! Benchmark loader support (added, not part of gaussian): the pending decision as the engine
//! lists it, an answer by index, and the default player's answer. No rule or player is changed.

use super::*;
use gx_core::control::{self as ctl, DecisionKind, Topic};
use gx_policy::{Attach, Hbot, Policy as _, answer_with_facts, seed::decision_seed};

/// The pending decision.
#[derive(Clone, Debug)]
pub struct RawAsk {
    /// The answering seat.
    pub seat: u8,
    /// Its kind.
    pub kind: DecisionKind,
    /// Its topic.
    pub topic: Topic,
    /// The legal list.
    pub codes: Vec<u32>,
    /// `x`, `mode`, `share`, `kick`, `kicks`, `gift`, `mana`, or empty.
    pub asked: &'static str,
    /// The `Choose` frame's kind.
    pub ckind: Option<u8>,
    /// The asking object's slot (a spell or an ability on the stack).
    pub source: Option<u16>,
    /// The posing frame's kind.
    pub frame: String,
    /// How many picks remain.
    pub bounds: Option<(u8, u8)>,
    dec: ctl::Decision,
}

/// The default player at every seat.
pub struct RawBots {
    seed: u64,
    pols: [Hbot; 4],
    ords: [u32; 4],
    facts: gx_encode::facts::CardFacts,
}

impl<G: Layout> Game<G> {
    fn raw_ask(&mut self) -> Result<Option<RawAsk>, Refusal> {
        let Some(dec) = self.pending()? else { return Ok(None) };
        let codes = self.legal_codes(&dec)?;
        let asked = match ctl::cast::asked(&mut *self.g, &self.prog, dec.frame) {
            Some(ctl::cast::Asked::Mana(..)) => "mana",
            Some(ctl::cast::Asked::Kick(_, false)) => "kick",
            Some(ctl::cast::Asked::Kick(_, true)) => "kicks",
            Some(ctl::cast::Asked::Gift) => "gift",
            Some(ctl::cast::Asked::Mode) => "mode",
            Some(ctl::cast::Asked::X) => "x",
            Some(ctl::cast::Asked::Share) => "share",
            _ => "",
        };
        let src = ctl::cast::asker(&mut *self.g, dec.frame);
        let r = self.g.regions();
        let source = src.and_then(|o| store::resolve(r.slots, o));
        let open = codes.iter().filter(|&&c| gx_core::legal::class_of(c) == gx_core::legal::class::CHOOSE).count();
        let bounds = ctl::choose::bounds(r.frames, r.control.used, dec.frame, open).map(|(a, b)| (a as u8, b as u8));
        let f = ctl::frame_at(r.frames, r.control.used, dec.frame);
        let ckind = f.filter(|f| f.kind == ctl::FrameKind::Choose).and_then(|f| {
            r.frames
                .get(usize::from(f.at) + core::mem::offset_of!(gx_state::store::d04_control_stack::FrameChoose, ckind))
                .map(|c| c & 0x0f)
        });
        let frame = f.map(|f| format!("{:?}/{}", f.kind, f.pc)).unwrap_or_default();
        Ok(Some(RawAsk { seat: dec.answerer, kind: dec.kind, topic: dec.topic, codes, asked, ckind, source, frame, bounds, dec }))
    }

    fn raw_answer(&mut self, a: &RawAsk, index: u16) -> Result<(), Refusal> {
        self.tape.asker = Some(a.seat);
        self.control(|g, d, log, env| ctl::apply::<Full, Counts, G, ScenarioTape>(g, d, log, env, a.dec.tag, index).map(|_| ()))
    }

    fn raw_bots(&self, seed: u64) -> RawBots {
        RawBots {
            seed,
            pols: core::array::from_fn(|s| {
                let mut p = Hbot::new();
                p.reset(seed, s as u8);
                p
            }),
            ords: [0; 4],
            facts: gx_encode::facts::CardFacts::build(&self.prog, self.cards),
        }
    }

    fn raw_bot(&mut self, b: &mut RawBots, a: &RawAsk) -> Result<u16, Refusal> {
        gx_view::chars::pull(&*self.g, &mut *self.d, &self.prog, &mut *self.walk).map_err(|e| refused(format!("chars: {e:?}")))?;
        let s = usize::from(a.seat);
        let cx = gx_policy::Ctx {
            seed: decision_seed(b.seed, a.seat, u64::from(b.ords[s])),
            seat: a.seat,
            ordinal: b.ords[s],
            turn: self.g.regions().turn_plan.turn_no,
        };
        b.ords[s] += 1;
        let names = gx_view::ce::part::Program::choosable_names(&self.prog);
        let view = Some(gx_view::derive::Buffer::view(&*self.d));
        Ok(answer_with_facts(&mut b.pols[s], &mut *self.g, view, &a.dec, &a.codes, &cx, Attach { names, facts: Some(&b.facts) }))
    }

    /// Sets a commander's earlier casts and damage (CR 903.8, 903.10a), which no scenario line does.
    fn raw_commander(&mut self, seat: usize, k: usize, casts: u8) {
        use core::mem::offset_of;
        use gx_state::store::d13_multiplayer::SeatCmdr;
        let at = offset_of!(SeatCmdr, cmd_casts_0) + k;
        if let Some(c) = self.g.regions().seats.get_mut(seat).and_then(|s| s.commander.get_mut(at)) {
            *c = casts;
        }
        self.touched(None, Some(seat), !0);
    }

    fn raw_damage(&mut self, seat: usize, from: usize, k: usize, n: u16) {
        let r = self.g.regions();
        let at = seat * 2 * r.n + 2 * from + k;
        if let Some(c) = r.cmd_damage.get_mut(at) {
            *c = n as _;
        }
        self.touched(None, Some(seat), !0);
    }
}

/// What gaussian's search seat keeps over a game (`examples/play/seat.rs`, with its default settings).
pub struct RawSearch {
    sims: u32,
    seed: u64,
    prev: Option<ctl::Decision>,
    decl: Option<gx_search::tree::macros::Variant>,
    ord: u64,
    follow: gx_search::tree::follow::Follow,
    seen: gx_policy::repeat::TurnHistory,
}

impl RawSearch {
    /// A seat with `sims` simulations a decision.
    pub fn new(sims: u32, seed: u64) -> Self {
        RawSearch { sims, seed, prev: None, decl: None, ord: 0, follow: gx_search::tree::follow::Follow::NONE, seen: gx_policy::repeat::TurnHistory::NEW }
    }
    /// Called after each of the seat's decisions.
    pub fn answered(&mut self, a: &RawAsk) {
        self.prev = Some(a.dec);
        self.ord += 1;
    }
}

impl<G: Layout + 'static> Game<G>
where
    G::Derived: 'static,
{
    /// The search's choice; `None` where the seat's walk policy answers.
    fn raw_search(&mut self, m: &mut RawSearch, a: &RawAsk, facts: &gx_encode::facts::CardFacts) -> Result<Option<u16>, Refusal> {
        use gx_search::determinise::{Dv, St};
        use gx_search::sim::{Never, Root, SearchCtx, walk::searched};
        use gx_search::tree::{self, follow::Follow, macros::{NO_STEP, Variant, declaration, macro_step, needs_base}};
        gx_view::chars::pull(&*self.g, &mut *self.d, &self.prog, &mut *self.walk).map_err(|e| refused(format!("chars: {e:?}")))?;
        let g: &dyn core::any::Any = &*self.g;
        let dv: &dyn core::any::Any = &*self.d;
        let (Some(g), Some(dv)) = (g.downcast_ref::<St>(), dv.downcast_ref::<Dv>()) else { return Ok(None) };
        let (d, codes) = (&a.dec, &a.codes[..]);
        let on = declaration(d) && m.prev.is_some_and(|p| (p.kind, p.answerer, p.frame) == (d.kind, d.answerer, d.frame));
        if on {
            return Ok(match m.decl {
                Some(Variant::Base) | None => None,
                Some(v) if needs_base(v) => None,
                Some(v) => Some(macro_step(v, g, d, codes, NO_STEP)).filter(|&i| i != NO_STEP),
            });
        }
        m.decl = None;
        let step = |f: &mut Follow| f.next(&mut Box::new(*g), d, codes).0;
        if m.follow.holds()
            && let Some(i) = step(&mut m.follow)
        {
            return Ok(Some(i));
        }
        if !searched(d, m.prev.map(|p| (p.kind, p.answerer, p.frame))) {
            return Ok(None);
        }
        let mut s = gx_search::seat::keys::Settings::DEFAULT;
        s.config.sims = m.sims;
        let cx = SearchCtx { seed: decision_seed(m.seed, d.answerer, m.ord) };
        let root = Root::new(g, dv, &self.prog, *d, codes).after(m.prev.as_ref());
        let pol = gx_policy::WithFacts::new(Hbot::new(), facts);
        let mut t = Box::new(tree::Searcher::with_policy(&self.prog, pol).with_eval(s.eval.resolve()).guarded_by(d.answerer, m.seen));
        let o = t.run(&root, &cx, &s.config, &mut Never);
        m.seen = t.history(d.answerer);
        if declaration(d) && o.searched {
            m.decl = o.variant;
        }
        m.follow = Follow::start(&o, d);
        if m.follow.holds()
            && let Some(i) = step(&mut m.follow)
        {
            return Ok(Some(i));
        }
        Ok(Some(o.choice))
    }
}

impl CoreEngine {
    /// The search seat's choice.
    pub fn raw_search(&mut self, m: &mut RawSearch, b: &RawBots, a: &RawAsk) -> Result<Option<u16>, Refusal> {
        each!(self, g => g.raw_search(m, a, &b.facts), Err(refused("no game")))
    }
    /// The pending decision; `None` when the game is over.
    pub fn raw_ask(&mut self) -> Result<Option<RawAsk>, Refusal> {
        each!(self, g => g.raw_ask(), Err(refused("no game")))
    }
    /// Answers it with entry `index` of its list.
    pub fn raw_answer(&mut self, a: &RawAsk, index: u16) -> Result<(), Refusal> {
        each!(self, g => g.raw_answer(a, index), Err(refused("no game")))
    }
    /// The default player for every seat.
    pub fn raw_bots(&mut self, seed: u64) -> Option<RawBots> {
        each!(self, g => Some(g.raw_bots(seed)), None)
    }
    /// The default player's answer.
    pub fn raw_bot(&mut self, b: &mut RawBots, a: &RawAsk) -> Result<u16, Refusal> {
        each!(self, g => g.raw_bot(b, a), Err(refused("no game")))
    }
    /// A commander's casts so far.
    pub fn raw_commander(&mut self, seat: usize, k: usize, casts: u8) {
        each!(self, g => g.raw_commander(seat, k, casts), ())
    }
    /// Damage `seat` has taken from commander `k` of seat `from`.
    pub fn raw_damage(&mut self, seat: usize, from: usize, k: usize, n: u16) {
        each!(self, g => g.raw_damage(seat, from, k, n), ())
    }}

impl<G: Layout> Game<G> {
    fn raw_attackers(&mut self) -> Vec<(u32, u16)> {
        use gx_core::control::combat as cb;
        let g = &mut *self.g;
        (0..cb::n_rows(g))
            .filter_map(|i| {
                let c = cb::row(g, i)?;
                let o = ObjRef::from_u32(c.obj);
                (c.flags & gx_state::event::emit::combat_role::MASK == gx_state::event::emit::combat_role::ATTACKER).then_some((i as u32, o.slot))
            })
            .collect()
    }
}
impl CoreEngine {
    /// The attackers' combat rows with their slots.
    pub fn raw_attackers(&mut self) -> Vec<(u32, u16)> {
        each!(self, g => g.raw_attackers(), Vec::new())
    }
}
impl CoreEngine {
    /// The name of a creature type.
    pub fn raw_subtype(&mut self, id: u16) -> String {
        each!(self, g => g.prog.subtype_name(id).unwrap_or_default().to_string(), String::new())
    }
    /// The winners' seat mask once the game is over.
    pub fn raw_winners(&mut self) -> Option<u8> {
        each!(self, g => {
            use gx_state::store::d13_multiplayer::SeatHeader;
            let r = g.g.regions();
            let at = |o: usize| r.header.seat_fields.get(o).copied().unwrap_or(0);
            let over = at(core::mem::offset_of!(SeatHeader, flags)) & gx_core::control::GAME_OVER_FLAG != 0;
            over.then(|| at(core::mem::offset_of!(SeatHeader, winners)))
        }, None)
    }
}
