// Penalty recorder for Spellbook Table. It adds listeners to one game object and its four players and only reads.
// The engine's look-ahead plays on copies of the game, which don't get the listeners.
export async function makeRecorder(J) {
  const { needsTargetIn } = await import(J + 'effects.js'), { legalTargets } = await import(J + 'resolve.js');
  const C50 = await import(J + 'cards50.js');
  const isCounter = (o) => (o.fx.spell || []).some((e) => e.k === 'counter');
  const KW = ['flying', 'reach', 'menace', 'trample', 'deathtouch', 'indestructible', 'hexproof', 'double strike'];
  const plain = (n) => String(n ?? '').split(' // ')[0].replace(/ Token$/i, '');
  const nm = (o) => plain(o.card?.name);

  return function record(g, rows) {
    const life = g.players.map((p) => p.life), ctx = [], sid = new Map(), last = new Map(), hitBy = new Map(), lastBad = [], reported = new Set(), gone = new Map();
    let why = null, cost = null, extra = false, dmg = null, decl = null, block = null, shrink = new Map(), inSba = false, fetching = false, cycling = false, ending = false;
    const add = (r) => { rows.push(r); return r; };
    const ref = (o) => ({ id: idOf(o), name: nm(o), seat: o.controller });
    const idOf = (o) => (o.zone !== 'battlefield' && sid.has(o) ? 's' + sid.get(o) : o.iid);
    const cause = () => { const c = ctx.at(-1); return c && c.src?.card ? { name: nm(c.src), seat: c.p.idx } : null; };
    const state = () => g.alive().map((p) => ({
      seat: p.idx, life: p.life, hand: p.hand.map(nm), library: p.library.length,
      board: p.battlefield.filter((o) => !o.phasedOut).map((o) => {
        const b = { id: o.iid, name: o.faceDown ? 'face-down creature' : nm(o), tapped: !!o.tapped, keywords: KW.filter((k) => g.has(o, k)) };
        if (g.has(o, 'unblockable')) b.keywords.push("can't be blocked");
        if (o.fx.type.creature) { b.power = g.power(o); b.toughness = g.toughness(o); }
        return b;
      }),
    }));
    // Life lost or gained other than by damage. The engine changes the number first and then tells.
    const syncLife = (paidBy) => {
      for (const p of g.players) {
        const d = p.life - life[p.idx]; if (!d) continue;
        life[p.idx] = p.life;
        const r = { e: 'life', seat: p.idx, amount: d };
        if (cost && d < 0 && cost.p === p) { r.paid = true; if (cost.o) { r.name = nm(cost.o); r.by_seat = p.idx; } }
        else if (dmg?.src && d > 0) { r.name = nm(dmg.src); r.by_seat = p.idx; }   // lifelink
        else if (fetching && d < 0 && !ctx.length) { r.paid = true; r.name = nm(fetching); r.by_seat = p.idx; }
        else { const c = cause(); if (c) { r.name = c.name; r.by_seat = c.seat; } }
        add(r); if (d < 0) lastBad[p.idx] = r;
      }
    };
    const targetsOf = (item) => [...(item.targets || []), item.auraTarget && { obj: item.auraTarget }].filter((t) => t && !t.none).map((t) => (t.player != null ? { player: t.player } : t.spell ? { id: 's' + t.spell.sid, name: nm(t.spell.o), seat: t.spell.p.idx } : t.obj ? ref(t.obj) : null)).filter(Boolean);
    const quiet = (f, no) => { const a = g.payingFor, b = g.targetSrc, c = g.castChoice50; try { return f(); } catch { return no; } finally { g.payingFor = a; g.targetSrc = b; g.castChoice50 = c; } };
    // Has it a legal target? The engine's own list, as its players use it.
    const aims = (p, o, fx) => {
      if (fx.type.permanent || fx.type.aura) return true;
      const can = (x) => {
        if (!needsTargetIn(x, g.rules)) return true;
        if (['counter', 'counterAbility', 'copySpell'].includes(x.k)) return g.stack.length > 0;
        const prev = g.targetSrc; g.targetSrc = o;
        try { const r = legalTargets(g, p, x, o); return !!(r.objs?.length || r.players?.length) || !!x.upTo; } finally { g.targetSrc = prev; }
      };
      return fx.modes ? fx.modes.modes.some((m) => m.every(can)) : (fx.spell || []).every(can);
    };
    const couldRespond = (item) => {
      const out = {};
      for (const q of g.alive()) {
        if (q === item.p) continue;
        out[q.idx] = item.o.fx.splitSecond ? [] : q.hand.filter((o) => (o.fx.type.instant || isCounter(o)) && quiet(() => g.canCast(q, o) && (isCounter(o) ? !(g.rules >= 19 && item.uncounterable) && !item.o.fx.uncounterable && q.agent.fits(o, item.o, g, item) : aims(q, o, o.fx)), false)).map(nm);
      }
      return out;
    };
    const playable = (p) => {
      const out = [], put = (o, name, kind, zone, x) => { const r = { name: plain(name), kind }; if (zone !== 'hand') r.from = zone; if (x) r.x = true; out.push(r); };
      const lands = quiet(() => p.landsPlayed < g.landDrops(p), false);
      for (const zone of ['hand', 'command', 'graveyard', 'exile', 'library']) for (const o of zone === 'library' ? p.library.slice(-1) : p[zone]) {
        if (o.fx.type.land) {
          if (lands && (zone === 'hand' || quiet(() => (zone === 'library' ? g.topPlayable(p, o) : zone === 'graveyard' ? g.gyLandOk(p, o) : zone === 'exile' && o.mayPlay?.p === p.idx && o.mayPlay.until >= g.turn && !o.mayPlay.castOnly), false))) put(o, o.card.name, 'land', zone);
          continue;
        }
        const x = (c) => /\{X\}/i.test(c.manaCost || '');
        if (quiet(() => g.canCast(p, o) && aims(p, o, o.fx), false)) put(o, o.card.name, o.isCommander && zone === 'command' ? 'commander' : 'spell', zone, x(o.card));
        else if (quiet(() => g.faceCastMode(p, o) && aims(p, o, o.card.altFace.fx), false)) put(o, o.card.altFace.name, 'spell', zone, x(o.card.altFace));
        else if (lands && zone === 'hand' && quiet(() => g.canPlayBackLand(p, o), false)) put(o, o.card.altFace.name, 'land', zone);
      }
      for (const eq of p.battlefield) if (eq.fx.type.equipment && eq.fx.equip && quiet(() => p.battlefield.some((c) => c !== eq && c !== eq.attachedTo && c.fx.type.creature && g.canTarget(p, c, eq)) && !!g.planPayment(p, g.equipCost(p, eq), 0), false)) put(eq, eq.card.name, 'equip', 'hand');
      return out;
    };
    const couldAttack = (p) => {
      const l = [];
      for (const o of p.battlefield) {
        if (!g.canAttack(o)) continue;
        let to = g.opponents(p).filter((q) => {
          if (g.has(o, 'flying') && q.battlefield.some((s) => s.fx.noFlyAttack)) return false;
          if (q.battlefield.some((s) => s.fx.noAttackNamed26 && o.card.name.toLowerCase() === s.fx.noAttackNamed26)) return false;
          if (g.rules >= 50 && C50.attackBan50(g, o, q.idx)) return false;
          if (o.fx.attackOnce25 && o.attackedPlayers25?.turn === g.turn && o.attackedPlayers25.list.includes(q.idx)) return false;
          const tax = q.battlefield.reduce((s, x) => s + (x.fx.attackTax || 0) + (x.fx.attackTaxDyn ? g.countControlled(q, x.fx.attackTaxDyn) : 0) + C50.attackTax50(g, x), 0);
          return !tax || quiet(() => !!g.planPayment(p, { generic: tax, pips: [], x: 0 }), false);
        }).map((q) => q.idx);
        if (o.goaded && o.goaded.until >= g.turn && to.some((s) => s !== o.goaded.by)) to = to.filter((s) => s !== o.goaded.by);
        if (to.length) l.push({ id: o.iid, to });
      }
      return l;
    };
    const flushAttack = () => {
      if (!decl) return; const d = decl; decl = null;
      d.attackers = g.players[d.seat].battlefield.filter((o) => o.attacking != null).map((o) => ({ id: o.iid, name: nm(o), power: g.power(o), toughness: g.toughness(o), to: o.attacking, ...(o.attackingObj ? { at: { id: o.attackingObj.iid, name: nm(o.attackingObj) } } : {}) }));
      add(d);
    };
    const countered = (c) => { for (const it of g.stack) if (it.countered && !it.ability && !reported.has(it)) { reported.add(it); const r = { e: 'countered', id: 's' + it.sid, name: nm(it.o) }; if (c) { r.by_name = c.name; r.by_seat = c.seat; } add(r); } };
    const wrap = (k, f) => { const old = g[k].bind(g); g[k] = (...a) => f(old, ...a); };

    wrap('emit', (old, ev, d) => {
      if (ev === 'life' && dmg && d.d < 0 && d.p === dmg.q) { life[d.p] += d.d; dmg.q = -1; const r = old(ev, d); return r; }
      const r = old(ev, d);
      if (ev === 'life') syncLife();
      else if (ev === 'turn') { add({ e: 'turn', n: g.turn, seat: d.idx, extra, state: state() }); }
      else if (ev === 'hit' && dmg?.o && dmg.o.iid === d.iid) { hitBy.set(d.iid, dmg.src ? { name: nm(dmg.src), seat: dmg.src.controller } : null); add({ e: 'damage', ...(dmg.src ? { id: idOf(dmg.src), name: nm(dmg.src), seat: dmg.src.controller } : {}), to: ref(dmg.o), amount: d.n, combat: dmg.combat }); }
      else if (ev === 'cast') {
        const it = g.stack.at(-1); if (it?.o !== d.o || d.o.spellCopy) return r;
        sid.set(d.o, it.sid);
        add({ e: 'cast', seat: d.p.idx, id: 's' + it.sid, name: nm(d.o), ...(/\{X\}/i.test(d.o.card.manaCost || '') ? { x: it.x || 0 } : {}), targets: targetsOf(it), from: d.o.castFrom, could_respond: couldRespond(it) });
        countered(null);
      }
      return r;
    });
    wrap('fire', (old, ev, i) => { if (ev === 'landPlay') add({ e: 'land', seat: i.p, id: i.o.iid, name: nm(i.o) }); return old(ev, i); });
    wrap('damagePlayer', (old, q, n, src, combat) => {
      const s = g.players[src?.controller], b = s?.stats.damage ?? 0, at = rows.length, was = dmg;
      dmg = { q: q.idx, src };
      try { return old(q, n, src, combat); } finally {
        dmg = was; const k = (s?.stats.damage ?? 0) - b;
        if (k > 0) { const r = { e: 'damage', id: idOf(src), name: nm(src), seat: src.controller, to: { player: q.idx }, amount: k, combat: !!combat }; rows.splice(at, 0, r); lastBad[q.idx] = r; }
      }
    });
    wrap('damageObj', (old, o, n, src, combat = false) => { const was = dmg; dmg = { o, src, combat: !!combat }; try { return old(o, n, src, combat); } finally { dmg = was; } });
    const during = (w) => (old, ...a) => { const was = why; why = w(...a); try { return old(...a); } finally { why = was; } };
    wrap('destroy', during(() => ({ why: 'destroy' })));
    wrap('sacrifice', during(() => ({ why: 'sacrifice' })));
    wrap('move', (old, o, to, opts) => {
      if (o.zone !== 'battlefield') {
        if (to === 'command' && gone.has(o)) { gone.get(o).to = 'command'; gone.delete(o); }
        if (to === 'battlefield') gone.delete(o);
        return old(o, to, opts);
      }
      const r = { e: 'leave', ...ref(o) }, w = why, isC = o.fx.type.creature, t = isC ? g.toughness(o) : 0, was = why;
      let c = cause();
      if (w) { r.why = w.why; } else if (inSba) {
        c = null;
        if (isC && t <= 0) { r.why = 'toughness'; c = shrink.get(o.iid) ?? null; }
        else if (isC && to === 'graveyard' && (o.damage >= t || o.deathtouched)) { r.why = 'damage'; c = hitBy.get(o.iid) ?? null; }
        else r.why = o.fx.saga && o.lore >= o.fx.saga.length ? 'sacrifice' : 'other';
      } else r.why = to === 'graveyard' && (cost || fetching) ? 'sacrifice' : to === 'exile' ? 'exile' : to === 'hand' || to === 'library' ? 'bounce' : 'other';
      if (cost) c = cost.o ? { name: nm(cost.o), seat: cost.p.idx } : null;
      if (c) { r.by_name = c.name; r.by_seat = c.seat; }
      add(r); why = null;
      try { return old(o, to, opts); } finally { why = was; r.to = o.zone === 'gone' || o.zone === 'battlefield' ? to : o.zone; if (o.isCommander) gone.set(o, r); }
    });
        wrap('sbaPass', (old) => { const was = inSba; inSba = true; try { return old(); } finally { inSba = was; } });
    wrap('playLand', async (old, p, o) => { const was = fetching; fetching = o; try { return await old(p, o); } finally { fetching = was; } });
    const paying = (k, f) => wrap(k, (old, ...a) => { const was = cost; cost = f(...a); const end = () => { syncLife(); cost = was; }; let r; try { r = old(...a); } catch (e) { end(); throw e; } if (r?.then) return r.finally(end); end(); return r; });
    paying('commitPayment', (p) => ({ p, o: g.payingFor?.o ?? null }));
    paying('payCosts', (p, o, c, spell) => ({ p, o: spell || o }));
    wrap('discard', (old, p, cards, w) => { for (const c of cards) add({ e: 'discard', seat: p.idx, name: nm(c), why: cost || cycling ? 'cost' : ending && w === null ? 'hand size' : w === null && g.payingFor && !ctx.length ? 'cost' : 'effect' }); return old(p, cards, w); });
    wrap('cycle', async (old, p, o) => { cycling = true; try { return await old(p, o); } finally { cycling = false; } });
    const effect = (k) => wrap(k, async (old, p, src, ...a) => {
      ctx.push({ p, src }); const c = cost, w = why, f = fetching, y = cycling; cost = null; why = null; fetching = false; cycling = false;
      try { return await old(p, src, ...a); } finally {
        syncLife(); countered({ name: nm(src), seat: p.idx });
        for (const o of g.alive().flatMap((q) => q.battlefield)) if (o.fx.type.creature) { if (g.toughness(o) <= 0) { if (!shrink.has(o.iid)) shrink.set(o.iid, { name: nm(src), seat: p.idx }); } else shrink.delete(o.iid); }
        ctx.pop(); cost = c; why = w; fetching = f; cycling = y;
      }
    });
    effect('runEffects');
    wrap('doEffect', async (old, p, src, ...a) => { const r = await old(p, src, ...a); countered({ name: nm(src), seat: p.idx }); return r; });
    wrap('priority', async (old, item) => {
      if (item.ability && item.kind === 'ability' && !item.loopStart && !item.effects.every((e) => e?.k === 'addMana' || e?.k === 'addManaN')) {
        const eq = item.label === 'equip' || item.label === 'reconfigure';
        add({ e: 'activate', ...ref(item.o), seat: item.p.idx, targets: targetsOf(item), ...(eq ? { equip: true } : {}) });
      }
      const f = fetching; fetching = false; const cy = cycling; cycling = false; const e = ending; ending = false;
      const c = cost; cost = null;
      try { return await old(item); } finally { countered(null); fetching = f; cycling = cy; ending = e; cost = c; }
    });
    wrap('ping', async (old, p, o, targets) => { if (o.zone === 'battlefield' && o.counters) add({ e: 'activate', ...ref(o), seat: p.idx, targets: targets.map((t) => (t.player != null ? { player: t.player } : ref(t.obj))) }); return old(p, o, targets); });
    wrap('crew', async (old, p, v, crew) => { const at = rows.length, r = await old(p, v, crew); if (r) rows.splice(at, 0, { e: 'activate', ...ref(v), seat: p.idx, targets: [] }); return r; });
    wrap('sacTo', async (old, p, outlet, victim, w) => { const at = rows.length, was = why; why = { why: 'sacrifice' }; const n = outlet.fx.sacOutlet?.effects?.length; let r; const c = cost; cost = { p, o: outlet }; try { r = await old(p, outlet, victim, w); } finally { why = was; cost = c; } if (r && !n) add({ e: 'activate', ...ref(outlet), seat: p.idx, targets: [] }); return r; });
    wrap('extraTurns45', async (old, p) => { extra = true; try { return await old(p); } finally { extra = false; } });
    wrap('beat', async (old, w) => { flushAttack(); return old(w); });
    wrap('blockKeywords', (old, q, attackers) => {
      const b = block?.q === q ? block.l : []; block = null;
      add({ e: 'block', seat: q.idx, blocks: attackers.flatMap((a) => a.blockedBy.map((x) => ({ blocker: x.iid, attacker: a.iid }))), could_block: b });
      return old(q, attackers);
    });
    wrap('endSteps', async (old, p) => {
      if (!g.over && !p.lost) add({ e: 'main_end', seat: p.idx, playable: playable(p), lands_played: p.landsPlayed, mana_left: quiet(() => g.availableMana(p), null) });
      ending = true; try { return await old(p); } finally { ending = false; }
    });
    wrap('lose', (old, q, reason, rule) => {
      const was = q.lost, seatName = g.players.find((p) => p !== q && String(reason).startsWith(p.name)); syncLife();
      const at = rows.length, r = old(q, reason, rule);
      if (!was && q.lost) {
        const why = /life total/.test(reason) ? 'life' : /empty library$/.test(reason) ? 'library' : /poison/.test(reason) ? 'poison' : /combat damage from/.test(reason) ? 'commander damage' : 'card';
        const x = { e: 'lose', seat: q.idx, why, life: q.life }, b = lastBad[q.idx];
        if (why === 'life' && b) { if (b.name) x.by_name = b.name; const s = b.e === 'damage' ? b.seat : b.by_seat; if (s != null) x.by_seat = s; }
        if (why === 'commander damage') { x.by_name = String(reason).split('combat damage from ')[1].split(' // ')[0]; const c = g.players.find((p) => p !== q && Object.keys(q.cmdDamage).some((i) => q.cmdDamage[i] >= 21 && g.objects.get(+i)?.owner === p.idx)); if (c) x.by_seat = c.idx; }
        if (why === 'card') { const c = cause(); if (c) { x.by_name = c.name; x.by_seat = c.seat; } else if (seatName) x.by_seat = seatName.idx; x.how = String(reason).replace(/^.* won with /, 'combo: '); }
        rows.splice(at, 0, x);
      }
      return r;
    });
    for (const p of g.players) {
      const a = p.agent, da = a.declareAttackers, db = a.declareBlockers;
      a.declareAttackers = function (g2, me) { if (g2 === g) { decl = { e: 'attack', seat: me.idx, could_attack: couldAttack(me), state: state() }; } return da.call(this, g2, me); };
      a.declareBlockers = function (g2, q, attackers) {
        if (g2 === g) block = { q, l: q.battlefield.filter((b) => b.fx.type.creature).map((b) => ({ id: b.iid, name: nm(b), power: g.power(b), toughness: g.toughness(b), attackers: attackers.filter((x) => g.canBlock(b, x)).map((x) => x.iid) })).filter((b) => b.attackers.length) };
        return db.call(this, g2, q, attackers);
      };
    }
    return { finish() { flushAttack(); syncLife(); } };
  };
}
