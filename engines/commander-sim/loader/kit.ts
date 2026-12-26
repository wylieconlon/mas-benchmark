// Loads a prepared position into commander-sim, follows its script (or lets its own bot decide) and prints the boards.
import * as X from "@mtg-commander-sim/engine";
import { applyBotAction, } from "../packages/bot/src/localHarness.js";
import { decideAction } from "../packages/bot/src/decide.js";
import { filterGameStateForViewer } from "@mtg-commander-sim/protocol";
import fs from "node:fs";
const E: any = X;
const [mode, file, only = "", part = "0", of = "1"] = process.argv.slice(2);
const trace = only !== "" && only !== "-";
const front = (n: string) => n.split(" // ")[0]!.toLowerCase();
const DEFS: Record<string, any> = { ...E.TEST_CARD_DEFINITIONS };
DEFS["kit-wastes"] = { ...structuredClone(E.TEST_CARD_DEFINITIONS["plains"]), id: "kit-wastes", name: "Wastes", subtypes: [], colorIdentity: [] };
DEFS["kit-wastes"].activatedAbilities = JSON.parse(JSON.stringify(DEFS["kit-wastes"].activatedAbilities ?? []).replace(/"W"/g, '"C"'));
const BY = new Map<string, any>(); for (const d of Object.values(DEFS)) if (!d.isToken && !d.isBackFace && !BY.has(front(d.name))) BY.set(front(d.name), d);
class Stop extends Error {}
const RANK: any = { upkeep: 1, draw: 2, main1: 3, combat_begin: 4, attackers: 5, blockers: 6, damage: 7, combat_end: 8, main2: 9, end: 10 };
function rank(g: any) {
  if (g.phase === "precombat-main") return 3; if (g.phase === "postcombat-main") return 9;
  const s = String(g.step);
  if (g.phase === "combat") return s.includes("begin") ? 4 : s.includes("attackers") ? 5 : s.includes("blockers") ? 6 : s.includes("damage") ? 7 : 8;
  return s === "untap" ? 0 : s === "upkeep" ? 1 : s === "draw" ? 2 : s === "end" ? 10 : 11;
}

class Run {
  g: any; ids: any = {}; todo: any[]; now: any = {}; used: any = {}; notes: string[] = []; made: string[] = []; seen = new Set<string>(); T0 = 0; last = 0; attacks = false; ai = new Set<number>(); start = Date.now(); aims: string[] = [];
  constructor(public s: any, seed: number, ai: boolean) {
    this.todo = [...(s.script ?? [])]; for (const a of this.todo) { this.last = Math.max(this.last, a.turn ?? 0); this.attacks ||= a.do === "attack"; }
    if (ai) this.ai = new Set(s.script?.length ? [0] : [0, 1, 2, 3]);
    let r = seed * 7919; Math.random = () => { r = (r * 1103515245 + 12345) % 2147483648; return r / 2147483648; };
    const need = new Set<string>(); for (const p of s.players) for (const z of ["hand", "library", "graveyard", "exile", "battlefield"]) for (const e of p[z] ?? []) if (!e.token) need.add(front(e.name ?? e));
    const miss = [...need].filter((n) => !BY.has(n)); if (miss.length) throw new RangeError("no " + miss.join("; "));
    const g = (this.g = E.createGameState(["seat0", "seat1", "seat2", "seat3"], DEFS));
    const later: any[] = [];
    s.players.forEach((p: any, i: number) => {
      const me = g.players[i]; me.life = p.life ?? 40; me.turnsTaken = 5;
      for (const z of ["hand", "library", "graveyard", "exile"]) for (const c of p[z] ?? []) E.createCardInstance(g, BY.get(front(c)).id, me.id, z);
      for (const c of p.command ?? []) if (!BY.has(front(c)) && c !== 'Atogatog') throw new RangeError('no ' + c); else if (BY.has(front(c))) E.createCardInstance(g, BY.get(front(c)).id, me.id, "command", { isCommander: true });
      for (const [c, n] of Object.entries(p.commander_casts ?? {})) { const x = me.command.find((q: any) => front(DEFS[q.definitionId].name) === front(c)); if (x) me.commanderCastCount[x.instanceId] = n; }
      for (const b of p.battlefield ?? []) {
        if (b.token) throw new RangeError("a token on the board");
        const d = BY.get(front(b.name)); const o = E.createCardInstance(g, d.id, g.players[b.owner ?? i].id, "battlefield", { isCommander: (p.commanders ?? []).some((c: string) => front(c) === front(b.name)) });
        if (b.owner !== undefined && b.owner !== i) E.moveControl(g, o, me.id);
        o.tapped = !!b.tapped; o.summoningSickness = !!b.sick; o.enteredOnTurn = b.sick ? g.turnNumber : -1; o.loyalty = b.counters?.loyalty ?? d.loyalty ?? 0;
        for (const [k, n] of Object.entries(b.counters ?? {})) if (k === "+1/+1") o.plusOneCounters = n; else if (k === "-1/-1") o.minusOneCounters = n; else if (k !== "loyalty") o.otherCounters = n;
        if (b.id) this.ids[b.id] = o.instanceId; if (b.attached_to) later.push([o, b.attached_to]);
      }
    });
    for (const [o, h] of later) o.attachedTo = this.ids[h];
    s.players.forEach((p: any, i: number) => { for (const d of p.commander_damage ?? []) {
      let c = [...g.players[d.from].battlefield, ...g.players[d.from].command].find((x: any) => front(DEFS[x.definitionId].name) === front(d.card));
      if (!c) throw new RangeError("damage from a commander it doesn't have"); g.players[i].commanderDamageTaken[c.instanceId] = d.damage; } });
    g.turnNumber = 21; g.phase = "precombat-main"; g.step = "main"; g.activePlayerIndex = g.priorityPlayerIndex = s.active ?? 0; this.T0 = 21;
    for (const p of g.players) for (const c of p.battlefield) this.seen.add(c.instanceId);
  }
  name(id: string) { const f = E.findInstance(this.g, id); return f ? DEFS[f.instance.definitionId]?.name ?? "" : ""; }
  seat(id: string) { return this.g.players.findIndex((p: any) => p.id === id); }
  words() { return [...(this.now.choices ?? []), ...(this.s.choices ?? [])] as string[]; }
  says(t: string) { return this.words().some((w) => w.toLowerCase().includes(t)); }
  how(t: string) { return (this.now.how ?? "").toLowerCase().includes(t); }
  yes(pay = false) { return pay ? this.says(": yes") : this.says(": yes") || !this.says(": no"); }
  ranked(ids: string[], most: number) {
    const out: string[] = [];
    for (const c of this.words().sort((a, b) => (this.used[a] ?? 0) - (this.used[b] ?? 0))) {
      const l = c.toLowerCase(), many = /both|two|three|seven/.test(l), hits = new Map<number, string[]>();
      for (const i of ids) { const m = l.indexOf(front(this.name(i))); if (this.name(i) && m >= 0 && !out.includes(i) && (many || !hits.has(m))) hits.set(m, [...(hits.get(m) ?? []), i]); }
      const add = [...hits.keys()].sort((a, b) => a - b).flatMap((k) => hits.get(k)!).slice(0, most - out.length);
      if (add.length) { this.used[c] = (this.used[c] ?? 0) + 1; out.push(...add); break; }
    }
    return out;
  }
  find(w: string): any {
    const g = this.g, c = w.indexOf(":"), k = c < 0 ? "" : w.slice(0, c), v = w.slice(c + 1);
    if (k === "seat") return { kind: "player", playerId: g.players[+v].id };
    if (k === "spell") { const o = [...g.stack].reverse().find((x: any) => E.isSpellOnStack(g, x) && front(this.name(x.sourceInstanceId ?? x.cardInstanceId ?? "")) === front(v)); return o && { kind: "spell", stackObjectId: o.id }; }
    let hit: any;
    if (k === "graveyard") { const [i, ...n] = v.split(":"); hit = g.players[+i!].graveyard.find((x: any) => front(this.name(x.instanceId)) === front(n.join(":"))); }
    else if (k === "name") hit = [this.now.seat ?? 0, 0, 1, 2, 3].flatMap((i) => g.players[i].battlefield).find((x: any) => front(this.name(x.instanceId)) === front(v));
    else return this.ids[k === "id" ? v : w] && { kind: "card", instanceId: this.ids[k === "id" ? v : w] };
    return hit && { kind: "card", instanceId: hit.instanceId };
  }
  static same(a: any, b: any) { return JSON.stringify([a.kind, a.playerId ?? a.instanceId ?? a.stackObjectId]) === JSON.stringify([b.kind, b.playerId ?? b.instanceId ?? b.stackObjectId]); }
  due(n: any) { const st = n.step || ((n.turn ?? 0) > 0 && n.do !== "attack" && n.do !== "block" ? "main1" : ""); return this.g.turnNumber === this.T0 + (n.turn ?? 0) && (n.do === "block" || !st || rank(this.g) === RANK[st]); }
  atCheck() {
    const g = this.g, t = g.turnNumber - this.T0, r = rank(g), quiet = !g.stack.length, later = t > this.last, c: string = this.s.check_at;
    if (c.startsWith("turn:")) { const [, a, b] = c.split(":"); return t > +a! || (t === +a! && r >= (b ? RANK[b] : 3) && quiet); }
    if (c === "after_script") return later || (!this.todo.length && quiet && t === this.last && (!this.attacks || r > 8));
    if (c === "end_of_turn") return later || (quiet && r === 10);
    if (c === "next_turn") return t > 0 && ((quiet && r >= 1) || r > 1);
    if (c === "next_main") return t > 0 && quiet && r === 3;
    return (later && quiet && g.activePlayerIndex === +c.split(":")[1]! && r === 10) || t > 5;
  }
  take() { this.now = this.todo.shift(); this.used = {}; this.aims = [...(this.now.targets ?? [])]; }
  look() { for (const [i, p] of this.g.players.entries()) for (const c of p.battlefield) if (!this.seen.has(c.instanceId)) { this.seen.add(c.instanceId); if (DEFS[c.definitionId]?.isToken || c.isTokenCopy) this.made.push(`${i}:${DEFS[c.definitionId].name}`); } }
  bot(i: number) {
    const id = this.g.players[i].id, a: any = decideAction(filterGameStateForViewer(this.g, id), id);
    if (trace) console.error("   BOT", i, JSON.stringify(a).slice(0, 200), this.name(a.instanceId ?? "")); return a;
  }
  try(f: () => void) { const copy = structuredClone(this.g); try { f(); return ""; } catch (e: any) { for (const k of Object.keys(this.g)) delete this.g[k]; Object.assign(this.g, copy); return String(e.message ?? e); } }

  /** Answers whatever question is open. Returns false when nothing is. */
  answer(): boolean {
    const g = this.g; const q = g.pendingEnterChoice ?? g.pendingSearch ?? g.pendingModal ?? g.pendingArrange ?? g.pendingConfirmation ?? g.pendingTargetChoices[0] ?? g.pendingSacrifice ?? g.pendingCardChoices[0] ?? g.pendingAmount ?? g.pendingDiscards[0] ?? g.pendingColorChoice;
    if (!q) return false; const id = q.playerId, i = this.seat(id);
    if (this.ai.has(i)) { applyBotAction(g, id, this.bot(i)); return true; }
    let did: any;
    if (q === g.pendingEnterChoice) { const c = q.choice; const type = /choose (\w+)/i.exec(this.words().join(" "))?.[1] ?? "Elf"; did = c.kind === "creature-type" ? { creatureType: type } : c.kind === "number" ? { number: 0 } : c.kind === "keywords" ? { keywords: c.from.slice(0, c.count) } : c.kind === "mode" ? { mode: c.options[0] } : c.kind === "basic-land-type" ? { basicLandType: "Forest" } : { cardName: "Sol Ring" }; E.resolveEnterChoice(g, id, did); }
    else if (q === g.pendingSearch) { did = this.ranked(q.candidateInstanceIds, 1)[0] ?? null; E.resolveSearch(g, id, did); }
    else if (q === g.pendingModal) { did = 0; E.resolveModal(g, id, 0); }
    else if (q === g.pendingArrange) { const top = this.ranked(q.cardInstanceIds, 9); did = [...top, ...q.cardInstanceIds.filter((x: string) => !top.includes(x))]; E.resolveArrange(g, id, did, false); }
    else if (q === g.pendingConfirmation) { did = this.yes(!!q.cost); if (did && q.cost?.mana) E.autoTapForCost(g, id, q.cost.mana); E.resolveConfirmation(g, id, did); }
    else if (q === g.pendingTargetChoices[0]) {
      did = []; for (const w of [...this.aims]) { const t = this.find(w); if (t && did.length < q.max && q.candidates.some((c: any) => Run.same(c, t))) { did.push(t); this.aims.splice(this.aims.indexOf(w), 1); } }
      if (!did.length) { const r = this.ranked(q.candidates.filter((c: any) => c.kind === "card").map((c: any) => c.instanceId), q.max); did = r.map((x) => ({ kind: "card", instanceId: x })); }
      if (!did.length && (q.min > 0 || this.yes())) did = [q.candidates.find((c: any) => c.kind === "player" && c.playerId !== id) ?? q.candidates[0]].filter(Boolean);
      E.chooseTriggerTargets(g, id, did);
    }
    else if (q === g.pendingSacrifice) { did = this.ranked(q.candidateInstanceIds, 1)[0] ?? (q.optional ? null : q.candidateInstanceIds[0]); E.resolveSacrificeChoice(g, id, did); }
    else if (q === g.pendingCardChoices[0]) { did = this.ranked(q.candidateInstanceIds, q.max); while (did.length < q.min) did.push(q.candidateInstanceIds.find((x: string) => !did.includes(x))); E.resolveCardChoice(g, id, did); }
    else if (q === g.pendingAmount) { did = this.now.x ?? 0; E.resolveAmountChoice(g, id, did); }
    else if (q === g.pendingDiscards[0]) { const h = g.players[i].hand.map((c: any) => c.instanceId); did = this.ranked(h, 1)[0] ?? h[0]; E.resolveDiscard(g, id, did); }
    else { const col = [["white", "W"], ["blue", "U"], ["black", "B"], ["red", "R"], ["green", "G"]].find(([w]) => this.says(w!))?.[1] ?? "W"; did = col; E.resolveColorChoice(g, id, col); }
    if (trace) console.error("   ANSWER", i, (q.prompt ?? "").slice(0, 120), "->", JSON.stringify(did).slice(0, 160)); return true;
  }

  /** The ways to announce a step, the plainest first. */
  *ways(n: any, i: number): Generator<() => void> {
    yield* this.plain(n, i, false); yield* this.plain(n, i, true); // second time: every source tapped by hand, for costs its auto-tapper doesn't reduce
  }
  tapAll(i: number, forCard?: any) { // restricted mana (Cavern of Souls) isn't tapped by its auto-tapper, so take it by hand, in a colour the card needs
    const g = this.g, id = g.players[i].id, need = forCard ? DEFS[forCard.definitionId].manaCost?.colors ?? {} : {};
    for (const c of [...g.players[i].battlefield]) { const abs = (DEFS[c.definitionId].activatedAbilities ?? []).map((a: any, k: number) => [a, k]).filter(([a]: any) => a.effect?.kind === "addMana");
      abs.sort(([a]: any, [b]: any) => (b.producesRestrictedMana && need[b.effect.color] ? 1 : 0) - (a.producesRestrictedMana && need[a.effect.color] ? 1 : 0));
      for (const [, k] of abs) this.try(() => E.activateAbility(g, id, c.instanceId, k)); } }
  *plain(n: any, i: number, hand: boolean): Generator<() => void> {
    const cast = (p: any, id: string, c: string, s: any, x: any) => { if (hand) this.tapAll(i, this.g.players[i].hand.find((x: any) => x.instanceId === c)); (hand ? E.castSpell : E.castSpellWithAutoTap)(p, id, c, s, x); };
    const act = (p: any, id: string, c: string, k: number, s: any) => { if (hand) this.tapAll(i); (hand ? E.activateAbility : E.activateAbilityWithAutoTap)(p, id, c, k, s); };
    const g = this.g, me = g.players[i], id = me.id; const t = (n.targets ?? []).map((w: string) => this.find(w)); if (t.some((x: any) => !x)) return;
    const mine = (z: string) => me[z].find((c: any) => front(DEFS[c.definitionId].name) === front(n.card ?? "")); const sets = [t, []];
    if (n.do === "play_land") { const c = mine("hand"); if (c) yield () => E.playLand(g, id, c.instanceId); return; }
    if (n.do === "cast") {
      const c = (n.from === "command" ? mine("command") : mine("hand") ?? mine("command") ?? mine("graveyard") ?? mine("exile")); if (!c) return;
      const o: any = { fromCommandZone: c.zone === "command", chosenX: n.x }; const free = this.how("without paying") || this.how("exile") || this.how("free");
      const pitch = this.ranked(me.hand.map((x: any) => x.instanceId), 1)[0];
      const opts = free ? [{ ...o, useAlternativeCost: true, exileFromHandInstanceId: pitch }, { ...o, useAlternativeCost: true }] : this.how("kick") ? [{ ...o, kicked: true }] : [o, { ...o, chosenMode: 0 }, { ...o, chosenMode: 1 }];
      for (const x of opts) for (const s of sets) yield () => cast(g, id, c.instanceId, s, x);
      return;
    }
    const ab = (n.ability ?? "").toLowerCase(); const c = mine("battlefield"), h = mine("hand") ?? mine("graveyard");
    if (c) for (let k = 0; k < (DEFS[c.definitionId].activatedAbilities ?? []).length; ++k) for (const s of sets) if (!E.isFreeManaAbility || ab === "" || !DEFS[c.definitionId].activatedAbilities[k].isManaAbility) yield () => act(g, id, c.instanceId, k, s);
    if (c && DEFS[c.definitionId].loyaltyAbilities) for (let k = 0; k < DEFS[c.definitionId].loyaltyAbilities.length; ++k) yield () => E.activateLoyaltyAbility(g, id, c.instanceId, k, t);
    if (h) { for (let k = 0; k < (DEFS[h.definitionId].activatedAbilities ?? []).length; ++k) for (const s of sets) yield () => act(g, id, h.instanceId, k, s); if (ab.startsWith("cycl")) yield () => E.cycleCard(g, id, h.instanceId); if (ab.startsWith("susp")) yield () => E.suspendCard(g, id, h.instanceId); }
  }

  declare(kind: string) {
    const g = this.g;
    if (kind === "attack") {
      const i = g.activePlayerIndex, id = g.players[i].id; let a: any[] = [];
      if (this.ai.has(i)) { const b = this.bot(i); if (b.kind === "declareAttackers") a = b.declarations; else return this.tryNote(() => E.declareAttackers(g, id, []), "attack"); }
      else if (this.todo[0]?.do === "attack" && this.due(this.todo[0])) { this.take(); a = this.now.attackers.map((x: any) => ({ attackerInstanceId: this.ids[x.id], defendingPlayerId: this.find(x.defender)?.playerId })); if (this.says("pay") && this.yes(true)) E.autoTapForCost(g, id, { generic: 2, colors: {} }); }
      if (trace) console.error("   ATTACK", i, JSON.stringify(a));
      const why = this.try(() => E.declareAttackers(g, id, a));
      if (this.now.refused && a.length && !this.ai.has(i)) { if (!why) this.notes.push("allowed: attack"); }
      else if (why) this.notes.push("attack refused: " + why);
      return;
    }
    const by = new Map<string, any[]>();
    for (const [i, p] of g.players.entries()) if (this.ai.has(i) && !p.hasLost && i !== g.activePlayerIndex) { const b = this.bot(i); if (b.kind === "declareBlockers") by.set(p.id, b.declarations); }
    while (this.todo[0]?.do === "block" && g.turnNumber === this.T0 + (this.todo[0].turn ?? 0)) { this.take(); if (!this.ai.has(this.now.seat)) by.set(g.players[this.now.seat].id, this.now.blocks.map((b: any) => ({ blockerInstanceId: this.ids[b.blocker], attackerInstanceId: this.ids[b.attacker] }))); }
    for (const [id, d] of by) { if (trace) console.error("   BLOCK", id, JSON.stringify(d)); const why = this.try(() => E.declareBlockers(g, id, d)); if (this.now.refused) { if (!why) this.notes.push("allowed: block"); } else if (why) this.notes.push("block refused: " + why); }
  }
  tryNote(f: () => void, what: string) { const w = this.try(f); if (w && trace) console.error("   ", what, w); }

  play() {
    const g = this.g; let declaredA = "", declaredB = "", stuck = 0;
    for (let n = 0; n < 4000; ++n) {
      this.look();
      if (g.players.filter((p: any) => !p.hasLost).length < 2) return;
      if (this.answer()) continue;
      const key = g.turnNumber + ":" + g.combatPhasesThisTurn + ":" + g.extraCombatPhases, i = g.priorityPlayerIndex, id = g.players[i].id;
      if (rank(g) === 5 && declaredA !== key) { declaredA = key; if (!Object.keys(g.attackers).length) { this.declare("attack"); continue; } }
      if (rank(g) === 6 && declaredB !== key) { declaredB = key; this.declare("block"); continue; }
      while (this.todo[0]?.do === "block" && (g.turnNumber > this.T0 + (this.todo[0].turn ?? 0) || rank(g) > 6)) this.take();
      if (i === g.activePlayerIndex && this.atCheck()) return;
      if (this.ai.has(i)) { const a = this.bot(i); if (a.kind !== "passPriority" && !a.kind.startsWith("declare")) { const w = this.try(() => applyBotAction(g, id, a)); if (!w) continue; this.notes.push("bot refused: " + w); if (trace) console.error("   REFUSED", w); } }
      else {
        const s = this.todo[0]; const top = g.stack.at(-1);
        if (s && !["attack", "block"].includes(s.do) && (s.seat ?? 0) === i && this.due(s) && (s.in_response_to ? top && front(this.name(top.sourceInstanceId ?? "")) === front(s.in_response_to.replace(/^trigger:/, "")) : !g.stack.length)) {
          this.take(); let why = "no way to do it", ok = false;
          for (const w of this.ways(this.now, i)) { why = this.try(w); if (trace) console.error("   DO", this.now.do, this.now.card, why || "ok"); if (!why) { ok = true; break; } }
          if (ok) { if (this.now.refused) this.notes.push("allowed: " + this.now.card); continue; }
          if (!this.now.refused) this.notes.push(`not possible: ${this.now.do} ${this.now.card} ${why}`);
        }
      }
      const was = `${g.turnNumber}${g.step}${g.stack.length}${g.priorityPlayerIndex}`;
      E.passPriority(g, id);
    }
    throw new Error("too many steps");
  }
  castable(seat: number, card: string) { const save = this.g; this.g = structuredClone(save); this.g.priorityPlayerIndex = seat; const old = this.now; this.now = {}; let ok = false;
    const c = [...this.g.players[seat].hand, ...this.g.players[seat].command].find((x: any) => front(DEFS[x.definitionId].name) === front(card));
    if (c) { const d = DEFS[c.definitionId], sel = d.castEffect ? E.targetSelectorsOf(d.castEffect) : []; const ts = sel.length ? E.legalTargetsFor(this.g, sel[0], this.g.players[seat].id, c.instanceId) : [undefined]; for (const t of ts) if (!this.try(() => E.castSpellWithAutoTap(this.g, this.g.players[seat].id, c.instanceId, t ? [t] : [], { fromCommandZone: c.zone === "command" }))) { ok = true; break; } }
    this.g = save; this.now = old; return ok; }
  board(seed: number) {
    const g = this.g, nm = (l: any[]) => l.map((c) => DEFS[c.definitionId].name);
    return { id: this.s.id, seed, active: g.activePlayerIndex, seconds: (Date.now() - this.start) / 1000, seats: g.players.map((p: any, i: number) => ({
      in_game: !p.hasLost, life: p.life, castable: (this.s.expect ?? []).filter((f: any) => f.fact === "can_cast" && f.seat === i && this.castable(i, f.card)).map((f: any) => f.card),
      hand: nm(p.hand), library: nm(p.library), graveyard: nm(p.graveyard), exile: nm(p.exile), command: nm(p.command),
      battlefield: p.battlefield.map((c: any) => { const cr = E.typesOf(g, c).map((x: string) => x.toLowerCase()).includes("creature"); const cs = [["P1P1", c.plusOneCounters], ["M1M1", c.minusOneCounters], ["LOYALTY", c.loyalty], ["OTHER", c.otherCounters]].filter(([, n]: any) => n > 0).map(([k, n]) => `${k} x ${n}`);
        return { name: DEFS[c.definitionId].name, counters: cs.length ? `[${cs.join(", ")}]` : "", token: !!DEFS[c.definitionId].isToken || !!c.isTokenCopy, tapped: c.tapped, creature: cr, power: cr ? E.effectivePower(g, c) : 0, toughness: cr ? E.effectiveToughness(g, c) : 0 }; }) })) };
  }
}
for (const [at, s] of JSON.parse(fs.readFileSync(file!, "utf8")).entries()) {
  if (trace ? s.id !== only : at % +of !== +part) continue;
  for (let seed = 1; seed <= (mode === "choices" && !trace ? 10 : 1); ++seed) {
    let r: Run | undefined;
    try { r = new Run(s, seed, mode === "choices"); r.play(); console.log("BOARD\t" + JSON.stringify(r.board(seed))); console.log(`TOKENS\t${s.id}\t${seed}\t${r.made.join(",")}`); if (r.todo.length) r.notes.push("left undone: " + r.todo[0].do + " " + r.todo[0].card); for (const n of new Set(r.notes)) console.log(`NOTE\t${s.id}\t${seed}\t${n}`); if (trace) for (const l of r.g.log.slice(-40)) console.error("   |", l.text ?? l); }
    catch (e: any) { if (r && mode === "choices" && /must finish searching/.test(e.message)) { console.log("BOARD\t" + JSON.stringify(r.board(seed))); console.log(`TOKENS\t${s.id}\t${seed}\t`); console.log(`NOTE\t${s.id}\t${seed}\tengine stuck: ${e.message}`); continue; } console.log(`ERROR\t${s.id}\t${e instanceof RangeError ? "not loadable: " : "crash "}${String(e.message).slice(0, 200)}`); if (trace) console.error(e.stack); break; }
  }
}
