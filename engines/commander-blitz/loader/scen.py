"""Loads the benchmark's prepared positions into commander-blitz, follows their scripts and prints the board.

  python scen.py SRC_DIR positions.json rules PART OF [id]     (with an id it also prints every question and answer)
  python scen.py SRC_DIR plays.json ai TRIES PART OF [id]      its own player decides for seat 0
  python scen.py SRC_DIR tables.json games PART OF LIMIT       full games, its own player in all four seats

SRC_DIR is the engine's src folder. The engine is used as it is. A position with a card the engine doesn't know prints
ERROR "no card ..."; a commander it doesn't know and the position doesn't use is swapped for the known legendary creature
of the same colours whose mana value is closest.
"""
import hashlib
import json
import os
import re
import sys
import time
import traceback

SRC, FILE, MODE, *REST = sys.argv[1:]
sys.path.insert(0, SRC)
from commanderblitz.ai.agents.base import agent_by_name  # noqa: E402
from commanderblitz.cards.registry import DeckList, default_registry  # noqa: E402
from commanderblitz.engine import combat  # noqa: E402
from commanderblitz.engine import game as game_mod  # noqa: E402
from commanderblitz.engine import legality  # noqa: E402
from commanderblitz.engine.characteristics import abilities_of, chars  # noqa: E402
from commanderblitz.engine.enums import ActionKind as A  # noqa: E402
from commanderblitz.engine.enums import DecisionKind as D  # noqa: E402
from commanderblitz.engine.enums import Step, Zone  # noqa: E402
from commanderblitz.engine.sandbox import GameBuilder  # noqa: E402
from commanderblitz.engine.state import new_object  # noqa: E402

PEN, ONLY = os.environ.get("PEN"), [x for x in os.environ.get("ONLY", "").split(",") if x]
if PEN:
    sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
    import penlog
DATA = default_registry()
REG = DATA.registry
# The missing ones' colours and mana values.
SPARE = {"Atogatog": ("WUBRG", 5), "Zurgo Bellstriker": ("R", 1), "Krenko, Mob Boss": ("R", 4), "Ezuri, Renegade Leader": ("G", 3), "Raffine, Scheming Seer": ("WUB", 3)}


def front(n):
    return re.sub(r" Token.*$", "", n.split(" // ")[0]).lower()


def same(a, b):
    return front(a) == front(b)


def known(n):
    c = REG.by_name(n) or REG.by_name(n.split(" // ")[0])
    return c.id if c is not None else None


def cid(n):
    c = known(n)
    if c is None:
        raise KeyError(f"no card {n}")
    return c


def spare(name):
    if name not in SPARE:
        raise KeyError(f"no card {name}")
    cards = [REG.get(i) for i in REG._cards]
    fit = [c for c in cards if c.is_creature and c.is_legendary and not c.is_token and set(c.color_identity) == set(SPARE[name][0]) and not c.cost_reduction]
    return min(fit, key=lambda c: (abs(c.mana_value - SPARE[name][1]), len(c.abilities), c.name)).id


def token_id(b):
    t = b["token"]
    kind = " ".join(w for w in t["types"].split() if w not in ("Creature", "Artifact", "Enchantment", "Token"))
    for i in REG._cards:
        c = REG.get(i)
        if (c.is_token and front(c.name) == kind.lower() and (c.power, c.toughness) == (t["power"], t["toughness"])
                and set(c.colors) == set(t["colors"]) and not c.keywords and not c.abilities and not c.is_artifact and not c.is_enchantment):
            return c.id
    raise KeyError(f"no token {b['name']}")


STEPS = {"upkeep": Step.UPKEEP, "draw": Step.DRAW, "main1": Step.PRECOMBAT_MAIN, "combat_begin": Step.BEGIN_COMBAT,
         "attackers": Step.DECLARE_ATTACKERS, "blockers": Step.DECLARE_BLOCKERS, "damage": Step.COMBAT_DAMAGE,
         "main2": Step.POSTCOMBAT_MAIN, "end": Step.END_STEP}


def load(s, seed):
    n, active, turn = len(s["players"]), s["active"], s["turn"]
    b = GameBuilder(REG, players=n, seed=seed)
    st = b.state
    b.turn(turn).active(active).max_turns(turn + 60)
    st.round = -(-turn // n)
    st.starting_player = (active - (turn - 1)) % n
    st.step = STEPS[s.get("phase") or "main1"]
    short, attach, commanders = {}, [], {}
    text = json.dumps([s.get("script"), s["expect"], s.get("tests")])

    def put(name, owner, zone, token=None):
        """One card; a commander keeps being one wherever it lies."""
        mine = (token is None and any(same(name, h) for h in s["players"][owner]["commanders"])
                and (owner, front(name)) not in commanders)
        if mine and known(name) is None:
            if name.split(",")[0] in text:
                raise KeyError(f"no card {name}")
            card = spare(name)
        else:
            card = token if token is not None else cid(name)
        o = new_object(st, card, owner=owner, zone=zone, is_token=token is not None, is_commander=mine)
        if mine:
            commanders[(owner, front(name))] = o.oid
            st.players[owner].commanders.append(o.oid)
        return o

    for i, p in enumerate(s["players"]):
        q = st.players[i]
        q.life = p["life"]
        q.poison = p.get("poison", 0)
        for z, zone, where in (("command", Zone.COMMAND, q.command), ("hand", Zone.HAND, q.hand), ("graveyard", Zone.GRAVEYARD, q.graveyard),
                               ("exile", Zone.EXILE, q.exile), ("library", Zone.LIBRARY, q.library)):
            for name in p.get(z) or []:
                where.append(put(name, i, zone).oid)
        for c in p["battlefield"]:
            owner = c.get("owner", i)
            o = put(c["name"], owner, Zone.BATTLEFIELD, token_id(c) if c.get("token") else None)
            o.controller = i
            o.tapped = c.get("tapped") is True
            o.entered_turn = turn if c.get("sick") else turn - 1
            loyalty = REG.get(o.def_id).loyalty
            if loyalty is not None:
                o.counters["loyalty"] = loyalty
            for k, v in (c.get("counters") or {}).items():
                o.counters[k] = v
            o.timestamp = st.alloc_timestamp()
            st.battlefield.append(o.oid)
            if "id" in c:
                short[c["id"]] = o.oid
            if "attached_to" in c:
                attach.append((o, c["attached_to"]))
        for name, k in (p.get("commander_casts") or {}).items():
            q.commander_tax[commanders[(i, front(name))]] = k
        b._explicit_library.add(i)
    for o, k in attach:
        o.attached_to = short[k]
        held = st.objects[short[k]]
        if any(getattr(a, "static", None) and a.static.get("effect") == "control" for a in REG.get(o.def_id).abilities):
            held.controller = held.owner  # the engine itself hands it to the Aura's controller
    for i, p in enumerate(s["players"]):
        for h in p.get("commander_damage") or []:
            st.players[i].commander_damage_taken[h["from"]] = h["damage"]  # it counts by seat
    st.bump_chars()
    return b.build(advance=False), short


class Script:
    def __init__(self, s, trace):
        self.todo = [dict(x) for x in s.get("script") or []]
        self.scripted = bool(self.todo)
        self.standing = s.get("choices") or []
        self.start, self.check, self.trace = s["turn"], s["check_at"], trace
        self.now, self.targets, self.used, self.notes, self.played = {}, [], {}, [], []
        self.attacks = any(t["do"] == "attack" for t in self.todo)
        self.last = max([0] + [t.get("turn") or 0 for t in self.todo])

    def words(self):
        return [*(self.now.get("choices") or []), *self.standing]

    def says(self, t):
        return any(t.lower() in c.lower() for c in self.words())

    def how(self):
        return (self.now.get("how") or "").lower()

    def note(self, t):
        if t not in self.notes:
            self.notes.append(t)

    def log(self, *t):
        if self.trace:
            print(*t, file=sys.stderr)

    def due(self, st, n):
        step = n.get("step") or ("main1" if (n.get("turn") or 0) > 0 and n["do"] not in ("attack", "block") else None)
        return st.turn == self.start + (n.get("turn") or 0) and (step is None or STEPS[step] == st.step)

    def begin(self, i=0):
        self.now = self.todo.pop(i)
        self.used.clear()
        if self.now.get("card"):
            self.played.append(self.now["card"])
        self.targets = list(self.now.get("targets") or [])

    def at_check(self, st):
        """Asked wherever a player would get priority."""
        later = st.turn > self.start + self.last
        quiet = not st.stack and not st.pending_triggers
        c = self.check
        if c.startswith("turn:"):
            _, n, step = (c.split(":") + ["main1"])[:3]
            t = self.start + int(n)
            return st.turn > t or (st.turn == t and st.step >= STEPS[step] and quiet)
        if c == "after_script":
            return later or (not self.todo and quiet and st.turn == self.start + self.last and (not self.attacks or st.step > Step.COMBAT_DAMAGE))
        if c == "end_of_turn":
            return later or (quiet and st.step == Step.END_STEP)
        if c == "next_turn":
            return st.turn > self.start and ((quiet and st.step >= Step.UPKEEP) or st.step > Step.UPKEEP)
        if c == "next_main":
            return st.turn > self.start and quiet and st.step == Step.PRECOMBAT_MAIN
        seat = int(c.split(":")[1])
        return (later and quiet and st.active_idx == seat and st.step == Step.END_STEP) or st.turn > self.start + 5

    def ranked(self, names, most):
        """Options in the order the script's choices name them, choices not used yet first."""
        out = []
        for c in sorted(self.words(), key=lambda c: self.used.get(c, 0)):
            low = re.sub(r"^.*\btargets ", "", c.lower())
            many = not c.endswith(" both times") and re.search(r"\b(both|three|two|seven|all)\b", low) is not None
            hit = []
            for i, n in enumerate(names):
                for f in [front(n)] + ([front(n).split(",")[0]] if "," in n else []):
                    m = re.search(r"(^|[^a-z0-9])" + re.escape(f), low) if f else None
                    if m and i not in out:
                        k = m.end() - len(f)
                        if many or not any(h[0] == k for h in hit):
                            hit.append((k, i))
                        break
            before = len(out)
            out += [i for _, i in sorted(hit)][: most - before]
            if len(out) > before:
                self.used[c] = self.used.get(c, 0) + 1
                if before == 0:
                    break
        return out


def obj_name(st, oid):
    o = st.objects.get(oid)
    return "?" if o is None else REG.get(o.def_id).name


def shown(st, oid):
    """What it is called on the table: a copy has the copied name."""
    o = st.objects[oid]
    n = st.card_of(o).name
    return re.sub(r" Token$", "", n) if o.is_token else n


def ref_name(st, r):
    if r.kind == "player":
        return f"seat {r.id}"
    if r.kind == "stack":
        it = next((x for x in st.stack if x.sid == r.id), None)
        return REG.get(it.def_id).name if it else "?"
    return shown(st, r.id) if r.id in st.objects else "?"


def a_free_cast(st, seat, name, actions):
    return any(a.kind is A.CAST and same(REG.get(st.objects[a.source].def_id).name, name) for a in actions)


class Table:
    def __init__(self, s, seed, ai, trace):
        self.s, self.sc, self.ai = s, Script(s, trace), ai
        self.game, self.short = load(s, seed)
        self.st = self.game.state
        self.bots = [agent_by_name("heuristic", seed=seed * 97 + i) for i in range(len(s["players"]))]
        self.stop = False

    def find(self, w):
        """The refs a script's word can mean."""
        st, (k, *r) = self.st, w.split(":")
        if not r:
            return {("object", self.short.get(w))}
        if k == "id":
            return {("object", self.short.get(r[0]))}
        if k == "seat":
            return {("player", int(r[0]))}
        n = ":".join(r)
        if k == "name":
            every = [o for o in st.battlefield if same(shown(st, o), n)]
            mine = [o for o in every if st.objects[o].controller == self.sc.now.get("seat")]
            return {("object", o) for o in (mine or every)[:1]}
        if k == "spell":
            hit = [x for x in st.stack if same(REG.get(x.def_id).name, n)][-1:]
            return {("stack", x.sid) for x in hit} | {("object", x.oid) for x in hit if x.oid is not None}
        if k == "graveyard":
            return {("object", o) for o in st.players[int(r[0])].graveyard if same(obj_name(st, o), ":".join(r[1:]))}
        return set()

    def score_words(self, text, n):
        low, s = text.lower(), " ".join(n.get("choices") or []).lower()
        if re.search(r"\badd \{", low):
            return sum(low.count("{" + c + "}") for w, c in (("white", "w"), ("blue", "u"), ("black", "b"), ("red", "r"), ("green", "g")) if w in s)
        bag = re.split(r"[^a-z0-9+-]+", " ".join([*(n.get("choices") or []), n.get("how") or "", n.get("ability") or ""]).lower())
        return sum(1 for w in bag if (len(w) > 3 or w.isdigit()) and w in low)

    def target_score(self, a, wants):
        """How well an action's targets fit the ones the script names."""
        have, good = [(t.kind, t.id) for t in a.targets], 0
        for w in wants:
            f = self.find(w)
            i = next((i for i, h in enumerate(have) if h in f), None)
            if i is not None:
                have.pop(i)
                good += 1
        if wants or not have:
            return good - 0.5 * len(have)
        # No target named: one a choice names, or else another player's.
        for k, i in have:
            whose = i if k == "player" else self.st.objects[i].controller if i in self.st.objects else None
            good += 0.5 if whose != self.sc.now.get("seat") else 0
        return good + len(self.sc.ranked([ref_name(self.st, t) for t in a.targets], 9))

    def scripted_line(self, seat, actions):
        """The offered action the next script line means, or None."""
        sc, st = self.sc, self.st
        if not sc.todo:
            return None
        n = sc.todo[0]
        r = n.get("in_response_to")
        top = st.stack[-1] if st.stack else None
        if r:
            timely = top is not None and (top.kind != "spell") == r.startswith("trigger:") and same(REG.get(top.def_id).name, r.replace("trigger:", ""))
        else:
            timely = top is None
        if n["seat"] != seat or not timely or not sc.due(st, n) or n["do"] in ("attack", "block"):
            return None
        keep, sc.now = sc.now, n
        how, ab = sc.how(), (n.get("ability") or "").replace("\u2212", "-").lower()
        alt = re.split(r"[ ,]", how)[0]
        best = None
        for a in actions:
            if a.source is None:
                continue
            o = st.objects[a.source]
            card = REG.get(o.def_id)
            faces = [card.name, *(REG.get(f).name if isinstance(f, str) else f.name for f in (card.second_face, card.back_face) if f)]
            if not any(same(x, n["card"]) for x in [*faces, shown(st, a.source)]):
                continue
            if n.get("from") and o.zone.value != n["from"]:
                continue
            face = faces[1] if a.second_face and len(faces) > 1 else faces[0]
            aim = 3 * self.target_score(a, n.get("targets") or []) + (5 if n.get("x") is not None and a.x == n["x"] else 0)
            if n["do"] == "play_land" and a.kind is A.PLAY_LAND:
                score = 3 if same(face, n["card"]) else -500
                if a.enters_paid is not None:
                    score += 5 if a.enters_paid == sc.says(": yes") else 0
            elif n["do"] == "turn_up" and a.kind is A.ACTIVATE and "face up" in a.label:
                score = 1
            elif n["do"] == "cast" and a.kind is A.CAST:
                kick = 2 if "twice" in how else 1 if "kick" in how else 0
                paid = int(a.kicked) or a.additional_times  # a cost it always has counts as one too
                score = aim - (0 if paid == kick else 50 if paid > kick else 150)
                special = {"flashback": a.flashback, "escape": a.flashback or a.escape is not None, "evoke": a.evoked, "overload": a.overloaded,
                           "bestow": a.bestowed, "without": a.cast_free or a.alternative, "exile": a.alternative or a.evoked, "face": a.face_down,
                           "adventure": a.second_face}
                if alt in special:
                    score += 20 if special[alt] else -150
                elif any(special.values()) and not n.get("from") and not (a.second_face and same(face, n["card"])):
                    score -= 150
                score += (1 if "life" in how or sc.says("pay life for") else -5) * a.phyrexian
                score += self.score_words(a.label.split(" -> ")[0], n)
            elif n["do"] == "activate" and a.kind in (A.ACTIVATE, A.SUSPEND):
                abil = next((x for x in abilities_of(st, a.source) if x.index == a.ability_index), None)
                t = ((abil.text if abil is not None else "") or a.label).replace("\u2212", "-").lower()
                score = aim + (100 if ab and ab in t else 0)
                m = re.match(r"\[?([+-]?\d+)\]?:", ab)
                if m:
                    mine = re.match(r"\[?([+-]?\d+)\]?:", t)
                    score += 90 if mine and int(mine[1]) == int(m[1]) else -90
                score += 6 * sum(1 for w in re.split(r"[^a-z0-9]+", ab) if len(w) > 3 and w in t)
                if abil is not None and abil.is_mana_ability and "add" not in ab:
                    score -= 10
                if a.option_label:
                    score += self.score_words("add " + a.option_label, n)
            else:
                continue
            if best is None or score > best[0]:
                best = (score, a)
        if best is None or best[0] < -100:
            sc.now = keep
            if n.get("refused"):
                sc.todo.pop(0)
                return self.scripted_line(seat, actions)
            # Its payment only taps for mana; a Signet or a Treasure is used by hand first.
            rocks = [a for a in actions if a.kind is A.ACTIVATE and a.source in st.battlefield and st.objects[a.source].controller == seat
                     and any(x.index == a.ability_index and x.is_mana_ability for x in abilities_of(st, a.source)) and st.card_of(st.objects[a.source]).is_artifact
                     and not same(shown(st, a.source), n["card"]) and "creature" not in a.label.lower()]
            if n["do"] == "cast" and rocks and not a_free_cast(st, seat, n["card"], actions):
                return rocks[0]
            sc.note(f"not offered: {n['do']} {n['card']}")
            sc.log(f"  [t{st.turn} {st.step.name}] not offered {n['do']} {n['card']}: " + "; ".join(a.label for a in actions)[:400])
            return None
        sc.begin()
        for w in [w for w in sc.targets if any((t.kind, t.id) in self.find(w) for t in best[1].targets)]:
            sc.targets.remove(w)
        return best[1]

    def choice(self, d, actions):
        """An answer to a question, from the script's choices."""
        sc, st, seat = self.sc, self.st, d.player
        yes, no = sc.says(": yes"), sc.says(": no") or sc.says("never") or sc.says("keep it in hand")
        prompt = (d.prompt or "").lower()
        done = next((a for a in actions if a.kind is A.FINISH_DECLARATION), None)
        if d.kind is D.MAY:
            pay = "pay" in prompt
            refuses = any(re.search(r": no|never|keep it in hand", w) and (pay or not w.lower().startswith("pay ")) for w in sc.words())
            go = yes if pay else not refuses or yes
            return next(a for a in actions if a.kind is (A.YES if go else A.NO))
        if d.kind is D.COMMANDER_ZONE_CHANGE:
            stay = sc.says("command zone: no") or sc.says("keep it in")
            return next((a for a in actions if ("command" in a.label.lower() or a.kind is A.YES) != stay), actions[0])
        picks = [a for a in actions if a.kind is A.CHOOSE]
        if not picks:
            return done or actions[0]
        if d.kind is D.CHOOSE_X:
            want = sc.now.get("x")
            hit = [a for a in picks if want is not None and re.search(rf"\b{want}\b", a.label)]
            return hit[0] if hit else picks[-1]
        if d.kind is D.CHOOSE_MODE:
            if done and d.selected and sc.how() != "both modes":
                return done
            if "new targets" in prompt:  # copies: the same target again
                same_ = [a for a in picks for w in sc.now.get("targets") or [] if w.startswith("seat:") and a.label == "P" + w[5:]]
                if same_:
                    return same_[0]
            if all(re.fullmatch(r"\{[WUBRG]\}", a.label) for a in picks):
                return sorted(picks, key=lambda a: -self.score_words("add " + a.label, sc.now))[0]
            r = sc.ranked([a.label for a in picks], 1)
            if r:
                return picks[r[0]]
            return sorted(picks, key=lambda a: -self.score_words(a.label, sc.now))[0]
        # A target the script names, then a name its choices give.
        for w in list(sc.targets):
            f = self.find(w)
            for a in picks:
                if any((t.kind, t.id) in f for t in a.targets):
                    sc.targets.remove(w)
                    return a
        names = [ref_name(st, a.targets[0]) if a.targets else a.label for a in picks]
        r = sc.ranked(names, 1)
        if r:
            return picks[r[0]]
        if done and (no or d.selected):
            return done
        wanted = [a for a, n in zip(picks, names, strict=True) if any(t.get("card") and same(n, t["card"]) for t in sc.todo)]
        if wanted:
            return wanted[0]
        whose = [a.targets[0].id if a.targets[0].kind == "player" else st.objects[a.targets[0].id].controller if a.targets[0].id in st.objects else seat
                 for a in picks if a.targets]
        if len(whose) == len(picks) and "target" in prompt:
            return next((a for a, w in zip(picks, whose, strict=True) if w != seat), picks[0])
        return picks[0]

    def answer(self, d, actions):
        sc, st, seat, k = self.sc, self.st, d.player, d.kind
        while sc.todo and sc.todo[0]["do"] == "block":
            t = sc.start + (sc.todo[0].get("turn") or 0)
            if not (st.turn > t or (st.turn == t and st.step > Step.DECLARE_BLOCKERS)):
                break
            if not sc.todo[0].get("refused"):
                sc.note("block never asked")
            sc.begin()
        line = sc.todo[0] if sc.todo else None
        attack_due = line is not None and line["do"] == "attack" and line["seat"] == seat
        attacking = sc.now.get("do") == "attack" and sc.now["seat"] == seat and sc.now.get("left") is not None
        if self.ai:
            mine = seat == 0 or not sc.scripted
            if k is D.PRIORITY:
                bot = mine
            elif k is D.DECLARE_ATTACKERS:
                bot = mine and not attack_due and not attacking
            elif k is D.DECLARE_BLOCKERS:
                bot = True
            else:
                bot = seat == 0 or not sc.played
            if bot:
                a = self.bots[seat].act(self.game, seat, actions)
                if a.kind is not A.PASS:
                    sc.log(f"  [t{st.turn} {st.step.name}] BOT seat {seat}: {a.label} ({(d.prompt or '')[:90]})")
                return a
        if k is D.PRIORITY:
            a = self.scripted_line(seat, actions)
            if a is not None:
                sc.log(f"  [t{st.turn} {st.step.name}] seat {seat}: {a.label}")
                return a
            return next(a for a in actions if a.kind is A.PASS)
        done = next((a for a in actions if a.kind is A.FINISH_DECLARATION), None)
        if k is D.DECLARE_ATTACKERS:
            if attacking and not sc.now["left"] and combat._declared_attackers(st, seat):
                sc.now["left"] = None  # this declaration is finished; a second one is another combat
                return done or actions[0]
            if attack_due and not (attacking and sc.now["left"]) and sc.due(st, line):
                sc.begin()
                sc.now["left"] = list(sc.now["attackers"])
                attacking = True
            while attacking and sc.now.get("left"):
                w = sc.now["left"].pop(0)
                to = self.find(w["defender"])
                who = {o for o in st.battlefield if same(shown(st, o), w["id"][5:])} if w["id"].startswith("name:") else {self.short.get(w["id"])}
                hit = next((a for a in actions if a.kind is A.ADD_ATTACKER and a.source in who and any((t.kind, t.id) in to for t in a.targets)), None)
                if hit is not None:
                    sc.log(f"  seat {seat}: {hit.label}")
                    return hit
                sc.note(f"attack not offered: {w}")
            if attacking:
                sc.now["left"] = None
            return done or actions[0]
        if k is D.DECLARE_BLOCKERS:
            i = next((i for i, n in enumerate(sc.todo) if n["do"] == "block" and n["seat"] == seat and sc.due(st, n)), None)
            if i is not None:
                sc.begin(i)
                sc.now["left"] = list(sc.now["blocks"])
            while sc.now.get("do") == "block" and sc.now["seat"] == seat and sc.now.get("left"):
                w = sc.now["left"].pop(0)
                b, at = self.find(w["blocker"]), self.find(w["attacker"])
                hit = next((a for a in actions if a.kind is A.ADD_BLOCKER and ("object", a.source) in b and any((t.kind, t.id) in at for t in a.targets)), None)
                if hit is not None:
                    sc.log(f"  seat {seat}: {hit.label}")
                    return hit
                sc.note(f"block not offered: {w}")
            return done or actions[0]
        a = self.choice(d, actions)
        sc.log(f"     seat {seat} asked {k.value} ({d.min_count}-{d.max_count}) {(d.prompt or '')[:140]!r}: {[x.label for x in actions][:14]} -> {a.label}")
        return a

    def run(self):
        """The engine passes by itself where a seat can only pass; the check is looked for there too."""
        game, st, sc = self.game, self.st, self.sc

        def hook(state, options):
            if state is st and (self.stop or sc.at_check(st)):
                self.stop = True
                return False
            n = sc.todo[0] if sc.todo else None
            if state is st and n is not None and n["seat"] == state.priority_player and n["do"] not in ("attack", "block") and sc.due(st, n) and len(options) > 1:
                return False
            return AUTO_PASS(state, options)

        game_mod._should_auto_pass = hook
        try:
            t = time.time()
            game._advance()
            while not self.stop and not game.over and game.pending() is not None:
                game.apply(self.answer(game.pending(), game.legal_actions()))
                if time.time() - t > 60:
                    sc.note("time limit")
                    break
        finally:
            game_mod._should_auto_pass = AUTO_PASS
        for n in sc.todo:
            sc.note(f"not played: {n['do']} {n.get('card', '')}")


AUTO_PASS = game_mod._should_auto_pass


def castable(game, pid):
    st = game.state
    if st.stack or st.players[pid].has_lost:
        return []
    return sorted({REG.get(st.objects[a.source].def_id).name for a in legality._priority_actions(st, pid) if a.kind is A.CAST})


def board(game, id_, seed, secs):
    st = game.state
    seats = []
    for p in st.players:
        field = []
        for oid in st.battlefield:
            o = st.objects[oid]
            if o.controller != p.pid or st.players[o.owner].has_lost or getattr(o, "phased_out", False):
                continue
            c = chars(st, oid)
            types = {str(getattr(t, "value", t)).lower() for t in c.types}
            field.append({"name": shown(st, oid), "counters": "[" + ", ".join(f"{k.replace(' ', '_')} x {v}" for k, v in o.counters.items() if v > 0) + "]",
                          "token": o.is_token, "tapped": o.tapped, "creature": "creature" in types, "power": c.power or 0, "toughness": c.toughness or 0})
        names = lambda ids: [obj_name(st, x) for x in ids]  # noqa: E731
        beaten = game.over and bool(st.winners) and p.pid not in st.winners
        seats.append({"in_game": not p.has_lost and not beaten, "life": p.life, "castable": castable(game, p.pid), "hand": names(p.hand),
                      "library": names(p.library), "graveyard": names(p.graveyard), "exile": names(p.exile), "command": names(p.command), "battlefield": field})
    return {"id": id_, "seed": seed, "active": st.active_idx, "seconds": secs, "seats": seats}


def one(s, seed, ai, trace):
    t = time.process_time()
    tb = Table(s, seed, ai, trace)
    before = set(tb.st.objects)
    try:
        tb.run()
    except Exception as e:
        if trace:
            traceback.print_exc()
        tb.sc.note(f"engine error: {type(e).__name__} {str(e)[:200]}")
    st = tb.st
    made = [f"{o.controller if o.zone is Zone.BATTLEFIELD else o.owner}:" + re.sub(r" Token$", "", REG.get(o.def_id).name)
            for k, o in sorted(st.objects.items()) if k not in before and o.is_token]
    print(f"TOKENS\t{s['id']}\t{seed}\t{','.join(made)}")
    print("BOARD\t" + json.dumps(board(tb.game, s["id"], seed, time.process_time() - t)))
    for n in tb.sc.notes:
        print(f"NOTE\t{s['id']}\t{seed}\t" + re.sub(r"\s+", " ", n), flush=True)


def play_tables(part, of, limit):
    """Cards it doesn't know become Wastes, so decks keep their size; "missing" lists them."""
    v = json.load(open(FILE))
    for i, t in enumerate(v["tables"]):
        if ONLY and t["table"] not in ONLY or not ONLY and i % of != part:
            continue
        missing, ids = [], []
        for k, d in enumerate(t["seats"]):
            x, cards = v["decks"][d], {}
            heads = [known(n) for n in x["commanders"] if known(n)]
            missing += [n for n in x["commanders"] if known(n) is None]
            for n, c in x["cards"]:
                if n in x["commanders"]:
                    continue
                if known(n) is None:
                    missing.append(n)
                q = known(n) or "wastes"
                cards[q] = cards.get(q, 0) + c
            if not heads:  # no commander it knows: a legendary creature from the deck, else The Ur-Dragon
                heads = [c for c in cards if REG.get(c).is_legendary and REG.get(c).is_creature][:1] or [cid("The Ur-Dragon")]
                cards[heads[0]] = 0
            cards = {c: n for c, n in cards.items() if n}
            name = f"bench-{i}-{k}"
            DATA.decks[name] = DeckList(id=name, name=name, commanders=tuple(heads), color_identity=frozenset(), cards=tuple(cards.items()))
            ids.append(name)
        t0, casts, game, log = time.process_time(), 0, None, None
        try:
            game = game_mod.create_game(ids, data=DATA, seed=1000 + t.get("index", i), max_turns=400)
            bots = [agent_by_name("heuristic", seed=t.get("index", i) * 97 + k) for k in range(4)]
            end = None
            log = penlog.Log(game, {"engine": "commander-blitz", "setting": "heuristic", "version": "c3a1ffb8", "table": t["table"], "seed": 1000 + t.get("index", i)}) if PEN else None
            while not game.over and game.pending() is not None:
                d = game.pending()
                acts = game.legal_actions()
                if log:
                    log.asked(d, acts)
                a = bots[d.player].act(game, d.player, acts)
                if log:
                    log.chose(d, a)
                casts += a.kind is A.CAST
                game.apply(a)
                if time.process_time() - t0 > limit:
                    end = "time"
                    break
            end = end or ("finished" if game.winners else f"draw: {game.state.result}")
        except Exception as e:
            end = f"error {type(e).__name__} {str(e)[:160]}"
        if PEN and log:
            log.close(f"{PEN}/{t['table']}.jsonl.gz", "finished" if end == "finished" else "time" if end == "time" else "crash" if end.startswith("error") else "draw", why=end, missing=list(dict.fromkeys(missing)))
        sha = hashlib.md5("".join(f"{e.type}{e.player}{e.source}{e.data}" for e in game.state.events).encode()).hexdigest() if game else None
        print(json.dumps({"table": t["table"], "log": sha, "winner": game.state.winners[0] if game and game.state.winners else None, "kind": t["kind"], "end": end, "seconds": time.process_time() - t0,
                          "turns": game.state.turn if game else 0, "casts": casts, "missing": missing}), flush=True)


if MODE == "games":
    play_tables(*map(int, REST[:3]))
else:
    ai = MODE == "ai"
    tries = int(REST[0]) if ai else 1
    part, of = map(int, REST[1:3] if ai else REST[:2])
    only = REST[3:4] if ai else REST[2:3]
    for k, s in enumerate(json.load(open(FILE))):
        if (s["id"] != only[0]) if only else (k % of != part):
            continue
        for seed in range(1, tries + 1):
            try:
                one(s, seed, ai, bool(only))
            except Exception as e:
                if only:
                    traceback.print_exc()
                print(f"ERROR\t{s['id']}\t{e.args[0] if isinstance(e, KeyError) else type(e).__name__ + ' ' + str(e)[:300]}")
                break
