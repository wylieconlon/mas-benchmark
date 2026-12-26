"""Runs our prepared positions through sereilly/mtg-engine: builds the board, follows the script, prints the result.
kit.py rules FILE.json [ONLY-ID]
Cards: the printed text of every card our boards use (all_cards.json), read by the engine's own reader. ENGINE_SRC and ALL_CARDS name the two folders."""
import random, sys, json, re, copy, time, traceback, dataclasses
import os, tempfile
SRC = os.environ['ENGINE_SRC']   # the engine's folder
sys.path.insert(0, SRC)
from engine import Game, PlayerState
from engine.card_loader import load_cards
from engine.models import Permanent
from engine.oracle import compile_card_oracle
from engine import pending_choices as PC, ai_combat, ai_simulator as SIM, pt
from engine.aura_attachment import attach_aura
from engine.equipment import attach_equipment
from engine.tokens import make_token_card
from engine.replacement_choices import ReplacementChoice, resolve_choice
from engine.special_actions import take_permanent_special_action
from engine.game_types import SimulationResult
from engine.named_counters import add_counters, counter_kinds_on
from engine.pt import add_plus1_counters
from engine.ai_combat import run_ai_combat_phase
from web.payment_plan import pay_from_board

FIRST = 21
front = lambda s: s.split(' // ')[0].lower()
plain = lambda s: s.lower().replace('\u2212', '-').replace('\u2019', "'")
FILL = {
    'atogatog': dict(name='Atogatog', mana_cost='{W}{U}{B}{R}{G}', cmc=5, type_line='Legendary Creature — Atog', oracle_text='', power='5', toughness='5', colors=list('WUBRG'), color_identity=list('WUBRG')),
}
CARDS = {}
for c in load_cards(os.environ['ALL_CARDS']):
    CARDS.setdefault(front(c.name), c)
with tempfile.NamedTemporaryFile('w', suffix='.json') as f:
    json.dump(list(FILL.values()), f)
    f.flush()
    filled = load_cards(f.name)
for c in filled:
    CARDS[front(c.name)] = c
OK = {}


class Stop(Exception):
    pass


def supported(name):
    n = front(name)
    if n not in CARDS:
        return False
    if n not in OK:
        try:
            r = compile_card_oracle(CARDS[n])
            # A card the engine calls supported can still carry an ability it says it can't run.
            OK[n] = r.supported and all(a.supported for a in r.activated_abilities) and all(a.supported for a in r.triggered_abilities)
        except Exception:
            OK[n] = False
    return OK[n]


def nm(p):
    n = p.effective_card.name if hasattr(p, 'effective_card') else p.name
    return n[:-6] if n.endswith(' Token') else n


STEPS = ['untap', 'upkeep', 'draw', 'precombat_main', 'beginning_of_combat', 'declare_attackers', 'declare_blockers', 'combat_damage', 'end_of_combat', 'postcombat_main', 'end', 'cleanup']
NAMES = dict(upkeep='upkeep', draw='draw', main1='precombat_main', combat_begin='beginning_of_combat', attackers='declare_attackers', blockers='declare_blockers', damage='combat_damage', main2='postcombat_main', end='end')


def rank(g):
    s = g.current_step
    if s in STEPS:
        return STEPS.index(s)
    p = g.current_turn_phase
    if p == 'precombat_main': return 3
    if p == 'postcombat_main': return 9
    if p == 'ending': return 10
    if 'first' in s: return 7
    if 'combat' in s: return 4 if 'begin' in s else 8
    return 0


class Script:
    def __init__(k, s, g, ids, trace):
        k.s, k.g, k.ids, k.trace = s, g, ids, trace
        k.todo = list(s.get('script') or [])
        k.now, k.used, k.targets, k.notes, k.made = {}, {}, [], [], []
        k.last = max([n.get('turn', 0) or 0 for n in k.todo] or [0])
        k.attacks = any(n['do'] == 'attack' for n in k.todo)
        k.ai = set()
        k.seen = {id(p) for _, p in g.permanents_with_controller()}
        k.tried = set()

    def words(k):
        return list(k.now.get('choices') or []) + list(k.s.get('choices') or [])

    def says(k, t):
        return any(t.lower() in w.lower() for w in k.words())

    def ranked(k, names, most):
        out = []
        for c in sorted(k.words(), key=lambda w: k.used.get(w, 0)):
            l = c.lower()
            many = any(m in l for m in ('both', 'three', 'two', 'seven'))
            hits = {}
            for i, n in enumerate(names):
                n = front(n)
                if not n or i in out: continue
                m = re.search(r'(?<![a-z])' + re.escape(n), l)
                if m and (many or m.start() not in hits): hits.setdefault(m.start(), []).append(i)
            new = [i for at in sorted(hits) for i in hits[at]][:most - len(out)]
            if new:
                k.used[c] = k.used.get(c, 0) + 1
                first = not out
                out += new
                if first: break
        return out

    def yes(k, pay=False):
        if k.says('never') or k.says('keep it in hand'): return False
        if pay: return k.says(': yes')
        return k.says(': yes') or not (k.says(': no') and not k.says('pay'))

    def field(k, seat=None):
        return [(s, p) for s, p in k.g.permanents_with_controller() if seat is None or s == seat]

    def find(k, w):
        g = k.g
        kind, _, v = w.partition(':')
        if kind == 'seat': return ('seat', int(v))
        if kind == 'spell':
            for i in range(len(g.stack) - 1, -1, -1):
                if front(g.stack[i].card.name) == front(v): return ('stack', i)
            return None
        if kind == 'graveyard':
            s, n = v.split(':', 1)
            for i, c in enumerate(g.players[int(s)].graveyard):
                if front(c.name) == front(n): return ('grave', int(s), i)
            return None
        if kind == 'name':
            me = k.now.get('seat', 0)
            for s, p in k.field(me) + k.field():
                if front(nm(p)) == front(v): return ('perm', p, s)
            return None
        p = k.ids.get(v if kind == 'id' else w)
        if p is None: return None
        for s, q in k.field():
            if q is p: return ('perm', p, s)
        return None

    def due(k, n):
        turn = n.get('turn', 0) or 0
        st = n.get('step') or ''
        if not st and turn > 0 and n['do'] not in ('attack', 'block'): st = 'main1'
        return k.g.turn == FIRST + turn and (n['do'] == 'block' or not st or rank(k.g) == STEPS.index(NAMES[st]))

    def at_check(k):
        g, t, r = k.g, k.g.turn, rank(k.g)
        quiet = not g.stack
        later = t > FIRST + k.last
        c = k.s['check_at']
        if c.startswith('turn:'):
            q = c.split(':')[1:]
            at = FIRST + int(q[0]); st = STEPS.index(NAMES[q[1]]) if len(q) > 1 else 3
            return t > at or t == at and r >= st and quiet
        if c == 'after_script': return later or not k.todo and quiet and t == FIRST + k.last and (not k.attacks or r > 8)
        if c == 'end_of_turn': return later or quiet and r == 10
        if c == 'next_turn': return t > FIRST and (quiet and r >= 1 or r > 1)
        if c == 'next_main': return t > FIRST and quiet and r == 3
        n = int(c.split(':')[1])
        return later and quiet and g.active_player_index == n and r == 10 or t > FIRST + 5

    def look(k):
        for s, p in k.field():
            if id(p) not in k.seen:
                k.seen.add(id(p)); k.keep = getattr(k, 'keep', []); k.keep.append(p)
                if is_token(p): k.made.append(f'{s}:{nm(p)}')
        while k.todo and k.todo[0]['do'] == 'block' and (k.g.turn > FIRST + (k.todo[0].get('turn') or 0) or k.g.turn == FIRST + (k.todo[0].get('turn') or 0) and rank(k.g) > 6):
            k.now = k.todo.pop(0); k.used = {}

    # -- plays ------------------------------------------------------------
    def driver(k, g, seat):
        if g is not k.g: return False
        k.look()
        if seat == g.active_player_index and not g.pending_choices and k.at_check(): raise Stop()
        if seat in k.ai:
            from engine.ai_priority import act_at_priority
            act = act_at_priority(g, seat)
            if act is None: return False
            r = getattr(act, 'result', None)
            if k.trace: print('   AI', seat, act.kind, getattr(getattr(act, 'card', None), 'name', ''), getattr(r, 'details', r), file=sys.stderr)
            return bool(r is None or getattr(r, 'supported', True))
        while k.todo:
            n = k.todo[0]
            r = n.get('in_response_to') or ''
            if not r: timely = not g.stack
            else:
                timely = False
                if g.stack:
                    top = g.stack[-1]; trig = r.startswith('trigger:')
                    timely = trig != is_spell(top) and front(top.card.name) == front(r.split(':', 1)[1] if trig else r)
            if n.get('seat', 0) != seat or not timely or not k.due(n) or n['do'] in ('attack', 'block'): return False
            key = (len(k.todo), g.turn, rank(g), len(g.stack))
            if key in k.tried: return False
            k.tried.add(key)
            before = (k.now, k.used)
            k.now, k.used = n, {}
            why = k.play(n, seat)
            if why is None:
                if n.get('refused'): k.notes.append('allowed: ' + n.get('card', ''))
                k.todo.pop(0)
                return True
            k.now, k.used = before
            if n.get('refused'):
                k.todo.pop(0); continue
            k.notes.append(f"not possible: {n['do']} {n.get('card', '')} {why}")
            return False
        return False

    def aims(k, n):
        a = dict(); perms = []; roles = []
        for t in n.get('targets') or []:
            f = k.find(t)
            if f is None: return None
            if f[0] == 'seat': a['target_player_index'] = f[1]; roles.append({'seat': f[1]})
            elif f[0] == 'perm':
                perms.append(f[1].permanent_id); a.setdefault('target_player_index', f[2]); roles.append({'permanent_id': f[1].permanent_id})
            elif f[0] == 'stack': a['target_stack_index'] = f[1]; roles.append({'stack': True})
            else:
                a['target_player_index'] = f[1]; a.setdefault('target_graveyard_indices', []).append(f[2]); roles.append({'graveyard_seat': f[1], 'graveyard_index': f[2]})
        if perms: a['target_permanent_ids'] = perms
        a['_roles'] = roles
        return a

    def tries(k, n, seat):
        """The ways of announcing the step, the plainest first."""
        g, do, how = k.g, n['do'], (n.get('how') or '').lower()
        a = k.aims(n)
        if a is None: return
        roles = a.pop('_roles')
        me = g.players[seat]
        card = n.get('card', '')
        name = lambda c: front(c.name) == front(card)
        aims = [a] + ([dict(target_role_refs=roles)] if len(roles) > 1 else [])
        x = n.get('x')
        if do in ('cast', 'play_land'):
            zones = [('hand', me.hand), ('command', me.command_zone), ('graveyard', me.graveyard), ('exile', me.exile)]
            want = n.get('from')
            if 'flashback' in how or 'escape' in how: want = 'graveyard'
            for z, pile in zones:
                if want and z != want: continue
                hit = next((c for c in pile if name(c)), None)
                if hit is None: continue
                base = {}
                if z != 'hand': base['from_zone'] = z
                if x is not None: base['x_value'] = x
                extra = [{}]
                if 'overload' in how or 'face down' in how or 'without paying' in how or 'free' in how:
                    extra = [dict(alternative_cost=True)] + [dict(alternative_cost=True, alternative_cost_index=i) for i in range(3)]
                if 'kick' in how:
                    extra = [dict(optional_cost_payments={w: 2 if 'twice' in how else 1}) for w in ('kicker', 'multikicker')]
                if 'convoke' in how:
                    extra = [dict(convoke_permanent_ids=[p.permanent_id for s, p in k.field(seat) if is_token(p)])]
                if k.says('sacrifice'):
                    mine = [p for _, p in k.field(seat)]
                    pick = k.ranked([nm(p) for p in mine], 1)
                    if pick: extra = [dict(e, cost_permanent_ids=[mine[i].permanent_id for i in pick]) for e in extra]
                if 'exile' in how and k.says('exile'):
                    pick = k.ranked([c.name for c in me.hand], 1)
                    if pick: extra = [dict(e, alternative_cost_hand_index=pick[0]) for e in extra]
                modes = [{}]
                prog = compile_card_oracle(hit)
                if prog.modes: modes = [dict(mode_index=i) for i in sorted(range(len(prog.modes)), key=lambda i: -k.fits(str(getattr(prog.modes[i], 'label', prog.modes[i]))))]
                for e in extra:
                    for m in modes:
                        for t in aims:
                            yield ('queue_from_hand', (seat, hit.name), dict(base, **e, **m, **t))
        elif do == 'activate':
            ab = plain(n.get('ability') or '')
            perm = None
            for s, p in k.field(seat):
                if name(p.card) or front(nm(p)) == front(card): perm = p; break
            cost = {}
            if k.says('sacrifice'):
                mine = [p for _, p in k.field(seat)]
                pick = k.ranked([nm(p) for p in mine], 1)
                if pick: cost['cost_permanent_ids'] = [mine[i].permanent_id for i in pick]
            col = next((c for w, c in (('white', 'W'), ('blue', 'U'), ('black', 'B'), ('red', 'R'), ('green', 'G')) if k.says(w)), None)
            if x is not None: cost['x_value'] = x
            if perm is not None:
                abl = compile_card_oracle(perm.effective_card).activated_abilities
                order = sorted(range(len(abl)), key=lambda i: -overlap(ab, plain(ability_text(abl[i]))))
                for i in order or [0]:
                    for t in aims:
                        for c in ([dict(mana_color=col)] if col else []) + [{}]:
                            yield ('queue_permanent_ability', (seat, perm.card.name), dict(cost, permanent_index=g.battlefield_index_of(perm), ability_index=i, **c, **t))
            if any(name(c) for c in me.hand):
                for i in range(3):
                    for t in aims: yield ('activate_from_hand', (seat, next(c.name for c in me.hand if name(c))), dict(cost, ability_index=i, **t))
            if any(name(c) for c in me.graveyard):
                for i in range(2):
                    for t in aims: yield ('activate_from_graveyard', (seat, next(c.name for c in me.graveyard if name(c))), dict(cost, ability_index=i, **t))
        elif do == 'turn_up':
            for s, p in k.field(seat):
                if getattr(p.card, 'face_down_of', None) is not None: yield ('TURN', (seat, p), {})

    def fits(k, label):
        return sum(1 for w in re.findall(r'[a-z]{4,}', ' '.join(k.words() + [k.now.get('how') or '']).lower()) if w in label.lower())

    def play(k, n, seat):
        g, card = k.g, n.get('card', '')
        why = 'nothing to do it with'
        for call, args, kw in k.tries(n, seat):
            def go(game, call=call, args=args, kw=kw):
                if call == 'TURN':
                    slot = g.battlefield_index_of(args[1])
                    why = take_permanent_special_action(game, args[0], game.permanent_at(args[0], slot), 'turn_face_up')
                    return SimulationResult(card, why is None, '', why or 'turned up')
                return getattr(game, call)(*args, **kw)
            try:
                pay_from_board(g, seat, go)
                r = go(g)
            except Stop: raise
            except (ValueError, TypeError, IndexError, KeyError) as e:
                why = f'{type(e).__name__} {e}'; continue
            if not r.supported and 'mana' in str(r.details) and k.by_hand(seat, go):
                return None
            if k.trace: print('  ', call, args[1] if call != 'TURN' else 'face up', kw, '->', r.supported, r.details, file=sys.stderr)
            if r.supported: return None
            why = r.details
        return str(why)[:200]

    def by_hand(k, seat, go):
        """The engine's own payer found nothing: tap for each colour a source can make, tried on copies first."""
        g = k.g
        line, seen = [(g, [])], set()
        for _ in range(8):
            new = []
            for h, done in line:
                for slot, p in enumerate(h.controlled_by(seat)):
                    if p.tapped: continue
                    abl = compile_card_oracle(p.effective_card).activated_abilities
                    ways = [(i, c) for i, a in enumerate(abl) if 'add' in ability_text(a).lower() for c in ('W', 'U', 'B', 'R', 'G', None)]
                    if 'Land' in p.effective_card.type_line and not ways: ways = [('land', None)]
                    for i, c in ways:
                        def tap(x, slot=slot, i=i, c=c, name=p.card.name):
                            q = x.permanent_at(seat, slot)
                            if i == 'land': x.tap_land_for_mana(seat, slot); return q.tapped
                            return x.queue_permanent_ability(seat, name, permanent_index=slot, ability_index=i, mana_color=c).supported
                        x = copy.deepcopy(h)
                        try:
                            if not tap(x): continue
                        except Exception: continue
                        key = str((sorted(x.players[seat].mana_pool.items()), str(x.players[seat].restricted_mana), [q.tapped for q in x.controlled_by(seat)]))
                        if key in seen or len(seen) > 400: continue
                        seen.add(key)
                        y = copy.deepcopy(x)
                        try: ok = go(y).supported
                        except Exception: ok = False
                        if ok:
                            for t in done + [tap]: t(g)
                            return go(g).supported
                        new.append((x, done + [tap]))
            line = new
        return False

    # -- answers ----------------------------------------------------------
    def answer(k, choice):
        """What the script says about a question, as the engine's own kind of answer; None for no opinion."""
        g, me, d, kind = k.g, choice.player_index, choice.data, choice.kind
        if k.trace: print('   ASK', kind, 'seat', me, {a: str(b)[:90] for a, b in d.items()}, getattr(choice, 'options', ''), file=sys.stderr)
        P = g.players[me]
        def perms(least=0, most=1, of=None):
            ids = of or [i for key in ('permanent_ids', 'candidates', 'candidate_ids', 'targets', 'legal_ids', 'offered') for i in as_ids(d.get(key))]
            c = [p for _, p in k.field() if not ids or p.permanent_id in ids]
            out = [c[i] for i in k.ranked([nm(p) for p in c], most)]
            if not out:
                for t in list(k.now.get('targets') or []):
                    f = k.find(t)
                    if f and f[0] == 'perm' and f[1] in c and t not in k.used: k.used[t] = 1; out.append(f[1]); break
            return [p.permanent_id for p in out]
        def hand(most): return k.ranked([c.name for c in P.hand], most)
        if kind == 'search_library':
            seat = d.get('library_seat', d.get('library_owner', me))
            lib = g.players[seat if isinstance(seat, int) else me].library
            most = int(d.get('count') or d.get('max') or 1)
            got = k.ranked([c.name for c in lib], most)
            if not got: return None
            if most > 1 or 'picks' in d: return [dict(picks=[dict(zone='library', index=i, library_index=i) for i in got]), dict(library_index=got[0], zone='library')]
            return dict(library_index=got[0], zone='library')
        if kind == 'discard':
            got = hand(int(d.get('count') or d.get('amount') or 1))
            return dict(hand_indices=got, to_library=[]) if got else None
        if kind == 'sacrifice':
            got = perms(most=int(d.get('count') or 1), of=[p.permanent_id for _, p in k.field(me)])
            return dict(permanent_ids=got) if got else None
        if kind in ('optional_pay',): return dict(accept=k.yes(bool(d.get('cost')) or 'mana' in str(d.get('cost_alternatives'))))
        if kind == 'mana_payment': return dict(pay=k.yes(True))
        if kind in ('trigger_target', 'reflexive_target', 'permanent_choice'):
            got = perms()
            if got: return dict(permanent_id=got[0])
            pile = [t for t in d.get('targets') or [] if isinstance(t, dict) and t.get('kind') == 'graveyard']
            i = k.ranked([t['name'] for t in pile], 1)
            if i: return dict(seat=pile[i[0]]['seat'], graveyard_index=pile[i[0]]['graveyard_index'])
            for p in range(4):
                if any(k.says(f'{w} seat {p}') for w in ('at', 'to', 'choose')): return dict(seat=p, permanent_id=None)
            return None
        if kind in ('untap_up_to', 'permanent_set_choice'):
            got = perms(most=int(d.get('count') or d.get('up_to') or 9))
            return dict(permanent_ids=got) if got else None
        if kind == 'creature_type_choice':
            m = re.search(r'choose (\w+)', ' '.join(k.words()))
            return dict(creature_type=m.group(1)) if m else None
        if kind in ('color_choice', 'mana_color_choice'):
            for w, c in (('white', 'W'), ('blue', 'U'), ('black', 'B'), ('red', 'R'), ('green', 'G')):
                if k.says(w): return [dict(mana_color=c, color=c), dict(mana_color=w, color=w)]
            return None
        if kind in ('put_from_hand_choice', 'exile_from_hand_choice'):
            got = hand(1)
            return dict(hand_index=got[0]) if got else dict(hand_index=None) if k.says(': no') else None
        if kind == 'copy_cast':
            p = next((p for p in range(4) if k.says(f'at seat {p}')), None)
            return dict(accept=k.yes(), announcement=dict(target_player_index=p) if p is not None else {})
        if kind == 'commander_zone_change': return dict(option=1 if k.says('keep it') else 0)
        if kind == 'enter_choice':
            m = re.search(r'choose (\w+)', ' '.join(k.words()))
            return dict(creature_type=m.group(1)) if m else None
        if kind == 'legend_rule':
            got = perms()
            return [dict(permanent_id=got[0]), dict(permanent_ids=got), dict(keep=got[0])] if got else None
        return None


def as_ids(v):
    if isinstance(v, (list, tuple, set)):
        for i in v:
            if isinstance(i, int): yield i
            elif isinstance(i, dict) and 'permanent_id' in i: yield i['permanent_id']
            elif hasattr(i, 'permanent_id'): yield i.permanent_id


def is_token(p):
    from engine.tokens import TOKEN_CARD_KEY
    return bool((p.card.raw or {}).get(TOKEN_CARD_KEY)) or bool(p.metadata.get('is_token'))


def is_spell(item):
    return not (item.ability_instruction or item.source_permanent or item.source_label or item.activated or item.ability_text)


def ability_text(a):
    for f in ('source_line',):
        if getattr(a, f, None): return str(getattr(a, f))
    return str(a)


def overlap(want, have):
    if want and have.startswith(want): return 60
    if want and want in have: return 40
    return sum(10 for w in re.findall(r'[a-z0-9]{3,}', want) if w in have)


K = [None]
_specs = PC.CHOICE_SPECS
for _kind, _spec in list(_specs.items()):
    def wrap(old, spec):
        def default(game, choice):
            k = K[0]
            if k is not None and game is k.g and choice.player_index not in k.ai:
                r = k.answer(choice)
                for one in (r if isinstance(r, list) else [r]):
                    if one is None: continue
                    try:
                        ok = spec.resolve(game, choice, one)
                    except Stop: raise
                    except Exception as e:
                        k.notes.append(f'answer refused {choice.kind} {type(e).__name__} {e}'[:200]); ok = False
                    if k.trace: print('      ', one, ok, file=sys.stderr)
                    if ok or ok is None: return None
            return old(game, choice)
        return default
    object.__setattr__(_spec, 'default', wrap(_spec.default, _spec))
import engine.replacement_choices as RC
_offer = RC.resolve_choice
def _steered(game, choice, option):
    k = K[0]
    if k is not None and game is k.g and choice.kind == 'commander_zone_change' and k.says('keep it'): option = 1
    if k is not None and k.trace and game is k.g: print('   REPLACE', choice.kind, choice.options, option, file=sys.stderr)
    return _offer(game, choice, option)
RC.resolve_choice = _steered

_attack, _block = ai_combat.declare_ai_attackers, ai_combat.declare_ai_blockers


def attackers(g, seat, *, outcome=None):
    k = K[0]
    if k is None or g is not k.g or seat in k.ai: return _attack(g, seat, outcome=outcome)
    k.look()
    pick, at, walkers = [], {}, {}
    if k.todo and k.todo[0]['do'] == 'attack' and k.todo[0].get('seat', 0) == seat and k.due(k.todo[0]):
        k.now, k.used = k.todo.pop(0), {}
        for a in k.now.get('attackers') or []:
            i = a['id']
            if i.startswith('name:'):
                p = next((p for _, p in k.field(seat) if front(nm(p)) == front(i[5:]) and g.battlefield_index_of(p) not in pick), None)
            else: p = k.ids.get(i)
            to = k.find(a['defender'])
            slot = g.battlefield_index_of(p) if p is not None else None
            if slot is None or to is None: k.notes.append(f'no attacker {i}'); continue
            pick.append(slot)
            if to[0] == 'seat': at[slot] = to[1]
            else: walkers[slot] = to[1].permanent_id
    def go(game): 
        ok, why = game.declare_attackers(seat, pick, next(iter(at.values()), None), attacker_targets=at or None, attacker_planeswalker_ids=walkers or None)
        class R: supported = ok; details = why
        return R
    if pick: pay_from_board(g, seat, go)
    r = go(g)
    if k.trace: print('   ATTACK', pick, at, walkers, r.supported, r.details, file=sys.stderr)
    if not r.supported:
        k.notes.append(f'attack refused {r.details}')
        ok, why = g.declare_attackers(seat, [])
        if not ok: _attack(g, seat, outcome=outcome)


def blockers(g, seat, *, outcome=None):
    k = K[0]
    if k is None or g is not k.g or seat in k.ai: return _block(g, seat, outcome=outcome)
    out = {}
    for i, n in enumerate(k.todo):
        if n['do'] == 'block' and n.get('seat', 0) == seat and k.due(n):
            k.todo.pop(i); k.now, k.used = n, {}
            for b in n.get('blocks') or []:
                w, a = k.find(b['blocker']), k.find(b['attacker'])
                if not w or not a: k.notes.append('block not offered'); continue
                out[g.battlefield_index_of(w[1])] = g.battlefield_index_of(a[1])
            break
    ok, why = g.declare_blockers(seat, out)
    if k.trace: print('   BLOCK', seat, out, ok, why, file=sys.stderr)
    if not ok:
        k.notes.append(f'block refused {why}'); g.declare_blockers(seat, {})


ai_combat.declare_ai_attackers, ai_combat.declare_ai_blockers = attackers, blockers


def answer_all(g):
    g.auto_resolve_pending_choices()


def token_card(name):
    kinds = {'treasure': ('Token Artifact — Treasure', '{T}, Sacrifice this token: Add one mana of any color.'), 'clue': ('Token Artifact — Clue', '{2}, Sacrifice this token: Draw a card.')}
    if name.lower() in kinds:
        t, o = kinds[name.lower()]
        return make_token_card(name, None, None, t, oracle_text=o)
    return make_token_card(name, 1, 1, f'Token Creature — {name}', colors=('W',))


def load(s, trace=False):
    need = {c for p in s['players'] for z in ('hand', 'library', 'graveyard', 'exile', 'commanders') for c in p.get(z) or []} | {b['name'] for p in s['players'] for b in p['battlefield'] if not b.get('token')}
    miss = sorted(c for c in need if not supported(c))
    if miss: raise LookupError('no ' + '; '.join(miss))
    C = lambda n: CARDS[front(n)]
    ps = []
    for i, p in enumerate(s['players']):
        P = PlayerState(name=f'seat{i}', life=p.get('life', 40))
        for z in ('hand', 'library', 'graveyard', 'exile'): getattr(P, z).extend(C(c) for c in p.get(z) or [])
        P.commanders = [C(c) for c in p.get('commanders') or []]
        P.command_zone = [C(c) for c in p.get('command') or []]
        for n, v in (p.get('commander_casts') or {}).items(): P.commander_casts[C(n).name] = v
        ps.append(P)
    g = Game(players=ps, enforce_mana_costs=True, commander_variant='commander', prompt_driver=answer_all)
    g.turn, g.active_player_index, g.normal_rotation_anchor = FIRST, s.get('active') or 0, s.get('active') or 0
    g.current_turn_phase = g.current_step = 'precombat_main'; g.current_phase = 'main'
    ids, tie = {}, []
    for i, p in enumerate(s['players']):
        for n, b in enumerate(p['battlefield']):
            card = token_card(b['name']) if b.get('token') else C(b['name'])
            q = Permanent(card=card)
            # Put there as it is: nothing enters, so nothing triggers.
            q.metadata['summoning_sickness_turn'] = FIRST if b.get('sick') else -99
            q.tapped = bool(b.get('tapped'))
            if b.get('token'): q.metadata['is_token'] = True
            q.metadata['owner_player_index'] = b.get('owner', i)
            for c, v in (b.get('counters') or {}).items():
                if c == '+1/+1': add_plus1_counters(q, v)
                else: add_counters(q, c, v)
            g.players[i].battlefield.append(q)
            ids[b.get('id') or f'#{i}.{n}'] = q
            if b.get('attached_to'): tie.append((q, b['attached_to']))
    for q, to in tie:
        if 'Equipment' in q.card.type_line: attach_equipment(g, q, ids[to])
        else: attach_aura(q, ids[to])
    g._sync_control()
    for i, p in enumerate(s['players']):
        for d in p.get('commander_damage') or []:
            g.players[i].commander_damage_taken[(d['from'], C(d['card']).name)] = d['damage']
    return g, ids


def castable(g, seat):
    if g.players[seat].lost: return []
    out = []
    for z, pile in (('hand', g.players[seat].hand), ('command', g.players[seat].command_zone)):
        for c in pile:
            if c.name in out or 'Land' in c.type_line: continue
            aims = [{}] + [dict(target_player_index=i) for i in range(4)] + [dict(target_player_index=s, target_permanent_ids=[p.permanent_id]) for s, p in g.permanents_with_controller()] + [dict(target_stack_index=i) for i in range(len(g.stack))]
            for a in aims:
                h = copy.deepcopy(g)
                def go(x): return x.queue_from_hand(seat, c.name, from_zone=z, x_value=0 if '{X}' in c.mana_cost else None, **a)
                try:
                    pay_from_board(h, seat, go)
                    if go(h).supported: out.append(c.name); break
                except Exception: pass
    return sorted(out)


def board(g, sid, secs, can=True):
    seats = []
    K[0] = None
    for i, P in enumerate(g.players):
        field = []
        for s, p in g.permanents_with_controller():
            if s != i: continue
            cr = g._is_creature(p)
            cs = [f'{a} x {v}' for a, v in counter_kinds_on(p).items() if v]
            pw, to = ((p.effective_power, p.effective_toughness) if cr else (0, 0))
            field.append(dict(name=nm(p), counters='[' + ', '.join(cs) + ']', token=is_token(p), tapped=bool(p.tapped), creature=bool(cr), power=pw, toughness=to))
        N = lambda pile: [c.name for c in pile]
        seats.append(dict(in_game=not P.lost, life=P.life, castable=castable(g, i) if can else [], hand=N(P.hand), library=N(P.library), graveyard=N(P.graveyard), exile=N(P.exile), command=N(P.command_zone), battlefield=field))
    return dict(id=sid, seed=1, active=g.active_player_index, seconds=secs, seats=seats)


def walk(g):
    """The rest of the turn we start in, then whole turns, on the engine's own walk."""
    rep = SIM.SimulationReport(1, 0, 0)
    for t in range(12):
        if t: g.start_next_turn()
        a = g.active_player_index
        g._resolve_priority_window(); answer_all(g)
        if g.is_game_over(): return
        if (K[0] is None or a in K[0].ai) and g.current_turn_phase == 'precombat_main':
            SIM.play_main_phase(g, a, rep, 1, t)
            g._resolve_priority_window(); answer_all(g)
            if g.is_game_over(): return
        if g.current_turn_phase in ('precombat_main', 'combat'): SIM._play_combat_phase(g, a, rep, 1, t)
        if g.is_game_over(): return
        SIM._play_rest_of_turn(g, a, rep, 1, t)


_casts = SIM._play_casts
SIM._play_casts = lambda g, a, *r: _casts(g, a, *r) if K[0] is None or a in K[0].ai else 0


def run(s, trace, seed=1, ai=False):
    g, ids = load(s, trace)
    g.rng = random.Random(seed)
    k = Script(s, g, ids, trace)
    if ai: k.ai = {0} if s.get('script') else {0, 1, 2, 3}
    K[0] = k
    g.priority_driver = k.driver
    t0 = time.time(); why = ''
    try:
        walk(g); why = 'over' if g.is_game_over() else 'the walk ended'
    except Stop: pass
    k.look()
    if why: k.notes.append(f'ended before the check: {why}')
    for n in k.todo: k.notes.append(f"not played: {n['do']} {n.get('card', '')}")
    if trace: print('\n'.join('   | ' + l for l in g.log[-30:]), file=sys.stderr)
    b = board(g, s['id'], time.time() - t0, not ai); b['seed'] = seed
    print(f"TOKENS\t{s['id']}\t{seed}\t{','.join(k.made)}"); print('BOARD\t' + json.dumps(b))
    for n in k.notes: print(f"NOTE\t{s['id']}\t{seed}\t" + n.replace('\n', ' '))


if __name__ == '__main__':
    only = sys.argv[3] if len(sys.argv) > 3 else ''
    ai = sys.argv[1] == 'choices'
    part, of = (int(x) for x in sys.argv[4:6]) if len(sys.argv) > 5 else (0, 1)
    for i, s in enumerate(json.load(open(sys.argv[2]))):
        if only not in ('', '-') and s['id'] != only or i % of != part: continue
        for seed in range(1, 11 if ai else 2):
            try: run(s, only not in ('', '-') and seed == 1, seed, ai)
            except LookupError as e: print(f"ERROR\t{s['id']}\tnot loadable: {e}"); break
            except Exception as e:
                print(f"ERROR\t{s['id']}\tcrash {type(e).__name__} {e}".replace('\n', ' ')[:300])
                if only not in ('', '-'): traceback.print_exc()
                break
            sys.stdout.flush()
