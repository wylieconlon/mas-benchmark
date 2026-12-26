// Records Kitchen Table's own games in the format of docs/games.md.
//   SRC=ENGINE_FOLDER node record.mjs tables.json OUTDIR SECONDS MS TABLE...
// The player and rules are the engine's own. The only change to the engine is one line in recordEvent that hands us its damage
// events (`globalThis.__events?.push(event)`), read only while a real move is applied. Asking what a player could do calls the
// engine's own legalActions and payableActions, on states it never changes; that time is not counted in SECONDS.
import { readFileSync, writeFileSync, appendFileSync, existsSync, renameSync } from 'node:fs';
import { gzipSync } from 'node:zlib';
const ROOT = process.env.SRC + '/';
const E = await import(ROOT + 'game/engine.js'), A = await import(ROOT + 'game/ai.js'), { loadCatalog } = await import(ROOT + 'src/catalog.js');
const catalog = await loadCatalog(ROOT + 'data/oracle-cards.jsonl.gz');
const front = (n) => String(n ?? '').split(' // ')[0].toLowerCase(), same = (a, b) => front(a) === front(b);
const by = new Map(); for (const [n, c] of catalog) { if (c.layout === 'art_series' || c.layout === 'token' || c.layout === 'double_faced_token' || /^Token|^Card$/.test(c.type_line)) continue; by.set(n.toLowerCase(), n); } for (const n of [...by.values()]) if (!by.has(front(n))) by.set(front(n), n);
const full = (n) => by.get(n.toLowerCase()) ?? by.get(front(n));
const cpu = () => { const u = process.cpuUsage(); return (u.user + u.system) / 1e6; };
const SEATS = ['you', 'left', 'across', 'right'], seat = (p) => SEATS.indexOf(p);
const WORDS = ['flying', 'reach', 'menace', 'trample', 'deathtouch', 'indestructible', 'hexproof', 'double strike'];

const find = (s, id) => s.objects.find((o) => o.id === Number(id));
const title = (s, o) => { const c = s.game.cards?.[o.id]; return c?.faces?.[0]?.name ?? o.name; };
const live = (s) => SEATS.filter((p) => !(s.game.eliminated ?? []).includes(p));
const pt = (s, o) => { if (!o.types.includes('creature')) return {}; const v = E.aiPowerToughness(s, o.id); return { power: v.power, toughness: v.toughness }; };
/** The log lines a move added: the engine keeps only the last 300 and counts them all in logSeq */
const fresh = (b, s) => { const n = (s.game.logSeq ?? s.game.log.length) - (b.game.logSeq ?? b.game.log.length); return n > 0 ? s.game.log.slice(-n) : []; };
const thing = (s, id) => { const o = find(s, id); return o ? { id: o.id, name: title(s, o), seat: seat(o.controller) } : { id }; };
const table = (s) => live(s).map((p) => ({
  seat: seat(p), life: s.life[p],
  hand: s.objects.filter((o) => o.zone === 'hand' && o.controller === p).map((o) => title(s, o)),
  library: s.objects.filter((o) => o.zone === 'library' && o.controller === p).length,
  board: s.objects.filter((o) => o.zone === 'battlefield' && o.controller === p).map((o) => ({ id: o.id, name: title(s, o), ...pt(s, o), tapped: !!o.status?.tapped, keywords: WORDS.filter((w) => E.aiHasKeyword(s, o.id, w)) })),
}));
/** What `p` could play and pay for if it had priority now */
function could(s, p) {
  const open = { ...s, game: { ...s.game, priority: p, passed: [] } };
  return [...E.legalActions(open).filter((a) => a.player === p), ...A.payableActions(open, p)];
}
const isEquip = (s, a) => { const c = s.game.cards[a.objectId]; return a.type === 'activate' && !!(c && E.__plansFor(c).abilities[a.abilityIndex]?.equip); };
function playable(s, p) {
  const out = new Map();
  for (const a of could(s, p)) {
    const o = find(s, a.objectId); if (!o) continue;
    const kind = a.type === 'playLand' ? 'land' : a.type === 'cast' ? (o.zone === 'command' ? 'commander' : 'spell') : isEquip(s, a) ? 'equip' : null;
    if (!kind || out.has(o.id + kind)) continue;
    out.set(o.id + kind, { name: title(s, o), kind, ...(kind !== 'equip' && kind !== 'commander' && o.zone !== 'hand' ? { from: o.zone } : {}), ...(kind !== 'equip' && /\{X\}/.test(s.game.cards[o.id]?.mana_cost ?? '') ? { x: true } : {}) });
  }
  return [...out.values()];
}

/** The events of one applied move, from the state before, the state after, the engine's damage events and its new log lines */
function events(B, a, S, seen, log, mem) {
  const out = [], own = (id) => find(B, id) ?? find(S, id), g = B.game;
  const act = a.objectId != null ? own(a.objectId) : null, actor = a.player ?? g.priority;
  const targets = Object.values(a.targets ?? {}).flat().concat(a.kaboomTargets ?? []).map((v) => {
    if (SEATS.includes(v)) return { player: seat(v) };
    const it = typeof v === 'string' ? B.stack.find((x) => x.id === v) : null;
    return it ? { id: it.sourceId, name: thing(B, it.sourceId).name ?? it.name, seat: seat(it.controller) } : thing(B, v);
  });
  if (a.type === 'cast') out.push({ e: 'cast', seat: seat(actor), id: act.id, name: title(B, act), ...(a.xPaid != null && /\{X\}/.test(g.cards[act.id]?.mana_cost ?? '') ? { x: a.xPaid } : {}), targets, from: act.zone, cast: true });
  if ((a.type === 'activate' && !a.mana) || a.type === 'loyalty' || a.type === 'cycle') out.push({ e: 'activate', seat: seat(actor), id: act.id, name: title(B, act), targets, ...(isEquip(B, a) ? { equip: true } : {}) });
  if (a.type === 'playLand') out.push({ e: 'land', seat: seat(actor), id: act.id, name: title(B, act) });
  if (a.type === 'declareAttackers') {
    const gate = E.legalActions(B).find((x) => x.type === 'declareAttackers'), who = gate.defenders.filter((d) => SEATS.includes(d)).map(seat);
    out.push({ e: 'attack', seat: seat(actor), attackers: (a.attackers ?? []).map((id) => { const o = find(B, id), to = S.game.combat.attackTargets?.[id] ?? a.attackTargets?.[id]; return { id: o.id, name: title(B, o), ...pt(S, find(S, id) ?? o), to: seat(E.defenderOf(S, id)), ...(typeof to === 'number' ? { at: thing(B, to) } : {}) }; }), could_attack: gate.candidates.map((c) => ({ id: c.id, to: who })), state: table(B) });
  }
  if (a.type === 'declareBlockers') {
    const gate = E.legalActions(B).find((x) => x.type === 'declareBlockers'), can = new Map();
    for (const t of gate.attackers) for (const c of t.candidates) { if (!can.has(c.id)) can.set(c.id, { id: c.id, name: title(B, find(B, c.id)), power: c.power, toughness: c.toughness, attackers: [] }); can.get(c.id).attackers.push(t.id); }
    out.push({ e: 'block', seat: seat(actor), blocks: Object.entries(a.blocks ?? {}).flatMap(([at, ids]) => ids.map((b) => ({ blocker: Number(b), attacker: Number(at) }))), could_block: [...can.values()] });
  }
  // the spell or ability that resolved in this move, if one did
  let item = g.pendingChoice ? B.stack.find((x) => x.id === g.pendingChoice.itemId) : null;
  if (!item && a.type === 'pass' && B.stack.length) { const top = B.stack.at(-1); if (!S.stack.some((x) => x.id === top.id) || S.game.pendingChoice?.itemId === top.id) item = top; }
  const src = item ? { name: thing(own(item.sourceId) === find(B, item.sourceId) ? B : S, item.sourceId).name ?? item.name, seat: seat(item.controller) } : null;
  const paying = ['cast', 'activate', 'playLand', 'cycle', 'payWard'].includes(a.type) && act ? { name: title(B, act), seat: seat(actor) } : null;
  const gone = new Set((S.game.eliminated ?? []).filter((p) => !(g.eliminated ?? []).includes(p)));
  for (const p of (g.eliminated ?? [])) gone.delete(p);
  if (S.game.turn !== B.game.turn) mem.damaged.clear();
  const lost = {};
  for (const e of seen) if (e.type === 'damage' && e.amount > 0) {
    const s = own(e.sourceId), name = s ? title(find(B, e.sourceId) ? B : S, s) : undefined, from = { name, seat: seat(e.sourceController) };
    const to = SEATS.includes(e.target) ? { player: seat(e.target) } : thing(find(B, e.target) ? B : S, e.target);
    out.push({ e: 'damage', id: e.sourceId, ...(name ? { name } : {}), seat: from.seat, to, amount: e.amount, combat: !!e.combat });
    if (SEATS.includes(e.target)) { lost[e.target] = (lost[e.target] ?? 0) + e.amount; mem.hurt[e.target] = from; } else mem.damaged.set(e.target, from);
  }
  for (const p of SEATS) {
    let left = (S.life[p] ?? 0) - (B.life[p] ?? 0) + (lost[p] ?? 0);
    for (const l of log) { const m = l.match(new RegExp(`^${p} gains (\\d+) life from (.+)$`)); if (m) { out.push({ e: 'life', seat: seat(p), amount: +m[1], name: m[2], by_seat: seat(p) }); left -= +m[1]; } }
    if (!left) continue;
    const who = paying && p === actor ? paying : src;
    out.push({ e: 'life', seat: seat(p), amount: left, ...(who ? { name: who.name, by_seat: who.seat } : {}), ...(who && who === paying && left < 0 ? { paid: true } : {}) });
    if (left < 0 && who) mem.hurt[p] = who;
  }
  for (const it of B.stack) { const m = it.kind === 'spell' && log.find((l) => l.startsWith(`${it.name} is countered by `)); if (m && !S.stack.some((x) => x.id === it.id)) out.push({ e: 'countered', id: it.sourceId, name: thing(B, it.sourceId).name ?? it.name, by_name: src?.name ?? m.split(' is countered by ')[1], ...(src ? { by_seat: src.seat } : {}) }); }
  const ops = JSON.stringify(item?.plan ?? {}), after = new Map(S.objects.map((o) => [o.id, o]));
  const sacrificed = new Set(seen.filter((e) => e.type === 'leaves' && e.sacrificed).map((e) => e.objectId));
  for (const o of B.objects) {
    const n = after.get(o.id);
    if (o.zone === 'battlefield' && n?.zone !== 'battlefield') {
      const owner = g.owners?.[o.id]; if (n?.zone === 'outside' || (owner && gone.has(owner)) || gone.has(o.controller)) continue;
      const name = title(B, o), dies = log.find((l) => l.startsWith(`${o.name} dies with `)), to = n?.zone;
      let why = 'other', from = paying && !src ? paying : src;
      if (sacrificed.has(o.id) || log.includes(`${o.controller} sacrifices ${o.name}`)) why = 'sacrifice';
      else if (dies && /damage$/.test(dies)) { why = 'damage'; from = mem.damaged.get(o.id) ?? null; }
      else if (dies) why = 'toughness';
      else if (to === 'exile') why = 'exile';
      else if (to === 'hand' || to === 'library') why = 'bounce';
      else if (/"type":"DESTROY/.test(ops)) why = 'destroy';
      else if (/"type":"SACRIFICE/.test(ops)) why = 'sacrifice';
      const zone = to ?? (['damage', 'toughness', 'destroy', 'sacrifice'].includes(why) ? 'graveyard' : undefined);
      out.push({ e: 'leave', id: o.id, name, seat: seat(o.controller), ...(zone ? { to: zone } : {}), why, ...(from ? { by_name: from.name, by_seat: from.seat } : {}) });
    }
    if (o.zone === 'hand' && n?.zone === 'graveyard' && a.type !== 'cycle') out.push({ e: 'discard', seat: seat(o.controller), name: title(B, o), why: paying ? 'cost' : 'effect' });
  }
  const order = [...(S.game.eliminated ?? [])].filter((p) => !(g.eliminated ?? []).includes(p));
  for (const p of order) {
    const l = log.find((x) => x.includes(p) && /is at 0 life|21 combat damage|loses by deck-out/.test(x)) ?? '';
    const why = l.includes('0 life') ? 'life' : l.includes('21 combat') ? 'commander damage' : l.includes('deck-out') ? 'library' : 'card', w = why === 'library' ? src : why === 'card' ? src : mem.hurt[p];
    out.push({ e: 'lose', seat: seat(p), why, ...(w ? { by_name: w.name, by_seat: w.seat } : {}), life: S.life[p] });
  }
  if (g.step === 'main2' && (S.game.step !== 'main2' || S.game.turn !== g.turn) && live(S).includes(g.active)) out.push({ e: 'main_end', seat: seat(g.active), ...(mem.playable ? { playable: mem.playable } : {}), lands_played: g.landPlayed[g.active] ? 1 : 0 });
  if (S.game.turn !== g.turn && !S.game.result) out.push({ e: 'turn', n: S.game.turn, seat: seat(S.game.active), extra: false, state: table(S) });
  return out;
}

function play(v, i, limit, ms, out) {
  const t = v.tables[i], decks = {}; let missing = 0;
  t.seats.forEach((d, k) => {
    const q = v.decks[d], mine = decks[SEATS[k]] = [], ok = (n) => full(n) && E.cardSupport(catalog.get(full(n))).playable;
    for (const c of q.commanders) { if (!ok(c)) missing++; if (full(c)) mine.push({ name: full(c), count: 1, commander: true }); }
    for (const [n, c] of q.cards) { if (q.commanders.some((x) => same(x, n))) continue; if (!ok(n)) { missing += c; continue; } mine.push({ name: full(n), count: c }); }
    // as in the first test: a card it can't play becomes one more of the deck's own basic lands
    const gap = 100 - mine.reduce((a, b) => a + b.count, 0), basics = mine.filter((x) => ['Plains', 'Island', 'Swamp', 'Mountain', 'Forest', 'Wastes'].includes(x.name));
    if (gap > 0) { if (basics.length) for (let g = 0; g < gap; g++) basics[g % basics.length].count++; else mine.push({ name: 'Wastes', count: gap }); }
  });
  const file = `${out}/${t.table}.jsonl`, write = (rows) => { if (rows.length) appendFileSync(file, rows.map((r) => JSON.stringify(r) + '\n').join('')); };
  writeFileSync(file, JSON.stringify({ e: 'game', engine: 'kitchen-table', setting: `${ms / 1000} s a decision`, version: '954b1058', table: t.table, seed: 1000 + (t.index ?? i), cards_left_out: missing, players: t.seats.map((d, k) => ({ seat: k, commanders: v.decks[d].commanders })) }) + '\n');
  let end = 'finished', why, s, spent = 0, began = false, last = cpu();
  const mem = { hurt: {}, damaged: new Map(), playable: null }, tick = (own) => { const now = cpu(); if (own) spent += now - last; last = now; };
  try {
    s = E.createGame({ catalog, players: SEATS, decks, seed: 1000 + (t.index ?? i), startingLife: 40, mulligan: true }); let queue = [], qp = null;
    while (!s.game.result) {
      if (spent > limit) { end = 'time'; why = `${limit} processor seconds`; break; }
      const pid = A.actorOf(s); if (!pid) { end = 'crash'; why = 'nobody is allowed to act'; break; }
      if (qp !== pid) queue = [];
      if (!queue.length) { queue = A.decide(s, pid, { budgetMs: ms }) ?? [A.fallback(s)]; qp = pid; }
      let a = queue.shift();
      const apply = (x) => { globalThis.__events = []; const r = x ? E.applyAction(s, x) : { error: 'no move' }; r.seen = globalThis.__events; globalThis.__events = null; return r; };
      let r = apply(a);
      if (r.error) { queue = []; a = A.fallback(s); r = apply(a); if (r.error) { end = 'crash'; why = r.error; break; } }
      tick(true);
      if (!began && s.game.step !== 'mulligan') { began = true; write([{ e: 'turn', n: s.game.turn, seat: seat(s.game.active), extra: false, state: table(s) }]); }
      if (began) {
        if (s.game.step === 'main2' && a.type === 'pass' && pid === s.game.active && !s.stack.length) mem.playable = playable(s, pid);
        const rows = events(s, a, r.state, r.seen, fresh(s, r.state), mem);
        for (const row of rows) if (row.cast) { delete row.cast; row.could_respond = Object.fromEntries(live(r.state).filter((p) => p !== pid).map((p) => [seat(p), [...new Map(could(r.state, p).filter((x) => x.type === 'cast').map((x) => [x.objectId, title(r.state, find(r.state, x.objectId))])).values()]])); }
        if (rows.some((x) => x.e === 'main_end')) mem.playable = null;
        write(rows);
      }
      tick(false); s = r.state;
    }
  } catch (e) { globalThis.__events = null; end = 'crash'; why = String(e.message).slice(0, 200); }
  write([{ e: 'end', end, winner: s?.game.result ? seat(s.game.result.winner) : null, ...(why ? { why } : {}), seconds: Math.round(spent * 10) / 10, turns: s?.game.turn }]);
  writeFileSync(file + '.gz', gzipSync(readFileSync(file))); console.log(t.table, end, Math.round(spent), s?.game.turn, why ?? '');
}
const [tables, out, limit, ms, ...wanted] = process.argv.slice(2), v = JSON.parse(readFileSync(tables, 'utf8'));
v.tables.forEach((t, i) => { if (wanted.includes(t.table) && !existsSync(`${out}/${t.table}.jsonl.gz`)) play(v, i, +limit, +ms, out); });
