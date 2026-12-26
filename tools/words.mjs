// Shared by the loaders for the JavaScript engines: reads the script's words the same way in each.
export const front = (n) => String(n ?? '').split(' // ')[0].toLowerCase();
export const same = (a, b) => front(a) === front(b) || String(a).toLowerCase() === String(b).toLowerCase();
export const say = (t) => process.stdout.write(t + '\n');
export const cpu = () => { const u = process.cpuUsage(); return (u.user + u.system) / 1e6; };
export const NAMED = { upkeep: 1, draw: 2, main1: 3, combat_begin: 4, attackers: 5, blockers: 6, damage: 7, main2: 9, end: 10 };
/** The script of one position and the answers it gives. `v` views the engine: turn(), place(), quiet(), active(). */
export class Words {
  constructor(p, v) {
    this.p = p; this.v = v; this.todo = [...(p.script ?? [])]; this.now = {}; this.standing = p.choices ?? []; this.targets = []; this.notes = [];
    this.used = new Map(); this.played = new Set(); this.start = v.turn(); this.scripted = this.todo.length > 0; this.made = []; this.why = '';
    this.last = Math.max(0, ...this.todo.map((t) => t.turn ?? 0)); this.attacks = this.todo.some((t) => t.do === 'attack');
  }
  note(t) { if (!this.notes.includes(t)) this.notes.push(t); }
  words() { return [...(this.now.choices ?? []), ...this.standing]; }
  says(t) { return this.words().some((w) => w.toLowerCase().includes(t.toLowerCase())); }
  how() { return (this.now.how ?? '').toLowerCase(); }
  due(n) { const late = n.turn ?? 0; const st = n.step ?? (late > 0 && !['attack', 'block'].includes(n.do) ? 'main1' : undefined); return this.v.turn() === this.start + late && (st === undefined || NAMED[st] === this.v.place()); }
  begin(n) { this.todo.splice(this.todo.indexOf(n), 1); this.now = n; this.used.clear(); if (n.card) this.played.add(front(n.card)); this.targets = [...(n.targets ?? [])]; }
  ranked(names, max) {
    const out = [];
    for (const c of this.words().slice().sort((a, b) => (this.used.get(a) ?? 0) - (this.used.get(b) ?? 0))) {
      const l = c.toLowerCase(), many = ['both', 'three', 'two', 'seven'].some((x) => l.includes(x)), hit = [];
      names.forEach((nm, i) => {
        const n = front(nm); let at = -1;
        if (n) { for (let k = l.indexOf(n); k >= 0; k = l.indexOf(n, k + 1)) if (k === 0 || !/[a-z]/.test(l[k - 1])) { at = k; break; } if (at < 0 && n.includes(',')) at = l.indexOf(n.split(',')[0]); }
        if (at >= 0 && !out.includes(i) && (many || !hit.some((h) => h[0] === at))) hit.push([at, i]);
      });
      hit.sort((a, b) => a[0] - b[0] || a[1] - b[1]);
      const before = out.length;
      for (const [, i] of hit) if (out.length < max) out.push(i);
      if (out.length > before) { this.used.set(c, (this.used.get(c) ?? 0) + 1); if (!before) break; }
    }
    return out;
  }
  asked(source, text) {
    const l = text.toLowerCase();
    if (/unless (that player|its controller|they) pays?/.test(l)) return true;
    const k = `pay for ${front(source)}:`, x = this.words().map((w) => w.toLowerCase()).find((w) => source && w.includes(k));
    if (x && /pay|unless/.test(l)) return x.includes(': yes');
    if (l.includes('command zone')) return !this.says('keep it in hand');
    const pay = l.replace('without paying', 'for free').includes('pay') || l.includes('unless');
    if (this.says('never')) return false;
    if (pay) return this.says(': yes') && !(this.says('pay') && this.says(': no'));
    return this.says(': yes') || !(this.says(': no') && !this.says('pay'));
  }
  atCheck() {
    const t = this.v.turn(), p = this.v.place(), quiet = this.v.quiet(), later = t > this.start + this.last, c = this.p.check_at;
    if (c.startsWith('turn:')) { const [, a, b] = c.split(':'); const at = this.start + Number(a), st = b ? NAMED[b] : 3; return t > at || (t === at && p >= st && quiet); }
    if (c === 'after_script') return later || (!this.todo.length && quiet && t === this.start + this.last && (!this.attacks || p > 8));
    if (c === 'end_of_turn') return later || (quiet && p === 10);
    if (c === 'next_turn') return t > this.start && ((quiet && p >= 1) || p > 1);
    if (c === 'next_main') return t > this.start && quiet && p === 3;
    const seat = Number(c.split(':')[1]); return (later && quiet && this.v.active() === seat && p === 10) || t > this.start + 5;
  }
  /** Best lines of text (modes, abilities) for the script's words. */
  score(ab, t) { t = t.replace(/\u2212/g, '-').toLowerCase(); ab = (ab ?? '').replace(/\u2212/g, '-').toLowerCase(); if (!ab) return 0; let v = t.startsWith(ab) ? 120 : t.includes(ab) ? 100 : 0; for (const w of ab.split(/[^a-z0-9]+/)) if (w.length > 3 && t.includes(w)) v += 6; const c = ab.indexOf(':'); if (c > 0 && c < 5 && t.startsWith(ab.slice(0, c + 1))) v += 60; return v; }
  modeScore(t) { const ws = [...(this.now.choices ?? []), this.how(), this.now.about ?? ''].join(' ').toLowerCase().split(/[^a-z0-9+\-/]+/).filter((w) => w.length > 3); t = t.toLowerCase(); return ws.filter((w) => t.includes(w)).length; }
}
export const K = { '+1/+1': 'P1P1', '-1/-1': 'M1M1' };
export const counters = (c) => `[${Object.entries(c ?? {}).filter((k) => k[1] > 0).map(([k, v]) => `${K[k] ?? k.toUpperCase()} x ${v}`).join(', ')}]`;
