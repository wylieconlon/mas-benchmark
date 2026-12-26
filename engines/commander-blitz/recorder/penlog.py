"""Records a full game of commander-blitz in the format of full-games-design/penalties/README.md, from outside: no engine file is changed and the player never sees any of it.
Log(game, about).asked(decision, actions) before each choice, .chose(decision, action) after it, .close(file, end) at the end."""
import gzip
import json
import re
import sys

from commanderblitz.cards.registry import default_registry
from commanderblitz.engine import legality
from commanderblitz.engine.characteristics import chars
from commanderblitz.engine.costs import available_mana
from commanderblitz.engine.enums import ActionKind as A
from commanderblitz.engine.enums import DecisionKind as D
from commanderblitz.engine.enums import Step
from commanderblitz.engine.state import GameState

REG = default_registry().registry
SHOWN = {"flying", "reach", "menace", "trample", "deathtouch", "indestructible", "hexproof", "double strike", "unblockable"}
WHY = {"destroyed": "destroy", "sacrificed": "sacrifice", "lethal_damage": "damage", "deathtouch": "damage", "zero_toughness": "toughness", "exiled": "exile"}
LOG = {}  # id of a game's state -> its Log; the hook below is the only thing put into the engine
emit = GameState.emit


def hook(self, event_type, *, player=None, source=None, **data):
    log = LOG.get(id(self))
    if log and event_type == "end_step":
        log.main_end()
    e = emit(self, event_type, player=player, source=source, **data)
    if log:
        log.see(event_type, player, source, data)
    return e


GameState.emit = hook


def resolving():
    """The source of the effect being carried out, read off the engine's own call stack: its loss event doesn't name it."""
    f = sys._getframe(2)
    while f:
        c = f.f_locals.get("ctx")
        if getattr(c, "source_oid", None) is not None:
            return c.source_oid, getattr(c, "controller", None)
        f = f.f_back
    return None, None


def paying():
    f = sys._getframe(2)
    for _ in range(9):
        if f is None:
            return False
        if "pay" in f.f_code.co_name and "effect" not in f.f_code.co_name:
            return True
        f = f.f_back
    return False


class Log:
    def __init__(self, game, about):
        self.game, self.st, self.rows, self.open, self.names, self.own = game, game.state, [], {}, {}, {}
        self.last, self.hit, self.waits, self.on, self.asked_block, self.attacked = {}, {}, False, None, set(), []
        LOG[id(self.st)] = self
        st = self.st
        self.put("game", **about, players=[{"seat": p.pid, "commanders": [self.name(o) for o in p.commanders]} for p in st.players])
        for i, e in enumerate(st.events):  # the first turn may have begun already
            if e.type == "turn_began":
                self.see(e.type, e.player, e.source, e.data)

    def put(self, e, **o):
        r = {"e": e, **o}
        self.rows.append(r)
        return r

    def card(self, cid):
        return re.sub(r" Token$", "", REG.get(cid).name.split(" // ")[0])

    def name(self, oid):
        o = self.st.objects.get(oid)
        if o is None:
            return self.names.get(oid)
        self.names[oid] = self.card(o.def_id)
        self.own[oid] = o.controller
        return self.names[oid]

    def seat(self, oid):
        o = self.st.objects.get(oid)
        return o.controller if o else self.own.get(oid)

    def target(self, t):
        k = str(getattr(t.kind, "value", t.kind))
        if k == "player":
            return {"player": t.id}
        if k == "stack":
            x = self.st.stack_item(t.id)
            return {"id": f"stack-{t.id}", "name": self.card(x.def_id) if x else None, "seat": x.controller if x else None}
        return {"id": t.id, "name": self.name(t.id), "seat": self.seat(t.id)}

    def body(self, oid):
        c = chars(self.st, oid)
        return {"id": oid, "name": self.name(oid), "power": c.power or 0, "toughness": c.toughness or 0}

    def state(self):
        out = []
        for p in self.st.players:
            if p.has_lost:
                continue
            field = []
            for oid in self.st.battlefield:
                o = self.st.objects[oid]
                if o.controller != p.pid or getattr(o, "phased_out", False):
                    continue
                c = chars(self.st, oid)
                body = "Creature" in c.types
                words = {str(getattr(k, "value", k)).replace("_", " ").lower() for k in c.keywords}
                field.append({**(self.body(oid) if body else {"id": oid, "name": self.name(oid)}), "tapped": o.tapped, "keywords": sorted("can't be blocked" if w == "unblockable" else w for w in words & SHOWN), "creature": body})
            out.append({"seat": p.pid, "life": p.life, "hand": [self.name(x) for x in p.hand], "library": len(p.library), "board": field})
        return out

    def could(self, pid):
        return legality._priority_actions(self.st, pid)

    def main_end(self):
        st = self.st
        pid, step = st.active_player if isinstance(getattr(st, "active_player", None), int) else st.active_idx, st.step
        if st.players[pid].has_lost:
            return
        self.no_combat()
        st.step = Step.POSTCOMBAT_MAIN
        try:
            acts, mana = self.could(pid), available_mana(st, pid)
        finally:
            st.step = step
        by = {}
        for a in acts:
            if a.source is None:
                continue
            o = st.objects[a.source]
            d = REG.get(o.def_id)
            if a.kind is A.PLAY_LAND:
                r = {"name": self.name(a.source), "kind": "land"}
            elif a.kind is A.CAST:
                r = {"name": self.name(a.source), "kind": "commander" if o.is_commander else "spell", "cost": str(d.mana_cost), **({"x": True, "max_x": a.x} if has_x(d) else {})}
            elif a.kind is A.ACTIVATE and a.ability_index is not None and equips(st, a.source, a.ability_index):
                r = {"name": self.name(a.source), "kind": "equip"}
            else:
                continue
            zone = str(getattr(o.zone, "value", o.zone))
            if r["kind"] != "equip" and zone != "hand":
                r["from"] = zone
            k = (r["kind"], a.source)
            if k in by and "max_x" in r:
                r["max_x"] = max(r["max_x"], by[k]["max_x"])
            by[k] = r
        landed = 0
        for r in reversed(self.rows):
            if r["e"] == "turn":
                break
            landed += r["e"] == "land" and r["seat"] == pid
        self.put("main_end", seat=pid, playable=list(by.values()), lands_played=landed, mana_left=mana)

    # --- combat: attackers and blockers are chosen one at a time, so a declaration is written when it is finished
    def asked(self, d, actions):
        if d.kind not in (D.DECLARE_ATTACKERS, D.DECLARE_BLOCKERS) or (self.on and self.on["d"] == (d.kind, d.player)):
            return
        on = {"d": (d.kind, d.player), "picked": [], "can": {}}
        for a in actions:
            if a.kind in (A.ADD_ATTACKER, A.ADD_BLOCKER):
                on["can"].setdefault(a.source, []).append(a.targets[0])
        if d.kind is D.DECLARE_ATTACKERS:
            on["state"] = self.state()
            on["bodies"] = {o: self.body(o) for o in on["can"]}
        else:
            on["bodies"] = {o: self.body(o) for o in on["can"]}
        self.on = on

    def chose(self, d, a):
        on = self.on
        if not on or on["d"] != (d.kind, d.player):
            return
        if a.kind in (A.ADD_ATTACKER, A.ADD_BLOCKER):
            on["picked"].append((a.source, a.targets[0]))
            return
        if a.kind is not A.FINISH_DECLARATION:
            return
        self.on = None
        player = lambda t: str(getattr(t.kind, "value", t.kind)) == "player"  # noqa: E731
        if d.kind is D.DECLARE_ATTACKERS:
            to = lambda t: {"to": t.id} if player(t) else {"to": self.seat(t.id), "to_permanent": self.name(t.id)}  # noqa: E731
            self.waits = False
            row = [{**(on["bodies"].get(o) or self.body(o)), **to(t)} for o, t in on["picked"]]
            self.put("attack", seat=d.player, attackers=row, could_attack=[{"id": o, "to": [t.id for t in v if player(t)]} for o, v in on["can"].items()], state=on["state"])
            self.attacked, self.asked_block = sorted({r["to"] for r in row if r["to"] is not None}), set()
        else:
            self.asked_block.add(d.player)
            self.put("block", seat=d.player, blocks=[{"blocker": o, "attacker": t.id} for o, t in on["picked"]], could_block=[{**on["bodies"][o], "attackers": [t.id for t in v]} for o, v in on["can"].items()])

    def no_combat(self):
        if self.waits:
            self.waits = False
            self.put("attack", seat=self.st.active_idx, attackers=[], could_attack=[], state=self.state())
        for p in self.attacked:
            if p not in self.asked_block and not self.st.players[p].has_lost:
                self.put("block", seat=p, blocks=[], could_block=[])
        self.attacked = []

    # --- events
    def see(self, t, player, source, d):
        st = self.st
        if t == "turn_began":
            self.waits, self.attacked, self.open, self.hit = False, [], {}, {}
            self.put("turn", n=d.get("turn"), seat=player, extra=bool(d.get("extra")), state=self.state())
        elif t == "begin_combat":
            self.waits = True
        elif t == "postcombat_main":
            self.no_combat()
        elif t == "land_played":
            self.put("land", seat=player, id=d["oid"], name=self.name(d["oid"]))
        elif t == "spell_cast":
            c, item = REG.get(d["card"]), st.stack_item(d["sid"])
            could = {}
            for p in st.players:
                if p.pid != player and not p.has_lost:
                    could[str(p.pid)] = sorted({self.name(a.source) for a in self.could(p.pid) if a.kind is A.CAST and REG.get(st.objects[a.source].def_id).is_instant})
            self.put("cast", seat=player, id=d["oid"], name=self.name(d["oid"]), **({"x": d.get("x") or 0} if has_x(c) else {}), targets=[self.target(x) for x in (item.targets if item else ()) if x is not None], could_respond=could)
        elif t == "ability_activated" and not d.get("mana_ability"):
            item = st.stack_item(d.get("sid"))
            self.put("activate", seat=player, id=source, name=self.name(source), targets=[self.target(x) for x in (item.targets if item else ()) if x is not None], equip=equips(st, source, d.get("ability")))
        elif t == "spell_countered":
            by = d.get("by") if d.get("by") is not None else source
            self.put("countered", id=d.get("oid"), name=self.card(d["card"]) if d.get("card") else self.name(d.get("oid")), by_seat=self.seat(by) if by != d.get("oid") else None, by_name=self.name(by) if by != d.get("oid") else None)
        elif t == "damage_dealt":
            if d["to"] == "player":
                to = {"player": player}
                self.last[player] = (self.name(source), d.get("controller", self.seat(source)))
                self.hit[player] = (source, d["amount"])
                for k in range(len(self.rows) - 1, -1, -1):  # in combat the life is told before its damage
                    r = self.rows[k]
                    if r["e"] not in ("life", "damage"):
                        break
                    if r["e"] == "life" and r.get("src") == source and r["seat"] == player and r["amount"] == -d["amount"] and not r.get("paid"):
                        del self.rows[k], self.hit[player]
                        break
            else:
                to = {"id": d["oid"], "name": self.name(d["oid"]), "seat": self.seat(d["oid"])}
            self.name(source)
            seat = d.get("controller", self.seat(source))
            self.put("damage", id=source, name=self.name(source), seat=seat, to=to, amount=d["amount"], combat=bool(d.get("combat")))
        elif t in ("life_lost", "life_gained"):
            if t == "life_lost" and self.hit.get(player) == (source, d["amount"]):  # the life that damage took, told right after it
                self.hit.pop(player)
                return
            n = d["amount"] * (-1 if t == "life_lost" else 1)
            self.put("life", seat=player, amount=n, src=source, name=self.name(source), by_seat=self.seat(source), **({"paid": True} if n < 0 and paying() else {}))
            if n < 0:
                self.last[player] = (self.name(source), self.seat(source))
        elif t == "leaves_battlefield":  # the zone change that says why comes with it
            self.name(d["oid"])
            self.open[d["oid"]] = player
        elif t == "zone_change" and d.get("from") == "battlefield":
            why = WHY.get(d["cause"]) or ("exile" if d["to"] == "exile" else "bounce" if d["to"] in ("hand", "library") else "other")
            if d["cause"] == "player_left":
                return
            by = d.get("by")
            self.put("leave", id=d["oid"], name=self.card(d["card"]), seat=self.own.get(d["oid"], player), to=d["to"], why=why, by_name=self.card(d["by_card"]) if d.get("by_card") else self.name(by), by_seat=self.seat(by), cause=d["cause"])
        elif t == "discard":
            self.put("discard", seat=player, name=self.name(d["oid"]), why="hand size" if st.step == Step.CLEANUP and d.get("cause_controller") is None else "effect" if st.stack or d.get("cause_controller") is not None else "cost")
        elif t == "player_lost":
            why = {"life": "life", "empty_library": "library", "commander_damage": "commander damage", "poison": "poison"}.get(d["reason"], "card")
            n, s = self.last.get(player, (None, None)) if why in ("life", "commander damage", "poison") else (None, None)
            if d["reason"] == "lost_by_effect":
                oid, s = resolving()
                n = self.name(oid)
            self.put("lose", seat=player, why=why, by_name=n, by_seat=s, life=st.players[player].life, reason=d["reason"])
        elif t == "game_over":
            lost = {r["seat"] for r in self.rows if r["e"] == "lose"}
            for p in st.players:
                if d.get("winners") and p.pid not in d["winners"] and p.pid not in lost:
                    self.put("lose", seat=p.pid, why="card", by_name=None, by_seat=d["winners"][0], life=p.life, reason="another player won")

    def close(self, file, end, **why):
        LOG.pop(id(self.st), None)
        self.put("end", end=end, winner=self.st.winners[0] if self.st.winners and end == "finished" else None, **why)
        with gzip.open(file, "wt") as f:
            for r in self.rows:
                r.pop("src", None)
                f.write(json.dumps(r) + "\n")


def has_x(d):
    return "X" in str(d.mana_cost)


def equips(st, oid, k):
    from commanderblitz.engine.characteristics import abilities_of
    try:
        return bool(abilities_of(st, oid)[k].is_equip)
    except Exception:
        return False
