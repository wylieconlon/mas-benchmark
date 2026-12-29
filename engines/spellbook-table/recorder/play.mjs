// node play.mjs MIX.json CARDS.json OUT SECONDS [table...]: plays the tables with the site's own players and records each game (REC=0: without the recorder).
import { readFileSync, writeFileSync, existsSync } from 'node:fs';
import { gzipSync } from 'node:zlib';
const J = (process.env.SRC + '/') + 'public/js/';
const { Game } = await import(J + 'engine.js'), { Agent, guessStyle, wantsLookahead } = await import(J + 'ai.js'), { normalize } = await import(J + 'scryfall.js');
const { makeRecorder } = await import('./rec.mjs'), record = await makeRecorder(J);
const [file, cards, out, limit, ...only] = process.argv.slice(2), v = JSON.parse(readFileSync(file, 'utf8')), REC = process.env.REC !== '0';
const front = (n) => String(n).split(' // ')[0].toLowerCase(), by = new Map();
for (const c of JSON.parse(readFileSync(cards, 'utf8'))) { by.set(c.name.toLowerCase(), c); if (!by.has(front(c.name))) by.set(front(c.name), c); }
const raw = (n) => by.get(n.toLowerCase()) ?? by.get(front(n)), cpu = () => { const u = process.cpuUsage(); return (u.user + u.system) / 1e6; };
const [part, of] = (process.env.PART ?? '0/1').split('/').map(Number);
for (const [i, t] of v.tables.entries()) {
  if (only.length ? !only.includes(t.table) : i % of !== part) continue;
  const dest = `${out}/${t.table}.jsonl.gz`; if (!only.length && existsSync(dest)) continue;
  const missing = [], rows = [];
  const seats = t.seats.map((d, k) => {
    const q = v.decks[d], cs = q.commanders.map((n) => normalize(raw(n)));
    const cards = q.cards.filter(([n]) => !q.commanders.some((x) => front(x) === front(n))).filter(([n]) => raw(n) || (missing.push(n), false)).map(([n, c]) => ({ card: normalize(raw(n)), qty: c }));
    const st = guessStyle({ commanders: cs, cards });
    return { playerName: ['you', 'left', 'across', 'right'][k], deckName: `deck${k}`, color: '#888', agent: new Agent(st, { noise: 0, lookahead: wantsLookahead(st, 0) }), commanders: cs, cards };
  });
  const t0 = cpu(); let end = 'finished', reason = '', g, rec; const err = console.error; console.error = (e) => { reason += String(e?.stack ?? e).split('\n').slice(0, 3).join(' ').slice(0, 300); };
  try {
    g = new Game(seats, { beat: async () => { if (cpu() - t0 > +limit) { const e = new Error('time'); e.name = 'Abort'; end = 'time'; throw e; } } }, { seed: 1000 + (t.index ?? i), noLearning: true, format: 'commander', maxRounds: 200 });
    if (REC) rec = record(g, rows);
    await g.run(); if (!g.over && end !== 'time') end = 'crash';
  } catch (e) { end = 'crash'; reason += String(e.message).slice(0, 200); } console.error = err;
  rec?.finish();
  const w = g?.winner, winner = end !== 'finished' || w == null ? null : typeof w === 'number' ? w : w.idx, seconds = Math.round((cpu() - t0) * 100) / 100;
  if (end === 'finished') reason = g.winReason ?? ''; if (end === 'time') reason = `${limit} CPU seconds`;
  if (REC) writeFileSync(dest, gzipSync([{ e: 'game', engine: 'Spellbook Table', setting: 'look-ahead on', version: '08f8827f', table: t.table, seed: 1000 + (t.index ?? i), players: t.seats.map((d, k) => ({ seat: k, commanders: v.decks[d].commanders })), cards_missing: missing }, ...rows, { e: 'end', end, winner, reason, seconds, ...(g?.roundLimit45 ? { round_limit: true } : {}) }].map((r) => JSON.stringify(r)).join('\n') + '\n'));
  console.log(JSON.stringify({ table: t.table, end, winner_seat: winner, seconds, turns: g?.turn, steps: g?.steps, life: g?.players.map((p) => p.life), reason, missing, errors: g?.logEntries.map((e) => e.html).filter((x) => /Simulator error/.test(x)).slice(0, 2) }));
}
