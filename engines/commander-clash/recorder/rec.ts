// What the engine reports to the recorder. Added file (packages/engine/src/rec.ts): it only reads the state and appends to
// `s.rec`, a list record.ts puts on the state just before one action of the real game and takes off after it. A state the
// player is only thinking about has no such list, so nothing is recorded there. Part of the state, so an action the engine
// undoes takes its events back too.
import { characteristics, controllerOf } from "./layers";
import { cantBeBlockedNow, potentialAttackers, attackProblem, attackTaxPer } from "./game";
type Any = any;

const KEYS = ["flying", "reach", "menace", "trample", "deathtouch", "indestructible", "hexproof", "double strike", "first strike"];
export const front = (n: string) => n.split(" // ")[0]!.replace(/ Token$/, "");
export const rid = (s: Any, id: string) => `${id}@${s.objects[id]?.zoneChanges ?? 0}`;
export const cname = (s: Any, id: string): string => {
  const o = s.objects[id];
  if (!o) return "";
  if (o.faceDown) return "face-down card";
  return front((o.zone === "battlefield" || o.zone === "stack" ? (characteristics(s, o) as Any).name : undefined) ?? s.cards[o.copyOf ?? o.cardId]?.name ?? "");
};
export const seatOf = (s: Any, id: string): number => controllerOf(s, s.objects[id]);
const pt = (c: Any) => (c.types.includes("Creature") ? { power: c.power, toughness: c.toughness } : {});
export const body = (s: Any, id: string): Any => {
  const o = s.objects[id], c: Any = characteristics(s, o), has = new Set(c.keywords.map((k: string) => k.toLowerCase()));
  const keywords = KEYS.filter((k) => has.has(k));
  if (c.types.includes("Creature") && cantBeBlockedNow(s, o)) keywords.push("can't be blocked");
  return { id: rid(s, id), name: cname(s, id), ...pt(c), tapped: !!o.tapped, keywords, types: c.types };
};
export const snapshot = (s: Any) => s.players.filter((p: Any) => !p.lost).map((p: Any) => ({
  seat: p.id, life: p.life, hand: p.hand.map((id: string) => front(s.cards[s.objects[id].cardId].name)), library: p.library.length,
  board: s.battlefield.filter((id: string) => seatOf(s, id) === p.id).map((id: string) => body(s, id)),
}));
/** Who can attack whom, by the engine's own rules, and what an attack on that seat costs in mana where it costs any. */
export const couldAttack = (s: Any, pid: number) => potentialAttackers(s, pid).flatMap((o: Any) => {
  const to = s.players.filter((q: Any) => q.id !== pid && !q.lost && !attackProblem(s, o, q.id)).map((q: Any) => q.id);
  const tax = Object.fromEntries(to.map((q: number) => [q, attackTaxPer(s, q, false, o.id)]).filter((x: Any) => x[1]));
  return to.length ? [{ id: rid(s, o.id), to, ...(Object.keys(tax).length ? { tax } : {}) }] : [];
});

/** The spell or ability resolving now, or the last one that did in this action (the deaths checked right after it). */
let last: Any;
/** The action being taken: what a cost is paid for. */
let paying: Any;
/** The damage being dealt now: the life lost to it isn't a life event of its own. */
let hit: Any;
export function recStart(s: Any, act: Any) { s.rec = []; last = s.resolving ? itemOf(s, s.resolving.item) : undefined; hit = undefined; paying = act; }
const itemOf = (s: Any, item: Any) => {
  const n = item.kind === "spell" && item.objectId && s.objects[item.objectId] ? cname(s, item.objectId) : item.sourceCardId && s.cards[item.sourceCardId] ? front(s.cards[item.sourceCardId].name) : item.sourceId && s.objects[item.sourceId] ? cname(s, item.sourceId) : undefined;
  return { ...(n ? { by_name: n } : {}), by_seat: item.controller };
};
const by = (s: Any): Any => (s.resolving ? itemOf(s, s.resolving.item) : {});
/** What a cost being paid now is for. */
const cost = (s: Any): Any => (paying?.objectId && s.objects[paying.objectId] ? { by_name: front(s.cards[s.objects[paying.objectId].cardId].name), by_seat: paying.player } : {});

export function recResolve(s: Any) { if (s.rec && s.resolving) last = itemOf(s, s.resolving.item); }
export function recDamage(s: Any, e: Any) { if (s.rec) hit = e; }
export function recDealt(s: Any, e: Any, dealt: number, before: string | undefined) {
  hit = undefined;
  if (!s.rec || dealt <= 0) return;
  const to = "object" in e.to ? { id: before, name: cname(s, e.to.object), seat: seatOf(s, e.to.object) } : { player: e.to.player };
  s.rec.push({ e: "damage", ...(e.src.ref ? { id: `${e.src.ref.object}@${e.src.ref.zc}` } : {}), name: front(e.src.name), seat: e.src.controller, to, amount: dealt, combat: !!e.combat });
}
export function recLife(s: Any, pid: number, n: number, paid = false, lifelink = false) {
  if (!s.rec || (hit && n < 0)) return;
  const src = hit && n > 0 ? { by_name: front(hit.src.name), by_seat: hit.src.controller } : s.resolving ? by(s) : paid ? cost(s) : lifelink ? { by_seat: pid } : {};
  s.rec.push({ e: "life", seat: pid, amount: n, ...(src.by_name ? { name: src.by_name } : {}), ...(src.by_seat !== undefined ? { by_seat: src.by_seat } : {}), ...(paid ? { paid: true } : {}), ...(lifelink ? { lifelink: true } : {}) });
}
let paidNow = false;
export const recPaying = (on: boolean) => { paidNow = on; };
export const recPaid = () => paidNow;

export function recLeaving(s: Any, id: string): Any {
  const o = s.objects[id];
  if (!s.rec || !o || o.zone !== "battlefield") return undefined;
  const c: Any = characteristics(s, o);
  return { id: rid(s, id), oid: id, name: cname(s, id), seat: seatOf(s, id), types: c.types, mv: o.isToken ? 1 : c.manaValue, token: !!o.isToken, zero: c.types.includes("Creature") && c.toughness <= 0, hurt: (o.damage ?? 0) > 0 || !!o.deathtouchDamage };
}
export function recLeft(s: Any, was: Any, asked: string, opts: Any) {
  if (!was) return;
  const o = s.objects[was.oid], to = o ? o.zone : asked;
  if (to === "battlefield" || to === "phasedOut" || to === "merged") return;
  const why = opts.sacrificed ? "sacrifice" : opts.destroyed ? (!s.resolving && was.hurt ? "damage" : "destroy") : to === "exile" && asked === "exile" ? "exile" : to === "hand" || to === "library" ? "bounce" : was.zero && !s.resolving ? "toughness" : "other";
  // deaths checked right after a spell or ability resolved are its doing, unless damage says otherwise (record.ts)
  const who = s.resolving ? by(s) : opts.sacrificed && opts.cost ? cost(s) : why === "toughness" && last ? last : why === "destroy" && opts.destroyedBy !== undefined ? { by_seat: opts.destroyedBy } : {};
  s.rec.push({ e: "leave", id: was.id, name: was.name, seat: was.seat, to, why, ...who, types: was.types, mv: was.mv, ...(was.token ? { token: true } : {}) });
}
export function recCountered(s: Any, item: Any, ctx: Any) {
  if (!s.rec || item.kind !== "spell" || !item.objectId) return;
  s.rec.push({ e: "countered", id: rid(s, item.objectId), name: cname(s, item.objectId), by_seat: ctx.controller, ...(by(s).by_name ? { by_name: by(s).by_name } : {}) });
}
export function recDiscard(s: Any, pid: number, ids: string[], cause: number | undefined) {
  if (!s.rec) return;
  const why = s.pending?.kind === "discardToHandSize" ? "hand size" : cause !== undefined || s.resolving ? "effect" : "cost";
  for (const id of ids) s.rec.push({ e: "discard", seat: pid, name: front(s.cards[s.objects[id].cardId].name), why, ...(why === "effect" ? by(s) : {}) });
}
export function recLose(s: Any, pid: number, reason: string) {
  if (!s.rec) return;
  const why = reason === "life total reached 0" ? "life" : reason === "drew from an empty library" ? "library" : reason === "ten poison counters" ? "poison" : /^took 21 combat damage/.test(reason) ? "commander damage" : "card";
  const src: Any = why === "card" ? { by_name: front(reason.split(":")[0]!), ...(by(s).by_seat !== undefined ? { by_seat: by(s).by_seat } : last ? { by_seat: last.by_seat } : {}) } : {};
  if (why === "commander damage") { const n = reason.replace(/^took 21 combat damage from /, ""), o: Any = Object.values(s.objects).find((x: Any) => x.isCommander && s.cards[x.cardId]?.name === n); src.by_name = front(n); if (o) src.by_seat = o.owner; }
  if (why === "library" && last) Object.assign(src, last);
  s.rec.push({ e: "lose", seat: pid, why, ...src, life: s.players[pid].life, ...(why === "card" ? { reason } : {}) });
}
export function recCast(s: Any, item: Any, o: Any, from: string) { s.rec?.push({ e: "cast", item: item.id, oid: o.id, seat: item.controller, from }); }
export function recTurn(s: Any) { s.rec?.push({ e: "turn", n: s.turn, seat: s.activePlayer, extra: !!s.extraTurn, state: snapshot(s) }); }
export function recNoAttack(s: Any) { s.rec?.push({ e: "attack", seat: s.activePlayer, attackers: [], could_attack: [], state: snapshot(s) }); }
