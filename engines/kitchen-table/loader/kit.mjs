// Test kit for kitchen-table-mtg. Added file: nothing in the engine is changed.
//   node kit.mjs positions.json rules [id]  |  positions.json ai SEEDS PART OF MS [id]  |  tables.json games PART OF SECONDS MS
import { readFileSync } from 'node:fs';
const ROOT = process.env.SRC + '/';
const E = await import(ROOT + 'game/engine.js'), A = await import(ROOT + 'game/ai.js'), { loadCatalog } = await import(ROOT + 'src/catalog.js');
import { front, same, say, cpu, Words, counters } from '../../../tools/words.mjs';
const catalog = await loadCatalog(ROOT + 'data/oracle-cards.jsonl.gz');
const by = new Map(); for (const [n, c] of catalog) { if (c.layout === 'art_series' || /^Token|^Card$/.test(c.type_line)) continue; by.set(n.toLowerCase(), n); } for (const n of [...by.values()]) if (!by.has(front(n))) by.set(front(n), n);
const full = (n) => by.get(n.toLowerCase()) ?? by.get(front(n));
const SEATS = { 2: ['you', 'opponent'], 3: ['you', 'left', 'right'], 4: ['you', 'left', 'across', 'right'] };
const STEPS = { untap: 0, upkeep: 1, draw: 2, main1: 3, beginCombat: 4, declareAttackers: 5, declareBlockers: 6, assignDamage: 7, combatDamageFirst: 7, combatDamage: 7, endCombat: 8, main2: 9, end: 10, cleanup: 11 };
const TOK = (t, n) => { const k = `${n}`; const tl = t.types.replace(/^(Artifact )?Creature ?/, 'Token $1Creature — '); const key = `kit:${n}:${JSON.stringify(t)}`; if (!catalog.has(key)) catalog.set(key, { name: k, mana_cost: '', cmc: 0, type_line: tl, oracle_text: (t.keywords ?? []).join('\n'), power: String(t.power), toughness: String(t.toughness), loyalty: null, colors: [...(t.colors ?? '')], color_identity: [], keywords: t.keywords ?? [], layout: 'token', faces: null }); return key; };
const bad = (n) => { const f = full(n); if (!f) return 'unknown card'; const s = E.cardSupport(catalog.get(f)); return s.playable ? (s.notes ?? []).join('; ') : s.reason; };
// the engine itself refuses these wordings with more than two players (multiplayerWordingIssue in engine.js, not exported)
const TWO = /\bopponents?\b|\beach player\b|\bcontroller\b|\bhalf (?:their|his|her) life\b/i;
const two = (n) => { const f = full(n); if (!f) return ''; const q = E.__plansFor(catalog.get(f)); for (const plan of [q.spell, ...q.abilities.map((a) => a.plan)]) for (const o of [...(plan?.immediate ?? []), ...(plan?.layers ?? []).flatMap((l) => l.operations ?? [])]) { const t = [o.actionText, ...Object.values(o.params ?? {})].filter((v) => typeof v === 'string').find((v) => TWO.test(v)); if (t) return `not played with more than two players: "${t.trim().slice(0, 60)}"`; } return ''; };
const obj = (s, id) => s.objects.find((o) => o.id === Number(id));
const own = (s, id) => s.game.owners[id];
const place = (s) => STEPS[s.game.step] ?? 0;
const quiet = (s) => !s.stack.length && !s.game.pendingChoice && !(s.game.pendingTriggers?.length) && !s.game.freeCast && !s.game.pendingWard && !(s.game.commanderChoices?.length);

function load(p, seed) {
  const seats = SEATS[p.players.length], n = seats.length, decks = {}, plan = [];
  const why = new Set(), named = new Set([...(p.tests ?? []), ...(p.script ?? []).map((x) => x.card)].map(front));
  p.players.forEach((q, i) => {
    const used = new Set(q.commanders.map(front)), d = decks[seats[i]] = [];
    const put = (name, zone, b) => { const key = b?.token ? TOK(b.token, b.name) : full(name); if (!key) { why.add(`${name}: unknown card`); return; } if (!b?.token) { const x = bad(name) || (n > 2 ? two(name) : ''); if (x && named.has(front(name))) why.add(`${name}: ${x}`); } const c = !b?.token && used.has(front(name)); if (c) used.delete(front(name)); d.push({ name: key, count: 1, commander: c }); plan.push({ seat: i, name, zone, b }); };
    for (const z of ['command', 'hand', 'library', 'graveyard', 'exile']) for (const x of q[z] ?? []) put(x, z);
    for (const b of q.battlefield ?? []) { if ((b.owner ?? i) === i) put(b.name, 'battlefield', b); }
    p.players.forEach((q2, j) => { if (j !== i) for (const b of q2.battlefield ?? []) if (b.owner === i) { put(b.name, 'battlefield', { ...b, holder: j }); } });
    if (q.poison) why.add('poison counters are not in this engine');
  });
  if (why.size) throw new Error('not loadable: ' + [...why].slice(0, 4).join(' | '));
  const s = E.createGame({ catalog, players: seats, decks, seed, startingLife: 40 });
  const short = {}, ids = s.objects.map((o) => o.id).sort((a, b) => a - b), g = s.game;
  g.setup = null; g.log = []; g.events = []; g.pendingTriggers = [];
  const order = [];
  plan.forEach((x, k) => {
    const o = obj(s, ids[k]); order.push(o); o.zone = x.zone; o.controller = seats[x.b?.holder ?? x.seat];
    const cm = Object.keys(g.commanders).includes(String(o.id)); if (cm) g.commanderZones[o.id] = x.zone;
    if (x.b) {
      if (x.b.token) o.isToken = true;
      o.status.tapped = !!x.b.tapped; if (x.b.sick) g.turnEntered[o.id] = p.turn;
      if (o.loyalty != null) o.counters.loyalty = o.loyalty;
      for (const [c, v] of Object.entries(x.b.counters ?? {})) o.counters[c] = v;
      if (x.b.id !== undefined) short[x.b.id] = o.id; if (x.b.attached_to !== undefined) o.wants = x.b.attached_to;
    }
  });
  s.objects = order;
  for (const o of s.objects) if (o.wants !== undefined) { o.attachedTo = short[o.wants]; delete o.wants; }
  p.players.forEach((q, i) => {
    const me = seats[i], cid = (seat, c) => Object.keys(g.commanders).find((k) => g.commanders[k] === seats[seat] && same(g.cards[k].name, c));
    s.life[me] = q.life; g.pools[me] = []; g.landPlayed[me] = (q.lands_played ?? 0) > 0; g.turnBegan[me] = p.turn - ((p.active - i + n) % n);
    for (const [c, k] of Object.entries(q.commander_casts ?? {})) g.commanderCasts[cid(i, c)] = k;
    for (const h of q.commander_damage ?? []) (g.commanderDamage[me] ??= {})[cid(h.from, h.card)] = h.damage;
  });
  g.turn = p.turn; g.active = seats[p.active]; g.priority = seats[p.active]; g.step = 'main1'; g.passed = [];
  return { s: E.stateBasedActions(s), short, seats };
}

class Script extends Words {
  constructor(p, short, seats, box, trace) { super(p, { turn: () => box.s.game.turn, place: () => place(box.s), quiet: () => quiet(box.s), active: () => seats.indexOf(box.s.game.active) }); Object.assign(this, { short, seats, box, trace, seen: new Set(box.s.objects.filter((o) => o.isToken).map((o) => o.id)) }); }
  find(s, w) {
    const me = this.seats[this.now.seat ?? 0], k = w.indexOf(':'), a = w.slice(0, k), b = w.slice(k + 1);
    if (a === 'seat') return this.seats[Number(b)];
    const bf = s.objects.filter((o) => o.zone === 'battlefield' && same(o.name, b));
    if (a === 'name') return (bf.find((o) => o.controller === me) ?? bf[0])?.id;
    if (a === 'spell') { const it = [...s.stack].reverse().find((e) => e.kind === 'spell' && same(e.name, b)); return it && [it.id, it.sourceId]; }
    if (a === 'graveyard') { const j = b.indexOf(':'), seat = this.seats[Number(b.slice(0, j))]; return s.objects.find((o) => o.zone === 'graveyard' && own(s, o.id) === seat && same(o.name, b.slice(j + 1)))?.id; }
    return this.short[w.replace(/^id:/, '')];
  }
  fields(s, list) {
    const want = [...this.targets], out = {}, taken = new Set();
    for (const f of list ?? []) {
      const many = f.multiple ? (f.max ?? 1) : 1, got = [];
      const free = () => f.options.filter((o) => !got.includes(o.value));
      while (got.length < many) {
        let v;
        for (const w of want) { const x = [this.find(s, w)].flat(); const h = free().find((o) => x.some((y) => String(y) === String(o.value))); if (h) { v = h.value; want.splice(want.indexOf(w), 1); break; } }
        if (v === undefined) { const l = free().filter((o) => !taken.has(o.value)), r = this.ranked(l.map((o) => (typeof o.value === 'number' ? obj(s, o.value)?.name : s.stack.find((e) => e.id === o.value)?.name) ?? ''), 1); if (r.length) v = l[r[0]].value; }
        if (v === undefined) v = free().find((o) => this.seats.includes(o.value) && ['at', 'to', 'targets'].some((w) => this.says(`${w} seat ${this.seats.indexOf(o.value)}`)))?.value;
        if (v === undefined && f.multiple && got.length >= (f.min ?? 0)) break;
        if (v === undefined) v = (free().find((o) => !taken.has(o.value)) ?? free()[0])?.value;
        if (v === undefined) break;
        got.push(v); taken.add(v);
      }
      out[f.opId] = f.multiple ? got : got[0];
    }
    return out;
  }
  costs(s, list, self) {
    const out = {}, not = new Set([self, ...this.targets.map((w) => this.find(s, w)).flat()]);
    for (const c of list ?? []) {
      if (c.kind === 'x') { out[c.key] = this.now.x ?? (c.key === 'replicate' ? 0 : c.max); continue; }
      if (c.kind === 'convoke') { out[c.key] = this.how().includes('convoke') ? c.options.slice(0, c.max).map((o) => o.value) : c.options.slice(0, c.min).map((o) => o.value); continue; }
      const r = this.ranked(c.options.map((o) => obj(s, o.value)?.name ?? o.label), c.max).map((i) => c.options[i].value);
      for (const o of [...c.options.filter((x) => !not.has(x.value)), ...c.options]) if (r.length < c.min && !r.includes(o.value)) r.push(o.value);
      out[c.key] = r;
    }
    return out;
  }
  /** Taps for a play and returns the actions, or null. */
  pay(s, pid, action) {
    let r = E.applyAction(s, action); if (!r.error) return [action]; this.why = r.error;
    let taps = A.autoPayTaps(s, pid, action); if (!taps) taps = this.floating(s, pid, action); if (!taps) return null;
    let q = s; for (const t of taps) { q = E.applyAction(q, t); if (q.error) return null; q = q.state; } r = E.applyAction(q, action); if (r.error) { this.why = r.error; return null; }
    return [...taps, action];
  }
  floating(s, pid, action) {
    let q = s; const taps = [];
    for (let i = 0; i < 24; i++) { const m = E.legalActions(q).filter((a) => a.mana && a.player === pid && !taps.some((t) => t.objectId === a.objectId)); if (!m.length) return null; const r = E.applyAction(q, m[0]); if (r.error) return null; taps.push(m[0]); q = r.state; if (!E.applyAction(q, action).error) return taps; }
    return null;
  }
  offers(s, pid) {
    const out = [...E.legalActions(s).filter((a) => a.player === pid), ...A.payableActions(s, pid)], key = (a) => [a.type, a.objectId, a.abilityIndex, a.label].join('|'), have = new Set(out.map(key));
    // what more mana would allow: paying is tried afterwards, so a play that can't be paid is still refused
    const rich = structuredClone(s); rich.game.pools[pid] = ['W', 'U', 'B', 'R', 'G', 'C'].flatMap((c) => Array(12).fill(`{${c}}`));
    return [...out, ...E.legalActions(rich).filter((a) => a.player === pid && !a.mana && !have.has(key(a)))];
  }
  act(s, pid) {
    const seat = this.seats.indexOf(pid);
    for (;;) {
      const n = this.todo[0]; if (!n) return null;
      const top = s.stack.at(-1), w = n.in_response_to, tn = top && (top.kind === 'spell' ? top.name : obj(s, top.sourceId)?.name ?? s.game.cards[top.sourceId]?.name ?? top.name);
      const timely = w ? !!top && same(tn, w.replace(/^trigger:/, '')) && w.startsWith('trigger:') === (top.kind !== 'spell') : !s.stack.length;
      if (n.seat !== seat || !timely || !this.due(n) || ['attack', 'block'].includes(n.do)) return null;
      const prev = this.now, pt = this.targets; this.now = n; this.targets = [...(n.targets ?? [])]; this.why = 'not offered';
      const kinds = { cast: ['cast', 'suspend'], activate: ['activate', 'loyalty', 'cycle', 'suspend'], play_land: ['playLand'], turn_up: ['turnFaceUp'] }[n.do];
      const how = this.how(), faces = (o) => [o.name, ...(s.game.cards[o.id]?.faces ?? []).map((f) => f.name), s.game.faceDownCards?.[o.id]?.card.name].filter(Boolean);
      const zoneOk = (o) => !n.from || o.zone === n.from || (n.from === 'command' && o.zone === 'command');
      let list = this.offers(s, pid).filter((a) => { const o = obj(s, a.objectId); return o && kinds.includes(a.type) && zoneOk(o) && faces(o).some((x) => same(x, n.card)); });
      if (n.do === 'cast') list = list.filter((a) => { const o = obj(s, a.objectId), c = s.game.cards[o.id]; const back = c.faces && !same(c.faces[c.faceIndex ?? 0].name, n.card) && !same(c.name, n.card); return (a.type === 'suspend' ? how.includes('suspend') : true) && !!a.faceDown === how.includes('face down') && !!a.overload === how.includes('overload') && !!a.free === (how.includes('without')) && (back || how.includes('adventure') ? a.face === 1 : !a.face); });
      if (n.do === 'activate') { const ab = n.ability ?? ''; const sc = (a) => this.score(ab, a.label.slice(a.label.indexOf(': ') + 2)) + (/^(suspend|cycl)/i.test(ab) && a.type === (/^s/i.test(ab) ? 'suspend' : 'cycle') ? 200 : 0) - (a.mana ? 5 : 0); const ranked = list.map((a) => [sc(a), a]).sort((x, y) => y[0] - x[0]); if (ranked.length) list = ranked.filter((x) => x[0] >= ranked[0][0] - 10).map((x) => x[1]); const col = Object.entries({ white: 'W', blue: 'U', black: 'B', red: 'R', green: 'G' }).find((c) => this.says(c[0])); if (col) list.sort((a, b) => (b.manaColor === col[1]) - (a.manaColor === col[1])); }
      if (n.do === 'play_land') list.sort((a, b) => (b.entry && b.entry !== 'tapped') * (this.says(': yes') ? 1 : -1) - (a.entry && a.entry !== 'tapped') * (this.says(': yes') ? 1 : -1));
      list = list.map((a, i) => [a, this.modeScore(a.label), i]).sort((a, b) => (n.do === 'cast' ? b[1] - a[1] : 0) || a[2] - b[2]).map((x) => x[0]);
      let plan = null;
      for (const a of list) {
        const t0 = [...this.targets], x = { ...a }; delete x.autoPay;
        if (a.fields?.length) x.targets = this.fields(s, a.fields);
        if (a.costChoices?.length) x.costs = this.costs(s, a.costChoices, a.objectId);
        if (n.x != null && a.xPaid != null) x.xPaid = n.x;
        plan = this.pay(s, pid, x); this.targets = t0; if (plan) break;
      }
      if (plan) { if (this.trace) say(`  [t${s.game.turn} ${s.game.step}] ${pid} ${n.do} ${n.card} ${JSON.stringify({ ...plan.at(-1), fields: undefined }).slice(0, 300)}`); this.begin(n); return plan; }
      if (n.refused) { this.todo.shift(); this.now = prev; this.targets = pt; continue; }
      this.note(`not possible: ${n.do} ${n.card}: ${this.why}`); this.now = prev; this.targets = pt; return null;
    }
  }
  answer(s, pid, acts) {
    const a = acts[0], usual = () => A.decide(s, pid, { budgetMs: 200 });
    const gate = acts.find((x) => ['declareAttackers', 'declareBlockers', 'assignDamage'].includes(x.type));
    if (gate?.type === 'declareAttackers') {
      const n = this.todo[0], must = gate.candidates.filter((c) => c.mustAttack).map((c) => c.id), none = { ...gate, attackers: must, attackTargets: Object.fromEntries(must.map((m) => [m, gate.defenders[0]])) };
      if (!n || n.do !== 'attack' || this.seats[n.seat] !== pid || !this.due(n)) return [none];
      this.begin(n); let best = none, ids = [], tg = {};
      for (const x of n.attackers) { const id = x.id.startsWith('name:') ? gate.candidates.find((c) => same(obj(s, c.id).name, x.id.slice(5)) && !ids.includes(c.id))?.id : this.short[x.id]; const t = { ...gate, attackers: [...ids, id], attackTargets: { ...tg, [id]: this.find(s, x.defender) } }; const r = id ? E.applyAction(s, t) : { error: 'no such creature' }; if (r.error) { if (!n.refused) this.note(`no attack with ${x.id}: ${r.error}`); } else { best = t; ids = t.attackers; tg = t.attackTargets; } }
      return [best];
    }
    if (gate?.type === 'declareBlockers') {
      const n = this.todo.find((t) => t.do === 'block' && this.seats[t.seat] === pid && this.due(t)); let blocks = {};
      if (n) { this.begin(n); for (const b of n.blocks) { const w = this.find(s, b.blocker), k = this.find(s, b.attacker), t = { ...blocks, [k]: [...(blocks[k] ?? []), w] }; const r = E.applyAction(s, { ...gate, blocks: t }); if (r.error && !(n.blocks.filter((z) => z.attacker === b.attacker).length > 1)) { if (!n.refused) this.note(`no block: ${r.error}`); } else blocks = t; } if (E.applyAction(s, { ...gate, blocks }).error) { if (!n.refused) this.note('no block: ' + E.applyAction(s, { ...gate, blocks }).error); blocks = {}; } }
      return [{ ...gate, blocks }];
    }
    if (gate) return usual();
    if (a.type === 'commanderToCommand') return [this.says('keep it') ? acts[1] : a];
    if (a.type === 'putTrigger') { const r = { ...a, targets: this.fields(s, a.fields) }; return E.applyAction(s, r).error ? usual() : [r]; }
    if (s.game.pendingWard) { const pay = acts.find((x) => x.type === 'payWard'); const yes = this.says('pay for ward: yes'); if (yes) { const it = s.stack.find((e) => e.id === s.game.pendingWard.itemId); const x = pay ?? { ...a, type: 'payWard' }; if (pay?.fields) x.targets = this.fields(s, pay.fields); const pl = this.pay(s, pid, x); if (pl) return pl; } return [a]; }
    if (s.game.freeCast) { const c = acts.find((x) => x.type === 'cast'); if (c && !this.says(': no')) { const x = { ...c, targets: this.fields(s, c.fields), costs: this.costs(s, c.costChoices, c.objectId) }; if (!E.applyAction(s, x).error) return [x]; } return [acts.find((x) => x.type === 'declineFreeCast') ?? a]; }
    if (a.type === 'answerChoice') {
      const ok = (value) => { const x = { ...a, value }; return E.applyAction(s, x).error ? null : [x]; };
      if (a.kind === 'yesNo') { const y = this.asked(a.source, a.prompt); if (y) { const pl = this.pay(s, pid, { ...a, value: true }); if (pl) return pl; } return ok(false) ?? usual(); }
      if (a.kind === 'number' && this.now.x != null) return ok(this.now.x) ?? usual();
      const nm = a.options.map((o) => (typeof o.value === 'number' ? obj(s, o.value)?.name : o.label) ?? '');
      let r = this.ranked(nm, Math.max(1, a.max)).map((i) => a.options[i].value);
      if (!r.length) for (const w of this.targets) { const v = [this.find(s, w)].flat(), h = a.options.find((o) => v.some((y) => String(y) === String(o.value))); if (h) r.push(h.value); }
      if (!r.length && !this.says(': no')) { const nx = nm.findIndex((x) => this.todo.some((t) => t.card && same(t.card, x))); if (nx >= 0) r = [a.options[nx].value]; }
      if (!r.length) return usual();
      if (['objects', 'options', 'multiple'].includes(a.kind)) { for (const o of a.options) if (r.length < a.min && !r.includes(o.value)) r.push(o.value); return ok(r) ?? usual(); }
      return ok(r[0]) ?? usual();
    }
    return usual();
  }
}

function castable(s, pid) {
  if (s.game.result || A.actorOf(s) !== pid) return [];
  return [...new Set([...E.legalActions(s), ...A.payableActions(s, pid)].filter((a) => a.type === 'cast' && a.player === pid).map((a) => front2(s, a)))].sort();
}
const front2 = (s, a) => { const c = s.game.cards[a.objectId]; return (a.face != null ? c.faces[a.face].name : c.name).split(' // ')[0]; };
function board(s, id, seed, seconds, seats) {
  const list = (zone, pid) => s.objects.filter((o) => o.zone === zone && own(s, o.id) === pid).map((o) => o.name);
  return { id, seed, active: seats.indexOf(s.game.active), seconds, seats: seats.map((pid) => ({
    in_game: s.game.result ? s.game.result.winner === pid : !s.game.eliminated.includes(pid), life: s.life[pid], castable: castable(s, pid),
    hand: list('hand', pid), library: list('library', pid), graveyard: list('graveyard', pid), exile: list('exile', pid), command: list('command', pid),
    battlefield: s.objects.filter((o) => o.zone === 'battlefield' && o.controller === pid).map((o) => { const cr = o.types.includes('creature'), pt = E.aiPowerToughness(s, o.id); return { name: o.faceDown ? '' : o.name.replace(/ Token$/i, ''), counters: counters(o.counters), token: !!o.isToken, tapped: !!o.status.tapped, creature: cr, power: cr ? pt.power ?? 0 : 0, toughness: cr ? pt.toughness ?? 0 : 0 }; }),
  })) };
}
function run(p, seed, ai, ms, trace) {
  const { s: s0, short, seats } = load(p, seed), box = { s: s0 }, sc = new Script(p, short, seats, box, trace), t0 = cpu();
  let queue = [], qp = null;
  for (let n = 0; !box.s.game.result; n++) {
    const s = box.s;
    for (const o of s.objects) if (o.isToken && o.zone === 'battlefield' && !sc.seen.has(o.id)) { sc.seen.add(o.id); sc.made.push(`${seats.indexOf(o.controller)}:${o.name}`); }
    if (quiet(s) && sc.atCheck() && !queue.length) break;
    if (n > 6000 || cpu() - t0 > 120) { sc.note('no end'); break; }
    const acts = E.legalActions(s), pid = acts[0]?.player; if (!pid) { sc.note('stuck'); break; }
    const seat = seats.indexOf(pid), plain = quiet(s) || (acts.some((a) => a.type === 'pass')), src = front(s.game.pendingChoice?.source ?? s.game.pendingTriggers?.[0]?.name ?? '');
    const gate = acts.some((a) => a.type === 'declareAttackers');
    const mine = ai && (!sc.scripted || seat === 0 || (!acts.some((a) => a.type === 'pass') && !gate && !(src && sc.played.has(src))));
    if (qp !== pid) queue = [];
    if (!queue.length) { queue = (mine ? A.decide(s, pid, { budgetMs: ms }) : !acts.some((a) => a.type === 'pass') ? sc.answer(s, pid, acts) : sc.act(s, pid) ?? [acts.find((a) => a.type === 'pass')]) ?? [A.fallback(s)]; qp = pid; }
    const a = queue.shift();
    if (trace && a.type !== 'pass') say(`  t${s.game.turn} ${s.game.step} ${pid} ${mine ? 'AI ' : ''}${JSON.stringify({ ...a, fields: undefined, candidates: undefined, options: a.options?.length }).slice(0, 330)}`);
    const r = E.applyAction(s, a);
    if (r.error) { queue = []; sc.note(`answer refused: ${r.error}`); const f = A.fallback(s), q = f && E.applyAction(s, f); if (!q || q.error) { sc.note('stuck: ' + q?.error); break; } box.s = q.state; } else box.s = r.state;
  }
  const secs = cpu() - t0;
  if (trace || process.env.LOG) say(`LOG\t${p.id}\t${box.s.game.log.map((l) => l.text ?? l).filter((l) => !/passes priority|^Turn \d|untaps for|mana pool/.test(l)).join(' / ')}`);
  for (const n of sc.todo) sc.note(`not played: ${n.do} ${n.card ?? ''}`);
  say(`TOKENS\t${p.id}\t${seed}\t${sc.made.join(',')}`);
  say(`BOARD\t${JSON.stringify(board(box.s, p.id, seed, secs, seats))}`);
  for (const n of sc.notes) say(`NOTE\t${p.id}\t${seed}\t${n}`);
}
function games(v, part, of, limit, ms) {
  v.tables.forEach((t, i) => {
    if (i % of !== part) return;
    const seats = SEATS[4], decks = {}, left = []; let asked = 0;
    t.seats.forEach((d, k) => {
      const q = v.decks[d], out = decks[seats[k]] = [];
      for (const c of q.commanders) { asked++; const w = bad(c); if (!full(c) || !E.cardSupport(catalog.get(full(c))).playable) left.push(c); if (full(c)) out.push({ name: full(c), count: 1, commander: true }); }
      for (const [n, c] of q.cards) { if (q.commanders.some((x) => same(x, n))) continue; asked += c; const f = full(n); if (!f || !E.cardSupport(catalog.get(f)).playable) { left.push(n); continue; } out.push({ name: f, count: c }); }
      // a left-out card is replaced by one more of the deck's own basic lands, so decks stay at 100 cards
      const gap = 100 - out.reduce((a, b) => a + b.count, 0), basics = out.filter((x) => ['Plains', 'Island', 'Swamp', 'Mountain', 'Forest', 'Wastes'].includes(x.name));
      if (gap > 0) { if (basics.length) for (let g = 0; g < gap; g++) basics[g % basics.length].count++; else out.push({ name: 'Wastes', count: gap }); }
    });
    const t0 = cpu(); let casts = 0, n = 0, refused = 0, end = 'finished', why = '', s;
    try {
      s = E.createGame({ catalog, players: seats, decks, seed: 1000 + (t.index ?? i), startingLife: 40, mulligan: true }); let queue = [], qp = null;
      while (!s.game.result) {
        if (cpu() - t0 > limit) { end = 'time'; break; }
        const pid = A.actorOf(s); if (!pid) { end = 'error'; why = 'nobody to act'; break; }
        if (qp !== pid) queue = [];
        if (!queue.length) { queue = A.decide(s, pid, { budgetMs: ms }) ?? [A.fallback(s)]; qp = pid; }
        const a = queue.shift(); let r = a ? E.applyAction(s, a) : { error: 'no move' };
        if (r.error) { refused++; if (refused < 4) why += r.error.slice(0, 90) + '; '; queue = []; r = E.applyAction(s, A.fallback(s)); if (r.error) { end = 'error'; why += 'STOPPED: ' + r.error; break; } } else if (a.type === 'cast') casts++;
        s = r.state; if (s.game.log.length > 400) s.game.log = s.game.log.slice(-50); n++;
      }
    } catch (e) { end = 'error'; why += 'STOPPED: ' + String(e.message).slice(0, 160); }
    say(JSON.stringify({ table: t.table, kind: t.kind, end, seconds: cpu() - t0, decisions: n, refused, casts, turns: s?.game.turn, winner: s?.game.result ? seats.indexOf(s.game.result.winner) : null, life: s && seats.map((x) => s.life[x]), cards: asked, missing: left, ...(why ? { why } : {}) }));
  });
}
const [file, mode, ...a] = process.argv.slice(2), v = JSON.parse(readFileSync(file, 'utf8'));
if (mode === 'games') games(v, +a[0], +a[1], +a[2], +a[3]);
else { const ai = mode === 'ai', seeds = ai ? +a[0] : 1, part = ai ? +a[1] : 0, of = ai ? +a[2] : 1, ms = ai ? +a[3] : 0, only = ai ? a[4] : a[0];
  v.forEach((p, k) => { if (k % of !== part || (only && p.id !== only)) return; for (let seed = 1; seed <= seeds; seed++) try { run(p, seed, ai, ms, !!only); } catch (e) { say(`ERROR\t${p.id}\t${e.message}`); if (only) say(e.stack); if (e.message.startsWith('not loadable')) break; } }); }
