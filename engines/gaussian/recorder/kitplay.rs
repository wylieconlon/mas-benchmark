//! Benchmark loader (added, not part of gaussian): full four-player games on the prepared tables
//! with one of gaussian's own players in every seat. A card gaussian can't play is swapped by its
//! own stand-in picker, the way its `play` program does it, and listed as missing.
//! `kitgames KITCARDS.tsv TABLES.json PLAYER PART OF LIMIT`; with SEARCH=N set, gaussian's search
//! seat with N simulations a decision and its default settings (as `examples/play/seat.rs` runs it)
//! plays every seat and PLAYER answers only what it doesn't search.
gx_alloc::install!(root);

use gx_bench::real::Real;
use gx_bench::real_cmdr::SPELLS;
use gx_bench::real_cmdr::link::{self, Pool};
use gx_bench::real_cmdr::names::{Line, Resolved, Section, list_of};
use gx_bench::real_cmdr::standins::{Stock, stand_in};
use gx_bench::transition::n4::{Policy, RealWorld, Seating};
use gx_core::control::{Decision, Outcome, game::Options};
use gx_core::legal::{class, class_of};
use gx_encode::facts::CardFacts;
use gx_front::json::{Value, parse};
use gx_policy::seed::{decision_seed, game_seed};
use gx_policy::repeat::TurnHistory;
use gx_policy::{Attach, Ctx, Hbot, Policies, WithFacts, answer_with_facts};
use gx_search::seat::keys::Settings;
use gx_search::sim::{Never, Root, SearchCtx, walk::searched};
use gx_search::tree::{self, follow::Follow, macros::{NO_STEP, Variant, declaration, macro_step, needs_base}};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4::{Derived, Store};
use gx_view::ce::part::Program;
use gx_view::derive::Buffer;
use std::collections::HashMap;

/// What a search seat keeps over a game.
#[derive(Clone, Copy)]
struct Seat {
    prev: Option<Decision>,
    decl: Option<Variant>,
    follow: Follow,
    seen: TurnHistory,
}

fn search(m: &mut Seat, g: &Store, dv: &Derived, program: &dyn Program, d: &Decision, codes: &[u32], facts: &CardFacts, seed: u64, sims: u32) -> Option<u16> {
    let key = m.prev.map(|p| (p.kind, p.answerer, p.frame));
    if declaration(d) && key == Some((d.kind, d.answerer, d.frame)) {
        return match m.decl {
            Some(Variant::Base) | None => None,
            Some(v) if needs_base(v) => None,
            Some(v) => Some(macro_step(v, g, d, codes, NO_STEP)).filter(|&i| i != NO_STEP),
        };
    }
    m.decl = None;
    let step = |f: &mut Follow| f.next(&mut Box::new(*g), d, codes).0;
    if m.follow.holds()
        && let Some(i) = step(&mut m.follow)
    {
        return Some(i);
    }
    if !searched(d, key) {
        return None;
    }
    let mut s = Settings::DEFAULT;
    s.config.sims = sims;
    let root = Root::new(g, dv, program, *d, codes).after(m.prev.as_ref());
    let mut t = Box::new(tree::Searcher::with_policy(program, WithFacts::new(Hbot::new(), facts)).with_eval(s.eval.resolve()).guarded_by(d.answerer, m.seen));
    let o = t.run(&root, &SearchCtx { seed }, &s.config, &mut Never);
    m.seen = t.history(d.answerer);
    if declaration(d) && o.searched {
        m.decl = o.variant;
    }
    m.follow = Follow::start(&o, d);
    if m.follow.holds()
        && let Some(i) = step(&mut m.follow)
    {
        return Some(i);
    }
    Some(o.choice)
}

fn cpu() -> f64 {
    std::fs::read_to_string("/proc/self/schedstat").ok().and_then(|t| t.split(' ').next().and_then(|x| x.parse::<f64>().ok())).unwrap_or(0.0) / 1e9
}
fn q(t: &str) -> String {
    format!("\"{}\"", t.replace('\\', "\\\\").replace('"', "\\\""))
}
fn list(v: impl IntoIterator<Item = String>) -> String {
    format!("[{}]", v.into_iter().collect::<Vec<_>>().join(","))
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let ids: HashMap<String, String> = std::fs::read_to_string(&a[1]).expect("cards").lines().map(|l| { let f: Vec<&str> = l.split('\t').collect(); (f[0].to_string(), f[1].to_string()) }).collect();
    let back: HashMap<&str, &str> = ids.iter().map(|(n, i)| (i.as_str(), n.as_str())).collect();
    let v = parse(&std::fs::read(&a[2]).expect("tables")).expect("json");
    let (part, of): (usize, usize) = (a[4].parse().unwrap(), a[5].parse().unwrap());
    let limit: f64 = a[6].parse().unwrap();
    // Every answer (index and code) of a game is saved to FOLDER/TABLE.ans, so the recorder can play it again.
    let (out, only) = (&a[7], a.get(8));
    let pool = Pool::load().unwrap_or_else(|e| panic!("{e:?}"));
    let stock = Stock::load(&pool).unwrap_or_else(|e| panic!("{e:?}"));
    let policies = Policies::builtin();
    let decks = v.get("decks").expect("decks");
    let st = |v: &Value, k: &str| v.get(k).and_then(Value::str).unwrap_or("").to_string();
    for (n, t) in v.get("tables").and_then(Value::arr).unwrap().iter().enumerate().filter(|(n, t)| n % of == part && only.is_none_or(|o| *o == st(t, "table"))) {
        let mut missing = vec![];
        let mut lost = vec![];
        let mut heads = 0;
        let mut four = vec![];
        for d in t.get("seats").and_then(Value::arr).unwrap() {
            let deck = decks.get(d.str().unwrap()).unwrap();
            let cs: Vec<&str> = deck.get("commanders").and_then(Value::arr).unwrap().iter().filter_map(Value::str).collect();
            let line = |name: &str, count: u32, section: Section| Resolved {
                line: Line { count, name: name.into(), section, at: 0 },
                oracle: ids.get(name).cloned(),
                by_name: false,
                disagree: false,
                nearest: vec![],
            };
            let mut lines: Vec<Resolved> = cs.iter().map(|c| line(c, 1, Section::Commander)).collect();
            for c in deck.get("cards").and_then(Value::arr).unwrap() {
                let c = c.arr().unwrap();
                let name = c[0].str().unwrap();
                if !cs.contains(&name) {
                    lines.push(line(name, c[1].int().unwrap() as u32, Section::Main));
                }
            }
            let s = stand_in(&lines, &pool, &stock);
            heads += usize::from(s.commander);
            missing.extend(s.pairs.iter().map(|p| back.get(p.blocked.as_str()).map_or(p.blocked.clone(), |n| n.to_string())));
            lost.extend(s.failures.iter().cloned());
            four.push(list_of(&s.lines));
        }
        let mut answers: Vec<u8> = vec![];
        let start = cpu();
        let (mut end, mut turns, mut casts, mut decisions, mut life, mut winners) = (String::from("finished"), 0, 0u32, 0u64, vec![], 0);
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let l = match link::link(&pool, &four) {
                Ok(l) => l,
                Err(r) => {
                    end = format!("not linked: {:?}", r.by_reason);
                    return;
                }
            };
            let cmdr = |k: usize, i: usize| l.commanders.get(k).and_then(|c| c.get(i)).copied();
            let facts = CardFacts::build(&l.book, l.book.len() as u16);
            let seed = game_seed(gx_policy::seed::NUMBERED, 1000 + n as u64);
            let libraries: [Vec<u16>; 4] = core::array::from_fn(|k| l.decks.get(k).cloned().unwrap_or_default());
            let seating = Seating {
                libraries: libraries.clone(),
                commanders: core::array::from_fn(|k| cmdr(k, 0)),
                partners: core::array::from_fn(|k| cmdr(k, 1)),
                seed,
                commander: true,
                options: Options { autopay: true },
                policy: Policy::Commander,
                record: false,
            };
            let real = Real {
                lowerable: l.book.len(),
                decks: libraries,
                names: l.names.clone(),
                colours: core::array::from_fn(|k| cmdr(k, 0).and_then(|c| l.facts.get(usize::from(c))).map_or(0, |f| f.identity.bits().trailing_zeros() as u8)),
                spells: [SPELLS; 4],
                facts: l.facts.clone(),
                book: l.book,
            };
            let (mut w, mut d) = match RealWorld::seat(real, seating) {
                Ok(x) => x,
                Err(e) => {
                    end = format!("not seated: {e:?}");
                    return;
                }
            };
            let mut bots: Vec<_> = (0..4u8).map(|s| { let mut p = policies.make(&a[3]).expect("player"); p.reset(seed, s); p }).collect();
            let sims: u32 = std::env::var("SEARCH").ok().and_then(|x| x.parse().ok()).unwrap_or(0);
            let mut seats = [Seat { prev: None, decl: None, follow: Follow::NONE, seen: TurnHistory::NEW }; 4];
            let mut ords = [0u32; 4];
            let mut g = Box::new(Store::EMPTY);
            let mut dv = Box::new(Derived::ZERO);
            let mut x = Box::new(Scratch::ZERO);
            loop {
                turns = w.stats.turns;
                if cpu() - start > limit {
                    end = "time".into();
                    break;
                }
                let mut codes = [0u32; 512];
                let k = usize::from(d.answerer) % 4;
                let idx = {
                    let (gg, dd, program, n) = w.posed(&d, &mut codes);
                    *g = *gg;
                    *dv = *dd;
                    let cx = Ctx { seed: decision_seed(seed, d.answerer, u64::from(ords[k])), seat: d.answerer, ordinal: ords[k], turn: g.turn_plan.turn_no };
                    ords[k] += 1;
                    let chars = gx_view::chars::pull(&*g, &mut *dv, &program, &mut *x).ok().map(|_| dv.view());
                    let own = answer_with_facts(&mut *bots[k], &mut *g, chars, &d, &codes[..n], &cx, Attach { names: gx_view::ce::part::Program::choosable_names(&program), facts: Some(&facts) });
                    let found = if sims > 0 { search(&mut seats[k], &g, &dv, program, &d, &codes[..n], &facts, cx.seed, sims) } else { None };
                    seats[k].prev = Some(d);
                    let i = found.unwrap_or(own);
                    if codes[..n].get(usize::from(i)).is_some_and(|&c| class_of(c) == class::CAST) {
                        casts += 1;
                    }
                    i
                };
                decisions += 1;
                {
                    use std::io::Write;
                    let _ = writeln!(answers, "{idx} {}", codes[usize::from(idx)]);
                }
                match w.play_at::<NoJournal>(&d, idx) {
                    Ok(Outcome::Decision(next)) => d = next,
                    Ok(Outcome::Over) => {
                        if w.stats.winners == 0 && !w.stats.over {
                            end = "stopped by gaussian's own guard: too many decisions".into();
                        }
                        break;
                    }
                    Ok(Outcome::Halt(k)) => {
                        end = format!("engine stopped: {k:?}");
                        break;
                    }
                    Err(e) => {
                        end = format!("engine error: {e:?}");
                        break;
                    }
                }
            }
            turns = w.stats.turns;
            winners = w.stats.winners;
            life = w.stats.life.iter().map(|x| *x as i64).collect();
        }));
        if r.is_err() {
            end = "panic".into();
        }
        std::fs::write(format!("{out}/{}.ans", st(t, "table")), &answers).expect("answers");
        println!(
            "{{\"table\":{},\"kind\":{},\"mode\":{},\"end\":{},\"seconds\":{:.4},\"decisions\":{decisions},\"casts\":{casts},\"turns\":{turns},\"life\":{life:?},\"winners\":{winners},\"commanders_swapped\":{heads},\"lost\":{},\"missing\":{}}}",
            q(&st(t, "table")), q(&st(t, "kind")), q(&a[3]), q(&end), cpu() - start, list(lost.iter().map(|x| q(x))), list(missing.iter().map(|x| q(x)))
        );
    }
}
