//! Not part of cantrip: puts a prepared position on the table in the first main phase, between two frames.
use crate::{counters, ops, Cx, Game};
use cantrip_api::*;
use std::cell::RefCell;

#[derive(Clone, Default)]
pub struct Permanent {
    pub card: CardId,
    pub key: String,
    pub owner: u8,
    pub controller: u8,
    pub token: bool,
    pub tapped: bool,
    pub sick: bool,
    pub counters: Vec<(CounterKind, i32)>,
    pub attached_to: String,
    pub commander: bool,
}
#[derive(Clone, Default)]
pub struct Position {
    pub life: Vec<i32>,
    pub hand: Vec<Vec<CardId>>,
    pub graveyard: Vec<Vec<CardId>>,
    pub exile: Vec<Vec<CardId>>,
    pub field: Vec<Permanent>,
    pub casts: Vec<(u8, CardId, u32)>,
    pub damage: Vec<(u8, CardId, u8, u32)>,
    pub lands: Vec<i32>,
    pub ids: Vec<(String, ObjectId)>,
}
thread_local! { pub static BOARD: RefCell<Option<Position>> = const { RefCell::new(None) }; pub static IDS: RefCell<Vec<(String, ObjectId)>> = const { RefCell::new(Vec::new()) }; }

pub(crate) fn due(game: &Game) -> bool {
    // Only once the phase has begun: a card that is there at its beginning would trigger then.
    game.state.turn.number == 1 && game.state.turn.step() == Step::PrecombatMain && BOARD.with(|b| b.borrow().is_some())
        && game.log.iter().rev().any(|r| matches!(r.event, Event::StepBegan { step: Step::PrecombatMain }))
}

pub(crate) fn place(game: &mut Game) {
    let Some(p) = BOARD.with(|b| b.borrow_mut().take()) else { return };
    let seats = p.life.len();
    // The card drawn for the turn was an extra one.
    for seat in 0..seats {
        let you = PlayerId(seat as u8);
        for id in game.state.zone(Zone::hand(you)).to_vec() {
            game.state.zone_remove(Zone::hand(you), id);
            game.state.update_obj(id, |o| o.zone = Zone::GONE);
        }
        game.state.update_player(you, |pl| {
            pl.life = p.life[seat];
            pl.turn_began = 1;
        });
        for (zone, cards) in [(Zone::hand(you), &p.hand[seat]), (Zone::graveyard(you), &p.graveyard[seat]), (Zone::exile(you), &p.exile[seat])] {
            for &card in cards {
                let id = game.state.push_obj(Obj::new(card, you, zone));
                game.state.zone_push(zone, id);
            }
        }
    }
    let mut ids: Vec<(String, ObjectId)> = Vec::new();
    for (n, m) in p.field.iter().enumerate() {
        let def = game.cards.get(m.card);
        let mut counts = counters::intrinsic(def, None, None, None);
        for &(kind, amount) in &m.counters {
            counts[kind as usize] = amount;
        }
        let mut o = Obj::new(m.card, PlayerId(m.owner), Zone::BATTLEFIELD);
        o.token = m.token;
        o.controller = PlayerId(m.controller);
        if m.owner != m.controller {
            o.marks.control_base = Some(PlayerId(m.controller));
        }
        o.controlled_since = if m.sick { 1 } else { 0 };
        o.timestamp = 1 + n as u32;
        o.tapped = m.tapped;
        if m.commander {
            // The same physical card as the commander in the command zone, which is taken out of there.
            let at = game.state.zone(Zone::COMMAND).iter().copied().find(|&c| game.state.obj(c).card == m.card && game.state.obj(c).owner == PlayerId(m.owner));
            if let Some(c) = at {
                game.state.zone_remove(Zone::COMMAND, c);
                game.state.update_obj(c, |x| x.zone = Zone::GONE);
                o.commander = true;
                o.commander_id = Some(c);
            }
        }
        let id = game.state.push_obj(o);
        game.state.zone_push(Zone::BATTLEFIELD, id);
        game.state.update_obj(id, |o| o.put_path_add(&counts));
        ids.push((m.key.clone(), id));
    }
    for (n, m) in p.field.iter().enumerate() {
        if !m.attached_to.is_empty()
            && let Some(&(_, host)) = ids.iter().find(|(k, _)| *k == m.attached_to)
        {
            let id = ids[n].1;
            game.state.update_obj(id, |o| o.attached_to = Some(host));
        }
    }
    let commander = |game: &Game, seat: u8, card: CardId| {
        (0..game.state.objects.len()).map(|i| ObjectId(i as u32)).find(|&i| {
            let o = game.state.obj(i);
            o.card == card && o.owner == PlayerId(seat) && o.commander_id.is_some()
        }).and_then(|i| game.state.obj(i).commander_id)
    };
    for &(seat, card, times) in &p.casts {
        let Some(identity) = commander(game, seat, card) else { continue };
        for _ in 0..times {
            let mut o = Obj::new(card, PlayerId(seat), Zone::GONE);
            o.commander_id = Some(identity);
            let spell = game.state.push_obj(o);
            let event = Event::Cast(cantrip_api::history::Cast { spell, player: PlayerId(seat), types: game.cards.get(card).types, from: ZoneKind::Command, way: 0, by: Grant::NONE, fact: 0 });
            let serial = game.log.len() as u32;
            game.log.push(Record { serial, turn: 0, step: Step::PrecombatMain, active: PlayerId(seat), cause: Cause::Turn, event });
        }
    }
    for &(seat, card, to, amount) in &p.damage {
        let Some(identity) = commander(game, seat, card) else { continue };
        let live = (0..game.state.objects.len()).rev().map(|i| ObjectId(i as u32)).find(|&i| game.state.obj(i).commander_id == Some(identity)).unwrap_or(identity);
        let mut cx = Cx { g: game, frame: usize::MAX, cursor: 0, mana_source: None, entering: None, lineage: Vec::new(), damage: None, asked_at: None, doer: None, producing: None, reached: None };
        let known = ops::last_known_of(&mut cx, live);
        let known = game.state.last_known_push(known);
        let event = Event::Damage { source: live, target: Target::Player(PlayerId(to)), amount, kind: DamageKind::new(true, ColorSet::NONE), controller: PlayerId(seat), recipient_excess: 0, known };
        let serial = game.log.len() as u32;
        game.log.push(Record { serial, turn: 0, step: Step::CombatDamage, active: PlayerId(seat), cause: Cause::Turn, event });
    }
    game.state.next_timestamp = game.state.next_timestamp.max(p.field.len() as u32 + 2);
    game.state.see_statics();
    game.state.set_unsettled();
    IDS.with(|i| *i.borrow_mut() = ids);
}
