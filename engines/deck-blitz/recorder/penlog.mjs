// Records a full game of Deck Blitz in the format of full-games-design/penalties/README.md, from outside: no engine file is changed and the player never sees any of it.
//   const tape = penaltyLog(E, registry, nameOf)(game, table, FILE, about);   tape.asked(player, action) before each action is played   tape.close(end, winner)
import { writeFileSync } from "node:fs";
import { gzipSync } from "node:zlib";

const SHOWN = { flying: 1, reach: 1, menace: 1, trample: 1, deathtouch: 1, indestructible: 1, hexproof: 1, unblockable: 1, "double strike": 1, double_strike: 1, "double-strike": 1 };
export const penaltyLog = (E, registry, nameOf) => (game, table, file, about) => {
  const st = () => game.state, obj = (id) => game.state.objects[id], seats = Object.keys(game.state.players), seat = (p) => { const i = seats.indexOf(p); return i < 0 ? null : i; };
  const rows = [], put = (e, o) => { const r = { e, ...o }; rows.push(r); return r; };
  const names = new Map(), last = new Map(); // last: player -> what took life from them most recently
  const name = (id) => { const o = obj(id); if (!o) return names.get(id) ?? null; const src = o.kind === "ability" && o.sourceObjectId ? o.sourceObjectId : id; const n = src !== id && !obj(src) ? names.get(src) ?? o.cardName : nameOf(st(), src); names.set(id, n); return n; };
  const real = (id) => { const o = obj(id); return o?.kind === "ability" ? o.sourceObjectId ?? id : id; };
  const cause = () => { const s = st(), id = s.resolvingSpell ?? s.resolvingSource?.source; return s.resolutionSince === undefined || id === undefined ? null : { name: name(id), seat: seat(s.resolvingController) }; };
  const stats = (id) => { try { return E.computeCharacteristics(st(), registry, id); } catch { return {}; } };
  const has = (set, x) => set?.has?.(x) ?? set?.includes?.(x) ?? false;
  const quiet = (f) => { E.invalidateComputedCache(); try { return f(); } finally { E.invalidateComputedCache(); } };
  const target = (t) => t.kind === "player" ? { player: seat(t.player) } : { id: t.object, name: name(t.object), seat: seat(obj(t.object)?.controller) };

  const state = () => quiet(() => { const s = st(), out = [];
    for (const p of seats) { const q = s.players[p]; if (q.hasLost) continue; const z = s.zones.perPlayer[p], board = [];
      for (const id of s.zones.shared.battlefield) { const o = s.objects[id]; if (o.controller !== p || o.phasedOut !== undefined) continue; const c = stats(id), body = has(c.types, "creature");
        const card = { name: name(id), ...(body ? { power: c.power ?? 0, toughness: c.toughness ?? 0 } : {}), tapped: o.tapped === true, keywords: [...(c.keywords ?? [])].filter((k) => SHOWN[k]).map((k) => (k === "unblockable" ? "can't be blocked" : k.replace(/[-_]/, " "))), creature: body, ...(o.attachedTo ? { on: o.attachedTo } : {}) };
        for (let i = 0; i < Math.max(1, o.stackCount ?? 1); i++) board.push({ id: i ? `${id}#${i + 1}` : id, ...card }); } // equal tokens are one object to the engine
      out.push({ seat: seat(p), life: q.life, hand: z.hand.map(name), library: z.library.length, board }); }
    return out; });

  // What a player could do if it had priority now (in its last main phase, if `main`).
  const could = (p, main) => quiet(() => { const s = st(), h = s.priority.holder, step = s.turn.step; s.priority.holder = p; if (main) s.turn.step = "postcombat-main"; try { return game.legalActions(p); } catch { return null; } finally { s.priority.holder = h; s.turn.step = step; } });
  const instant = (id) => { const d = registry.has(obj(id).cardName) ? registry.get(obj(id).cardName) : null; return [d, ...(d?.faces ?? []).map((f) => (typeof f === "string" && registry.has(f) ? registry.get(f) : f))].some((x) => has(x?.types, "instant")); };
  const usual = (a) => a.manaCost !== undefined && !a.altCostText && !a.evoke;
  const playable = (list) => { const by = new Map();
    for (const a of list) { let r = null;
      if (a.kind === "play-land") r = { name: a.cardName, kind: "land" };
      else if (a.kind === "cast-spell") r = { name: a.cardName, kind: obj(a.card)?.isCommander ? "commander" : "spell", id: a.card, ...(a.manaCost ? { cost: a.manaCost } : {}), ...(a.xCost ? { x: true, max_x: a.xCost.maxX } : {}), ...(usual(a) ? {} : { other_cost: a.altCostText ?? (a.evoke ? "evoke" : "not its mana cost") }) };
      else if (a.kind === "activate-ability" && /^equip\b/i.test(a.text ?? "")) r = { name: a.cardName, kind: "equip", id: a.source };
      if (!r) continue; const zone = obj(a.card)?.zone; if (r.kind !== "equip" && zone !== "hand") r.from = zone; const k = `${r.kind}|${r.id ?? r.name}`, was = by.get(k); if (!was || (was.other_cost && !r.other_cost)) by.set(k, r); }
    return [...by.values()].map(({ id, ...r }) => r); };

  put("game", { ...about, table: table.table, players: seats.map((p, i) => ({ seat: i, commanders: Object.values(st().objects).filter((o) => o.isCommander && o.owner === p).map((o) => o.cardName) })) });
  let turn = 0, hit = null, open = new Map(), early = new Map(), hurt = new Map(), shrunk = new Map(), asked = new Set(), attacked = [], waits = false; // waits: a combat in which nobody was asked for attackers yet
  // Life paid for a cost is announced before what it was paid for.
  let paid = []; const forWhat = (p, id) => { for (const r of paid) if (r.name === null && r.seat === seat(p)) { r.name = name(id); const l = last.get(p); if (l && l.name === null) l.name = r.name; } paid = paid.filter((r) => r.name === null); };
  const see = {
    "mana-ability-resolved": (e) => forWhat(e.player, e.object),
    "permanent-entered-battlefield": (e) => forWhat(obj(e.object)?.controller, e.object),
    "land-played": (e) => put("land", { seat: seat(e.player), id: e.object, name: name(e.object) }),
    "spell-cast": (e) => { forWhat(e.player, e.object); const could_respond = {}; for (const p of seats) if (p !== e.player && !st().players[p].hasLost) { const l = could(p); if (l) could_respond[seat(p)] = [...new Set(l.filter((a) => a.kind === "cast-spell" && instant(a.card)).map((a) => a.cardName))]; }
      put("cast", { seat: seat(e.player), id: e.object, name: name(e.object), ...(e.x !== null && e.x !== undefined ? { x: e.x } : {}), targets: (e.targets ?? []).filter(Boolean).map(target), from: e.from, could_respond }); },
    "ability-activated": (e) => { forWhat(e.player, e.source); if (!e.onStack) return; const o = obj(e.ability); let text = ""; try { text = game.registry.get(o.cardName).activated[o.abilityIndex]?.text ?? ""; } catch {}
      put("activate", { seat: seat(e.player), id: e.source, name: name(e.source), targets: (o?.targets ?? []).filter(Boolean).map(target), equip: /^equip\b/i.test(text) }); },
    "spell-countered": (e) => { if (!e.ability) put("countered", { id: e.object, name: name(e.object), by_seat: seat(e.by), by_name: cause()?.name ?? null }); },
    "damage-dealt": (e) => { const t = e.target, by = e.by ?? obj(e.source)?.controller; hit = t.kind === "player" ? t.player : null;
      put("damage", { id: e.source, name: name(e.source), seat: seat(by), to: target(t), amount: e.amount, combat: e.combat, ...(e.sources > 1 ? { sources: e.sources } : {}) });
      if (t.kind === "player") last.set(t.player, { name: name(e.source), seat: seat(by), combat: e.combat }); else hurt.set(t.object, { name: name(e.source), seat: seat(by) }); return true; },
    "life-changed": (e) => { if (hit === e.player && e.delta < 0) return; const w = cause();
      const link = e.delta > 0 && !w ? rows.at(-1) : null, from = w ?? (link?.e === "damage" && link.seat === seat(e.player) ? link : null); // lifelink comes right after its damage
      const r = put("life", { seat: seat(e.player), amount: e.delta, name: from?.name ?? null, by_seat: from?.seat ?? null }); open.set(`life ${e.player}`, r);
      if (e.delta < 0) last.set(e.player, { name: w?.name ?? null, seat: w?.seat ?? null }); },
    "life-paid": (e) => { const r = open.get(`life ${e.player}`); if (r) { r.paid = true; if (r.name === null) paid.push(r); if (r.by_seat === null) r.by_seat = seat(e.player); const l = last.get(e.player); if (l) l.seat = seat(e.player); } },
    "pt-modified": (e) => { const w = cause(); if (w && (e.toughness ?? 0) < 0) shrunk.set(e.object, w); },
    "counter-added": (e) => { const w = cause(); if (w && e.counter === "-1/-1") shrunk.set(e.object, w); },
    "permanent-left-battlefield": (e) => { const o = obj(e.object), w = cause(), to = e.toZone;
      const r = put("leave", { id: e.object, name: name(e.object), seat: seat(o?.lastKnown?.controller ?? o?.controller), to, why: to === "exile" ? "exile" : to === "hand" || to === "library" ? "bounce" : "other", by_name: w?.name ?? null, by_seat: w?.seat ?? null });
      const b = early.get(e.object); if (b) { b(r); early.delete(e.object); } open.set(e.object, r); },
    "permanent-destroyed": (e) => { const w = cause(), f = (r) => { r.why = e.reason === "destroyed" ? "destroy" : /damage|deathtouch/.test(e.reason) ? "damage" : /toughness/.test(e.reason) ? "toughness" : "other"; if (r.why === "other") r.reason = e.reason;
        const by = r.why === "damage" ? hurt.get(e.object) : r.why === "toughness" ? shrunk.get(e.object) : w; r.by_name = by?.name ?? null; r.by_seat = by?.seat ?? null; };
      const r = open.get(e.object); if (r) f(r); else early.set(e.object, f); },
    "permanent-sacrificed": (e) => { const f = (r) => { r.why = "sacrifice"; }, r = open.get(e.object); if (r) f(r); else early.set(e.object, f); },
    "cards-discarded": (e) => { const w = cause(), why = w || e.cause ? "effect" : st().turn.step === "cleanup" ? "hand size" : "cost"; for (const id of e.objects) put("discard", { seat: seat(e.player), name: name(id), why }); },
    "player-lost": (e) => { const why = /life total/.test(e.reason) ? "life" : /commander/.test(e.reason) ? "commander damage" : /poison/.test(e.reason) ? "poison" : /empty library/.test(e.reason) ? "library" : "card";
      const named = / (?:from commander|the game to) (.*)$/.exec(e.reason)?.[1], l = why === "poison" ? null : why === "life" || why === "commander damage" ? last.get(e.player) : cause();
      put("lose", { seat: seat(e.player), why, by_name: named ?? l?.name ?? null, by_seat: l?.seat ?? (named && why === "card" ? seat(e.player) : null), life: st().players[e.player].life, reason: e.reason }); },
    "game-ended": (e) => { if (e.reason !== "last player remaining") for (const p of seats) if (p !== e.winner && !st().players[p].hasLost) put("lose", { seat: seat(p), why: "card", by_name: cause()?.name ?? null, by_seat: seat(e.winner), life: st().players[p].life, reason: e.reason }); },
  };
  const noBlocks = () => { if (waits) { waits = false; put("attack", { seat: seat(game.activePlayer), attackers: [], could_attack: [], state: state() }); } for (const p of attacked) if (!asked.has(p) && !st().players[p].hasLost) put("block", { seat: seat(p), blocks: [], could_block: [] }); attacked = []; asked = new Set(); };
  const steps = {
    "begin-combat": () => { waits = true; }, "combat-damage": noBlocks, "end-combat": noBlocks, "postcombat-main": noBlocks,
    end: () => { const p = game.activePlayer, l = could(p, true); let mana = null; try { mana = quiet(() => game.manaSourcesUncached(p).reduce((n, x) => n + game.constructor.sourceCapacity(x), 0)); } catch {}
      if (l && !st().players[p].hasLost) put("main_end", { seat: seat(p), playable: playable(l), lands_played: rows.slice(turn).filter((r) => r.e === "land" && r.seat === seat(p)).length, mana_left: mana }); },
  };
  const say = game.emit.bind(game);
  game.emit = (e) => {
    if (turn > 0 || e.type === "turn-began") { if (e.type === "step-began") steps[e.step]?.(); if (!see[e.type]?.(e) && e.type !== "life-changed") hit = null; if (e.type === "priority-received") { open.clear(); early.clear(); paid = []; } }
    const done = say(e);
    if (e.type === "turn-began") { turn = rows.length || 1; hurt.clear(); shrunk.clear(); attacked = []; asked.clear(); put("turn", { n: e.turn, seat: seat(e.activePlayer), extra: e.extra === true, state: state() }); }
    return done;
  };
  const body = (id) => { const c = stats(id); return { id, name: name(id), power: c.power ?? 0, toughness: c.toughness ?? 0 }; };
  return {
    // The attackers and blockers a player declares, with what else it could have declared.
    asked(player, action) {
      if (action.type === "declare-attackers") { const l = game.legalActions(player).find((a) => a.kind === "declare-attackers"), s = state(); quiet(() => {
        const who = (d) => seats.includes(d) ? { to: seat(d) } : { to: seat(obj(d)?.protector ?? obj(d)?.controller), to_permanent: name(d) }, many = (id) => Math.max(1, obj(id)?.stackCount ?? 1);
        put("attack", { seat: seat(player), attackers: action.attackers.flatMap((a) => Array.from({ length: a.count ?? 1 }, () => ({ ...body(a.attacker), ...who(a.defender) }))), could_attack: (l?.eligible ?? []).flatMap((id) => Array.from({ length: many(id) }, (_, i) => ({ id: i ? `${id}#${i + 1}` : id, to: (l.defendersFor?.[id] ?? l.defenders).filter((d) => seats.includes(d)).map(seat) }))), state: s }); });
        waits = false; attacked = [...new Set(action.attackers.map((a) => a.defender).map((d) => (seats.includes(d) ? d : obj(d)?.protector ?? obj(d)?.controller)))]; asked = new Set(); }
      if (action.type === "declare-blockers") { const l = game.legalActions(player).find((a) => a.kind === "declare-blockers"); asked.add(player);
        quiet(() => put("block", { seat: seat(player), blocks: action.blocks.map((b) => ({ blocker: b.blocker, attacker: b.attacker })), could_block: (l?.eligible ?? []).flatMap((x) => Array.from({ length: Math.max(1, obj(x.blocker)?.stackCount ?? 1) }, (_, i) => ({ ...body(x.blocker), id: i ? `${x.blocker}#${i + 1}` : x.blocker, attackers: x.canBlock }))) })); }
    },
    close(end, winner, seconds) { put("end", { end, winner: winner ? seat(winner) : null, seconds }); writeFileSync(file, gzipSync(rows.map((r) => JSON.stringify(r)).join("\n") + "\n")); },
  };
};
