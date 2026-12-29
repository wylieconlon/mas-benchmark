// Test kit for spellbook-table. Added file: nothing in the engine is changed.
//   node kit.mjs positions.json rules [id]  |  positions.json ai SEEDS PART OF auto|expert [id]  |  tables.json games PART OF SECONDS
import { readFileSync } from 'node:fs';
const ROOT = process.env.SRC + '/';
const J = ROOT + 'public/js/';
const { Game } = await import(J + 'engine.js'), { Agent, guessStyle, wantsLookahead } = await import(J + 'ai.js'), { HumanAgent } = await import(J + 'human.js');
const { normalize } = await import(J + 'scryfall.js'), { ignoredText, droppedSentences, needsTargetIn } = await import(J + 'effects.js'), { legalTargets, targetLegal } = await import(J + 'resolve.js'), { timingRefuses } = await import(J + 'mana.js'), { replacementGaps } = await import(J + 'replacements.js');
import { front, same, say, cpu, Words, NAMED } from '../../../tools/words.mjs';
const RAW = JSON.parse(readFileSync(process.env.CARDS, 'utf8')), by = new Map();
for (const c of RAW) by.set(c.name.toLowerCase(), c); for (const c of RAW) if (!by.has(front(c.name))) by.set(front(c.name), c);
const raw = (n) => by.get(n.toLowerCase()) ?? by.get(front(n));
const card = (n) => normalize(raw(n));
const reading = (c) => c.v51 ?? c.v26 ?? c.v8 ?? c;   // the reading a game at the current rules uses (Game.mk)
const faces = (c) => [c, c.altFace, c.backCard].filter(Boolean);
/** What the engine itself reports it can't play of a card's text. */
const bad = (n) => { if (!raw(n)) return 'unknown card'; const out = []; for (const f of faces(reading(card(n)))) { const i = ignoredText(f); if (i) out.push(i); for (const d of droppedSentences(f)) out.push('dropped: ' + (typeof d === 'string' ? d : JSON.stringify(d)).slice(0, 90)); try { for (const x of replacementGaps(f, f.fx.unread ?? [])) out.push('replacement not applied: ' + String(x.line).slice(0, 80)); } catch { /* none */ } } return [...new Set(out)].join('; '); };
const NAMES = { 2: ['you', 'opponent'], 3: ['you', 'left', 'right'], 4: ['you', 'left', 'across', 'right'] };
const PLACE = { untap: 0, upkeep: 1, draw: 2, main1: 3, combat: 4, main2: 9, end: 10 };
const plain = (t) => String(t).replace(/<[^>]+>/g, '').replace(/&#39;|&#039;|&apos;/g, "'").replace(/&quot;/g, '"').replace(/&amp;/g, '&');
class Stop extends Error {}
const token = (t, n) => normalize({ id: `kit:${n}:${JSON.stringify(t)}`, name: n, layout: 'token', mana_cost: '', cmc: 0, type_line: t.types.replace(/^(Artifact )?Creature ?/, 'Token $1Creature — '), oracle_text: (t.keywords ?? []).join('\n'), keywords: (t.keywords ?? []).map((k) => k[0].toUpperCase() + k.slice(1)), power: String(t.power), toughness: String(t.toughness), colors: [...(t.colors ?? '')], color_identity: [], legalities: {}, image_uris: {} });

class Kit extends Words {
  constructor(p, g, short, trace) { super(p, { turn: () => g.turn, place: () => (g.phase === 'combat' ? this.sub : PLACE[g.phase] ?? 0), quiet: () => !g.stack.length && !g.queue.length, active: () => g.active }); Object.assign(this, { g, short, trace, sub: 4, casting: false, depth: 0 }); }
  words() { const a = this.todo[0]; return [...super.words(), ...(this.now.do === 'play_land' && a?.do === 'activate' && a.card === this.now.card ? a.choices ?? [] : [])]; }
  check() { if (this.v.quiet() && this.atCheck()) throw new Stop(); }
  /** A script's word for a target, as the engine's own target. */
  find(w, seat = this.now.seat ?? 0) {
    const g = this.g, k = w.indexOf(':'), a = w.slice(0, k), b = w.slice(k + 1);
    if (a === 'seat') return { player: Number(b) };
    if (a === 'name') { const l = g.players.flatMap((q) => q.battlefield).filter((o) => named(o, b)); const o = l.find((x) => x.controller === seat) ?? l[0]; return o && { obj: o }; }
    if (a === 'spell') { const it = [...g.stack].reverse().find((i) => i.o && named(i.o, b)); return it && { spell: it }; }
    if (a === 'graveyard') { const j = b.indexOf(':'), o = g.players[Number(b.slice(0, j))].graveyard.find((x) => named(x, b.slice(j + 1))); return o && { obj: o }; }
    const o = this.short[w.replace(/^id:/, '')]; return o && { obj: o };
  }
  answer(seat, text, o) {
    const r = this.answer0(seat, plain(text), o, /<b>([^<]*)<\/b>|data-iid[^>]*>([^<]*)</.exec(text)); if (this.trace) say(`   ? ${seat} ${plain(text).slice(0, 150)} -> ${r.obj ? r.obj.card.name : r.player != null ? 'seat ' + r.player : typeof r.button === 'object' ? o.buttons.find((b) => b.value === r.button)?.label : String(r.button)}`); return r;
  }
  answer0(seat, t, { buttons = [], objs = [], players = [] }, m) {
    const src = plain(m?.[1] ?? m?.[2] ?? ''), l = t.toLowerCase(), has = (v) => buttons.some((b) => b.value === v), first = () => ({ button: (buttons.find((b) => b.primary) ?? buttons[0])?.value });
    const take = (pick) => { for (const w of this.targets) { const f = this.find(w); if (!f) continue; const h = pick(f); if (h !== undefined) { this.targets.splice(this.targets.indexOf(w), 1); return h; } } };
    const said = (list) => { const r = this.ranked(list.map((x) => x.card.name), 1); return r.length ? list[r[0]] : undefined; };
    if (/choose a target \(|to enchant|onto which creature|equip which creature|sacrifice which creature|^crew |^saddle |click a creature|damage left to assign/.test(l) || (objs.length && !/^discard|declare attackers/.test(l))) {
      let h = take((f) => (f.obj && objs.includes(f.obj) ? { obj: f.obj } : f.player != null && (players.includes(f.player) || buttons.some((b) => b.value?.player === f.player)) ? (players.includes(f.player) ? { player: f.player } : { button: buttons.find((b) => b.value?.player === f.player).value }) : undefined));
      if (h) return h;
      const s = said(objs); if (s) return { obj: s };
      const pl = players.find((x) => ['at', 'to', 'targets'].some((w) => this.says(`${w} seat ${x}`))); if (pl !== undefined) return { player: pl };
      if (this.casting && (this.now.targets ?? []).length && this.targets.length === (this.now.targets ?? []).length) { this.why = 'the target is not offered'; return { button: has('cancel') ? 'cancel' : has('ai') ? 'ai' : 'done' }; }
      if (has('none') && this.now.targets) return { button: 'none' };
      if (has('ai')) return { button: 'ai' };
      if (objs.length && !this.casting) return { obj: objs[0] };
      return has('cancel') ? { button: 'cancel' } : objs.length ? { obj: objs[0] } : first();
    }
    if (/choose a mode/.test(l)) {
      const c = this.modal, lines = (c?.card.text ?? '').split('\n').filter((x) => /^[•+]|^\s*[•]/.test(x)), all = c?.fx.modes?.modes ?? [];
      const sc = buttons.filter((b) => Array.isArray(b.value)).map((b) => [this.modeScore(lines[all.indexOf(b.value)] ?? b.label), b]).sort((x, y) => y[0] - x[0]);
      if (has('done') && !(sc[0]?.[0] > 0) && !/both|all modes|all three/.test(this.how() + this.words().join(' '))) return { button: 'done' }; return { button: sc[0]?.[1].value ?? 'cancel' };
    }
    if (/pay kicker/.test(l)) return { button: this.how().includes('kick') };
    if (/pay buyback/.test(l)) return { button: this.how().includes('buyback') };
    if (/choose x/.test(l)) return this.now.x != null ? { button: this.now.x } : { button: Math.max(0, ...buttons.map((b) => (typeof b.value === 'number' ? b.value : 0))) };
    if (/move it to the command zone/.test(l)) return { button: !this.says('keep it') };
    if (/^(scry|surveil) \d/.test(l)) {
      const n = plain(/\): (.*?)( \{| ·)/.exec(t)?.[1] ?? ''), w = this.words().map((x) => x.toLowerCase()).find((x) => x.includes(front(n)));
      if (w) { const i = w.indexOf(front(n)), rest = w.slice(i); return { button: /bottom|graveyard|away/.test(rest) ? 'away' : 'keep' }; } return { button: this.says('bottom') || this.says('graveyard') ? 'away' : 'ai' };
    }
    if (/phyrexian mana symbol/.test(l)) return { button: this.says('life') ? Math.max(...buttons.map((b) => b.value)) : Math.min(...buttons.map((b) => b.value)) };
    if (/triggers are waiting/.test(l)) { const r = this.ranked(buttons.filter((b) => typeof b.value === 'number').map((b) => b.label), 1); return { button: r.length ? r[0] : 0 }; }
    if (/how much/.test(l)) { const x = this.now.x; return { button: has(x) ? x : (buttons.find((b) => b.primary) ?? buttons[0]).value }; }
    if (/you may draw up to|loop of your triggers|replacement effects apply/.test(l)) { const n = /draw (\d)/.exec(this.words().join(' '))?.[1]; return n && has(Number(n)) ? { button: Number(n) } : first(); }
    const things = buttons.filter((b) => b.value?.card);
    if (things.length) {
      const r = this.ranked(things.map((b) => b.label), 1); if (r.length) return { button: things[r[0]].value };
      const h = take((f) => (f.obj && things.some((b) => b.value === f.obj) ? { button: f.obj } : undefined)); if (h) return h;
      if (/chosen|\(\d+ of/.test(l) && has('done')) return { button: 'done' };
      const nx = things.find((b) => this.todo.some((n) => n.card && same(n.card, b.value.card.name))); if (nx && !this.says(': no')) return { button: nx.value };
      return has('ai') ? { button: 'ai' } : has('done') ? { button: 'done' } : { button: things[0].value };
    }
    if (objs.length) { const s = said(objs); return s ? { obj: s } : has('ai') ? { button: 'ai' } : { obj: objs[0] }; }
    const pos = [true, 'pay', 'yes', 'take', 'lib'].find(has), neg = [false, 'no', 'more', 'none'].find(has);
    if (pos !== undefined && neg !== undefined) return { button: this.asked(src, t) ? pos : neg };
    if (neg === 'no' && buttons.length > 1) { const n = buttons.find((b) => typeof b.value === 'number' && this.says(`seat ${b.value}`)); return { button: n ? n.value : 'no' }; }
    const r = this.ranked(buttons.map((b) => b.label), 1); if (r.length) return { button: buttons[r[0]].value };
    const best = buttons.map((b) => [this.modeScore(b.label), b]).sort((x, y) => y[0] - x[0])[0]; if (best?.[0] > 0) return { button: best[1].value };
    return first();
  }
  /** Does everything the script has for this seat right now. */
  async acts(seat, item = null) {
    let did = false;
    for (let i = 0; i < 40; i++) {
      const n = this.todo[0]; if (!n || n.seat !== seat || this.g.over) break;
      if (['attack', 'block'].includes(n.do) || !this.due(n)) break;
      const w = n.in_response_to; if (w ? !item || w.startsWith('trigger:') !== !!item.ability || !named(item.o, w.replace(/^trigger:/, '')) : !!item) break;
      const keep = this.now, kt = this.targets, kc = this.casting, km = this.modal; this.begin(n); this.casting = true; this.why = 'not offered'; const log = this.g.logEntries.length; let ok = false;
      this.depth++; try { ok = await this.perform(n, seat, item); } finally { this.depth--; this.casting = kc; this.modal = km; }
      if (this.trace) say(`  [t${this.g.turn} ${this.g.phase}] seat ${seat} ${n.do} ${n.card} ${n.ability ?? ''} -> ${ok === false ? 'no: ' + this.why : 'done'}`);
      if (ok === false) { this.now = keep; this.targets = kt; if (n.refused) continue; const last = this.g.logEntries.slice(log).map((e) => plain(e.html)).find((x) => /can't|not /.test(x)); this.note(`not possible: ${n.do} ${n.card}: ${last ?? this.why}`); this.todo.unshift(n); break; }
      did = true; if (this.depth) { this.now = keep; this.targets = kt; } if (!item) this.check();
    }
    return did;
  }
  async perform(n, seat, item) {
    const g = this.g, p = g.players[seat], how = this.how(), zone = (z) => (z === 'library' ? p.library.slice(-1) : p[z]), agent = p.agent;
    const all = (zs) => zs.flatMap(zone).filter((o) => named(o, n.card));
    if (n.do === 'play_land') { for (const o of all(n.from ? [n.from] : ['hand', 'exile', 'library', 'graveyard'])) { if (await g.playLand(p, o)) { this.fetched = o.fx.fetch && o.zone === 'graveyard' ? front(n.card) : ''; return true; } } return false; }
    if (n.do === 'turn_up') { const o = g.players[seat].battlefield.find((x) => x.faceDown && (named(x, n.card) || named({ card: x.faceCard ?? x.baseCard ?? x.card }, n.card))) ?? p.battlefield.find((x) => x.faceDown); return o ? g.turnFaceUp(p, o) : false; }
    if (n.do === 'cast') {
      const list = all(n.from ? [n.from] : ['hand', 'command', 'graveyard', 'exile', 'library']); if (n.from === 'exile' || !n.from) for (const q of g.players) if (q !== p) list.push(...q.exile.filter((o) => named(o, n.card) && o.mayPlay?.p === p.idx));
      for (const o of list) {
        this.modal = o; const f = o.card.altFace, other = f && ((same(f.name, n.card) && !same(o.card.name, n.card)) || how.includes('adventure'));
        if (how.includes('face down')) { if (g.canCastFaceDown(p, o) && await g.cast(p, o, { mode: { alt: 'morph' } }) !== false) return true; continue; }
        if (other) { this.modal = { card: f, fx: f.fx }; if (g.faceCastMode(p, o) && await g.castFace(p, o) !== false) return true; continue; }
        const alts = [['cleave', () => g.canCleave(p, o)], ['fuse', () => g.canFuse(p, o)], ['bestow', () => g.canBestow(p, o)]].find((a) => how.includes(a[0])); if (alts) { if (alts[1]() && await g.cast(p, o, { mode: { alt: alts[0] } }) !== false) return true; continue; }
        let mode = g.castMode(p, o); const fx = o.fx;
        const want = [['overload', 'overload'], ['evoke', fx.evokePitch && /exil|pitch|without/.test(how) ? 'evokePitch' : 'evoke'], ['dash', 'dash'], ['blitz', 'blitz'], ['spectacle', 'spectacle'], ['emerge', 'emerge33'], ['suspend', 'suspend'], ['foretell', 'foretell'], ['plot', 'plot'], ['impending', 'impending'], ['miracle', 'miracle']].find((a) => how.includes(a[0]))?.[1];
        if (want && mode && mode.alt !== want && (want === 'evokePitch' || g.planPayment(p, g.altCost(o, want), 0))) mode = { alt: want };
        else if (!want && mode && ['overload', 'dash', 'blitz', 'suspend', 'foretell', 'plot', 'impending', 'morph', 'evoke', 'spectacle', 'emerge33', 'evokePitch'].includes(mode.alt)) { const { c, extra } = g.costOf(p, o); if (g.planPayment(p, c, extra, null, null, g.helpUnits(p, o))) mode = { alt: null }; else { this.why = `only castable another way (${mode.alt})`; continue; } }
        if (!mode) { this.why = 'the engine does not allow it'; continue; }
        if (timingRefuses(g, p, o, mode)) { this.why = 'wrong time'; continue; }
        if (item && fx.spell.some((e) => e.k === 'counter') && !agent.fits(o, item.o, g, item)) { this.why = 'it cannot counter that'; continue; }
        const z = o.zone; if (await agent.castWithChoices(g, p, o, { mode: want || mode.alt == null && g.castMode(p, o)?.alt ? mode : undefined, spellTarget: item ?? undefined, response: item ?? undefined }) !== false) return true;
        if (this.why === 'not offered') this.why = `cast refused (${z})`;
      }
      return false;
    }
    if (this.fetched === front(n.card)) { this.fetched = ''; return true; }
    // activate: every ability the card has now, best match with the script's words first
    const ab = n.ability ?? '', offers = [], add = (t, f, bonus = 0) => offers.push([this.score(ab, t) + bonus, t, f]), l = ab.toLowerCase();
    for (const o of all(n.from ? [n.from] : ['battlefield', 'hand', 'graveyard'])) {
      const sorcery = g.active === seat && ['main1', 'main2'].includes(g.phase) && !g.stack.length;
      if (o.zone === 'battlefield') {
        if (o.fx.type.planeswalker && !o.usedPW && sorcery) for (const a of o.fx.pw) if (o.loyalty + a.cost >= 0) add(`${a.cost > 0 ? '+' : ''}${a.cost}: ${a.text}`, () => g.activatePW(p, o, a));
        for (const a of g.abilitiesOf(o)) if (g.canActivate(p, o, a)) add(`${[a.cost, a.tap ? '{T}' : ''].filter(Boolean).join(', ')}: ${a.text}`, async () => { const h = agent.spellHint; if (item) agent.spellHint = item; try { return await g.activate(p, o, a); } finally { agent.spellHint = h; } });
        if (o.fx.equip && sorcery) add('Equip', async () => { const t = this.find(this.targets[0] ?? ''); return t?.obj ? g.equip(p, o, t.obj) : false; }, /^equip/.test(l) ? 100 : 0);
        if (o.fx.crew) add('Crew', async () => { const crew = []; const l2 = this.ranked(p.battlefield.filter((x) => x !== o && x.fx.type.creature && !x.tapped).map((x) => x.card.name), 9); const c = p.battlefield.filter((x) => x !== o && x.fx.type.creature && !x.tapped); for (const x of [...this.targets.map((w) => this.find(w)?.obj).filter((x) => c.includes(x)), ...l2.map((i) => c[i]), ...c]) if (!crew.includes(x) && crew.reduce((a, b) => a + g.power(b), 0) < o.fx.crew) crew.push(x); return crew.reduce((a, b) => a + g.power(b), 0) >= o.fx.crew ? g.crew(p, o, crew) : false; }, /^crew/.test(l) ? 100 : 0);
        if (o.fx.sacOutlet && !(o.fx.sacOutlet.tap && o.tapped)) add('Sacrifice a creature: ' + o.card.text, async () => { const c = p.battlefield.filter((x) => x.fx.type.creature && (x !== o || !o.fx.sacOutlet.other)); const r = this.ranked(c.map((x) => x.card.name), 1); const v = this.targets.map((w) => this.find(w)?.obj).find((x) => c.includes(x)) ?? c[r[0]] ?? c.find((x) => x !== o); return v ? g.sacTo(p, o, v) : false; });
        if (o.fx.pingCounters && o.counters > 0) add('Remove a +1/+1 counter: ' + o.card.text, async () => { const t = this.find(this.targets[0] ?? ''); return t ? g.ping(p, o, [t]) : false; });
        if (g.canUnlock?.(p, o)) add('Unlock', () => g.unlockRoom(p, o));
        if (!o.tapped && g.manaUnitsOf(p, o).length) add('{T}: Add mana', () => g.tapForMana(p, o), /add/.test(l) || (l && o.card.text.toLowerCase().split('\n').some((x) => x.startsWith(l) && /add/.test(x))) ? 30 : -5);
      } else if (o.zone === 'hand') {
        for (const alt of ['suspend', 'foretell', 'plot']) if (o.fx[alt] && sorcery && g.planPayment(p, alt === 'foretell' ? { generic: 2, pips: [], x: 0 } : g.altCost(o, alt), 0)) add(alt, () => g.cast(p, o, { mode: { alt } }), 50);
        if (g.canCycle(p, o)) add(o.fx.cycling ? 'Cycling' : 'Channel ' + o.card.text, () => g.cycle(p, o), 50); if (o.fx.handMana) add('Exile from your hand: Add', () => (g.exileForMana(p, o), true));
      } else { const k = g.graveAbility(p, o); if (k) add(k + ' ' + o.card.text, () => g.useGraveAbility(p, o, k), 50); }
    }
    offers.sort((a, b) => b[0] - a[0]);
    if (this.trace) say('   offers ' + offers.map((o) => `${o[0]} ${o[1].slice(0, 50)}`).join(' | '));
    const real = offers.filter((o) => !o[1].startsWith('{T}: Add mana')); if (offers[0]?.[0] <= 0 && real.length) offers.unshift(real[0]);
    if (!offers.length || (ab && offers[0][0] <= 0 && !real.length)) return false;
    const colour = Object.entries({ white: 'W', blue: 'U', black: 'B', red: 'R', green: 'G' }).find((c) => this.says(c[0])); if (colour) this.colour = colour[1];
    return (await offers[0][2]()) !== false;
  }
}
const named = (o, n) => [o.card.name, o.card.frontName, o.card.altFace?.name, o.card.wholeCard?.name, o.baseCard?.name].some((x) => x && same(x, n));

/** A seat that follows the script and otherwise passes. */
class Seat extends HumanAgent {
  constructor(seat, box) { super('balanced', { panels: false, replaying: false, view: null, ask: async (t, o = {}) => box.kit.answer(seat, t, o) }, { full: true }); this.seat = seat; this.box = box; }
  async castWithChoices(g, p, o, extra = {}) {
    const kit = this.box.kit, fx = o.fx; let effects = fx.type.permanent ? [] : fx.spell13 ?? fx.spell, picked, auraTarget; const targets = [], opt = {};
    if (!fx.type.permanent && fx.modes) { picked = effects = await this.pickModes(g, p, o); if (!effects) return false; }
    g.pickedTargets = targets;
    try { for (const e of effects) { if (e.k === 'counter' || e.k === 'counterAbility' || e.k === 'copySpell') { targets.push(extra.spellTarget ? { spell: extra.spellTarget } : null); continue; } if (!needsTargetIn(e, g.rules)) { targets.push(null); continue; } const t = await this.pickTarget(g, p, e, o); if (t === 'cancel') return false; targets.push(t); } } finally { g.pickedTargets = null; }
    if (fx.type.aura && !fx.s50?.enchantPlayer) { auraTarget = kit.targets.map((w) => kit.find(w)?.obj).find(Boolean); if (!auraTarget) { kit.why = 'nothing to enchant'; return false; } }
    if (fx.kicker) opt.kick = kit.how().includes('kick'); if (fx.buyback) opt.buyback = kit.how().includes('buyback');
    if (kit.now.x != null) opt.x = kit.now.x;
    if (!targets.some(Boolean) && !picked) return g.cast(p, o, { auraTarget, response: extra.response, ...opt, mode: extra.mode });
    return g.cast(p, o, { targets, effects: picked, auraTarget, response: extra.response, ...opt, mode: extra.mode });
  }
  async pickTarget(g, p, e, src) {
    const kit = this.box.kit, r = await super.pickTarget(g, p, e, src); if (r) this.last = r;
    if (r || !kit.casting || !kit.targets.length) return r;
    // The app's list has no targets for this kind of effect: hand the engine the script's own, or, where the engine
    // reads one target as two effects (Bite Down), the one it already has.
    const w = kit.targets[0], t = kit.find(w); if (t?.obj && this.last?.obj && !targetLegal(g, p, e, t, src) && targetLegal(g, p, e, this.last, src)) return this.last;
    if (t) kit.targets.shift(); return t ?? null;
  }
  async mainPhase() { this.box.kit.check(); await this.box.kit.acts(this.seat); this.box.kit.check(); }
  async stopAt() { await this.box.kit.acts(this.seat); }
  async endOfTurn() { await this.box.kit.acts(this.seat); }
  async combatResponse() { this.box.kit.sub = 5; await this.box.kit.acts(this.seat); return null; }
  async combatTrick() { this.box.kit.sub = 6; await this.box.kit.acts(this.seat); return null; }
  async respondToLoop() { return null; }
  async respond(g, q, item) {
    const k = this.box.kit, n = k.todo[0], w = n?.in_response_to;
    if (!w || n.seat !== this.seat || !k.due(n) || w.startsWith('trigger:') !== !!item.ability || !named(item.o, w.replace(/^trigger:/, ''))) return null;
    return { kind: 'kit', card: { iid: `${k.todo.length}` }, run: () => k.acts(this.seat, item) };
  }
  async declareAttackers(g, p) {
    const k = this.box.kit, n = k.todo[0]; k.sub = 5; if (!n || n.do !== 'attack' || n.seat !== this.seat || !k.due(n)) return [];
    k.begin(n); const out = [];
    for (const x of n.attackers) { const o = x.id.startsWith('name:') ? p.battlefield.find((c) => named(c, x.id.slice(5)) && !out.some((y) => y.o === c)) : k.short[x.id], d = k.find(x.defender); if (!o || !g.canAttack(o) || !d || (d.obj && !g.attackable(p, d.obj))) { if (!n.refused) k.note(`no attack with ${x.id}`); continue; } out.push({ o, target: d.obj ? (d.obj.fx.type.battle ? d.obj.protector : d.obj.controller) : d.player, obj: d.obj }); }
    return out;
  }
  async declareBlockers(g, q, attackers) {
    const k = this.box.kit, n = k.todo.find((t) => t.do === 'block' && t.seat === this.seat && k.due({ ...t, step: undefined, turn: t.turn ?? 0 })); k.sub = 6; if (!n) return [];
    k.begin(n); const out = [];
    for (const b of n.blocks) { const w = k.find(b.blocker, this.seat)?.obj, a = k.find(b.attacker, g.active)?.obj; if (!w || !a || !attackers.includes(a) || !g.canBlock(w, a)) { if (!n.refused) k.note(`no block: ${b.blocker}`); continue; } out.push({ b: w, a }); }
    return out;
  }
}
async function load(p, seed, mk) {
  const n = p.players.length, why = new Set(), tested = new Set([...(p.tests ?? []), ...(p.script ?? []).map((x) => x.card)].filter(Boolean).map(front));
  for (const q of p.players) for (const x of [...q.commanders, ...(q.hand ?? []), ...(q.library ?? []), ...(q.graveyard ?? []), ...(q.exile ?? []), ...(q.command ?? []), ...(q.battlefield ?? []).filter((b) => !b.token).map((b) => b.name)]) { if (!raw(x)) why.add(`${x}: unknown card`); else if (tested.has(front(x))) { const b = bad(x); if (b) why.add(`${x}: ${b}`); } }
  // Where the engine decides, a card it reads only in part is played as it reads it. A rules board can't be right without the whole card.
  if (why.size && p.kind === 'choice' && ![...why].some((x) => x.endsWith(': unknown card'))) why.clear();
  if (why.size) throw new Error('not loadable: ' + [...why].slice(0, 4).join(' | ').replace(/\n/g, ' '));
  const seats = p.players.map((q, i) => { const cards = [...(q.hand ?? []), ...(q.library ?? []), ...(q.graveyard ?? []), ...(q.exile ?? []), ...(q.battlefield ?? []).filter((b) => !b.token).map((b) => b.name)]; const deck = { commanders: q.commanders.map(card), cards: cards.map((c) => ({ card: card(c), qty: 1 })) }; return { playerName: NAMES[n][i], deckName: 'test', color: '#888', agent: mk(i, deck), commanders: deck.commanders, cards: [] }; });
  const t0 = cpu(), g = new Game(seats, { beat: async () => { if (cpu() - t0 > 120) throw new Stop('no end'); } }, { seed, noLearning: true, format: 'commander', maxRounds: 1e6 });
  const short = {}, wants = [], puts = [];
  g.turn = p.turn; g.round = 5; g.active = p.active; g.phase = 'main1';
  const make = (i, name) => { const q = p.players[i], pl = g.players[i], c = pl.command.find((o) => same(o.card.name, name) && !o.used); if (c && q.commanders.some((x) => same(x, name))) { c.used = true; return c; } const o = g.mk(card(name), pl); o.zone = 'library'; return o; };
  // commanders first, wherever they are; then the battlefield of every seat, so that nothing that enters sees a hand or graveyard
  p.players.forEach((q, i) => { for (const x of q.command ?? []) make(i, x); });
  p.players.forEach((q, j) => { for (const b of q.battlefield ?? []) { const i = b.owner ?? j; const o = b.token ? g.mk(token(b.token, b.name), g.players[i], { token: true }) : make(i, b.name); puts.push([o, b, j]); } });
  for (const [o, b, j] of puts) { if (o.zone === 'library') g.players[o.owner].library.push(o); g.move(o, 'battlefield', { under: j, stay: true }); }
  g.queue.length = 0;
  for (const [o, b] of puts) {
    o.tapped = !!b.tapped; o.sick = !!b.sick; o.enteredTurn = b.sick ? p.turn : p.turn - n; o.counters = 0; o.named = {}; o.lore = 0; o.hadMinus = false; o.kicked = false; if (o.impending) { o.impending = 0; o.fx = o.card.fx; }
    if (o.fx.type.planeswalker) o.loyalty = parseInt(o.card.loyalty, 10) || 0;
    for (const [c, v] of Object.entries(b.counters ?? {})) { if (c === '+1/+1') o.counters += v; else if (c === '-1/-1') { o.counters -= v; o.hadMinus = true; } else if (c === 'loyalty') o.loyalty = v; else if (c === 'lore') o.lore = v; else o.named[c] = v; }
    if (b.id !== undefined) short[b.id] = o; if (b.attached_to !== undefined) wants.push([o, b.attached_to]);
  }
  for (const [o, w] of wants) o.attachedTo = short[w];
  p.players.forEach((q, i) => {
    const pl = g.players[i]; for (const z of ['hand', 'graveyard', 'exile']) for (const x of q[z] ?? []) { const o = make(i, x); const at = pl.command.indexOf(o); if (at >= 0) { pl.command.splice(at, 1); o.cmdStay = true; } o.zone = z; pl[z].push(o); }
    pl.library = [...(q.library ?? [])].reverse().map((x) => { const o = make(i, x), at = pl.command.indexOf(o); if (at >= 0) pl.command.splice(at, 1); o.zone = 'library'; return o; });
    pl.life = q.life; pl.poison = q.poison ?? 0; pl.landsPlayed = q.lands_played ?? 0; pl.lost = false; pl.drewFromEmpty = false;
    const cm = (s, c) => [...g.objects.values()].find((o) => o.isCommander && o.owner === s && same(o.card.name, c));
    for (const [c, k] of Object.entries(q.commander_casts ?? {})) pl.castCount[cm(i, c).iid] = k;
    for (const h of q.commander_damage ?? []) { const c = cm(h.from, h.card); if (c) pl.cmdDamage[c.iid] = h.damage; }
  });
  g.logEntries.length = 0; g.trigCount = { turn: -1, n: 0 }; for (const q of g.players) { q.lostLifeTurn = -1; q.gainedTurn = -1; q.lostAmt = q.gainedAmt = 0; q.landfallTurn = -1; }
  g.s50dirty = true;
  return { g, short };
}
const counts = (o) => { const c = {}; if (o.age > 0) c.AGE = o.age; if (o.timeCounters > 0) c.TIME = o.timeCounters; if (o.fx.type.battle && o.defense > 0) c.DEFENSE = o.defense; if (o.counters > 0) c.P1P1 = o.counters; if (o.counters < 0) c.M1M1 = -o.counters; if (o.fx.type.planeswalker) c.LOYALTY = o.loyalty; if (o.fx.saga && o.lore) c.LORE = o.lore; for (const [k, v] of Object.entries(o.named ?? {})) if (v > 0) c[k.toUpperCase()] = v; if (o.impending > 0) c.TIME = o.impending; return `[${Object.entries(c).map(([k, v]) => `${k} x ${v}`).join(', ')}]`; };
function castable(g, p) {
  if (g.over || p.lost) return []; const out = new Set(), nm = (s) => s.split(' // ')[0];
  const ok = (o, fx) => { const e = fx.type.permanent ? [] : fx.modes ? null : fx.spell; if (fx.type.aura) return true; const can = (x) => { if (!needsTargetIn(x, g.rules)) return true; if (['counter', 'counterAbility', 'copySpell'].includes(x.k)) return g.stack.length > 0; const prev = g.targetSrc; g.targetSrc = o; try { const r = legalTargets(g, p, x, o); return !!(r.objs?.length || r.players?.length) || !!x.upTo; } finally { g.targetSrc = prev; } }; return e ? e.every(can) : fx.modes.modes.some((m) => m.every(can)); };
  for (const o of [...p.hand, ...p.command, ...p.graveyard, ...p.exile, ...p.library.slice(-1)]) { if (o.fx.type.land) continue; try { if (g.canCast(p, o) && ok(o, o.fx)) out.add(nm(o.card.name)); if (g.faceCastMode(p, o) && ok(o, o.card.altFace.fx)) out.add(nm(o.card.altFace.name)); } catch { /* not castable */ } }
  return [...out].sort();
}
function board(g, id, seed, seconds) {
  const names = (l) => l.map((o) => o.card.name);
  return { id, seed, active: g.active, seconds, seats: g.players.map((p) => ({ in_game: g.over ? g.winner === p || g.winner === p.idx || (g.winners ?? []).includes(p) : !p.lost, life: p.life, castable: castable(g, p), hand: names(p.hand), library: names([...p.library].reverse()), graveyard: names(p.graveyard), exile: names(p.exile), command: names(p.command),
    battlefield: p.battlefield.map((o) => { const cr = !!o.fx.type.creature && !g.dormant(o); return { name: o.faceDown ? '' : o.card.name.replace(/ Token$/i, ''), counters: counts(o), token: !!o.token, tapped: !!o.tapped, creature: cr, power: cr ? g.power(o) : 0, toughness: cr ? g.toughness(o) : 0 }; }) })) };
}
async function run(p, seed, ai, level, trace) {
  const box = {}, scripted = (p.script ?? []).length > 0, mk = (i, deck) => { if (!ai || (scripted && i !== 0)) return new Seat(i, box); const st = guessStyle(deck); return new Agent(st, { noise: 0, lookahead: level !== 'strong' && wantsLookahead(st, 0) }); };
  const { g, short } = await load(p, seed, mk), k = box.kit = new Kit(p, g, short, trace), t0 = cpu();
  const before = new Set([...g.objects.keys()]); const enter = g.entered.bind(g); g.entered = (o) => { if (o.token && !before.has(o.iid)) { before.add(o.iid); k.made.push(`${o.controller}:${o.card.name}`); } return enter(o); };
  const sp = g.setPhase.bind(g); g.setPhase = (ph) => { sp(ph); k.sub = 4; if (ph === 'main2' || ph === 'untap') k.check(); };
  const sf = g.stopFor.bind(g); g.stopFor = async (s, a) => { k.sub = 4; await sf(s, a); if (s !== 'end') k.check(); };
  const dr = g.doResponse.bind(g); g.doResponse = async (q, r, item) => (r.kind === 'kit' ? r.run() : dr(q, r, item));
  for (const q of g.players) { const a = q.agent, e = a.endOfTurn.bind(a); a.endOfTurn = async (g2, me, act) => { const r = await e(g2, me, act); if (g2 === g) { const l = g.order(act.idx).filter((x) => x !== act && !x.lost); if (l.at(-1) === me && g.phase === 'end') k.check(); } return r; }; if (!(a instanceof Seat)) { const m = a.mainPhase.bind(a); a.mainPhase = async (g2, me, ph) => { if (g2 === g) k.check(); const r = await m(g2, me, ph); if (g2 === g) k.check(); return r; }; } }
  try {
    await g.sba(); let me = g.players[g.active]; if (!g.over) { await me.agent.mainPhase(g, me, 'main1'); if (!g.over && !me.lost) await g.restOfTurn(me); }
    for (let i = 0; i < 40 && !g.over; i++) { await g.extraTurns45(me); if (g.over) break; g.active = g.nextAlive(g.active); me = g.players[g.active]; await g.takeTurn(me); }
  } catch (e) { if (!(e instanceof Stop)) { k.note(`engine stopped: ${String(e.stack).split('\n').slice(0, 2).join(' ')}`); } else if (e.message) k.note(e.message); }
  const secs = cpu() - t0;
  if (trace || process.env.LOG) say(`LOG\t${p.id}\t${g.logEntries.map((e) => plain(e.html)).join(' / ')}`);
  for (const n of k.todo) k.note(`not played: ${n.do} ${n.card ?? ''}`);
  for (const e of g.logEntries) { const t = plain(e.html); if (/Not simulated|Simulator error|can't be applied/.test(t)) k.note(t.slice(0, 160)); }
  say(`TOKENS\t${p.id}\t${seed}\t${k.made.join(',')}`); say(`BOARD\t${JSON.stringify(board(g, p.id, seed, secs))}`); for (const n of k.notes) say(`NOTE\t${p.id}\t${seed}\t${n}`);
}
async function games(v, part, of, limit) {
  for (let i = part; i < v.tables.length; i += of) {
    const t = v.tables[i], partly = []; let total = 0;
    const seats = t.seats.map((d, k) => { const q = v.decks[d], cs = q.commanders.map(card), cards = q.cards.filter(([n]) => !q.commanders.some((x) => same(x, n))).map(([n, c]) => ({ card: card(n), qty: c })); for (const [n, c] of [...q.commanders.map((x) => [x, 1]), ...q.cards]) { total += c; if (bad(n)) partly.push(n); } const st = guessStyle({ commanders: cs, cards }); return { playerName: NAMES[4][k], deckName: `deck${k}`, color: '#888', agent: new Agent(st, { noise: 0, lookahead: wantsLookahead(st, 0) }), commanders: cs, cards }; });
    const t0 = cpu(); let end = 'finished', why = '', g; const err = console.error; console.error = (e) => { why += String(e?.stack ?? e).split('\n').slice(0, 2).join(' ').slice(0, 200); };
    try { g = new Game(seats, { beat: async () => { if (cpu() - t0 > limit) { const e = new Error('time'); e.name = 'Abort'; end = 'time'; throw e; } } }, { seed: 1000 + (t.index ?? i), noLearning: true, format: 'commander', maxRounds: Number(process.env.ROUNDS ?? 200) }); await g.run(); if (!g.over && end !== 'time') end = 'error'; } catch (e) { end = 'error'; why += String(e.message).slice(0, 160); } console.error = err;
    const w = g?.winner, log = g?.logEntries.map((e) => plain(e.html)) ?? [];
    say(JSON.stringify({ table: t.table, kind: t.kind, end, seconds: cpu() - t0, casts: g?.players.reduce((a, p) => a + (p.stats?.spells ?? 0), 0), turns: g?.turn, winner: end !== 'finished' || w == null ? null : typeof w === 'number' ? w : w.idx, reason: g?.winReason ?? g?.winNote ?? undefined, round_limit: !!g?.roundLimit45, life: g?.players.map((p) => p.life), cards: total, partly_read: [...new Set(partly)], errors: log.filter((x) => /Simulator error/.test(x)).slice(0, 3), why }));
  }
}
const [file, mode, ...a] = process.argv.slice(2), v = JSON.parse(readFileSync(file, 'utf8'));
if (mode === 'games') await games(v, +a[0], +a[1], +a[2]);
else {
  const list = Array.isArray(v) ? v : v.positions ?? v.scenarios; const ai = mode === 'ai', seeds = ai ? +a[0] : 1, part = ai ? +a[1] : 0, of = ai ? +a[2] : 1, only = ai ? a[4] : a[0];
  for (let i = part; i < list.length; i += of) { const p = list[i]; if (only && p.id !== only) continue; for (let s = 1; s <= seeds; s++) { try { await run(p, s, ai, a[3], !!only); } catch (e) { say(`ERROR\t${p.id}\t${String(e.message).startsWith('not loadable') ? e.message : e.stack.split('\n').slice(0, 3).join(' ')}`); break; } } }
}
