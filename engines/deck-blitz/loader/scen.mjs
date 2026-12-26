// Loads the benchmark's prepared positions into Deck Blitz, follows their scripts and prints the board.
//   node scen.mjs ENGINE_DIR positions.json rules PART OF [id]       (with an id it also prints every question and answer)
//   node scen.mjs ENGINE_DIR plays.json ai TRIES PART OF [id]        its own player decides for seat 0
//   node scen.mjs ENGINE_DIR tables.json games PART OF LIMIT         full games, its own player in all four seats
// ENGINE_DIR is the engine workspace after `npm run build -w engine`.
import { readFileSync, writeSync } from "node:fs";
import { createHash } from "node:crypto";
import path from "node:path";
import { pathToFileURL } from "node:url";
const [, , DIR, FILE, MODE, ...rest] = process.argv;
const at = (f) => import(pathToFileURL(path.join(DIR, "dist", f)).href);
const E = await at("index.js");
const X = await at("target.js");
const D = process.env.SWAP ? await at("bot/determinize.js") : null;
const BOT = process.env.BOT ?? "live";
const BUDGET = Number(process.env.BUDGET ?? 1000); // the site's own: LIVE_BOT_BUDGET_MS
let combos; const comboTable = () => (combos ??= JSON.parse(readFileSync(path.join(DIR, "data/spellbook-combos.json"), "utf8")));
const registry = E.createDefaultRegistry();
const P = ["alice", "bob", "carol", "dave"].map(E.asPlayerId);
const print = (s) => { for (let b = Buffer.from(s + "\n"); b.length; ) { try { b = b.subarray(writeSync(1, b)); } catch (e) { if (e.code !== "EAGAIN") throw e; } } };
const front = (n) => n.split(" // ")[0].replace(/ Token.*$/, "").toLowerCase();
const same = (a, b) => front(a) === front(b);
const known = (n) => (registry.has(n) ? n : registry.has(n.split(" // ")[0]) ? n.split(" // ")[0] : null);
const cpu = () => { const u = process.cpuUsage(); return (u.user + u.system) / 1e6; };
// SHORT=20,0,20,0: those seats think at most 20 ms where all they can do is activate an ability or pass (99 of 100 times they pass)
const SHORT = process.env.SHORT?.split(",").map(Number);
// BUDGETS=25,100,25,100: another thinking time for each seat, in full games
const budgetOf = (p) => (process.env.BUDGETS ? Number(process.env.BUDGETS.split(",")[P.indexOf(p)]) : BUDGET);
const kindOf = (p) => (process.env.BOTS ? process.env.BOTS.split(",")[P.indexOf(p)] : BOT); // BOTS=v1,live,v1,live: a player for each seat
const makeBot = (p) => (kindOf(p) === "v1" ? new E.HeuristicBotController(p, registry) : new E.EvalBotController(p, registry, { ...(BUDGET > 0 ? { timeBudgetMs: budgetOf(p), ...(process.env.CLOCK === "work" ? { now: E.workClock } : {}) } : {}), ...(process.env.LOOK === "real" ? { libraryOrder: "real" } : {}), ...(process.env.COMBOS === "0" ? {} : { comboTable }) }));

// ---- names
const tokenName = (name) => {
  const d = registry.get(name);
  if (/^\d+\/\d+|^[\dXx*]+\//.test(name)) return d.subtypes.join(" ") || name;
  return name.replace(/ Token.*$/, "");
};
const nameOf = (s, id) => { const o = s.objects[id]; if (!o) return "?"; const n = E.printedCardName(o); if (!o.isToken || !E.isTokenCard(registry.get(n))) return n; const t = tokenName(n);
  // It calls every amassed token "Army"; the rules name it by its types ("Orc Army"), which it does track.
  return t === "Army" ? [...E.computeCharacteristics(s, registry, id).subtypes].map((x) => x[0].toUpperCase() + x.slice(1)).sort((x) => (x === "Army" ? 1 : -1)).join(" ") : t; };
const wholeOf = (s, id) => s.objects[id]?.cardName ?? "?";
const facesOf = (s, id) => { let o = s.objects[id]; if (!o) return []; if ((o.abilityKind ?? null) !== null && s.objects[o.sourceObjectId]) o = s.objects[(id = o.sourceObjectId)]; const d = registry.has(o.cardName) ? registry.get(o.cardName) : null; return [nameOf(s, id), o.cardName, ...(d?.faces ?? [])]; };
const called = (s, id, n) => facesOf(s, id).some((x) => same(x, n));

// ---- a position. The same steps as the scenario builder in the project's own server/src/builder.ts.
function load(s, seed, seats) {
  const N = s.players.length, players = P.slice(0, N), active = players[s.active], T = s.turn;
  const need = (n) => { const k = known(n); if (k === null) throw new Error(`no card ${n}`); return k; };
  const heads = s.players.map((p) => p.commanders.map(need));
  const game = E.Game.create({
    seed, shuffle: false, registry, startingPlayer: active, skipCompanionReveals: true, mulligans: true,
    rules: { ...E.COMMANDER_RULES, openingHandSize: 0 }, controllers: Object.fromEntries(players.map((p, i) => [p, seats[i]])),
    decks: players.map((player, i) => ({ player, cards: ["Plains", "Plains"], commanders: heads[i] })),
  });
  const st = game.state;
  st.turn.number = T - 1; st.turn.activePlayerIndex = (s.active + N - 1) % N;
  game.advanceUntil((g) => g.turn.step === "precombat-main" && g.priority.holder === active && g.zones.shared.stack.length === 0);
  if (st.turn.number !== T) throw new Error(`wound to turn ${st.turn.number}, not ${T}`);
  st.startingPlayer = players[(((s.active - (T - 1)) % N) + N) % N]; st.turn.round = Math.ceil(T / N);
  for (const p of players) { const z = st.zones.perPlayer[p]; for (const id of [...z.hand, ...z.library]) delete st.objects[id]; z.hand = []; z.library = []; }
  // Its player deals the cards it can't see by turn, seat and card id, so ten tries with the same ids are one try. Each try starts its ids elsewhere.
  if (MODE === "ai") st.nextObjectSeq += (seed - 1) * 1000;
  const short = {}, attach = [], taps = [], used = new Set();
  const cmdOf = (i, n) => [...st.zones.shared.command, ...st.zones.shared.battlefield, ...st.zones.shared.exile, ...Object.values(st.zones.perPlayer[players[i]]).flat()].find((id) => st.objects[id]?.isCommander && st.objects[id].owner === players[i] && same(st.objects[id].cardName, n));
  const put = (n, owner, zone, opts) => {
    const i = players.indexOf(owner), c = heads[i].some((h) => same(h, n)) ? cmdOf(i, n) : undefined;
    if (c === undefined || used.has(c)) return game.debugSpawn(need(n), owner, zone, opts);
    used.add(c);
    if (zone === "battlefield") { game.debugMove(c, "battlefield"); st.objects[c].tapped = opts?.tapped === true; st.objects[c].summoningSick = opts?.summoningSick !== false; return c; }
    st.zones.shared.command = st.zones.shared.command.filter((x) => x !== c);
    (zone === "exile" ? st.zones.shared.exile : st.zones.perPlayer[owner][zone]).push(c); st.objects[c].zone = zone; return c;
  };
  s.players.forEach((p, i) => { for (const n of p.command ?? []) { const c = cmdOf(i, n); if (c !== undefined) used.add(c); } });
  s.players.forEach((p, i) => {
    const me = players[i];
    for (const n of [...(p.library ?? [])].reverse()) { const c = heads[i].some((h) => same(h, n)) ? cmdOf(i, n) : undefined; if (c !== undefined && !used.has(c)) { used.add(c); st.zones.shared.command = st.zones.shared.command.filter((x) => x !== c); st.zones.perPlayer[me].library.unshift(c); st.objects[c].zone = "library"; } else game.debugSpawn(need(n), me, "library"); }
    for (const z of ["hand", "graveyard", "exile"]) for (const n of p[z] ?? []) put(n, me, z);
    for (const b of p.battlefield ?? []) {
      const owner = b.owner === undefined ? me : players[b.owner];
      const name = b.token ? tokenCard(b) : b.name;
      const id = put(name, owner, "battlefield", { tapped: b.tapped === true, summoningSick: b.sick === true });
      const o = st.objects[id]; taps.push([id, b.tapped === true]);
      if (b.token) o.isToken = true;
      if (owner !== me) o.controller = me;
      o.summoningSick = b.sick === true;
      if (b.sick !== true) o.enteredBattlefieldOnTurn = T - 1;
      if (b.counters) { const c = { ...o.counters }; for (const [k, n] of Object.entries(b.counters)) c[k] = n; o.counters = c; }
      if (b.id !== undefined) short[b.id] = id;
      if (b.attached_to !== undefined) attach.push([id, b.attached_to]);
    }
  });
  for (const [a, k] of attach) st.objects[a].attachedTo = short[k];
  s.players.forEach((p, i) => {
    const q = st.players[players[i]];
    q.life = p.life;
    if (p.poison) q.counters = { ...q.counters, poison: p.poison };
    if (p.commander_casts) q.commanderCastCounts = Object.fromEntries(Object.entries(p.commander_casts).map(([n, k]) => [known(n), k]));
    for (const h of p.commander_damage ?? []) q.commanderDamageTaken = { ...q.commanderDamageTaken, [cmdOf(h.from, h.card)]: h.damage };
  });
  if (st.awaiting !== null) game.advanceUntil((g) => g.awaiting === null);
  // Lands that enter tapped unless something is paid or controlled: as the position says.
  for (const [id, t] of taps) st.objects[id].tapped = t;
  st.pendingTriggers = [];
  st.rules = { ...st.rules, openingHandSize: 7 };
  E.invalidateComputedCache?.();
  return { game, short, players };
}
const tokens = E.TOKEN_CARDS;
function tokenCard(b) {
  const t = b.token, sub = t.types.split(" ").filter((w) => !["Creature", "Artifact", "Enchantment", "Token"].includes(w)).join(" ");
  const d = tokens.find((d) => d.subtypes.join(" ") === sub && d.power === t.power && d.toughness === t.toughness && d.keywords.length === (t.keywords ?? []).length && !d.triggered.length && !d.activated.length && !d.static.length && d.colors?.join("") === t.colors && d.types.join() === "creature");
  if (!d) throw new Error(`no token ${JSON.stringify(b)}`);
  return d.name;
}

// ---- following a script
const STEPS = E.TURN_SEQUENCE;
const step = { upkeep: "upkeep", draw: "draw", main1: "precombat-main", combat_begin: "begin-combat", attackers: "declare-attackers", blockers: "declare-blockers", damage: "combat-damage", main2: "postcombat-main", end: "end" };
const idx = (x) => STEPS.indexOf(x);
class Script {
  constructor(s, trace) { this.todo = (s.script ?? []).map((x) => ({ ...x })); this.scripted = this.todo.length > 0; this.standing = s.choices ?? []; this.start = s.turn; this.check = s.check_at; this.now = {}; this.targets = []; this.used = new Map(); this.notes = []; this.trace = trace; this.attacks = this.todo.some((t) => t.do === "attack"); this.last = Math.max(0, ...this.todo.map((t) => t.turn ?? 0)); this.played = []; }
  words() { return [...(this.now.choices ?? []), ...this.standing]; }
  says(t) { return this.words().some((c) => c.toLowerCase().includes(t.toLowerCase())); }
  how() { return (this.now.how ?? "").toLowerCase(); }
  note(t) { if (!this.notes.includes(t)) this.notes.push(t); }
  log(...t) { if (this.trace) console.error(...t); }
  due(g, n) { const st = n.step ?? ((n.turn ?? 0) > 0 && !["attack", "block"].includes(n.do) ? "main1" : null); return g.turn.number === this.start + (n.turn ?? 0) && (st === null || step[st] === g.turn.step); }
  begin(i = 0) { this.now = this.todo.splice(i, 1)[0]; this.used.clear(); if (this.now.card) this.played.push(this.now.card); this.targets = [...(this.now.targets ?? [])]; }
  atCheck(g) {
    const later = g.turn.number > this.start + this.last, quiet = g.zones.shared.stack.length === 0 && g.awaiting === null && g.pendingTriggers.length === 0, now = idx(g.turn.step), c = this.check;
    if (c.startsWith("turn:")) { const [, n, st] = c.split(":"); const t = this.start + Number(n); return g.turn.number > t || (g.turn.number === t && now >= idx(step[st ?? "main1"]) && quiet && g.priority.holder !== null); }
    if (c === "after_script") return later || (this.todo.length === 0 && quiet && g.priority.holder !== null && g.turn.number === this.start + this.last && (!this.attacks || now > idx("combat-damage")));
    if (c === "end_of_turn") return later || (quiet && g.turn.step === "end" && g.priority.holder !== null && this.asked);
    if (c === "next_turn") return g.turn.number > this.start && ((quiet && now >= idx("upkeep") && g.priority.holder !== null) || now > idx("upkeep"));
    if (c === "next_main") return g.turn.number > this.start && quiet && g.turn.step === "precombat-main";
    const s = P[Number(c.split(":")[1])];
    return (later && quiet && g.turnOrder[g.turn.activePlayerIndex] === s && g.turn.step === "end") || g.turn.number > this.start + 5;
  }
  // Options in the order the script's choices name them, choices not used yet first.
  ranked(names, max) {
    const w = [...this.words()].sort((a, b) => (this.used.get(a) ?? 0) - (this.used.get(b) ?? 0)), out = [];
    for (const c of w) {
      const l = c.toLowerCase().replace(/^.*\btargets /, ""), many = / both times$/.test(c) ? false : ["both", "three", "two", "seven", "all"].some((x) => new RegExp(`\\b${x}\\b`).test(l)), hit = [];
      names.forEach((n, i) => {
        const cands = [front(n)]; if (n.includes(",")) cands.push(front(n).split(",")[0]);
        for (const f of cands) { if (!f) continue; const m = new RegExp(`(^|[^a-z0-9])${f.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}`).exec(l); if (m && !out.includes(i)) { const k = m.index + m[1].length; if (many || !hit.some((h) => h[0] === k)) hit.push([k, i]); break; } }
      });
      hit.sort((a, b) => a[0] - b[0] || a[1] - b[1]);
      const before = out.length;
      for (const [, i] of hit) if (out.length < max) out.push(i);
      if (out.length > before) { this.used.set(c, (this.used.get(c) ?? 0) + 1); if (before === 0) break; }
    }
    return out;
  }
}

const refKey = (r) => (r === null || r === undefined ? "-" : r.kind === "player" ? r.player : r.object);
class Seat {
  constructor(i, sc) { this.playerId = P[i]; this.i = i; this.sc = sc; this.simple = new E.HeuristicBotController(P[i], registry); this.bot = null; this.ready = false; }
  get short() { return this.sc.short; }
  standIn(p) { return this.sc.seats[P.indexOf(p)]; }
  find(g, w) {
    const all = (zone, f, n) => Object.values(g.objects).find((o) => o.zone === zone && f(o) && called(g, o.id, n));
    const obj = (o) => (o === undefined ? null : { kind: "object", object: o.id });
    const [k, ...r] = w.split(":");
    if (r.length === 0) return this.short[w] === undefined ? null : { kind: "object", object: this.short[w] };
    if (k === "id") return { kind: "object", object: this.short[r[0]] };
    if (k === "seat") return { kind: "player", player: P[Number(r[0])] };
    const n = r.join(":");
    if (k === "name") return obj(all("battlefield", (o) => o.controller === P[this.sc.now.seat ?? this.i], n) ?? all("battlefield", () => true, n));
    if (k === "spell") return obj(all("stack", () => true, n));
    if (k === "graveyard") return obj(all("graveyard", (o) => o.owner === P[Number(r[0])], r.slice(1).join(":")));
    return null;
  }
  refName(g, r) { return r.kind === "player" ? `seat ${P.indexOf(r.player)}` : nameOf(g, r.object); }
  targetsFor(view, specs, options, facts) {
    const sc = this.sc, g = view.state, picked = [];
    if (sc.targets.length === 0 && sc.says("same target")) sc.targets = [...(sc.now.targets ?? [])];
    const wants = sc.targets.map((t) => [t, this.find(g, t)]).filter((x) => x[1]);
    const take = (opts) => {
      const k = wants.findIndex(([, r]) => opts.some((o) => refKey(o) === refKey(r)));
      if (k >= 0) { const [t, r] = wants.splice(k, 1)[0]; sc.targets.splice(sc.targets.indexOf(t), 1); return r; }
      const by = sc.ranked(opts.map((o) => this.refName(g, o)), 1);
      return by.length ? opts[by[0]] : undefined;
    };
    for (let i = 0; i < specs.length; i++) {
      const spec = specs[i], group = typeof spec === "object" && spec.kind === "any-number";
      if (group) {
        const { min, max } = X.groupBounds(spec, picked), from = picked.length;
        for (;;) {
          const opts = X.slotOptions(specs, options, picked.length, picked, facts);
          if (picked.length - from >= max || opts.length === 0) break;
          const r = take(opts) ?? (picked.length - from < min ? opts[0] : undefined);
          if (r === undefined) break; picked.push(r);
        }
        if (i < specs.length - 1) picked.push(null);
        continue;
      }
      const opts = X.slotOptions(specs, options, picked.length, picked, facts);
      // "Up to one": an unnamed one is still taken, from another player's side.
      const other = (r) => (r.kind === "player" ? r.player : (g.objects[r.object].controller ?? g.objects[r.object].owner)) !== this.playerId;
      picked.push(take(opts) ?? (X.isOptionalSpec(spec) ? (sc.words().length || (sc.now.targets ?? []).length ? null : (opts.find(other) ?? null)) : (opts[0] ?? null)));
    }
    return picked;
  }
  toAction(view, o, n) {
    const sc = this.sc, player = this.playerId, how = sc.how(), g = view.state, facts = view.targetFacts, x = n.x;
    const plain = new E.RandomController(player, () => 0.3);
    if (o.kind !== "cast-spell" && o.kind !== "activate-ability") return plain.actionFor(o);
    const objs = (list) => { const r = sc.ranked(list.map((id) => wholeOf(g, id)), 1); return list[r[0] ?? 0]; };
    let modes, specs = o.targetSpecs, options = o.targetOptions;
    if (o.castModal) {
      const m = o.castModal, k = how === "both modes" ? 2 : Math.max(1, m.minModes);
      const score = m.modes.map((q, i) => [this.modeScore(q.text, n), -i, i]).sort((a, b) => b[0] - a[0] || b[1] - a[1]);
      // A mode that can't take the wanted targets isn't the one meant.
      const wanted = sc.targets.map((t) => refKey(this.find(g, t)));
      if (score[0][0] === 0 && wanted.length) score.sort((a, b) => fits(b) - fits(a)); 
      function fits(a) { return wanted.filter((w) => m.modes[a[2]].targetOptions.flat().some((r) => refKey(r) === w)).length; }
      modes = score.slice(0, k).map((a) => a[2]).sort((a, b) => a - b);
      specs = modes.flatMap((i) => m.modes[i].targetSpecs); options = modes.flatMap((i) => m.modes[i].targetOptions);
    }
    const targets = this.targetsFor(view, specs, options, facts);
    let xValue; if (o.xCost) xValue = Math.max(o.xCost.minX ?? 0, x ?? 0);
    const tap = o.tapCost ? (() => { const c = o.tapCost.choices, w = sc.ranked(c.map((id) => nameOf(g, id)), 99).map((i) => c[i]); const d = E.defaultTapPicks({ ...o.tapCost, choices: [...w, ...c.filter((id) => !w.includes(id))] }, (id) => w.includes(id)); return w.length && o.tapCost.totalPower !== undefined && E.tapPicksPower(o.tapCost, w) >= o.tapCost.totalPower ? w : d; })() : undefined;
    const sacrifice = o.sacrifice?.choices.length ? objs(o.sacrifice.choices) : undefined;
    const division = o.divide ? this.divide(o.divide, targets, xValue, g) : undefined;
    if (o.kind === "activate-ability") return { type: "activate-ability", player, source: o.source, abilityIndex: o.abilityIndex, targets: E.withMustTarget(o, targets, options, specs, facts), ...(o.modes ? { modes: o.modes } : {}), ...(o.otherChooser ? { otherChooser: o.otherChooser } : {}), ...(o.costOption !== undefined ? { costOption: o.costOption } : {}), ...(o.costCard ? { costCard: o.costCard.card } : {}), ...(sacrifice ? { sacrifice } : {}), ...(o.manaColors ? { manaColors: o.manaColors } : {}), ...(xValue !== undefined ? { xValue } : {}), ...(tap ? { tap } : {}), ...(division ? { division } : {}) };
    const delve = o.delve ? E.delvePicks(o.delve, xValue ?? 0, "most") : undefined;
    const convoke = o.convoke ? E.convokeProofFor(o.convoke, xValue ?? 0, undefined, delve?.length ?? 0, modes) : [];
    const life = o.phyrexianPips && (how.includes("life") || sc.says("pay life for")) ? { phyrexianLife: o.phyrexianPips } : {};
    return { type: "cast-spell", player, card: o.card, targets: E.fitCastTargets(o, targets, options, specs) ?? targets, ...(modes ? { modes } : {}), ...(xValue !== undefined ? { xValue } : {}), ...E.echoedChoices(o), ...(sacrifice ? { sacrifice } : {}), ...(delve ? { delve } : {}), ...(convoke.length ? { convoke } : {}), ...(tap ? { tap } : {}), ...(o.escapeExile ? { escapeExile: o.escapeExile.choices.slice(0, o.escapeExile.count) } : {}), ...(division ? { division } : {}), ...life };
  }
  divide(d, targets, x, g) {
    const real = targets.slice(d.slot).filter((t) => t), total = d.x ? (d.totalByX?.[x] ?? x) : d.total, out = real.map(() => 1); let left = total - out.length;
    // "3 damage at seat 2": what the script says each gets.
    real.forEach((r, i) => { const n = this.refName(g, r).toLowerCase(); for (const c of this.sc.words()) { const m = /(\d+) .*\b(?:at|to) (.*)/.exec(c.toLowerCase()); if (m && m[2].includes(n)) { left -= Number(m[1]) - out[i]; out[i] = Number(m[1]); } } });
    if (left !== 0) out[out.length - 1] += left;
    return out;
  }
  modeScore(text, n) {
    const l = text.toLowerCase(), words = (n?.choices ?? this.sc.words()).join(" ").toLowerCase();
    if (/^add \{/.test(l)) return Object.entries({ white: "{w}", blue: "{u}", black: "{b}", red: "{r}", green: "{g}" }).reduce((k, [w, q]) => k + (words.includes(w) ? l.split(q).length - 1 : 0), 0);
    return [...(n?.choices ?? this.sc.words()), n?.how ?? "", n?.ability ?? ""].flatMap((c) => c.toLowerCase().split(/[^a-z0-9+-]+/)).filter((w) => (w.length > 3 || /^\d+$/.test(w)) && l.includes(w)).length;
  }
  priority(view) {
    const sc = this.sc, g = view.state, player = this.playerId, pass = { type: "pass-priority", player };
    for (;;) {
      const n = sc.todo[0]; if (!n) return pass;
      const stack = g.zones.shared.stack, top = stack[stack.length - 1], r = n.in_response_to;
      const timely = r ? top !== undefined && (r.startsWith("trigger:") ? isAbility(g.objects[top]) : !isAbility(g.objects[top])) && called(g, top, r.replace("trigger:", "")) : stack.length === 0;
      if (n.seat !== this.i || !timely || !sc.due(g, n) || n.do === "attack" || n.do === "block") return pass;
      sc.now = n;
      const how = sc.how(), ab = (n.ability ?? "").replaceAll("\u2212", "-").toLowerCase(), alt = how.split(/[ ,]/)[0];
      const offers = view.legalActions(); let best = null, seen = 0;
      for (const o of offers) {
        const id = o.card ?? o.source ?? o.permanent; if (id === undefined || !g.objects[id]) continue;
        const ob = g.objects[id];
        const faceName = o.face !== undefined ? registry.get(ob.cardName).faces?.[o.face] : undefined;
        if (!called(g, id, n.card) && !(faceName && same(faceName, n.card))) continue;
        if (n.from && ob.zone !== n.from) continue;
        let sc1 = null;
        if (n.do === "play_land" && o.kind === "play-land") { const full = registry.get(ob.cardName).faces?.[o.face ?? 0] ?? o.cardName; sc1 = same(full, n.card) ? 2 : -500; }
        else if (n.do === "turn_up" && o.kind === "turn-face-up") sc1 = 1;
        else if (n.do === "cast" && o.kind === "cast-spell") {
          sc1 = 5;
          const f = registry.get(ob.cardName).faces; const nm = o.via === "adventure" || o.face === undefined ? (f?.[0] ?? ob.cardName) : f?.[o.face];
          if (how === "adventure") sc1 += o.face ? 5 : -200; else if (nm && f && !same(nm, n.card) && !same(ob.cardName, n.card)) sc1 -= 200; else if (o.face) sc1 -= same(nm, n.card) && !same(f[0], n.card) ? 0 : 200;
          const kick = how.includes("twice") ? 2 : how.includes("kick") ? 1 : 0, kicks = o.kickCount ?? (o.kicked ? 1 : 0);
          sc1 += kicks === kick ? 0 : -150;
          const special = { flashback: o.via === "flashback", escape: o.via === "escape", evoke: o.evoke === true, overload: o.overload === true && (o.overloadKeyword === undefined), bestow: o.overloadKeyword === "bestow", without: o.free === true || o.altCost === true, exile: o.altCost === true, face: o.via === "face-down" };
          if (alt in special) sc1 += special[alt] ? 20 : -150;
          else if (o.evoke || o.overload || o.altCost || o.free || ["face-down", "dash", "blitz", "warp", "emerge", "sneak", "impending"].includes(o.via)) sc1 -= n.from && n.from !== "hand" && !o.evoke && !o.overload ? 1 : 150;
          if (o.costOptionText) sc1 += this.modeScore(o.costOptionText, n);
          // An offer whose slots can take the wanted targets.
          const all = [...o.targetOptions.flat(), ...(o.castModal?.modes ?? []).flatMap((m) => m.targetOptions.flat())].map(refKey);
          sc1 += 3 * (n.targets ?? []).filter((t) => all.includes(refKey(this.find(g, t)))).length;
          if ((n.x ?? 0) > (o.xCost?.maxX ?? 0)) sc1 -= 20;
        } else if (n.do === "activate" && ["activate-ability", "cycle", "suspend", "foretell", "plot", "unlock-door"].includes(o.kind)) {
          seen++; const t = (o.text ?? o.kind).replaceAll("\u2212", "-").toLowerCase(); sc1 = -(o.abilityIndex ?? 0) / 10;
          if (o.kind !== "activate-ability") sc1 += ab.includes(o.kind.replace("cycle", "cycling")) ? 80 : 0;
          if (ab && t.includes(ab)) sc1 += 100;
          const loyal = /^([+-]?\d+):/.exec(ab); if (loyal && o.loyalty !== undefined) sc1 += Number(loyal[1]) === o.loyalty ? 90 : -90;
          for (const w of ab.split(/[^a-z0-9]+/).filter((w) => w.length > 3)) if (t.includes(w)) sc1 += 6;
          if (o.manaAbility && !ab.includes("add")) sc1 -= 10;
          sc1 += 3 * (n.targets ?? []).filter((q) => o.targetOptions?.flat().some((r) => refKey(r) === refKey(this.find(g, q)))).length;
          if (o.costOptionText) sc1 += this.modeScore(o.costOptionText, n);
          if (o.manaColors) sc1 += this.words(n).some((w) => ({ white: "W", blue: "U", black: "B", red: "R", green: "G" })[w] === o.manaColors[0]) ? 5 : 0;
        }
        if (sc1 !== null && (best === null || sc1 > best[0])) best = [sc1, o];
      }
      if (seen > 1) sc.note(`${seen} abilities of ${n.card}, took ${best?.[1].text}`);
      if (best && best[0] > -120) {
        sc.begin();
        const a = this.toAction(view, best[1], n), why = sc.game.canDispatch(a);
        sc.log(`  [t${g.turn.number} ${g.turn.step}] seat ${this.i} ${brief(best[1])}\n      -> ${JSON.stringify(a)}`);
        if (why === null) return a;
        sc.note(`refused: ${n.do} ${n.card}: ${why}`); if (n.refused) continue; return pass;
      }
      if (n.refused) { sc.todo.shift(); continue; }
      sc.note(`not offered: ${n.do} ${n.card} (best ${best?.[0]})`);
      sc.log(`  not offered ${n.do} ${n.card}: ${offers.map((o) => `${o.kind} ${o.cardName ?? ""}`).join("; ")}`);
      return pass;
    }
  }
  words(n) { return (n.choices ?? []).join(" ").toLowerCase().split(/[^a-z]+/); }
  act(view) {
    const sc = this.sc, g = view.state;
    if (!sc.live) return this.simple.act(view);
    const aw = g.awaiting;
    if (aw === null) { sc.asked = true; }
    // A block line is over once its step is.
    while (sc.todo[0]?.do === "block" && (g.turn.number > sc.start + (sc.todo[0].turn ?? 0) || (g.turn.number === sc.start + (sc.todo[0].turn ?? 0) && idx(g.turn.step) > idx("declare-blockers")))) { const n = sc.todo[0]; if (!n.refused) sc.note("block never asked"); sc.begin(); }
    const line = sc.todo[0], attackDue = line?.do === "attack" && line.seat === this.i;
    if (this.bot && (aw === null ? this.i === 0 || !sc.scripted : aw.kind === "attackers" ? !attackDue && (this.i === 0 || !sc.scripted) : aw.kind === "blockers" ? true : this.i === 0 || !sc.played.some((c) => aw.source !== undefined && called(g, aw.source, c)))) { if (process.env.SWAP && this.i === 0 && !sc.dealt) { sc.dealt = true; const seen = (x) => { const o = Object.fromEntries(Object.keys(x.objects).sort().map((k) => [k, x.objects[k]])); return createHash("md5").update(JSON.stringify([x.zones, o, x.rngState])).digest("hex"); }; print(`DEAL\t${sc.id}\t${seen(g)}\t${seen(D.withHiddenCards(g, registry, this.playerId))}`); }
      const at = Date.now(), a = this.bot.act(view); if (process.env.ACTS && this.i === 0) print(`ACT\t${sc.id}\t${sc.seed}\t${aw?.kind ?? "priority"}\t${Date.now() - at}\t${describe(g, a)}`); if (a.type !== "pass-priority") sc.log(`  [t${g.turn.number} ${g.turn.step}] BOT seat ${this.i}: ${describe(g, a)}`); return a; }
    if (aw === null) return this.priority(view);
    let a = this.answer(view, aw);
    const o = view.legalActions();
    let why = a === null ? null : sc.game.canDispatch(a);
    if (why !== null) sc.note(`bad answer to ${aw.kind}: ${why}`);
    const own = a !== null && why === null;
    if (!own) a = this.simple.act(view);
    if (!own || why !== null || sc.trace) sc.log(`     seat ${this.i} asked ${aw.kind}: ${o.map(brief).join(" | ").slice(0, 700)}\n        -> ${own ? "" : "(its simple player) "}${describe(g, a)}`);
    return a;
  }
  answer(view, aw) {
    const sc = this.sc, g = view.state, player = this.playerId, o = view.legalActions()[0]; if (!o) return null;
    const nm = (id) => nameOf(g, id), whole = (id) => (g.objects[id]?.zone === "battlefield" ? nm(id) : wholeOf(g, id));
    const pickIds = (ids, min, max) => { const r = sc.ranked(ids.map(whole), max).map((i) => ids[i]); return r; };
    const yes = sc.says(": yes"), no = sc.says(": no") || sc.says("never") || sc.says("keep it in hand");
    switch (aw.kind) {
      case "attackers": {
        const n = sc.todo[0];
        if (!(n?.do === "attack" && n.seat === this.i && sc.due(g, n))) return { type: "declare-attackers", player, attackers: [] };
        sc.begin(); const attackers = [];
        for (const a of n.attackers) {
          const to = this.find(g, a.defender), d = to.kind === "player" ? to.player : to.object;
          const who = a.id.startsWith("name:") ? o.eligible.find((id) => called(g, id, a.id.slice(5)) && attackers.filter((q) => q.attacker === id).reduce((m, q) => m + (q.count ?? 1), 0) < (g.objects[id].stackCount ?? 1)) : this.short[a.id];
          if (who === undefined || !o.eligible.includes(who)) { sc.note(`no attacker ${a.id}`); continue; }
          const prior = attackers.findIndex((q) => q.attacker === who && q.defender === d);
          if (prior >= 0) attackers[prior] = { ...attackers[prior], count: attackers[prior].count + 1 };
          else attackers.push({ attacker: who, defender: d, ...((g.objects[who].stackCount ?? 1) > 1 ? { count: 1 } : {}) });
        }
        const act = { type: "declare-attackers", player, attackers }, why = sc.game.canDispatch(act);
        if (why !== null) { sc.note(`attack refused: ${why}`); return { type: "declare-attackers", player, attackers: [] }; }
        return act;
      }
      case "blockers": {
        const k = sc.todo.findIndex((n) => n.do === "block" && n.seat === this.i && sc.due(g, n)); if (k < 0) return { type: "declare-blockers", player, blocks: [] };
        sc.begin(k); const act = { type: "declare-blockers", player, blocks: sc.now.blocks.map((b) => ({ blocker: this.find(g, b.blocker)?.object, attacker: this.find(g, b.attacker)?.object })) }, why = sc.game.canDispatch(act);
        if (why === null) return act; sc.note(`block refused: ${why}`); return { type: "declare-blockers", player, blocks: [] };
      }
      case "discard": { const from = o.from, r = pickIds(from, o.count, o.count); if (o.orOneOf?.length && r.length === 0) return null; return r.length === 0 ? null : { type: "discard", player, cards: fill(r, from, o.count) }; }
      case "choose-from-zone": {
        const e = o.eligible, p = (o.prompt ?? "").toLowerCase();
        if (o.order) { const r = pickIds(e, e.length, e.length); return { type: "choose-from-zone", player, chosen: fill(r, e, o.min) }; }
        let r = pickIds(e, o.min, o.max);
        const next = () => e.filter((id) => sc.todo.some((t) => t.card && called(g, id, t.card))).slice(0, 1);
        if (r.length === 0 && (yes || no) && !(yes && no)) r = yes ? e.slice(0, Math.max(1, o.min)) : [];
        else if (r.length === 0 && o.min === 0 && !no) r = next().length ? next() : e.slice(0, 1);
        if (sc.says("find a land: no")) r = [];
        return { type: "choose-from-zone", player, chosen: fill(r, e, o.min) };
      }
      case "commander-replacement": return { type: "commander-replacement", player, toCommandZone: !(sc.says("command zone: no") || sc.says("keep it in")) };
      case "pay-life-for-untapped": return { type: "pay-life-for-untapped", player, pay: sc.says("life: yes") };
      case "reveal-for-untapped": return { type: "reveal-for-untapped", player, reveal: no ? null : (pickIds(o.options, 0, 1)[0] ?? o.options[0] ?? null) };
      case "miracle-reveal": return { type: "miracle-reveal", player, reveal: !no };
      case "choose-copy": return { type: "choose-copy", player, copy: pickIds(o.options, 0, 1)[0] ?? (no ? null : o.options[0]) };
      case "choose-enchant": { const t = sc.targets.map((t) => this.find(g, t)).map((r) => r && (r.kind === "player" ? r.player : r.object)).find((x) => x && (o.options.includes(x) || o.players?.includes(x))); return { type: "choose-enchant", player, enchant: t ?? pickIds(o.options, 1, 1)[0] ?? o.options[0] ?? o.players[0] }; }
      case "legend-rule": return { type: "legend-rule", player, keep: sc.says("original") ? [...o.options].sort((a, b) => (g.objects[a].enteredBattlefieldOnTurn ?? 0) - (g.objects[b].enteredBattlefieldOnTurn ?? 0))[0] : o.options[0] };
      case "choose-creature-type": { const r = sc.ranked(o.options.map(String), 1); if (r.length) return { type: "choose-creature-type", player, creatureType: o.options[r[0]] }; const seat = sc.words().map((w) => /seat (\d)/.exec(w)).find(Boolean); if (seat && o.options.includes(P[seat[1]])) return { type: "choose-creature-type", player, creatureType: P[seat[1]] }; return null; }
      case "choose-card-name": { const n = o.options.find((x) => sc.says(x)); return n ? { type: "choose-card-name", player, name: n } : null; }
      case "choose-modes": {
        const t = o.modeTexts, l = t.map((x) => x.toLowerCase());
        const isNo = (x) => /^(don['\u2019]t|do not|no\b|decline|skip|leave|keep|not )/.test(x.trim());
        const noAt = l.findIndex(isNo), context = (o.context ?? "").toLowerCase();
        const by = t.map((x, i) => [this.modeScore(x, sc.now), -i, i]).sort((a, b) => b[0] - a[0] || b[1] - a[1]);
        const pay = l.some((x) => /\bpay\b/.test(x)) || o.ward !== undefined;
        const mk = (modes) => ({ type: "choose-modes", player, modes, ...(o.xCost ? { xValue: Math.min(o.xCost.maxX, sc.now.x ?? o.xCost.maxX) } : {}) });
        if (o.minModes === 0 || noAt >= 0) {
          const yesAt = noAt < 0 ? by[0][2] : by.filter((b) => b[2] !== noAt)[0][2];
          const refuses = sc.words().some((w) => /: no|never|keep it in hand/i.test(w) && (pay || !/^pay /i.test(w)));
          const go = refuses && !yes ? false : pay ? sc.words().some((w) => /: yes/.test(w)) : true;
          if (go) return mk([yesAt]);
          return o.minModes === 0 ? mk([]) : mk([noAt]);
        }
        const k = sc.how() === "both modes" ? o.maxModes : o.minModes;
        return mk(by.slice(0, k).map((b) => b[2]).sort((a, b) => a - b));
      }
      case "choose-targets": { if (o.current && sc.says("same target")) return { type: "choose-targets", player, targets: o.current }; const targets = this.targetsFor(view, o.specs, o.options, view.targetFacts); if (o.current) return { type: "choose-targets", player, targets: targets.map((t, i) => t ?? o.current[i]) }; const division = o.divide ? this.divide(o.divide, targets, undefined, g) : undefined; return { type: "choose-targets", player, targets, ...(division ? { division } : {}) }; }
      case "cast-now": {
        if (sc.says(": no") && !yes) return { type: "cast-now", player, cast: null };
        const next = sc.todo.find((t) => t.card && o.casts.some((c) => called(g, c.card, t.card))), offers = [...o.casts, ...(o.lands ?? [])];
        if (offers.length === 0) return { type: "cast-now", player, cast: null };
        const r = sc.ranked(offers.map((c) => wholeOf(g, c.card)), 1), c = r.length ? offers[r[0]] : next ? offers.find((c) => called(g, c.card, next.card)) : offers[0];
        return { type: "cast-now", player, cast: this.toAction(view, c, sc.now) };
      }
      case "sacrifice": { const r = pickIds(o.eligible, o.count, o.count); return r.length ? { type: "sacrifice", player, permanents: fill(r, o.eligible, o.count) } : null; }
      case "proliferate": { const r = sc.ranked(o.eligible.map((t) => this.refName(g, t)), 99); return r.length ? { type: "proliferate", player, chosen: r.map((i) => o.eligible[i]) } : null; }
      case "choose-permanents": { const r = pickIds(o.eligible, o.min, o.max); if (r.length) return { type: "choose-permanents", player, permanents: fill(r, o.eligible, o.min) }; if (o.min === 0 && yes) return { type: "choose-permanents", player, permanents: o.eligible.slice(0, o.max) }; if (o.min === 0 && no) return { type: "choose-permanents", player, permanents: [] }; return null; }
      case "choose-permanent-or-player": { const w = sc.targets.map((t) => this.find(g, t)).find((r) => r && o.eligible.some((e) => refKey(e) === refKey(r))); const r = sc.ranked(o.eligible.map((t) => this.refName(g, t)), 1); return w || r.length ? { type: "choose-permanent-or-player", player, choice: w ?? o.eligible[r[0]] } : null; }
      case "scry": { const key = o.mode === "surveil" ? "graveyard" : "bottom"; return { type: "scry", player, away: o.cards.filter((id) => sc.words().some((w) => w.toLowerCase().includes(front(whole(id))) && w.toLowerCase().includes(key))) }; }
      case "assign-combat-damage": { if (!sc.says("the rest to the player") || o.mayDivide) return null; const a = o.blockers.map((_, i) => 1); a.push(o.power - a.length); return { type: "assign-combat-damage", player, assignment: a }; }
      case "choose-number": { const m = sc.words().map((w) => /\b(\d+)\b/.exec(w)).find(Boolean), v = sc.now.x ?? (m ? Number(m[1]) : null); return v === null || v === undefined ? null : { type: "choose-number", player, number: v }; }
      case "split-mana": { const c = Object.entries({ white: "W", blue: "U", black: "B", red: "R", green: "G" }).find(([w]) => sc.says(w)); return c && o.colors.includes(c[1]) ? { type: "split-mana", player, counts: { [c[1]]: o.amount } } : null; }
      default: return null;
    }
  }
}
const fill = (picked, from, min) => { const r = [...picked]; for (const id of from) { if (r.length >= min) break; if (!r.includes(id)) r.push(id); } return r; };
const isAbility = (o) => o !== undefined && (o.abilityKind ?? null) !== null;
const brief = (o) => JSON.stringify(o, (k, v) => (["targetSpecs", "specs"].includes(k) ? undefined : v)).slice(0, 420);
const describe = (g, a) => JSON.stringify(a).replace(/"(obj-[\w-]+)"/g, (_, id) => `"${nameOf(g, id)}#${id.slice(4)}"`).slice(0, 500);

function board(game, id, seed) {
  const s = game.state, list = (ids) => ids.map((x) => s.objects[x].cardName);
  const seats = P.slice(0, s.turnOrder.length).map((p) => {
    const q = s.players[p], z = s.zones.perPlayer[p], out = q.hasLost === true || (game.isOver && game.winner != null && game.winner !== p), field = [];
    for (const o of s.zones.shared.battlefield.map((x) => s.objects[x])) {
      if (o.controller !== p || o.phasedOut !== undefined || s.players[o.owner].hasLost) continue;
      const c = E.computeCharacteristics(s, registry, o.id), n = Math.max(1, o.stackCount ?? 1);
      const cs = Object.entries(o.counters ?? {}).filter(([, k]) => k > 0).map(([k, v]) => `${k.replaceAll(" ", "_")} x ${v}`).join(", ");
      for (let i = 0; i < n; i++) field.push({ name: nameOf(s, o.id), counters: `[${cs}]`, token: o.isToken === true, tapped: o.tapped, creature: c.types.includes("creature"), power: c.power ?? 0, toughness: c.toughness ?? 0 });
    }
    let castable = [];
    if (!out && s.awaiting === null && s.priority.holder === p) castable = castNames(game, p);
    else if (!out && s.awaiting === null) { const h = s.priority.holder; s.priority.holder = p; try { castable = castNames(game, p); } finally { s.priority.holder = h; } }
    return { in_game: !out, life: q.life, castable, hand: list(z.hand), library: list(z.library), graveyard: list(z.graveyard), exile: list(s.zones.shared.exile.filter((x) => s.objects[x].owner === p)), command: list(s.zones.shared.command.filter((x) => s.objects[x].owner === p && s.objects[x].isCommander)), battlefield: field };
  });
  return { id, seed, active: P.indexOf(s.turnOrder[s.turn.activePlayerIndex]), seconds: 0, seats };
}
const castNames = (game, p) => [...new Set(game.legalActions(p).filter((o) => o.kind === "cast-spell").flatMap((o) => [game.state.objects[o.card].cardName]))];

// Peeking test (peek.sh): the same game but for where cards seat 0 can't see lie. SWAP=hands: each opponent's three planted cards change places with three from their library. SWAP=mine: seat 0's own library is turned over.
function swapHidden(game, what) {
  const st = game.state, planted = (id) => ["Counterspell", "Cyclonic Rift", "Fog"].includes(st.objects[id].cardName);
  if (what === "none") return;
  if (what === "mine") { st.zones.perPlayer[P[0]].library.reverse(); return; }
  for (const p of st.turnOrder.slice()) {
    if (p === P[0]) continue;
    const z = st.zones.perPlayer[p], ids = z.library.length < 3 ? [] : z.hand.filter(planted).slice(-3);
    ids.forEach((id, k) => { const other = z.library[k]; z.library[k] = id; z.hand[z.hand.indexOf(id)] = other; st.objects[id].zone = "library"; st.objects[other].zone = "hand"; });
  }
}

function one(s, seed, ai, trace) {
  const sc = new Script(s, trace), seats = s.players.map((_, i) => new Seat(i, sc));
  sc.seats = seats; sc.id = s.id; sc.seed = seed;
  const { game, short } = load(s, seed, seats);
  sc.short = short; sc.game = game; sc.live = true;
  if (process.env.SWAP) swapHidden(game, process.env.SWAP);
  if (ai) seats.forEach((q) => { if (q.i === 0 || !process.env.SWAP) q.bot = makeBot(q.playerId); }); // in the peeking test the others only pass, so what they hold changes nothing they do
  const from = game.state.eventLog.length, t0 = cpu(), wall = Date.now();
  // Tokens made since the start, also ones already spent: read as each entry is announced.
  const names = [], emit = game.emit.bind(game);
  const told = new Set(); // the engine announces an entry twice, once as a batch
  game.emit = (e) => { if (!told.has(e.object) && e.type === "permanent-entered-battlefield" && e.notCreated !== true) { const o = game.state.objects[e.object]; if (o?.isToken) told.add(o.id); if (o?.isToken) for (let i = 0; i < (e.count ?? 1); i++) names.push(`${P.indexOf(o.controller)}:${nameOf(game.state, o.id)}`); } return emit(e); };
  let ticks = 0, limit = ai ? 240000 : 40000;
  try { game.advanceUntil((g) => { ticks++; if (Date.now() - wall > limit) { sc.note("time limit"); return true; } return sc.atCheck(g); }); } catch (e) { sc.note(`engine error: ${String(e.stack ?? e).slice(0, 400)}`); }
  for (const n of sc.todo) sc.note(`not played: ${n.do} ${n.card ?? ""}`);
  if (trace) for (const e of game.state.eventLog.slice(from)) console.error("LOG", JSON.stringify(e).replace(/"(obj-[\w-]+)"/g, (_, id) => `"${nameOf(game.state, id)}#${id.slice(4)}"`).slice(0, 300));
  const b = board(game, s.id, seed); b.seconds = cpu() - t0;
  print(`TOKENS\t${s.id}\t${seed}\t${names.join(",")}`);
  print(`BOARD\t${JSON.stringify(b)}`);
  for (const n of sc.notes) print(`NOTE\t${s.id}\t${seed}\t${n.replace(/\s+/g, " ")}`);
}

const penalties = process.env.PEN ? (await import("../recorder/penlog.mjs")).penaltyLog(E, registry, nameOf) : null;
function games([part, of, limit]) {
  const v = JSON.parse(readFileSync(FILE, "utf8"));
  v.tables.forEach((t, i) => {
    if (process.env.ONLY ? !process.env.ONLY.split(",").includes(t.table) : i % of !== part) return;
    const missing = [], start = cpu(), wall = Date.now();
    const decks = t.seats.map((d, k) => { const x = v.decks[d], get = (n) => { const q = known(n); if (q === null) missing.push(n); return q; }; return { player: P[k], commanders: x.commanders.map(get).filter(Boolean), cards: x.cards.filter(([n]) => !x.commanders.includes(n)).flatMap(([n, c]) => { const q = get(n); return q === null ? [] : Array(c).fill(q); }) }; });
    let end = "?", game, decisions = 0, pen = null; const casts = new Set(), log = createHash("md5");
    try {
      const bots = Object.fromEntries(P.map((p) => { const b = makeBot(p), act = b.act.bind(b); b.act = (view) => { decisions++; if (SHORT?.[P.indexOf(p)] > 0) b.timeBudgetMs = view.state.awaiting === null && view.legalActions().every((l) => l.kind === "activate-ability" || l.kind === "pass-priority") ? SHORT[P.indexOf(p)] : budgetOf(p); const a = act(view); tape?.acted(view, p); pen?.asked(p, a); if (a.type === "cast-spell") casts.add(`${a.card}:${view.state.turn.number}`); return a; }; return [p, b]; }));
      game = E.Game.create({ seed: 1000 + (t.index ?? i) + Number(process.env.SEED ?? 0), registry, mulligans: true, rules: E.COMMANDER_RULES, decks, controllers: bots });
      const say = game.emit.bind(game); // every event of the real game; its look-ahead plays on other Game objects
      game.emit = (e) => { log.update(JSON.stringify(e)); return say(e); };
      if (process.env.PEN) pen = penalties(game, t, path.join(process.env.PEN, `${t.table}.jsonl.gz`), { engine: "deckblitz", setting: BOT === "v1" ? "no look-ahead" : `${BUDGET / 1000}s`, version: "61746091", seed: 1000 + (t.index ?? i) + Number(process.env.SEED ?? 0) });
      let stop = null;
      game.advanceUntil((g) => { if (cpu() - start > limit) stop = "time"; else if (g.turn.number > 400) stop = "turns"; return stop !== null; });
      end = stop ?? (game.isOver ? "finished" : "?");
    } catch (e) { end = `error ${String(e.message ?? e).slice(0, 200)}`; }
    const st = game?.state;
    pen?.close(end.startsWith("error") ? "crash" : end === "finished" ? end : "time", game?.winner, Math.round((cpu() - start) * 10) / 10);
    print(JSON.stringify({ table: t.table, kind: t.kind, end, seconds: cpu() - start, wall: (Date.now() - wall) / 1000, decisions, casts: casts.size, log: log.digest("hex"), turns: st?.turn.number ?? 0, winner: game?.winner ? P.indexOf(game.winner) : null, life: st ? P.map((p) => st.players[p].life) : [], missing }));
  });
}

if (MODE === "games") games(rest.map(Number));
else {
  const ai = MODE === "ai", nums = rest.slice(0, ai ? 3 : 2).map(Number), only = rest[ai ? 3 : 2], tries = ai ? nums[0] : 1, [part, of] = ai ? nums.slice(1) : nums;
  JSON.parse(readFileSync(FILE, "utf8")).forEach((s, k) => {
    if (only ? s.id !== only : k % of !== part) return;
    for (let seed = 1; seed <= tries; seed++) try { one(s, seed, ai, only !== undefined); } catch (e) { print(`ERROR\t${s.id}\t${String(e.stack ?? e).replace(/\s+/g, " ").slice(0, 400)}`); }
  });
}
