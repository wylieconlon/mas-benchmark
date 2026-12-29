// Test kit for Commander Clash (zenith505/commander_clash). Added file: nothing in the engine is changed.
//   tsx kit.ts positions.json rules [id]   |   positions.json ai SEEDS PART OF [id]   |   tables.json games PART OF SECONDS
import { readFileSync } from "node:fs";
import * as E from "../packages/engine/src";
import { abilitiesOf, defOf } from "../packages/engine/src/cards";
import { legalTargets } from "../packages/engine/src/effects/targeting";
import * as G from "../packages/engine/src/game";
import { characteristics, controllerOf, invalidateCharacteristics } from "../packages/engine/src/layers";
import { landFaces, castableFaces, asFace } from "../packages/engine/src/faces";

type Any = any;
const ROOT = new URL("../", import.meta.url).pathname;
const front = (n: string) => n.split(" // ")[0]!.toLowerCase();
const same = (a: string, b: string) => front(a) === front(b) || a.toLowerCase() === b.toLowerCase();
const cards: Any[] = JSON.parse(readFileSync(ROOT + "data/generated/cards.json", "utf8"));
E.registerMeldResults(cards);
const by = new Map<string, Any>();
for (const c of cards) { by.set(c.name.toLowerCase(), c); if (!by.has(front(c.name))) by.set(front(c.name), c); }
/** A plain token in a position ("Soldier", 1/1 white). */
const tokenDef = (n: string, t: Any) => { const tl = t.types.replace(/^(Creature|Artifact Creature) /, "Token $1 — "); return { oracleId: `kit-${n}-${JSON.stringify(t)}`, name: n, manaCost: "", cmc: 0, typeLine: tl, ...E.parseTypeLine(tl), oracleText: (t.keywords ?? []).join("\n"), colors: [...(t.colors ?? "")], colorIdentity: [...(t.colors ?? "")], keywords: t.keywords ?? [], power: String(t.power), toughness: String(t.toughness) }; };
const def = (n: string) => { const c = by.get(n.toLowerCase()) ?? by.get(front(n)); if (!c) throw new Error(`unknown card ${n}`); return c; };
const say = (t: string) => process.stdout.write(t + "\n");
const cpu = () => { const u = process.cpuUsage(); return (u.user + u.system) / 1e6; };
const STEPS = ["untap", "upkeep", "draw", "main1", "beginCombat", "declareAttackers", "declareBlockers", "firstStrikeDamage", "combatDamage", "endCombat", "main2", "end", "cleanup"];
const PLACE = [0, 1, 2, 3, 4, 5, 6, 7, 7, 8, 9, 10, 11];
const place = (s: Any) => PLACE[STEPS.indexOf(s.step)]!;
const NAMED: Any = { upkeep: 1, draw: 2, main1: 3, combat_begin: 4, attackers: 5, blockers: 6, damage: 7, main2: 9, end: 10 };
const name = (s: Any, id: string): string => { const o = s.objects[id]; if (!o) return ""; const c = o.zone === "battlefield" || o.zone === "stack" ? characteristics(s, o) : undefined; const n = (c as Any)?.name ?? s.cards[o.copyOf ?? o.cardId]?.name ?? ""; return o.isToken ? n.replace(/ Token$/, "") : n; };
const defName = (s: Any, id: string): string => s.cards[s.objects[id]?.cardId]?.name ?? "";
const ctl = (s: Any, id: string) => controllerOf(s, s.objects[id]);

function load(p: Any, seed: number) {
  const s: Any = G.blankGame(seed);
  s.turnOrder = p.players.map((_: Any, i: number) => i);
  const short: Record<string, string> = {}, cmd: Record<string, string>[] = [];
  p.players.forEach((q: Any, i: number) => {
    const [a, b] = q.commanders;
    const pl: Any = G.seatPlayer(s, { name: `P${i}`, commander: def(a), ...(b ? { secondCommander: def(b) } : {}), deck: [], isBot: true } as Any, i);
    cmd[i] = {}; q.commanders.forEach((c: string, k: number) => { cmd[i]![front(c)] = pl.command[k]; });
    pl.command = [];
  });
  p.players.forEach((q: Any, i: number) => {
    const pl = s.players[i];
    const make = (n: string, zone: string, owner = i) => {
      const k = cmd[owner]![front(n)];
      if (k && !s.objects[k].placed) { const o = s.objects[k]; o.placed = true; o.zone = zone; if (zone === "battlefield" && E.isRoom(def(n))) o.unlocked = []; return k; }
      return G.newObject(s, def(n), owner, zone as Any).id;
    };
    for (const z of ["command", "hand", "library", "graveyard", "exile"]) for (const n of q[z] ?? []) pl[z].push(make(n, z));
    for (const b of q.battlefield ?? []) {
      const id = b.token ? G.newObject(s, tokenDef(b.name, b.token) as Any, b.owner ?? i, "battlefield").id : make(b.name, "battlefield", b.owner ?? i), o = s.objects[id];
      if (b.token) o.isToken = true;
      if (!(q.battlefield as Any[]).some((x) => b.id !== undefined && x.attached_to === b.id)) o.controller = i; // held by an attached card's effect
      o.tapped = !!b.tapped; o.controlledSinceTurn = b.sick ? p.turn : -1;
      const pr = b.token ? undefined : def(b.name).loyalty ?? def(b.name).faces?.[0]?.loyalty; if (pr && /^\d+$/.test(pr)) o.counters.loyalty = Number(pr);
      for (const [k, v] of Object.entries(b.counters ?? {})) o.counters[k] = v as number;
      s.battlefield.push(id);
      if (b.id !== undefined) short[b.id] = id;
      if (b.attached_to !== undefined) o.wants = b.attached_to;
    }
    pl.life = q.life; if (q.poison) pl.poison = q.poison;
    pl.landsPlayedThisTurn = q.lands_played ?? 0;
    pl.turnsTaken = 5; pl.turnBegan = p.turn - 1;
  });
  for (const id of s.battlefield) { const o = s.objects[id]; if (o.wants !== undefined) { o.attachedTo = short[o.wants]; delete o.wants; } }
  p.players.forEach((q: Any, i: number) => {
    for (const [n, k] of Object.entries(q.commander_casts ?? {})) s.players[i].commanderCasts[cmd[i]![front(n)]!] = k;
    for (const h of q.commander_damage ?? []) s.players[i].commanderDamage[cmd[h.from]![front(h.card)]!] = h.damage;
  });
  for (const o of Object.values(s.objects) as Any[]) delete o.placed;
  s.turn = p.turn; s.activePlayer = p.active; s.priority = p.active; s.step = "main1";
  s.players[p.active].turnBegan = p.turn;
  s.lifeAsTurnBegan = s.players.map((x: Any) => x.life); s.handAsTurnBegan = s.players.map((x: Any) => x.hand.length);
  invalidateCharacteristics(s);
  return { s, short };
}

const COLOR: Any = { white: "W", blue: "U", black: "B", red: "R", green: "G" };
class Script {
  todo: Any[]; now: Any = {}; standing: string[]; targets: string[] = []; notes: string[] = []; used = new Map<string, number>(); played = new Set<string>();
  start: number; last: number; attacks: boolean; scripted: boolean; seen: Set<string>; made: string[] = [];
  constructor(public p: Any, public short: Record<string, string>, s: Any, public ai: boolean, public trace: boolean) {
    this.todo = [...(p.script ?? [])]; this.standing = p.choices ?? []; this.start = s.turn; this.scripted = this.todo.length > 0;
    this.last = Math.max(0, ...this.todo.map((t) => t.turn ?? 0)); this.attacks = this.todo.some((t) => t.do === "attack"); this.seen = new Set(s.battlefield);
  }
  note(t: string) { if (!this.notes.includes(t)) this.notes.push(t); }
  words(): string[] { return [...(this.now.choices ?? []), ...this.standing]; }
  says(t: string) { return this.words().some((w) => w.toLowerCase().includes(t.toLowerCase())); }
  how() { return (this.now.how ?? "").toLowerCase(); }
  due(s: Any, n: Any) { const late = n.turn ?? 0; const st = n.step ?? (late > 0 && !["attack", "block"].includes(n.do) ? "main1" : undefined); return s.turn === this.start + late && (st === undefined || NAMED[st] === place(s)); }
  begin(n: Any) { this.todo.splice(this.todo.indexOf(n), 1); this.now = n; this.used.clear(); if (n.card) this.played.add(front(n.card)); this.targets = [...(n.targets ?? [])]; }
  /** Options in the order the script's choices name them, choices not used yet first. */
  ranked(names: string[], max: number): number[] {
    const out: number[] = [];
    for (const c of this.words().slice().sort((a, b) => (this.used.get(a) ?? 0) - (this.used.get(b) ?? 0))) {
      const l = c.toLowerCase(), many = ["both", "three", "two", "seven"].some((x) => l.includes(x)), hit: [number, number][] = [];
      names.forEach((nm, i) => {
        const n = front(nm); let at = -1;
        if (n) { for (let k = l.indexOf(n); k >= 0; k = l.indexOf(n, k + 1)) if (k === 0 || !/[a-z]/.test(l[k - 1]!)) { at = k; break; } if (at < 0 && n.includes(",")) at = l.indexOf(n.split(",")[0]!); }
        if (at >= 0 && !out.includes(i) && (many || !hit.some((h) => h[0] === at))) hit.push([at, i]);
      });
      hit.sort((a, b) => a[0] - b[0] || a[1] - b[1]);
      const before = out.length;
      for (const [, i] of hit) if (out.length < max) out.push(i);
      if (out.length > before) { this.used.set(c, (this.used.get(c) ?? 0) + 1); if (!before) break; }
    }
    return out;
  }
  /** What a target in the script means: a player number, an object id or a stack id. */
  find(s: Any, w: string): Any {
    const me = this.now.seat ?? 0, k = w.indexOf(":"), a = w.slice(0, k), b = w.slice(k + 1);
    if (a === "seat") return { kind: "player", id: Number(b) };
    const field = (mine: boolean) => s.battlefield.find((o: string) => (!mine || ctl(s, o) === me) && same(name(s, o), b));
    let id: string | undefined;
    if (a === "name") id = field(true) ?? field(false);
    else if (a === "spell") { const it = [...s.stack].reverse().find((e: Any) => e.kind === "spell" && same(defName(s, e.objectId), b)); return it && [{ kind: "stack", id: it.id }, { kind: "spell", id: it.id }, { kind: "object", id: it.objectId }, { kind: "stack", id: it.objectId }]; }
    else if (a === "graveyard") { const j = b.indexOf(":"); id = s.players[Number(b.slice(0, j))].graveyard.find((o: string) => same(name(s, o), b.slice(j + 1))); }
    else id = this.short[w.replace(/^id:/, "")];
    return id && { kind: "object", id };
  }
  atCheck(s: Any) {
    const t = s.turn, p = place(s), quiet = !s.stack.length && !s.triggerQueue.length, later = t > this.start + this.last, c: string = this.p.check_at;
    if (c.startsWith("turn:")) { const [, a, b] = c.split(":"); const at = this.start + Number(a), st = b ? NAMED[b] : 3; return t > at || (t === at && p >= st && quiet); }
    if (c === "after_script") return later || (!this.todo.length && quiet && t === this.start + this.last && (!this.attacks || p > 8));
    if (c === "end_of_turn") return later || (quiet && p === 10);
    if (c === "next_turn") return t > this.start && ((quiet && p >= 1) || p > 1);
    if (c === "next_main") return t > this.start && quiet && p === 3;
    const seat = Number(c.split(":")[1]); return (later && quiet && s.activePlayer === seat && p === 10) || t > this.start + 5;
  }
  look(s: Any) {
    for (const id of s.battlefield) if (!this.seen.has(id)) { this.seen.add(id); if (s.objects[id].isToken) this.made.push(`${ctl(s, id)}:${name(s, id)}`); }
    for (;;) { const n = this.todo[0]; if (n?.do === "block" && (s.turn > this.start + (n.turn ?? 0) || (s.turn === this.start + (n.turn ?? 0) && place(s) >= 7))) this.begin(n); else break; }
  }
  asked(source: string, text: string): boolean {
    const l = text.toLowerCase();
    if (/unless (that player|its controller|they) pays?/.test(l)) return true;
    const k = `pay for ${front(source)}:`, x = this.words().map((w) => w.toLowerCase()).find((w) => source && w.includes(k));
    if (x && /pay|unless/.test(l)) return x.includes(": yes");
    if (l.includes("command zone")) return !this.says("keep it in hand");
    const pay = l.replace("without paying", "for free").includes("pay") || l.includes("unless");
    if (this.says("never")) return false;
    if (pay) return this.says(": yes") && !(this.says("pay") && this.says(": no"));
    return this.says(": yes") || !(this.says(": no") && !this.says("pay"));
  }
  /** Targets for these specs from the script; null for a slot that can't be filled. */
  aim(s: Any, pid: number, specs: Any[], from: string | undefined, want = [...this.targets]): Any[] | null {
    const out: Any[] = [];
    for (const spec of specs.flatMap((x) => (x.many ? Array(Math.max(1, Math.min(want.length, 20))).fill({ ...x, many: undefined, optional: true }) : [x]))) {
      const legal: Any[] = legalTargets(s, spec, pid, undefined, undefined, from).filter((t: Any) => !out.some((o) => o.kind === t.kind && o.id === t.id));
      let got: Any;
      for (const w of want) { const f = this.find(s, w); for (const x of Array.isArray(f) ? f : f ? [f] : []) { got = legal.find((t) => t.kind === x.kind && t.id === x.id) ?? legal.find((t) => t.id === x.id); if (got) break; } if (got) { want.splice(want.indexOf(w), 1); break; } }
      if (!got) { const r = this.ranked(legal.map((t) => (t.kind === "player" ? "" : name(s, t.id) || defName(s, s.stack.find((e: Any) => e.id === t.id)?.objectId))), 1); if (r.length) got = legal[r[0]!]; }
      if (!got) got = legal.find((t) => t.kind === "player" && ["at", "to", "targets"].some((w) => this.says(`${w} seat ${t.id}`)));
      if (!got && !(this.now.targets?.length)) got = legal[0];
      if (!got && spec.optional) got = { kind: "none" };
      if (!got && this.now.targets?.length && out.length >= this.now.targets.length) got = { kind: "none" };
      if (!got) got = legal[0];
      if (!got) return null;
      out.push(got);
    }
    return out;
  }
  modes(s: Any, m: Any): number[][] {
    if (!m) return [undefined as Any];
    const how = this.how(), text = m.modes.map((x: Any) => x.text.toLowerCase());
    const n = m.modes.length;
    if (how.includes("both")) return [[...Array(n).keys()].slice(0, 2)];
    const words = [...(this.now.choices ?? []), how, this.now.about ?? ""].join(" ").toLowerCase().split(/[^a-z0-9+\-/]+/).filter((w) => w.length > 3);
    const sc = text.map((t: string, i: number) => ({ i, v: words.filter((w) => t.includes(w)).length })).sort((a: Any, b: Any) => b.v - a.v || a.i - b.i);
    const out: number[][] = [];
    const k = Math.max(1, m.min ?? 1);
    if (k === 1) for (const x of sc) out.push([x.i]); else out.push(sc.slice(0, k).map((x: Any) => x.i).sort(), [...Array(k).keys()]);
    return out;
  }
  /** Fill in what a list of extra costs is paid with: the cards the script names, else the first that fit. */
  fill(s: Any, pid: number, self: string, costs: Any[], targets: Any[], base: Any, test: (c: Any) => boolean): Any | null {
    const out = { ...base }, taken = new Set([self, ...targets.filter((t) => t.kind === "object" || t.kind === "player").map((t) => t.id)]);
    const KEY: Any = { sacrifice: "sacrifice", discard: "discard", exileFromGraveyard: "exileCards", exileFromHand: "exileFromHand", tap: "tap", returnToHand: "returnToHand", reveal: "reveal" };
    const pl = s.players[pid], mine = s.battlefield.filter((o: string) => ctl(s, o) === pid);
    const pool: Any = { sacrifice: mine, tap: mine.filter((o: string) => !s.objects[o].tapped), returnToHand: mine, discard: pl.hand, exileFromHand: pl.hand, reveal: [...pl.hand, ...mine], exileFromGraveyard: pl.graveyard };
    const need = costs.filter((c) => KEY[c.kind] && !c.top && !c.random && c.n);
    const go = (i: number, acc: Any): Any => {
      if (i === need.length) return test(acc) ? acc : null;
      const c = need[i], all: string[] = pool[c.kind].filter((o: string) => !taken.has(o) || (c.kind === "sacrifice" && !c.other && o === self));
      const r = this.ranked(all.map((o) => name(s, o)), c.n), order = [...r.map((k) => all[k]!), ...all.filter((_, k) => !r.includes(k))];
      const tries: string[][] = c.n === 1 ? order.map((o) => [o]) : [];
      if (c.n > 1) { tries.push(order.slice(0, c.n)); for (const nm of new Set(order.map((o) => name(s, o)))) { const g = order.filter((o) => name(s, o) === nm); if (g.length >= c.n) tries.push(g.slice(0, c.n)); } for (const ty of ["Creature", "Land", "Artifact"]) { const g = order.filter((o) => (characteristics(s, s.objects[o]) as Any).types?.includes(ty)); if (g.length >= c.n) tries.push(g.slice(0, c.n)); } }
      for (const t of tries.slice(0, 40)) { if (t.length < c.n) continue; const got = go(i + 1, { ...acc, [KEY[c.kind]]: [...(acc[KEY[c.kind]] ?? []), ...t] }); if (got) return got; }
      return null;
    };
    return go(0, out);
  }
  cast(s: Any, pid: number, id: string, n: Any): Any[] | null {
    const o = s.objects[id], how = this.how(), d = s.cards[o.cardId], key = how.split(/[, ]/)[0]!;
    const back = !same(d.name, n.card) || key === "adventure";
    const faces: Any[] = castableFaces(s, o).filter((f) => { const nm = d.faces?.[f]?.name; return key === "adventure" ? f === 1 : !!nm && same(nm, n.card) && (f > 0 || d.layout === "split"); });
    const alts = G.altCostsFor(s, pid, o).map((a) => a.kind) as Any[], own = ((E.compileCard(d) as Any).altCosts ?? []).map((a: Any) => a.kind);
    const ways: Any[] = o.zone === "graveyard" ? (G as Any).graveyardWays(s, o, pid).map((w: Any) => w.kind) : [undefined];
    if (o.zone === "graveyard" && !ways.length) ways.push(undefined);
    const all = [...new Set([...alts, ...own])];
    const special = ["evoke", "overload", "bestow", "alternative", "without", "exile"].includes(key) || (key === "face") || o.zone === "library";
    const altList: Any[] = special ? [...all, undefined] : key === "" || ["kicked", "delve", "convoke", "both", "adventure", "flashback", "escape", "indestructible"].includes(key) ? [undefined, ...(o.zone === "hand" || o.zone === "command" ? [] : all)] : [undefined, ...all];
    const kicks: Any[] = how.includes("kicked twice") ? [[0, 0], [0, 1]] : how.includes("kick") ? [[0]] : [undefined];
    const x = n.x as number | undefined;
    const why: string[] = [];
    for (const face of faces.length ? faces : [undefined]) for (const via of ways) for (const alt of altList) for (const k of kicks) for (const faceDown of key === "face" ? [true] : [undefined]) {
      const base: Any = { ...(face !== undefined ? { face } : {}), ...(via ? { via } : {}), ...(alt ? { alt } : {}), ...(k ? { kicks: k } : {}), ...(faceDown ? { faceDown } : {}) };
      const modal = faceDown ? undefined : face !== undefined ? (E.compileCard(faceDef(s, o, face)) as Any).spell?.modal : G.spellModes(s, id);
      for (const modes of this.modes(s, modal)) {
        const specs = faceDown ? [] : (G.spellTargets as Any)(s, id, modes, alt, { face, kicks: k, x, via });
        const targets = this.aim(s, pid, specs, id);
        if (!targets) { why.push("no targets"); continue; }
        if (targets.length && specs[0]?.divided) targets.forEach((t, i) => { t.amount ??= i ? 1 : 1; });
        for (const costOr of (E.compileCard(d) as Any).costOr ? [0, 1] : [undefined]) {
          const b2 = { ...base, ...(costOr !== undefined ? { costOr } : {}) };
          const costs = (G as Any).castExtraCosts(face !== undefined ? faceDef(s, o, face) : d, { ...b2, objectId: id, ...(modes ? { modes } : {}) }, x ?? 0, s, pid);
          const delve = /delve/.test(how) || this.says("exile seven") ? s.players[pid].graveyard.slice(0, 7) : undefined;
          const tryIt = (c: Any) => { for (const q of delve ? [{ ...c, delve }] : [c]) { const pl = E.planCast(s, pid, id, targets, modes, "auto", x, q); if (pl) { plan = pl; return true; } why.push(G.castProblem(s, pid, id, targets, modes, undefined, undefined, x, q) ?? "no plan"); } return false; };
          let plan: Any[] | null = null;
          if (this.fill(s, pid, id, costs, targets, b2, tryIt)) return plan;
        }
      }
    }
    if (back && !faces.length) why.push("face not found");
    this.why = [...new Set(why)].slice(0, 4).join("; ");
    return null;
  }
  why = "";
  /** Only payable with mana made first (the engine's own payer won't use a source that makes several): tap everything, then cast from the pool. */
  floating(s: Any, pid: number, id: string, n: Any): Any[] | null {
    const why = this.why, taps: Any[] = []; let q = s;
    // A source whose amount is counted (Everflowing Chalice) is an ordinary ability to the engine, marked as making mana.
    const counted = (): Any => { for (const b of q.battlefield as string[]) if (ctl(q, b) === pid && b !== id) { const i = ((abilitiesOf(q, q.objects[b]) as Any).activated ?? []).findIndex((x: Any) => x.mana && x.tap && !x.manaCost && !x.sacrificeSelf); if (i >= 0 && !q.objects[b].tapped) return { type: "activateAbility", player: pid, objectId: b, index: i, targets: [] }; } };
    for (let i = 0; i < 30; i++) { const a: Any = G.legalActions(q, pid).find((x: Any) => x.type === "activateMana") ?? counted(); if (!a) break; try { q = E.applyAction(q, a); taps.push(a); } catch { break; } if (q.pending) break; const p = this.cast(q, pid, id, n); if (p) return [...taps, ...p]; }
    this.why = why; return null;
  }
  activate(s: Any, pid: number, id: string, n: Any): Any[] | null {
    const o = s.objects[id], ab = (n.ability ?? "").replace("\u2212", "-").toLowerCase();
    const list: Any[] = (abilitiesOf(s, o) as Any).activated ?? [];
    const score = (t: string) => { t = t.replace(/\u2212/g, "-").toLowerCase(); if (!ab) return 0; let v = t.startsWith(ab) ? 120 : t.includes(ab) ? 100 : 0; for (const w of ab.split(/[^a-z0-9]+/)) if (w.length > 3 && t.includes(w)) v += 6; const c = ab.indexOf(":"); if (c > 0 && c < 5 && t.startsWith(ab.slice(0, c + 1))) v += 60; return v; };
    const order = list.map((a, i) => ({ a, i, v: score(a.text ?? a.body?.text ?? "") - (a.mana ? 5 : 0) })).sort((x, y) => y.v - x.v || x.i - y.i);
    const mana = E.manaAbilitiesOn(s, o).map((a: Any, i: number) => ({ a, i, v: score(a.text ?? "") }));
    if (order.length > 1) this.note(`${order.length} abilities of ${n.card}, took ${order[0]!.a.text}`);
    if (ab.startsWith("suspend")) { const pl = E.planSuspend(s, pid, id, n.x); if (pl) return pl as Any; }
    const why: string[] = [];
    const want = Object.keys(COLOR).find((c) => this.says(c));
    const manaTry = () => { for (const m of mana.sort((x, y) => y.v - x.v)) { const opts = E.manaOptions(s, o).filter((x: Any) => x.ability === m.i); const pick: Any = opts.find((x: Any) => x.mana === COLOR[want ?? ""]) ?? opts[0]; if (pick) { const pl = (E as Any).planManaAbility(s, pid, id, m.i, pick.mana, undefined, pick.extra, pick.combo, pick.instead); if (pl) return pl; } } return null; };
    if (mana.length && (!order.length || Math.max(...mana.map((m) => m.v)) > order[0]!.v)) { const m = manaTry(); if (m) return m; }
    for (const { a, i, v } of order) {
      if (order[0]!.v > 20 && v < order[0]!.v - 40) break;
      for (const modes of this.modes(s, a.body?.modal)) {
        const specs = modes ? (E as Any).withModes(a.body, modes).targets : a.body.targets;
        const targets = this.aim(s, pid, specs, id);
        if (!targets) { why.push("no targets"); continue; }
        let plan: Any[] | null = null;
        const x = n.x as number | undefined, costs = (G as Any).activatedCosts(a, x, o, s, pid);
        const st = a.station ? [s.battlefield.filter((o2: string) => o2 !== id && ctl(s, o2) === pid && !s.objects[o2].tapped && (characteristics(s, s.objects[o2]) as Any).types.includes("Creature"))].map((l: string[]) => { const k = this.ranked(l.map((o2) => name(s, o2)), 1); return [l[k[0] ?? 0]!]; })[0] : undefined;
        const crew = st ?? (a.crew !== undefined ? E.autoCrew(s, pid, id, a.crew, a.saddle, false) ?? undefined : undefined);
        if (this.fill(s, pid, id, costs, targets, {}, (c) => { const pl = E.planActivate(s, pid, id, i, targets, modes, crew, x, Object.keys(c).length ? c : undefined); if (pl) { plan = pl; return true; } why.push(G.abilityProblem(s, pid, id, i, targets, modes, crew, x, c) ?? "no plan"); return false; })) return plan;
      }
    }
    const m = manaTry(); if (m) return m;
    this.why = [...new Set(why)].slice(0, 4).join("; ") || `no such ability (${list.length})`;
    return null;
  }
  act(s: Any, pid: number): Any[] | null {
    for (;;) {
      const n = this.todo[0]; if (!n) return null;
      const top = s.stack[s.stack.length - 1], w: string | undefined = n.in_response_to;
      const topName = top && (top.kind === "spell" ? defName(s, top.objectId) : top.sourceId ? name(s, top.sourceId) || defName(s, top.sourceId) : "") || (top?.sourceCardId ? s.cards[top.sourceCardId]?.name : "");
      const timely = w ? !!top && same(topName, w.replace(/^trigger:/, "")) && w.startsWith("trigger:") === (top.kind !== "spell") : !s.stack.length && !s.triggerQueue.length;
      if (n.seat !== pid || !timely || !this.due(s, n) || ["attack", "block"].includes(n.do)) return null;
      const prev = this.now, pt = this.targets; this.now = n; this.targets = [...(n.targets ?? [])];
      const pl = s.players[pid], from: string | undefined = n.from;
      const called = (id: string) => same(name(s, id), n.card) || same(defName(s, id), n.card) || (s.cards[s.objects[id].cardId].faces ?? []).some((f: Any) => same(f.name, n.card));
      const zone: string[] = from ? (from === "library" ? pl.library.slice(0, 1) : from === "exile" ? s.players.flatMap((q: Any) => q.exile) : from === "graveyard" ? s.players.flatMap((q: Any) => q.graveyard) : pl[from]) : n.do === "turn_up" ? s.battlefield.filter((o: string) => ctl(s, o) === pid) : n.do === "activate" ? [...s.battlefield.filter((o: string) => ctl(s, o) === pid), ...pl.hand, ...pl.graveyard, ...pl.command, ...s.battlefield] : [...pl.hand, ...pl.command, ...pl.exile, ...s.players.flatMap((q: Any) => q.exile), ...pl.graveyard, ...pl.library.slice(0, 1)];
      this.why = "no such card";
      let plan: Any[] | null = null;
      for (const id of zone.filter(called)) {
        if (n.do === "cast") plan = this.cast(s, pid, id, n) ?? this.floating(s, pid, id, n);
        else if (n.do === "activate") plan = this.activate(s, pid, id, n);
        else if (n.do === "turn_up") plan = E.planTurnFaceUp(s, pid, id) as Any;
        else if (n.do === "play_land") {
          const f = landFaces(s, s.objects[id]).find((k) => same(s.cards[s.objects[id].cardId].faces[k].name, n.card));
          const a: Any = { type: "playLand", player: pid, objectId: id, ...(f ? { face: f } : {}), ...(this.says(": yes") ? { untapped: true } : {}) };
          try { E.applyAction(s, a); plan = [a]; } catch (e) { try { const b = { ...a }; delete b.untapped; E.applyAction(s, b); plan = [b]; } catch (e2) { this.why = String((e2 as Error).message); } }
        }
        if (plan) break;
      }
      if (plan) {
        // an action the engine refuses after all counts as not possible
        try { let q = s; for (const a of plan) q = E.applyAction(q, a); } catch (e) { this.why = String((e as Error).message); plan = null; }
      }
      if (plan) { if (this.trace) say(`  [t${s.turn} ${s.step}] seat ${pid} ${n.do} ${n.card} ${JSON.stringify(plan[plan.length - 1])}`); this.begin(n); return plan; }
      if (n.refused) { this.todo.shift(); this.now = prev; this.targets = pt; if (this.trace) say(`  refused as it should be: ${n.card}: ${this.why}`); continue; }
      this.note(`not possible: ${n.do} ${n.card}: ${this.why}`); this.now = prev; this.targets = pt; return null;
    }
  }
  attack(s: Any, pid: number): Any {
    const n = this.todo[0];
    const none = { type: "declareAttackers", player: pid, attacks: [] };
    if (!n || n.do !== "attack" || n.seat !== pid || !this.due(s, n)) return none;
    this.begin(n); const out: Any[] = [];
    for (const a of n.attackers) {
      const d = this.find(s, a.defender);
      const id = a.id.startsWith("name:") ? s.battlefield.find((o: string) => ctl(s, o) === pid && same(name(s, o), a.id.slice(5)) && !s.objects[o].tapped && !out.some((x) => x.attacker === o)) : this.short[a.id];
      const at = d.kind === "player" ? { attacker: id, defender: d.id } : { attacker: id, defender: ctl(s, d.id), planeswalker: d.id };
      const bad = id ? G.attackDeclarationProblem(s, pid, [...out, at]) : "no such creature";
      if (bad) this.note(`no attack with ${a.id}: ${bad}`); else out.push(at);
    }
    // an attack that costs mana: make it first
    const cost = out.length ? G.attackCost(s, out) : ""; if (cost) { const m = E.planMana(s, pid, E.parseManaCost(cost)); if (m) return [...m, { ...none, attacks: out }]; }
    return { ...none, attacks: out };
  }
  block(s: Any, pid: number): Any {
    const n = this.todo.find((t) => t.do === "block" && t.seat === pid && this.due(s, t)); const out: Any[] = [];
    if (n) {
      this.begin(n);
      for (const b of n.blocks) {
        const w = this.find(s, b.blocker)?.id, a = this.find(s, b.attacker)?.id;
        try { E.applyAction(s, { type: "declareBlockers", player: pid, blocks: [...out, { blocker: w, attacker: a }] }); out.push({ blocker: w, attacker: a }); } catch (e) { if (!n.refused) this.note(`no block: ${(e as Error).message}`); }
      }
    }
    return { type: "declareBlockers", player: pid, blocks: out };
  }
  /** The script's answer to a question that isn't "what do you do now"; the engine's own player answers what it says nothing about. */
  answer(s: Any, pid: number): Any[] {
    const q = s.pending, me = { player: pid }, usual = () => E.botActions(s, pid);
    const names = (ids: string[]) => ids.map((o) => name(s, o));
    const one = (a: Any) => [{ ...a, ...me }];
    switch (q.kind) {
      case "declareAttackers": return [this.attack(s, pid)].flat();
      case "declareBlockers": return [this.block(s, pid)];
      case "chooseMay": return one({ type: "chooseMay", yes: q.repeat ? this.says(": yes") : this.asked(q.source ?? "", `${q.prompt} ${q.pay ? "pay" : ""}`) });
      case "payUnless": return one({ type: "payUnless", pay: this.asked(q.source ?? "", "pay") });
      case "chooseTargets": { const t = this.aim(s, pid, q.specs, q.sourceId); return t ? one({ type: "chooseTargets", targets: t }) : usual(); }
      case "chooseModes": { const m = this.modes(s, { modes: q.modes.map((t: string) => ({ text: t })), min: q.min }).find((x) => x.every((i) => q.legal[i])); return m ? one({ type: "chooseModes", modes: m }) : usual(); }
      case "searchLibrary": {
        const nm = names(q.cards); let r = this.ranked(nm, q.max);
        if (!r.length && !this.says(": no")) { const nx = nm.findIndex((x) => this.todo.some((t) => t.card && same(t.card, x))); if (nx >= 0) r = [nx]; }
        if (!r.length) return usual();
        for (let i = 0; i < nm.length && r.length < q.min; i++) if (!r.includes(i)) r.push(i);
        return one({ type: "searchLibrary", found: r.map((i) => q.cards[i]) });
      }
      case "pickPermanents": { const r = this.ranked(names(q.options), q.count); if (!r.length && this.says("original")) return one({ type: "pickPermanents", ids: [q.options.slice().sort((a: string, b: string) => Number(a.replace(/\D/g, "")) - Number(b.replace(/\D/g, "")))[0]] }); if (!r.length) return usual(); for (let i = 0; i < q.options.length && r.length < q.count; i++) if (!r.includes(i)) r.push(i); return one({ type: "pickPermanents", ids: r.map((i) => q.options[i]) }); }
      case "discard": { const h = s.players[pid].hand, r = this.ranked(names(h), q.count); return r.length === q.count ? one({ type: "discard", objectIds: r.map((i) => h[i]) }) : usual(); }
      case "handToTop": { const h = q.discarding ?? s.players[pid].hand, r = this.ranked(names(h), q.count); return r.length === q.count ? one({ type: "handToTop", objectIds: r.map((i) => h[i]) }) : usual(); }
      case "chooseOption": { const l = (q.labels ?? q.options) as string[]; const r = this.ranked(l.map((x, i) => (s.objects[q.options[i]] ? name(s, q.options[i]) : x)), 1); return r.length ? one({ type: "chooseOption", choice: q.options[r[0]!] }) : usual(); }
      case "arrangeTop": {
        const nm = names(q.cards); const away: string[] = [], top: string[] = [];
        q.cards.forEach((c: string, i: number) => { const w = this.words().find((x) => x.toLowerCase().includes(front(nm[i]!))); if (w && /bottom|graveyard/i.test(w)) away.push(c); else top.push(c); });
        if (!this.words().some((x) => nm.some((m) => x.toLowerCase().includes(front(m))))) return q.how === "scry" || q.how === "surveil" ? one({ type: "arrangeTop", top: q.cards, away: [] }) : usual();
        const r = this.ranked(top.map((c) => name(s, c)), top.length); return one({ type: "arrangeTop", top: [...r.map((i) => top[i]), ...top.filter((_, i) => !r.includes(i))], away });
      }
      case "castFree": {
        const o = s.objects[q.objectId]; const no = this.words().some((w) => w.toLowerCase().includes(front(defName(s, q.objectId))) && /: no/.test(w));
        if (no) return one({ type: "chooseMay", yes: false });
        const c = this.freeCast(s, pid, o); return c ?? usual();
      }
      case "copyTargets": case "newTargets": {
        const w = this.words().find((x) => /new target/i.test(x));
        if (!w) return one({ type: q.kind });
        const t = this.aim(s, pid, q.specs, undefined, []); return t ? one({ type: q.kind, targets: t }) : usual();
      }
      case "divideDamage": case "distribute": { const w = this.words().map((x) => /(\d+) damage/.exec(x)).find(Boolean); if (!w && q.options.length === 1) return one({ type: q.kind, parts: { [q.options[0]]: q.total } }); return usual(); }
    }
    return usual();
  }
  freeCast(s: Any, pid: number, o: Any): Any[] | null {
    const modal = G.spellModes(s, o.id);
    for (const modes of this.modes(s, modal)) {
      const targets = this.aim(s, pid, (G.spellTargets as Any)(s, o.id, modes), o.id); if (!targets) continue;
      const a: Any = { type: "castSpell", player: pid, objectId: o.id, targets, ...(modes ? { modes } : {}) };
      try { E.applyAction(s, a); return [a]; } catch { /* next */ }
    }
    return null;
  }
}
const faceDef = (s: Any, o: Any, f: number) => asFace(s, o, f, () => defOf(s, o));

function castable(s: Any, pid: number): string[] {
  const out = new Set<string>(); const pl = s.players[pid];
  if (s.over || pl.lost || E.waitingOn(s) !== pid || s.pending) return [];
  const sc = new Script({ script: [], choices: [] }, {}, s, false, false);
  for (const id of [...pl.hand, ...pl.command, ...pl.graveyard, ...pl.exile, ...pl.library.slice(0, 1)]) {
    const d = s.cards[s.objects[id].cardId]; if (d.types?.includes("Land") && !d.faces) continue;
    sc.now = { seat: pid, card: d.name, do: "cast" };
    try { if (sc.cast(s, pid, id, sc.now)) out.add(d.name.split(" // ")[0]); } catch { /* can't */ }
  }
  return [...out].sort();
}
function board(s: Any, id: string, seed: number, seconds: number) {
  const list = (v: string[]) => v.map((o) => defName(s, o));
  const K: Any = { "+1/+1": "P1P1", "-1/-1": "M1M1" };
  const seats = s.players.map((p: Any) => ({
    in_game: s.over && s.winner !== null ? s.winner === p.id : !p.lost, life: p.life, castable: castable(s, p.id), hand: list(p.hand), library: list(p.library), graveyard: list(p.graveyard), exile: list(p.exile), command: list(p.command.filter((c: string) => s.objects[c].isCommander)),
    battlefield: s.battlefield.filter((o: string) => ctl(s, o) === p.id).map((o: string) => {
      const x = s.objects[o], c: Any = characteristics(s, x), cr = c.types.includes("Creature");
      return { name: x.faceDown ? "" : name(s, o), counters: `[${Object.entries(x.counters).filter((k) => (k[1] as number) > 0).map(([k, v]) => `${K[k] ?? k.toUpperCase()} x ${v}`).join(", ")}]`, token: x.isToken, tapped: x.tapped, creature: cr, power: cr ? E.power(s, x) : 0, toughness: cr ? E.toughness(s, x) : 0 };
    }),
  }));
  return { id, seed, active: s.activePlayer, seconds, seats };
}

function run(p: Any, seed: number, ai: boolean, trace: boolean) {
  let { s, short } = load(p, seed) as Any;
  if (p.kind === "hand") {
    s.mulligans = { taken: {}, kept: [], toDeclare: [0, 1, 2, 3], going: [] };
    s.pending = { kind: "mulligan", player: 0, taken: 0, bottomIfKept: 0, canMulligan: true };
    const x: Any = E.botActions(s, 0)[0]; say(`HAND\t${p.id}\t${seed}\t${x.keep ? "keep" : "mulligan"}`); return;
  }
  const sc = new Script(p, short, s, ai, trace), t0 = cpu();
  for (let n = 0; !s.over; n++) {
    sc.look(s);
    if (!s.pending && sc.atCheck(s)) break;
    if (n > 20000 || cpu() - t0 > 60) { sc.note("no end"); break; }
    const pid = E.waitingOn(s)!, q = s.pending, src = q ? front(String(q.source ?? (q.sourceId ? name(s, q.sourceId) : ""))) : "";
    const own = ai && (!sc.scripted || pid === 0 || (q && !["declareAttackers"].includes(q.kind) && !(src && sc.played.has(src))));
    const acts: Any[] = own ? E.botActions(s, pid) : q ? sc.answer(s, pid) : sc.act(s, pid) ?? [{ type: "passPriority", player: pid }];
    if (trace && (q || acts.some((a) => a.type !== "passPriority"))) say(`  t${s.turn} ${s.step} seat ${pid} ${own ? "AI " : ""}${q ? `${q.kind} [${q.source ?? ""}] ${JSON.stringify(q).slice(0, 260)} -> ` : ""}${JSON.stringify(acts).slice(0, 400)}`);
    try { for (const a of acts) { if (s.over || E.waitingOn(s) !== a.player) break; s = E.applyAction(s, a); } } catch (e) {
      sc.note(`answer refused: ${(e as Error).message} for ${q?.kind ?? "priority"} ${JSON.stringify(acts).slice(0, 200)}`);
      const b = q?.kind === "declareAttackers" && (acts[0].attacks ?? []).length ? [{ type: "declareAttackers", player: pid, attacks: [] } as Any] : q ? E.botActions(s, pid) : [{ type: "passPriority", player: pid } as Any];
      for (const a of b) s = E.applyAction(s, a);
    }
  }
  const secs = cpu() - t0;
  for (const n of sc.todo) sc.note(`not played: ${n.do} ${n.card ?? ""}`);
  say(`TOKENS\t${p.id}\t${seed}\t${sc.made.join(",")}`);
  say(`BOARD\t${JSON.stringify(board(s, p.id, seed, secs))}`);
  for (const n of sc.notes) say(`NOTE\t${p.id}\t${seed}\t${n}`);
}

function games(v: Any, part: number, of: number, limit: number) {
  v.tables.forEach((t: Any, i: number) => {
    if (i % of !== part) return;
    const missing: string[] = [];
    const setup = t.seats.map((d: string) => {
      const k = v.decks[d], deck: Any[] = [];
      for (const [n, c] of k.cards) { if (k.commanders.some((x: string) => x === n)) continue; try { const x = def(n); for (let j = 0; j < c; j++) deck.push(x); } catch { missing.push(n); } }
      const cs = k.commanders.map(def), pick = (c: Any) => ((E.compileCard(c) as Any).pregameColorIsColor ? "W" : undefined);
      return { name: d, commander: cs[0], ...(pick(cs[0]) ? { commanderColor: pick(cs[0]) } : {}), ...(cs[1] ? { secondCommander: cs[1] } : {}), deck, isBot: true };
    });
    const t0 = cpu(); let casts = 0, n = 0, refused = 0, end = "finished", s: Any, why = "";
    try {
      s = E.createGame(setup, 1000 + (t.index ?? i), { mulligans: true });
      while (!s.over) {
        if (cpu() - t0 > limit) { end = "time"; break; }
        const pid = E.waitingOn(s)!, kept = s;
        try { for (const a of E.botActions(s, pid)) { if (s.over || E.waitingOn(s) !== a.player) break; s = E.applyAction(s, a); if (a.type === "castSpell") casts++; } }
        catch (e) {
          // the engine's own player chose something its rules refuse (its site would stop here): do nothing instead
          refused++; if (refused < 4) why += String((e as Error).message).slice(0, 90) + "; "; s = kept;
          const k = s.pending?.kind; s = E.applyAction(s, k === "declareAttackers" ? { type: "declareAttackers", player: pid, attacks: [] } : k === "declareBlockers" ? { type: "declareBlockers", player: pid, blocks: [] } : { type: "passPriority", player: pid });
          if (refused > 200) throw e;
        }
        n++;
      }
    } catch (e) { end = "error"; why += "STOPPED: " + String((e as Error).message).slice(0, 160); }
    say(JSON.stringify({ table: t.table, kind: t.kind, end, seconds: cpu() - t0, decisions: n, refused, casts, turns: s?.turn, winner: s?.over ? s.winner : null, life: s?.players.map((p: Any) => p.life), missing, ...(why ? { why } : {}) }));
  });
}

/** Does the player use cards it can't see? Ask it twice: once as things are, once with the cards in the other hands and all libraries dealt again. */
function hidden(v: Any, table: number, max: number) {
  const setup = v.tables[table].seats.map((d: string) => { const k = v.decks[d], deck: Any[] = []; for (const [n, c] of k.cards) if (!k.commanders.includes(n)) try { const x = def(n); for (let j = 0; j < c; j++) deck.push(x); } catch { /* unknown */ } const cs = k.commanders.map(def); return { name: d, commander: cs[0], ...(cs[1] ? { secondCommander: cs[1] } : {}), deck, isBot: true }; });
  let s: Any = E.createGame(setup, 77, { mulligans: true }), n = 0, diff = 0, r = 12345; const kinds: Any = {};
  const rnd = (k: number) => { r = (r * 1103515245 + 12345) & 0x7fffffff; return r % k; };
  while (!s.over && n < max) {
    const pid = E.waitingOn(s)!, a = E.botActions(s, pid), q: Any = E.cloneState(s);
    for (const p of q.players) { const ids = p.id === pid ? p.library : [...p.hand, ...p.library]; for (let i = ids.length - 1; i > 0; i--) { const j = rnd(i + 1), x = q.objects[ids[i]], y = q.objects[ids[j]]; [x.cardId, y.cardId] = [y.cardId, x.cardId]; } }
    invalidateCharacteristics(q);
    // questions that show cards of a library or a hand are left out
    const shown = s.pending && JSON.stringify(s.pending).includes('"o') && /searchLibrary|arrangeTop|drawLook|castFree|chooseOption|chooseMay/.test(s.pending.kind);
    if (!shown) { n++; let b: Any; try { b = E.botActions(q, pid); } catch (e) { b = String(e); } if (JSON.stringify(a) !== JSON.stringify(b)) { diff++; const k = s.pending?.kind ?? "priority"; kinds[k] = (kinds[k] ?? 0) + 1; if (diff < 6) say(`t${s.turn} ${s.step} ${k} ${JSON.stringify(a).slice(0, 220)} | ${JSON.stringify(b).slice(0, 220)}`); } }
    try { for (const x of a) { if (s.over || E.waitingOn(s) !== x.player) break; s = E.applyAction(s, x); } } catch { s = E.applyAction(s, { type: "passPriority", player: pid }); }
  }
  say(`HIDDEN table ${table}: ${n} decisions, ${diff} change when hidden cards are dealt again ${JSON.stringify(kinds)}`);
}

const [file, mode, ...a] = process.argv.slice(2);
const v = JSON.parse(readFileSync(file!, "utf8"));
if (mode === "games") games(v, Number(a[0]), Number(a[1]), Number(a[2]));
else if (mode === "hidden") hidden(v, Number(a[0]), Number(a[1]));
else {
  const ai = mode === "ai", seeds = ai ? Number(a[0]) : 1, part = ai ? Number(a[1]) : 0, of = ai ? Number(a[2]) : 1, only = ai ? a[3] : a[0];
  (v as Any[]).forEach((p, k) => {
    if (k % of !== part || (only && p.id !== only)) return;
    for (let seed = 1; seed <= seeds; seed++) try { run(p, seed, ai, !!only); } catch (e) { say(`ERROR\t${p.id}\t${(e as Error).message}`); if (only) say((e as Error).stack ?? ""); }
  });
}
