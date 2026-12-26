// Records games of Commander Clash in the penalty format (../../README.md). The engine's own player and rules decide
// everything; this asks it for the next move, makes it, and writes down what happened.
//   tsx record.ts tables.json OUTDIR SECONDS SETTING VERSION TABLE...     (TABLE: its number in tables.json, from 0)
import { readFileSync, writeFileSync, mkdirSync } from "node:fs";
import { gzipSync } from "node:zlib";
import * as E from "../packages/engine/src";
import { abilitiesOf } from "../packages/engine/src/cards";
import { characteristics } from "../packages/engine/src/layers";
import { legalTargets } from "../packages/engine/src/effects/targeting";
import * as G from "../packages/engine/src/game";
import * as R from "../packages/engine/src/rec";
import { Script, def, say, cpu } from "./kit";
type Any = any;

const target = (s: Any, t: Any): Any[] => {
  if (t.kind === "player") return [{ player: t.id }];
  if (t.kind === "object" && s.objects[t.id]) return [{ id: R.rid(s, t.id), name: R.cname(s, t.id), seat: ["battlefield", "stack"].includes(s.objects[t.id].zone) ? R.seatOf(s, t.id) : s.objects[t.id].owner, zone: s.objects[t.id].zone }];
  if (t.kind === "stack") { const i = s.stack.find((x: Any) => x.id === t.id); if (i) return [i.objectId && s.objects[i.objectId] ? { id: R.rid(s, i.objectId), name: R.cname(s, i.objectId), seat: i.controller, zone: "stack" } : { id: i.id, name: R.front(s.cards[i.sourceCardId]?.name ?? ""), seat: i.controller, zone: "stack" }]; }
  return [];
};
const targets = (s: Any, list: Any[] | undefined) => (list ?? []).flatMap((t) => target(s, t));

/** The states after making mana first from sources that give two or more at once, which the engine's own payer won't use. */
function floated(s: Any, pid: number): Any[] {
  const out: Any[] = [], used = new Set<string>(), pool = (q: Any) => Object.values(q.players[pid].manaPool).reduce((a: Any, b: Any) => a + b, 0) as number;
  let q = s;
  for (let i = 0; i < 20 && !q.pending && !q.over; i++) {
    let next: Any;
    for (const a of G.legalActions(q, pid) as Any[]) {
      if (a.type !== "activateMana" || used.has(a.objectId)) continue;
      try { const r: Any = E.applyAction(q, a); if (!r.pending && !r.over && pool(r) >= pool(q) + 2) { used.add(a.objectId); next = r; break; } } catch { /* not this one */ }
    }
    if (!next) break;
    out.push(q = next);
  }
  return out;
}
/** The spells `pid` could cast and pay for now: each is a plan the engine's own payer made and its rules accept. */
function castable(s: Any, pid: number): Any[] {
  const p = s.players[pid], out: Any[] = [];
  if (s.over || p.lost || s.pending || E.waitingOn(s) !== pid) return out;
  const sc: Any = new Script({ script: [], choices: [] }, {}, s, false, false);
  let more: Any[] | undefined;
  for (const id of [...p.hand, ...p.command, ...p.graveyard, ...p.exile, ...p.library.slice(0, 1)]) {
    const o = s.objects[id], d = s.cards[o.cardId];
    if (d.types?.includes("Land") && !d.faces) continue;
    const go = (x?: number): boolean => {
      sc.now = { seat: pid, card: d.name, do: "cast", ...(x !== undefined ? { x } : {}) };
      const from = (at: Any) => { try { const plan = sc.cast(at, pid, id, sc.now); if (!plan) return false; let q = at; for (const a of plan) q = E.applyAction(q, a); return true; } catch { return false; } };
      if (from(s)) return true;
      if (!/not enough mana|no plan/.test(sc.why)) return false;
      return (more ??= floated(s, pid)).some(from);
    };
    if (!go()) { if (process.env.WHY && o.zone === "hand" && s.activePlayer === pid && (d.cmc ?? 0) <= E.availableMana(s, pid)) say(`WHY t${s.turn} seat ${pid} ${d.name} ${d.manaCost} mana ${E.availableMana(s, pid)}: ${sc.why}`); continue; }
    let xMax: number | undefined;
    if (/\{X\}/.test(d.manaCost ?? "")) { xMax = 0; while (xMax < 60 && go(xMax + 1)) xMax++; }
    out.push({ name: R.front(d.name), kind: o.isCommander ? "commander" : "spell", ...(xMax !== undefined ? { x: true, x_max: xMax } : {}), ...(o.zone !== "hand" ? { from: o.zone } : {}), types: d.types });
  }
  return out;
}
function playable(s: Any, pid: number): Any[] {
  const out: Any[] = [], seen = new Set<string>();
  for (const a of G.legalActions(s, pid) as Any[]) if (a.type === "playLand" && !seen.has(a.objectId)) {
    seen.add(a.objectId);
    const o = s.objects[a.objectId], d = s.cards[o.cardId];
    out.push({ name: R.front(d.name), kind: "land", ...(o.zone !== "hand" ? { from: o.zone } : {}), ...(a.face ? { face: d.faces?.[a.face]?.name } : {}) });
  }
  out.push(...castable(s, pid));
  for (const id of s.battlefield) {
    if (R.seatOf(s, id) !== pid) continue;
    const o = s.objects[id], list: Any[] = (abilitiesOf(s, o) as Any).activated ?? [];
    const can = list.some((ab, i) => ab.equip && legalTargets(s, ab.body.targets[0], pid, undefined, undefined, id).some((t: Any) => {
      if (t.kind !== "object" || t.id === o.attachedTo) return false;
      try { const plan = E.planActivate(s, pid, id, i, [t]); if (!plan) return false; let q = s; for (const a of plan) q = E.applyAction(q, a); return true; } catch { return false; }
    }));
    if (can) out.push({ id: R.rid(s, id), name: R.cname(s, id), kind: "equip", attached: !!o.attachedTo });
  }
  return out;
}
/** Each other player's turn to answer comes as the ones before pass: the state they'd answer in, played on a copy. */
function couldRespond(s: Any, caster: number): Any {
  const out: Any = {}; let q = s;
  for (let i = 0; i < s.players.length && !q.over && !q.pending; i++) {
    const pid = E.waitingOn(q)!;
    if (i && pid === caster) break;
    if (pid !== caster) out[pid] = castable(q, pid).map((c) => c.name);
    if (q.stack.length < s.stack.length) break;
    try { q = E.applyAction(q, { type: "passPriority", player: pid }); } catch { break; }
    if (q.stack.length < s.stack.length) break;
  }
  return out;
}

function record(v: Any, i: number, limit: number, setting: string, version: string): Any {
  const t = v.tables[i], missing: string[] = [];
  const setup = t.seats.map((d: string) => {
    const k = v.decks[d], deck: Any[] = [];
    for (const [n, c] of k.cards) { if (k.commanders.some((x: string) => x === n)) continue; try { const x = def(n); for (let j = 0; j < c; j++) deck.push(x); } catch { missing.push(n); } }
    const cs = k.commanders.map(def), pick = (c: Any) => ((E.compileCard(c) as Any).pregameColorIsColor ? "W" : undefined);
    return { name: d, commander: cs[0], ...(pick(cs[0]) ? { commanderColor: pick(cs[0]) } : {}), ...(cs[1] ? { secondCommander: cs[1] } : {}), deck, isBot: true };
  });
  const seed = 1000 + (t.index ?? i), ev: Any[] = [{ e: "game", engine: "commander-clash", setting, version, table: t.table, seed, players: t.seats.map((d: string, seat: number) => ({ seat, commanders: v.decks[d].commanders.map(R.front), deck: d })) }];
  let play = 0, end = "finished", why = "", refused = 0, n = 0, casts = 0, s: Any, began = false, ending: Any, clock = cpu();
  const hits: Record<string, Any> = {}, lost: Record<number, Any> = {};
  /** What one action did, in the engine's order, with what only the states before and after show. */
  const note = (p: Any, a: Any, q: Any) => {
    const rec: Any[] = q.rec ?? []; delete q.rec;
    const out: Any[] = [];
    // the active player passes with nothing waiting in a main phase: the last look at what it leaves unused
    if (a.type === "passPriority" && a.player === p.activePlayer && !p.stack.length && /^main/.test(p.step)) ending = { turn: p.turn, s: p };
    if (ending && ending.s.step === "main2" && (q.turn !== ending.turn || q.step === "end" || q.step === "cleanup") || ending && q.turn !== ending.turn) {
      const w = ending.s, me = w.activePlayer; ending = undefined;
      if (!w.players[me].lost) out.push({ e: "main_end", seat: me, playable: playable(w, me), lands_played: w.players[me].landsPlayedThisTurn, mana_left: E.availableMana(w, me) });
    }
    if (a.type === "playLand") out.push({ e: "land", seat: a.player, id: R.rid(p, a.objectId), name: R.front(a.face ? p.cards[p.objects[a.objectId].cardId].faces[a.face].name : p.cards[p.objects[a.objectId].cardId].name) });
    if (a.type === "declareAttackers") out.push({ e: "attack", seat: p.activePlayer, attackers: a.attacks.map((x: Any) => ({ ...only(R.body(p, x.attacker)), to: x.defender, ...(x.planeswalker ? { at: R.cname(p, x.planeswalker) } : {}) })), could_attack: R.couldAttack(p, p.activePlayer), state: R.snapshot(p) });
    if (a.type === "declareBlockers") {
      const seat = p.pending.defender ?? a.player, atk = p.battlefield.filter((id: string) => p.objects[id].attacking === seat);
      const could = p.battlefield.filter((id: string) => R.seatOf(p, id) === seat && (characteristics(p, p.objects[id]) as Any).types.includes("Creature")).map((id: string) => ({ ...only(R.body(p, id)), attackers: atk.filter((x: string) => !G.blockProblem(p, p.objects[id], p.objects[x])).map((x: string) => R.rid(p, x)) })).filter((x: Any) => x.attackers.length);
      out.push({ e: "block", seat, blocks: a.blocks.map((b: Any) => ({ blocker: R.rid(p, b.blocker), attacker: R.rid(p, b.attacker) })), could_block: could });
    }
    if (a.type === "activateAbility") {
      const ab: Any = (abilitiesOf(p, p.objects[a.objectId]) as Any).activated?.[a.index], item = q.stack.find((x: Any) => x.sourceId === a.objectId && !p.stack.some((y: Any) => y.id === x.id));
      if (ab && !ab.mana) out.push({ e: "activate", seat: a.player, id: R.rid(p, a.objectId), name: R.cname(p, a.objectId), targets: targets(p, a.targets ?? item?.targets), ...(a.x !== undefined ? { x: a.x } : {}), ...(ab.equip ? { equip: true } : {}), text: ab.text });
    }
    for (const r of rec) {
      if (r.e === "cast") {
        const item = q.stack.find((x: Any) => x.id === r.item) ?? q.castItems?.[r.item], o = q.objects[r.oid];
        casts++;
        out.push({ e: "cast", seat: r.seat, id: R.rid(q, r.oid), name: R.cname(q, r.oid), ...(/\{X\}/.test(q.cards[o.cardId].manaCost ?? "") ? { x: item?.x ?? 0 } : {}), targets: targets(q, item?.targets), ...(item?.modes ? { modes: item.modes } : {}), from: r.from, ...(q.over || q.pending ? {} : { could_respond: couldRespond(q, r.seat) }) });
        continue;
      }
      if (r.e === "turn") for (const k of Object.keys(hits)) delete hits[k];
      if (r.e === "damage") { if (r.to.id) hits[r.to.id] = r; else lost[r.to.player] = { by_name: r.name, by_seat: r.seat }; }
      if (r.e === "life" && r.amount < 0) lost[r.seat] = { by_name: r.name, by_seat: r.by_seat };
      if (r.e === "leave" && r.why === "damage" && hits[r.id]) { r.by_name = hits[r.id].name; r.by_seat = hits[r.id].seat; }
      if (r.e === "lose" && r.why === "life" && lost[r.seat]) Object.assign(r, lost[r.seat]);
      out.push(r);
    }
    ev.push(...out);
    if (!began && q.pending?.kind !== "mulligan" && q.pending?.kind !== "bottomCards" && q.turn >= 1) { began = true; if (!ev.some((x) => x.e === "turn")) { const at = ev.length - out.length; ev.splice(at, 0, { e: "turn", n: q.turn, seat: q.activePlayer, extra: false, state: R.snapshot(q) }); } }
  };
  const act = (a: Any) => {
    clock = cpu();
    const p = s, start = { ...p, rec: [] as Any[] }; R.recStart(start, a);
    const q: Any = E.applyAction(start, a); play += cpu() - clock;
    s = q; pending.push([p, a, q]);
  };
  let pending: Any[] = [];
  const flush = () => { for (const [p, a, q] of pending) note(p, a, q); pending = []; };
  try {
    s = E.createGame(setup, seed, { mulligans: true });
    while (!s.over) {
      if (play > limit) { end = "time"; break; }
      const pid = E.waitingOn(s)!, kept = s;
      try {
        clock = cpu(); const acts = E.botActions(s, pid); play += cpu() - clock;
        for (const a of acts) { if (s.over || E.waitingOn(s) !== a.player) break; act(a); }
      } catch (e) {
        // the engine's own player chose something its rules refuse (its site would stop here): do nothing instead
        refused++; if (refused < 4) why += String((e as Error).message).slice(0, 90) + "; "; s = kept; pending = [];
        const k = s.pending?.kind;
        act(k === "declareAttackers" ? { type: "declareAttackers", player: pid, attacks: [] } : k === "declareBlockers" ? { type: "declareBlockers", player: pid, blocks: [] } : { type: "passPriority", player: pid });
        if (refused > 200) throw e;
      }
      flush(); n++;
    }
  } catch (e) { end = "crash"; why += "STOPPED: " + String((e as Error).stack).slice(0, 400); }
  ev.push({ e: "end", end, winner: s?.over ? s.winner : null, ...(end === "time" ? { reason: `${limit} CPU seconds used` } : end === "crash" ? { reason: why.replace(/^.*STOPPED: /s, "").split("\n")[0] } : s.winner === null ? { reason: "draw" } : {}), seconds: Math.round(play * 10) / 10, turns: s?.turn, decisions: n, refused, ...(why ? { note: why } : {}) });
  return { ev, line: { table: t.table, kind: t.kind, end, seconds: play, decisions: n, refused, casts, turns: s?.turn, winner: s?.over ? s.winner : null, life: s?.players.map((p: Any) => p.life), missing, all_seconds: cpu(), ...(why ? { why } : {}) } };
}
const only = ({ id, name, power, toughness }: Any) => ({ id, name, power, toughness });

const [file, dir, limit, setting, version, ...which] = process.argv.slice(2);
const v = JSON.parse(readFileSync(file!, "utf8"));
mkdirSync(dir!, { recursive: true });
for (const w of which) {
  const { ev, line } = record(v, Number(w), Number(limit), setting!, version!);
  writeFileSync(`${dir}/${line.table}.jsonl.gz`, gzipSync(ev.map((x: Any) => JSON.stringify(x)).join("\n") + "\n"));
  say(JSON.stringify(line));
}
