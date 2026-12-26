//! Benchmark loader (added, not part of gaussian): plays a saved game again from its answers and writes it in the penalty format (rec.rs).
//! `kitrec KITCARDS.tsv TABLES.json PLAYER PART OF LIMIT ANSWERS TABLE OUT XCARDS.txt`. The rest is kitplay.rs: full four-player games on the prepared tables
//! with one of gaussian's own players in every seat. A card gaussian can't play is swapped by its
//! own stand-in picker, the way its `play` program does it, and listed as missing.
//! `kitgames KITCARDS.tsv TABLES.json PLAYER PART OF LIMIT`; with SEARCH=N set, gaussian's search
//! seat with N simulations a decision and its default settings (as `examples/play/seat.rs` runs it)
//! plays every seat and PLAYER answers only what it doesn't search.
gx_alloc::install!(root);
#[path = "kitrec_rec.rs"]
mod rec;

use gx_bench::real::Real;
use gx_bench::real_cmdr::SPELLS;
use gx_bench::real_cmdr::link::{self, Pool};
use gx_bench::real_cmdr::names::{Line, Resolved, Section, list_of};
use gx_bench::real_cmdr::standins::{Stock, stand_in};
use gx_bench::transition::n4::{Policy, RealWorld, Seating};
use gx_core::control::{Decision, Outcome, game::Options};
use gx_front::json::{Value, parse};
use gx_policy::seed::game_seed;
use gx_state::event::emit::EmitStore;
use gx_state::journal::{Full, MarkOps, NoJournal};
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4::{Derived, Store};
use std::collections::HashMap;

fn cpu() -> f64 {
    std::fs::read_to_string("/proc/self/schedstat").ok().and_then(|t| t.split(' ').next().and_then(|x| x.parse::<f64>().ok())).unwrap_or(0.0) / 1e9
}
use rec::{list, q};

fn casts_of(w: &RealWorld, seat: u8) -> u16 {
    w.position().0.history[usize::from(seat)][gx_state::event::tally::CASTS]
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let ids: HashMap<String, String> = std::fs::read_to_string(&a[1]).expect("cards").lines().map(|l| { let f: Vec<&str> = l.split('\t').collect(); (f[0].to_string(), f[1].to_string()) }).collect();
    let back: HashMap<&str, &str> = ids.iter().map(|(n, i)| (i.as_str(), n.as_str())).collect();
    let v = parse(&std::fs::read(&a[2]).expect("tables")).expect("json");
    let (part, of): (usize, usize) = (a[4].parse().unwrap(), a[5].parse().unwrap());
    let _limit: f64 = a[6].parse().unwrap();
    // Every answer (index and code) of a game is saved to FOLDER/TABLE.ans, so the recorder can play it again.
    let only = a.get(8);
    let pool = Pool::load().unwrap_or_else(|e| panic!("{e:?}"));
    let stock = Stock::load(&pool).unwrap_or_else(|e| panic!("{e:?}"));
    let has_x: std::collections::HashSet<String> = std::fs::read_to_string(&a[10]).expect("x cards").lines().map(str::to_string).collect();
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
        let (mut lines, mut left, mut heads_in, mut tries, mut failed) = (Vec::<String>::new(), 0usize, Vec::<String>::new(), 0u32, 0u32);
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
                record: true,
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
            // A second world, to try out whether a listed cast can really be paid.
            let twin = Real { lowerable: real.lowerable, decks: real.decks.clone(), names: real.names.clone(), colours: real.colours, spells: real.spells, facts: real.facts.clone(), book: link::link(&pool, &four).ok().expect("linked before").book };
            let same = Seating { libraries: seating.libraries.clone(), commanders: seating.commanders, partners: seating.partners, seed, commander: true, options: Options { autopay: true }, policy: Policy::Commander, record: false };
            let (mut t2, _) = RealWorld::seat(twin, same).ok().expect("seated before");
            gx_bench::real_cmdr::Reach::replay_next(true);
            let (mut w, mut d) = match RealWorld::seat(real, seating) {
                Ok(x) => x,
                Err(e) => {
                    end = format!("not seated: {e:?}");
                    return;
                }
            };
            let names = w.real.names.clone();
            for k in 0..4 {
                heads_in.push(list((0..2).filter_map(|i| cmdr(k, i)).map(|c| q(names[usize::from(c) - 1].split(" // ").next().unwrap_or("")))));
            }
            let answers = std::fs::read_to_string(format!("{}/{}.ans", a[7], a[8])).expect("answers");
            let mut answers = answers.lines().map(|l| l.split_once(' ').map(|(i, c)| (i.parse::<u16>().unwrap(), c.parse::<u32>().unwrap())).unwrap());
            let mut r = rec::Rec::new(&names, &has_x);
            let (mut g, mut dv, mut x) = (Box::new(Store::EMPTY), Box::new(Derived::ZERO), Box::new(Scratch::ZERO));
            let mut over = false;
            let (mut last, mut skipped) = (None::<u32>, 0u32);
            loop {
                turns = w.stats.turns;
                // Write down every row up to here, unless a cast is half done and could still be taken back.
                let mut now = Box::new(*w.position().0);
                if EmitStore::regions(&mut *now).mb.open_marks() == 0 || over {
                    let log = w.reach.as_deref_mut().and_then(|r| r.record.as_deref_mut()).expect("a record");
                    gx_log::replay::steps(log, &mut *g, &mut *dv, |g, dv, ev, after| r.row(g, dv, &w.real.book, &mut x, ev, after)).unwrap_or_else(|e| {
                        for (i, r) in log.log.rows().enumerate() {
                            eprintln!("{i} {:?}", gx_state::event::Event::from_bytes(r));
                        }
                        panic!("steps {e:?}")
                    });
                    if over {
                        break;
                    }
                    log.checkpoint().unwrap_or_else(|e| panic!("checkpoint {e:?}"));
                }
                let mut codes = [0u32; 512];
                let n = w.posed(&d, &mut codes).3;
                // The full journal has less room in one payment, so a mana ability that can be used without end (it pays for itself) stops being offered
                // a few uses earlier than in the played game. Those extra uses are left out; the end of the game must still be the same.
                let mut next = answers.next();
                while let Some((i, c)) = next {
                    if codes[usize::from(i)] == c || Some(c) != last || !format!("{:?}", gx_core::legal::operand::decode(c)).contains("Mana {") { break }
                    skipped += 1;
                    decisions += 1;
                    next = answers.next();
                }
                let Some((idx, code)) = next else {
                    end = "answers end here".into();
                    break;
                };
                last = Some(code);
                if codes[usize::from(idx)] != code {
                    end = format!("replay differs at answer {decisions}");
                    eprintln!("answer {decisions}: wanted option {idx} = {code:?}, offered {n}: {:?}; turn {turns}", &codes[..usize::from(n).min(12)]);
                    break;
                }
                {
                    *g = *w.position().0;
                    *dv = *w.position().1;
                    let mut can = |i: usize| {
                        t2.copy_from(&w);
                        tries += 1;
                        let before = casts_of(&t2, d.seat);
                        let mut o = t2.play_at::<NoJournal>(&d, i as u16);
                        for _ in 0..200 {
                            let Ok(Outcome::Decision(n)) = o else { break };
                            if casts_of(&t2, d.seat) != before {
                                return true;
                            }
                            if n.kind == gx_core::control::DecisionKind::Priority {
                                // An activation counts no cast: it is done when priority comes back with it on the stack.
                                let deep = |w: &RealWorld| w.position().0.zone_slots(gx_state::zone::stack(4)).len();
                                let done = deep(&t2) > deep(&w);
                                failed += u32::from(!done);
                                return done;
                            }
                            o = t2.play(&n);
                        }
                        failed += 1;
                        false
                    };
                    r.asked(&mut g, &mut dv, &w.real.book, &mut x, &d, &codes[..n], &mut can);
                }
                if std::env::var_os("KITX").is_some() {
                    if let gx_core::legal::operand::Action::Cast { slot, .. } = gx_core::legal::operand::decode(code) {
                        eprintln!("CAST {}", names[usize::from(w.position().0.slots[usize::from(slot)].card) - 1]);
                    }
                    eprintln!("D {decisions} seat {} {:?} takes {idx} of {n}: {:?}", d.seat, d.kind, codes[..n.min(12)].iter().map(|&c| gx_core::legal::operand::decode(c)).collect::<Vec<_>>());
                }
                if gx_core::legal::class_of(code) == gx_core::legal::class::CAST {
                    casts += 1;
                }
                decisions += 1;
                match w.play_at::<Full>(&d, idx) {
                    Ok(Outcome::Decision(next)) => d = next,
                    Ok(Outcome::Over) => over = true,
                    Ok(Outcome::Halt(k)) => {
                        end = format!("engine stopped: {k:?}");
                        over = true;
                    }
                    Err(e) => {
                        end = format!("engine error: {e:?}");
                        over = true;
                    }
                }
            }
            if skipped > 0 { eprintln!("{skipped} extra uses of a mana ability left out") }
            r.finish();
            lines = std::mem::take(&mut r.out);
            left = answers.count();
            turns = w.stats.turns;
            winners = w.stats.winners;
            life = w.stats.life.iter().map(|x| *x as i64).collect();
        }));
        if r.is_err() {
            end = "panic".into();
        }
        std::fs::write(format!("{}/{}.lines", a[9], st(t, "table")), lines.into_iter().filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n")).expect("lines");
        println!(
            "{{\"commanders\":[{}],\"left\":{left},\"tries\":{tries},\"failed\":{failed},\"table\":{},\"kind\":{},\"mode\":{},\"end\":{},\"seconds\":{:.4},\"decisions\":{decisions},\"casts\":{casts},\"turns\":{turns},\"life\":{life:?},\"winners\":{winners},\"commanders_swapped\":{heads},\"lost\":{},\"missing\":{}}}",
            heads_in.join(","), q(&st(t, "table")), q(&st(t, "kind")), q(&a[3]), q(&end), cpu() - start, list(lost.iter().map(|x| q(x))), list(missing.iter().map(|x| q(x)))
        );
    }
}
