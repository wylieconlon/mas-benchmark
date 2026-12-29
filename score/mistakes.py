"""The 18 mistakes looked for in a recorded game. docs/games.md says in words what counts and what doesn't.

Every rule is fixed: the same recorded game always gets the same count, and nobody judges a play.
Rules read what a card does from its printed text. A rule only fires when the record shows all it needs.
"""
import collections
import gzip
import json
import os
import re

RULES = ['own_target', 'self_kill', 'own_wipe', 'cannot_die', 'x_zero', 'extra_combat', 'fog', 'loop', 'no_land',
         'idle', 'discard', 'never_equips', 'missed_kill', 'no_block', 'overkill', 'bad_attack', 'held_answer', 'left_open']
AVOIDABLE = ('no_block', 'left_open', 'self_kill')    # the mistakes that knock their own player out
I = re.IGNORECASE
CARDS = {}    # name -> [mana cost, mana value, type, text]


def read_cards(path):
    with (gzip.open if path.endswith('.gz') else open)(path, 'rt') as f:
        CARDS.update(json.load(f))


def card(name):
    return CARDS.get(name) or CARDS.get((name or '').split(' // ')[0]) or ['', 0, '', '']


def cost(name):
    return card(name)[0] or ''


def full_text(name):
    return card(name)[3] or ''


def text(name):
    """The printed text without reminder text."""
    return re.sub(r'\([^)]*\)', '', full_text(name))


def kind(name):
    return (card(name)[2] or '').split(' // ')[0].lower()


def is_spell(name):
    return 'instant' in kind(name) or 'sorcery' in kind(name)


def clauses(name):
    return [c for c in re.split(r'[.\n•]', text(name)) if c.strip()]


REMOVE = re.compile(r'\b(destroy|exile)s? (up to \w+ )?(another |other )?target|owner of target .*shuffles it into', I)
WIPE = re.compile(r'(destroy|exile) (all|each)|damage to each (?!opponent\b|player\b|of\b)'
                  r'|(all|each) (other )?(non\S+ )?creatures? gets? -|each player sacrifices (?!an? |one )|return (all|each) ', I)
# Permanents that make their controller hard to attack.
SHIELD = re.compile(r"attack you\b.*unless|creatures can attack you|can't attack you\b|damage that would be dealt to you"
                    r"|life total to less than|can't lose the game", I)
# Can't be hurt until their own next turn (Teferi's Protection, The One Ring), or a fog this turn.
SAFE = re.compile(r"you gain protection from everything|your life total can't change|you can't lose the game this turn", I)
FOG_NOW = re.compile(r'prevent all (combat )?damage that would be dealt (this turn|to you)', I)
# A creature that gives something when it dies, or comes back: losing it in an attack isn't a mistake.
GOOD_DEATH = re.compile(r'\b(encore|undying|persist)\b|when(ever)? [^.\n]{0,60}\bdies\b', I)
# Cards that are often better kept for later.
KEEP = re.compile(r'end step, sacrifice (it|this)|cumulative upkeep|\bevoke\b|\bimprint\b|opponent gains control of'
                  r'|sacrifice this[^:.]*: add|when [^.]*\benters\b[^.]*\b(destroy|exile|damage|counter target)', I)
NEEDS_CREATURE = re.compile(r'^equip\b|tap an untapped creature you control', I | re.M)
SMALL_TOKENS = re.compile(r'(Treasure|Food|Clue|Blood|Map|Gold|Junk|Powerstone|Lander)( Token)?$')


def removal_clauses(name):
    return [c for c in clauses(name) if REMOVE.search(c)]


def removes_opponents_permanents(name):
    """It can destroy, exile or shuffle away a permanent of somebody else, and gives nothing back for using it on your own."""
    t = text(name)
    # the target you own is for its other effect (Sheltered by Ghosts, Airbender's Reversal)
    if re.search(r"^enchant [^\n]*you control|target (?![^.,]*don't control)[^.,]*you control\b", t, I | re.M):
        return False
    # Polymorph gives another creature back
    if re.search(r"return (it|that card|them|those cards|the exiled)|that('s| is|’s) a copy|that are copies|copies of (it|that)"
                 r'|reveals cards from the top of their library until', t, I):
        return False
    return any(not re.search(r'target[^,]*(you control|you own)|target[^,]*\bcards?\b', c, I) for c in removal_clauses(name))


def nothing_gained_by_holding(play, has_creatures=True):
    """A creature, artifact, enchantment, planeswalker or commander that is as good now as later."""
    name = play['name']
    if KEEP.search(text(name)) or not has_creatures and NEEDS_CREATURE.search(text(name)):
        return False
    if play.get('x') or play.get('kind') not in ('spell', 'commander'):
        return False
    k = kind(name)
    if not k or not card(name)[1] or 'aura' in k or is_spell(name) or re.search(r'\bflash\b|multikicker', text(name), I):
        return False
    return any(w in k for w in ('creature', 'artifact', 'enchantment', 'planeswalker'))


def useless_at_zero(name):
    """An X spell that does nothing when X is 0."""
    t = text(name)
    if re.search(r'rather than pay this spell|search your library', t, I):
        return False
    # a token has mana value 0 (Entrancing Melody), and so do some spells (Electrodominance)
    if re.search(r'target [^.]*with mana value X|spell with mana value X', t, I):
        return False
    if re.search(r'gains? [^.]*(hexproof|indestructible|protection)', t, I):    # Tyvar's Stand
        return False
    if is_spell(name):
        rest = [c for c in clauses(name) if not re.search(r'\bX\b|this way|that (much|many)', c)]
        does = r'\b(draw|destroy|exile|create|return|counter|damage|gain|search|untap|get|fight|hexproof|indestructible)\w*\b'
        return not any(re.search(does, c, I) for c in rest)
    return 'creature' in kind(name) and bool(re.search(r'enters with (x|twice x) \+1/\+1 counters', t, I))


def is_creature(permanent):
    return permanent.get('power') is not None


def has(permanent, keyword):
    return any(keyword in str(k).lower() for k in permanent.get('keywords') or [])


def seats(state):
    return {s['seat']: s for s in state or []}


def match(wanted, partners):
    """How the most of `wanted` can each get a partner of their own, taken in order. partners(x) lists the ids that fit x."""
    taken, found = {}, []

    def place(x, tried):
        for c in partners(x):
            if c not in tried:
                tried.add(c)
                if c not in taken or place(taken[c], tried):
                    taken[c] = x
                    return True
        return False
    for x in wanted:
        if place(x, set()):
            found.append(x)
    return found


class Game:
    """One recorded game. score() returns its mistakes: rule, turn, seat and a note in words."""

    def __init__(self, path):
        with (gzip.open if path.endswith('.gz') else open)(path, 'rt') as f:
            self.events = [json.loads(line) for line in f]
        for e in self.events:
            if e['e'] in ('cast', 'activate'):
                e.setdefault('name', '')    # an ability of a card that no longer exists
        self.head, self.last = self.events[0], self.events[-1]
        self.turns, self.found = [], []
        for e in self.events:
            if e['e'] == 'turn':
                self.turns.append({'n': e.get('n'), 'seat': e['seat'], 'events': [], 'state': e.get('state')})
            elif self.turns and e['e'] != 'end':
                self.turns[-1]['events'].append(e)
        self.players = [p['seat'] for p in self.head['players']]
        self.commanders = {p['seat']: p.get('commanders') or [] for p in self.head['players']}
        self.own_turns = collections.Counter(t['seat'] for t in self.turns)

    def mistake(self, rule, turn, seat, note):
        self.found.append({'rule': rule, 'turn': turn['n'], 'seat': seat, 'note': note})

    def score(self):
        self.idle_last_turn = {}
        self.could_equip, self.equipped = collections.defaultdict(set), set()
        self.commander_damage = collections.Counter()
        self.out, self.safe, self.sent_away = set(), set(), {}
        for i, t in enumerate(self.turns):
            t['next'] = self.turns[i + 1]['state'] if i + 1 < len(self.turns) else None
            t['lost'] = {e['seat']: e for e in t['events'] if e['e'] == 'lose'}
            self.safe.discard(t['seat'])
            for e in t['events']:
                if e['e'] == 'cast' and SAFE.search(text(e.get('name'))):
                    self.safe.add(e['seat'])
            t['fog'] = any(e['e'] in ('cast', 'activate') and FOG_NOW.search(text(e.get('name'))) for e in t['events'])
            self.cards_played(t)
            self.self_kill(t)
            self.own_wipe(t)
            self.loop(t)
            self.unused(t)
            self.combats(t)
            self.held_answer(t)
            self.out |= set(t['lost'])
            self.remember_attack(t)
        for (seat, name), turns in self.could_equip.items():
            if len(turns) >= 3 and (seat, name) not in self.equipped:
                self.found.append({'rule': 'never_equips', 'turn': max(turns), 'seat': seat, 'note': f'{name} ({len(turns)} turns)'})
        return self.found

    # own_target, cannot_die, x_zero, extra_combat, fog

    def cards_played(self, t):
        board = {b['id']: b for s in t['state'] or [] for b in s.get('board') or []}
        attacked = False
        for i, e in enumerate(t['events']):
            for s in e.get('state') or []:
                board.update((b['id'], b) for b in s.get('board') or [])
            attacked = attacked or e['e'] == 'attack' and bool(e.get('attackers'))
            if e['e'] == 'activate' and e.get('equip'):
                self.equipped.add((e['seat'], e['name']))
            if e['e'] not in ('cast', 'activate') or e.get('copy'):
                continue
            self.targets_of(t, i, e, board)
            if e['e'] == 'cast':
                self.x_zero(t, i, e)
                self.combat_spells(t, i, e, attacked)

    def targets_of(self, t, i, e, board):
        name, seat = e.get('name'), e['seat']
        at_players = any('player' in x for x in e.get('targets') or [])
        targets = [x for x in e.get('targets') or []
                   if 'player' not in x and not x.get('spell') and x.get('zone', 'battlefield').lower() == 'battlefield']
        if not targets:
            return
        # with several effects, the target may be for another one than the removal
        several = ('•' in full_text(name) or e['e'] == 'activate'
                   or len(removal_clauses(name)) < sum('target' in c.lower() for c in clauses(name)))
        if not at_players and all(x.get('seat') == seat for x in targets) and removes_opponents_permanents(name):
            # its own creature may be about to go anyway (Path to Exile in answer to a forced sacrifice)
            answering = t['seat'] != seat and any(y['e'] in ('cast', 'activate', 'attack') and y['seat'] != seat
                                                  for y in t['events'][max(0, i - 3):i])
            removed = {x['id'] for x in t['events'][i + 1:] if x['e'] == 'leave' and x.get('by_name') == name
                       and x.get('why') in ('destroy', 'exile', 'other', 'bounce') and x.get('to') != 'hand'}
            if not answering and (not several or any(x['id'] in removed for x in targets)):
                self.mistake('own_target', t, seat, f"{name} on own {', '.join(x['name'] for x in targets)}")
        # Artifact Mutation and Polymorph do something anyway
        does_more = (r"\bexile|gets? -|loses? (all abilities|indestructible)|where X is that \w+'s mana value"
                     r'|reveals cards from the top')
        if (e['e'] == 'cast' and not several and re.search(r'\bdestroy target', text(name), I) and not re.search(does_more, text(name), I)
                and all(x.get('indestructible') or has(board.get(x['id'], {}), 'indestructible') for x in targets)):
            self.mistake('cannot_die', t, seat, f"{name} on {', '.join(x['name'] for x in targets)}")

    def x_zero(self, t, i, e):
        name, seat = e['name'], e['seat']
        if '{X}' not in cost(name) or not useless_at_zero(name):
            return
        if 'x' in e:
            wasted = e['x'] == 0 and e.get('from', 'hand') in ('hand', 'command') and not self.stayed(t, i, e)
        else:    # X isn't recorded, so only a creature that dies at once is seen
            wasted = 'creature' in kind(name) and any(
                y['e'] == 'leave' and y['name'] == name and y['seat'] == seat and y.get('why') == 'toughness' for y in t['events'][i + 1:i + 4])
        if wasted:
            self.mistake('x_zero', t, seat, name)

    @staticmethod
    def stayed(t, i, e):
        """A creature cast for X = 0 is still in play at the next look: something else gave it a counter."""
        state = next((x['state'] for x in t['events'][i + 1:] if x.get('state')), t['next'])
        return 'creature' in kind(e['name']) and any(b['name'] == e['name'] for b in seats(state).get(e['seat'], {}).get('board') or [])

    def combat_spells(self, t, i, e, attacked):
        name, seat, words = e['name'], e['seat'], text(e['name'])
        if not is_spell(name):
            return
        if 'additional combat phase' in words.lower() and seat == t['seat'] and 'cards' not in words.lower():
            later = any(y['e'] == 'attack' and y.get('attackers') for y in t['events'][i + 1:])
            # Full Throttle untaps later
            needs_attackers = 'attacked this turn' in words.lower() and not re.search('postcombat|second main|beginning of each combat', words, I)
            if not attacked and needs_attackers or not later:
                self.mistake('extra_combat', t, seat, f"{name}, {'before any attack' if later else 'no attack after it'}")
        if (not attacked and '•' not in words and 'transform all' not in words.lower()
                and re.search(r'prevent all combat damage that would be dealt( this turn| by)', words, I)):
            self.mistake('fog', t, seat, name)

    # self_kill

    def self_kill(self, t):
        for seat, lost in t['lost'].items():
            if not any(p != seat and p not in self.out and p not in t['lost'] for p in self.players):
                continue
            why, before = lost.get('why'), t['events'][:t['events'].index(lost)]
            by, own = lost.get('by_name'), lost.get('by_seat') == seat
            if why == 'life':
                by, own = self.last_life(t, seat, before, by, own)
            elif why in ('commander damage', 'poison'):
                own = False
            elif why == 'library':
                by, own = self.last_card(t, seat, lost, before, by, own)
            if own and (by in CARDS or by is None):
                what = by or ('drew or milled its own last cards' if why == 'library' else 'own card')
                self.mistake('self_kill', t, seat, f'{what} ({why})')

    @staticmethod
    def last_life(t, seat, before, by, own):
        """What took the player's last life, and whether that was its own doing."""
        taken = [e for e in before if e['e'] == 'life' and e['seat'] == seat and (e.get('amount') or 0) < 0
                 or e['e'] == 'damage' and (e.get('to') or {}).get('player') == seat]
        if not taken:
            return by, own
        last = taken[-1]
        name, paid = last.get('name'), last.get('paid') is True
        own = paid or (last.get('seat') if last['e'] == 'damage' else last.get('by_seat')) == seat
        # an opponent changed the card (Deadpool, Trading Card swaps text boxes)
        if last['e'] == 'life' and name in CARDS and not re.search(r'\blife\b', full_text(name)):
            own = False
        # on another player's turn a trigger of its own permanent isn't its choice (an opponent's board wipe and Undead Augur)
        trigger = 'land' not in kind(name) and re.search(r'\b(when|whenever|at the beginning)\b', text(name), I)
        used = any(e['e'] in ('cast', 'activate') and e['seat'] == seat and e['name'] == name for e in t['events'])
        if t['seat'] != seat and not paid and trigger and not used:
            own = False
        return name, own

    @staticmethod
    def last_card(t, seat, lost, before, by, own):
        """Whether the player emptied its own library."""
        if lost.get('by_seat') is None:
            sizes = [s['library'] for e in [{'state': t['state']}, *before] for s in e.get('state') or []
                     if s['seat'] == seat and s.get('library') is not None]
            drew = any(e['e'] in ('cast', 'activate') and e['seat'] == seat and re.search(r'draw|mill|library', text(e['name']), I) for e in before)
            return None, bool(sizes and sizes[-1] >= 4 and drew and t['seat'] == seat)
        return by, own and t['seat'] == seat    # on another player's turn, another player's spell set off the last draw

    # own_wipe

    def own_wipe(self, t):
        events = t['events']
        removed = collections.defaultdict(list)
        for e in events:
            if e['e'] == 'leave' and e.get('by_name') and e.get('by_seat') is not None:
                removed[e['by_name'], e['by_seat']].append(e)
        played = {(e['name'], e['seat']) for e in events if e['e'] in ('cast', 'activate')}
        looks = [seats(x.get('state')) for x in [t, *events] if x.get('state')]
        power = {b['id']: b.get('power') or 0 for look in looks for s in look.values() for b in s.get('board') or []}
        for (name, seat), gone in removed.items():
            words = text(name)
            gives_back = r'to the battlefield|cast (it|them|those)|this way, (you )?(create|draw)'
            if (name, seat) not in played or not WIPE.search(words) or re.search(gives_back, words, I):
                continue
            gone = [e for e in gone if not SMALL_TOKENS.match(e['name'])]
            # it took a player out the same turn (Culling Ritual with Blood Artist)
            if not gone or any(e['e'] == 'lose' and e['seat'] != seat for e in events[events.index(gone[0]):]):
                continue
            # its creatures were worth something dying (Omnath, Locus of Rage)
            mine = {b['name'] for look in looks for b in look.get(seat, {}).get('board') or []}
            if any(re.search(r'whenever [^.]*\bdies\b[^.]*,[^.]*(damage|lose|drain|draw)', text(n), I) for n in mine):
                continue
            everything = re.search(r'(all|each) (other )?(nonland )?permanents?', words, I)
            if not everything:
                gone = [e for e in gone if 'creature' in kind(e['name']) or e.get('token') or not kind(e['name'])]
            # an engine whose card also destroys small creatures: not the player's choice (Elspeth, Sun's Champion)
            if limit := re.search(r'power (\d+) or (greater|less)', words):
                in_reach = (lambda p: p >= int(limit[1])) if limit[2] == 'greater' else (lambda p: p <= int(limit[1]))
                gone = [e for e in gone if (in_reach(power[e['id']]) if e['id'] in power else not (e.get('token') or e['name'] not in CARDS))]
            ours = [e for e in gone if e['seat'] == seat and e['name'] != name]
            theirs = [e for e in gone if e['seat'] != seat]
            (a, strong), (b, weak) = ((sum(self.worth(e) for e in side), sum(power.get(e['id'], 1) for e in side)) for side in (ours, theirs))
            if a > b and strong >= weak:
                self.mistake('own_wipe', t, seat, f"{name}: own {'permanents' if everything else 'creatures'} worth {a:g} ({len(ours)}), "
                                                  f"opponents' {b:g} ({len(theirs)})")

    @staticmethod
    def worth(e):
        return 1 if e.get('token') or not kind(e['name']) or e['name'] not in CARDS else card(e['name'])[1]

    # loop

    def loop(self, t):
        def look(state, seat):
            """((life, hand, board, power), library) of the player, and the same of the others."""
            by_seat = {s['seat']: ((s['life'], len(s['hand']), len(s['board']), sum(b.get('power') or 0 for b in s['board'])), s['library'])
                       for s in state or []}
            mine = by_seat.pop(seat, None)
            return mine and (mine, list(by_seat.values()))

        def got_nothing(before, after):
            (mine, library), others = before
            (mine2, library2), others2 = after
            return (all(p >= q for p, q in zip(mine, mine2)) and library == library2
                    and all(o[0] <= n[0] and o[2] <= n[2] and lib == lib2 for (o, lib), (n, lib2) in zip(others, others2)))
        states = [(-1, t['state']), *((i, e['state']) for i, e in enumerate(t['events']) if e.get('state')), (len(t['events']), t['next'])]
        run, reported = None, set()
        for i, e in enumerate([*t['events'], {'e': 'stop'}]):
            key = (e['seat'], e.get('id'), e['name']) if e['e'] == 'activate' else None
            if run and key == run['key']:
                run['times'] += 1
                continue
            # station puts on charge counters, which aren't in the state
            if (run and run['times'] >= 10 and run['key'] not in reported and not re.search(r'^station\b', text(run['key'][2]), I | re.M)):
                seat, _, name = run['key']
                before = look([s for j, s in states if j < run['start']][-1], seat)
                after = look(next(s for j, s in states if j >= i), seat)
                if before and after and got_nothing(before, after):
                    reported.add(run['key'])
                    self.mistake('loop', t, seat, f"{name}, {run['times']} times")
            run = {'key': key, 'times': 1, 'start': i} if key else None

    # no_land, idle, discard, never_equips

    def unused(self, t):
        seat, events = t['seat'], t['events']
        ends = [i for i, e in enumerate(events) if e['e'] == 'main_end' and e['seat'] == seat]
        # a turn that ended in combat never came to its last main phase
        if not ends or seat in t['lost'] or any(e['e'] == 'attack' and e['seat'] == seat for e in events[ends[-1]:]):
            self.idle_last_turn[seat] = False
            return
        playable = events[ends[-1]].get('playable') or []
        me = seats(t['next'] or t['state']).get(seat, {})
        board = me.get('board') or []
        # a land with a mana value is the back of a spell (Sea Gate, Reborn), and keeping the spell can be right
        lands = {p['name'] for p in playable if p.get('kind') == 'land' and 'land' in kind(p['name']) and not card(p['name'])[1]}
        # Lotus Field costs two lands, and Golgari Rot Farm returns itself when it is alone
        landless = 'board' in me and not any('land' in kind(b['name']) for b in board)
        lands = sorted(n for n in lands if not re.search(r'enters, sacrifice (a|two) lands?', text(n), I)
                       and not (landless and re.search(r'return a land you control', text(n), I)))
        if lands:
            self.mistake('no_land', t, seat, ', '.join(lands))
        in_play = {b['name'] for b in board}
        could = [p for p in playable if nothing_gained_by_holding(p, any(is_creature(b) for b in board)) and p['name'] not in in_play]
        idle = bool(could) and not any(e['e'] == 'cast' and e['seat'] == seat for e in events)
        if idle and self.idle_last_turn.get(seat):
            self.mistake('idle', t, seat, ', '.join(sorted({p['name'] for p in could})))
        self.idle_last_turn[seat] = idle
        thrown = [e['name'] for e in events[ends[-1]:] if e['e'] == 'discard' and e['seat'] == seat and e.get('why') == 'hand size']
        in_hand = sorted({p['name'] for p in could if p.get('from', 'hand') == 'hand' and p.get('kind') == 'spell'})
        if thrown and in_hand:
            self.mistake('discard', t, seat, f"threw away {', '.join(thrown)} while {', '.join(in_hand)} could be cast")
        for p in playable:
            if p.get('kind') == 'equip':
                self.could_equip[seat, p['name']].add(t['n'])

    # missed_kill, no_block, left_open, overkill, bad_attack

    def combats(self, t):
        events, reported = t['events'], set()
        attacks = [i for i, e in enumerate(events) if e['e'] == 'attack' and e['seat'] == t['seat']]
        for i, following in zip(attacks, [*attacks[1:], len(events)]):
            stop = next((j for j in range(i + 1, following) if events[j]['e'] in ('main_end', 'land')
                         or (events[j].get('phase') or '').startswith('main')), following)
            c = Combat(self, t, events[i], events[i + 1:stop], i, reported)
            c.missed_kill()
            c.no_block()
            c.left_open()
            c.overkill()
            c.bad_attack()
            for e in c.events:
                if e['e'] == 'damage' and e.get('combat') and e['seat'] == t['seat'] and 'player' in (e.get('to') or {}):
                    self.commander_damage[e['to']['player'], t['seat'], e['name']] += e['amount']

    def remember_attack(self, t):
        """For left_open: who attacked with what on its own last turn, and what the others had in play then."""
        seat = t['seat']
        self.sent_away.pop(seat, None)
        attacks = [e for e in t['events'] if e['e'] == 'attack' and e['seat'] == seat and e['attackers'] and e.get('state')]
        if not attacks or any(p != seat for p in t['lost']):
            return
        state = seats(attacks[-1]['state'])
        if seat in state:
            power = {p: sum(max(0, b['power']) for b in s['board'] if is_creature(b)) for p, s in state.items() if p != seat}
            self.sent_away[seat] = {'turn': t, 'ids': {x['id'] for e in attacks for x in e['attackers']}, 'life': state[seat]['life'], 'power': power}

    # held_answer

    def held_answer(self, t):
        for i, e in enumerate(t['events']):
            if e['e'] != 'cast' or not e.get('could_respond'):
                continue
            name, after = e['name'], t['events'][i + 1:]
            if any(x['e'] == 'countered' and x.get('id') == e.get('id') for x in after):
                continue
            until_attack = next((j for j, x in enumerate(after) if x['e'] in ('attack', 'main_end')), len(after))
            for seat, names in e['could_respond'].items():
                seat = int(seat)
                answers = [n for n in names if re.search(r'\bcounter target (noncreature )?spell\b', text(n), I) and 'unless' not in text(n)
                           and not ('noncreature spell' in text(n) and 'creature' in kind(name))]
                lost = t['lost'].get(seat)
                if seat == e['seat'] or not answers or not lost or lost not in after:
                    continue
                if any(x['e'] == 'cast' and x['seat'] == seat and x['name'] in answers for x in after[:until_attack]):
                    continue
                pump = re.search(r'creatures you control (get|gain|have)', text(name), I) and lost.get('by_seat') == e['seat']
                if lost.get('by_name') == name or pump:
                    self.mistake('held_answer', t, seat, f"{', '.join(answers)} not used on {name}")


class Combat:
    """One declared attack, with what happened until the combat ended."""

    def __init__(self, game, turn, attack, events, at, reported):
        self.game, self.turn, self.attack, self.events, self.at, self.reported = game, turn, attack, events, at, reported
        self.me = turn['seat']
        self.state = seats(attack.get('state'))
        self.mine = {b['id']: b for b in self.state.get(self.me, {}).get('board') or []}
        self.blockers = {s: [b for b in x['board'] if is_creature(b) and not b.get('tapped') and 'creature' in (kind(b['name']) or 'creature')]
                         for s, x in self.state.items()}
        self.sent = collections.defaultdict(list)    # player -> attackers
        for x in attack['attackers']:
            self.sent[x.get('to')].append(x)
        end = game.last
        self.wins_game = end.get('end') == 'finished' and end.get('winner') == self.me and turn is game.turns[-1]

    def once(self, rule, player, *mistake):
        self.reported.add((rule, player))
        self.game.mistake(rule, *mistake)

    def has(self, attacker, keyword):
        return has(self.mine.get(attacker['id'], {}), keyword)

    def power(self, attacker):
        """The damage it deals to a player. Infect deals none, double strike twice."""
        if self.has(attacker, 'infect'):
            return 0
        known = attacker if attacker.get('power') is not None else self.mine.get(attacker['id'], attacker)
        return max(0, known.get('power') or 0) * (2 if self.has(attacker, 'double strike') else 1)

    def total(self, attackers):
        return sum(self.power(x) for x in attackers)

    def at_player(self, player):
        """The attackers that go for the player and not for a planeswalker."""
        return [x for x in self.sent[player] if not (x.get('to_permanent') or x.get('at'))]

    def unblockable(self, attacker, player):
        """No untapped creature of that player could block it."""
        creature, blockers = self.mine.get(attacker['id'], attacker), self.blockers.get(player, [])
        return (not blockers or has(creature, "can't be blocked") or has(creature, 'menace') and len(blockers) < 2
                or has(creature, 'flying') and not any(has(b, 'flying') or has(b, 'reach') for b in blockers))

    def cannot_be_hurt(self, player):
        return player in self.game.safe or self.turn['fog']

    def in_this_combat(self, lost):
        return self.turn['events'].index(lost) >= self.at

    def missed_kill(self):
        if ('missed_kill', None) in self.reported or self.wins_game or any(p != self.me for p in self.turn['lost']):
            return
        for p, s in self.state.items():
            if p == self.me or self.cannot_be_hurt(p) or any(SHIELD.search(text(b['name'])) for b in s['board']):
                continue
            could = [self.mine[x['id']] for x in self.attack.get('could_attack') or []
                     if p in x['to'] and not x.get('tax') and x['id'] in self.mine and self.unblockable(self.mine[x['id']], p)]
            sent = self.total(x for x in self.at_player(p) if self.unblockable(x, p))
            if could and self.total(could) >= s['life'] > sent:
                self.once('missed_kill', None, self.turn, self.me,
                          f"{self.total(could)} damage player {p} at {s['life']} life couldn't block, sent {sent}")
                return

    def no_block(self):
        for b in self.events:
            if b['e'] != 'block' or b['seat'] not in self.turn['lost'] or not self.state.get(b['seat']):
                continue
            p, lost = b['seat'], self.turn['lost'][b['seat']]
            when, block = self.turn['events'].index(lost), self.turn['events'].index(b)
            if not self.in_this_combat(lost) or when > block + len(self.events):
                continue
            if lost.get('why') not in ('life', 'commander damage') or ('no_block', p) in self.reported:
                continue
            attackers, life = self.at_player(p), self.state[p]['life']
            can_block = collections.defaultdict(list)
            for c in b.get('could_block') or []:
                for a in c['attackers']:
                    can_block[a].append(c['id'])
            # a blocked trampler counts as stopped here, so `now` is never too high
            blocked = {z['attacker'] for z in b['blocks']}
            now = self.total(x for x in attackers if x['id'] not in blocked)
            best = self.total(attackers) - self.total(self.stoppable(attackers, lambda x: can_block[x['id']]))
            deadly = [x for x in attackers if x['name'] in self.game.commanders[self.me]
                      and self.game.commander_damage[p, self.me, x['name']] + self.power(x) >= 21]
            if now >= life > best and all(can_block[x['id']] for x in deadly):
                self.once('no_block', p, self.turn, p, f'{now} damage at {life} life, blocks could have made it {best}')
            elif (lost.get('why') == 'commander damage' and best < life and len(deadly) == 1 and deadly[0]['id'] not in blocked
                  and can_block[deadly[0]['id']] and self.one_blocker_stops(deadly[0])):
                self.once('no_block', p, self.turn, p, 'commander damage it could have blocked')

    def one_blocker_stops(self, attacker):
        return not self.has(attacker, 'trample') and not self.has(attacker, 'menace') and self.power(attacker) > 0

    def stoppable(self, attackers, blockers_of):
        """The attackers that single blocks could stop together, the strongest first."""
        strongest = sorted((x for x in attackers if self.one_blocker_stops(x)), key=self.power, reverse=True)
        return match(strongest, blockers_of)

    def left_open(self):
        for p, lost in self.turn['lost'].items():
            before = self.game.sent_away.get(p)
            if (p == self.me or not before or not self.state.get(p) or lost.get('why') != 'life' or not self.in_this_combat(lost)
                    or ('left_open', p) in self.reported or ('no_block', p) in self.reported):
                continue
            blocked = {z['attacker'] for b in self.events if b['e'] == 'block' for z in b['blocks']}
            attackers = [x for x in self.at_player(p) if x['id'] not in blocked]
            now, life = self.total(attackers), self.state[p]['life']
            if now < life or before['power'].get(self.me, 0) < before['life']:
                continue
            home = [b for b in self.state[p]['board'] if b['id'] in before['ids'] and b.get('tapped') and is_creature(b)]

            def blockers_of(x):
                if self.has(x, "can't be blocked"):
                    return []
                return [c['id'] for c in home if not self.has(x, 'flying') or has(c, 'flying') or has(c, 'reach')]
            left = now - self.total(self.stoppable(attackers, blockers_of))
            if life > left:
                self.once('left_open', p, before['turn'], p, f"attacked with {', '.join(sorted(b['name'] for b in home))}, then died to "
                                                             f'{now} damage at {life} life that they could have cut to {left}')

    def overkill(self):
        for p, attackers in self.sent.items():
            if p not in self.state or p not in self.turn['lost'] or ('overkill', p) in self.reported or self.wins_game:
                continue
            hits = [e['amount'] for e in self.events if e['e'] == 'damage' and e.get('combat') and (e.get('to') or {}).get('player') == p and e['amount'] > 0]
            total, life = sum(hits), self.state[p]['life']
            some_of = {0}    # what every choice of the hits adds up to
            for h in hits:
                some_of |= {s + h for s in some_of}
            for q, s in self.state.items():
                if q in (self.me, p) or self.cannot_be_hurt(q) or q in self.turn['lost'] or self.blockers[q] or s['life'] <= 0:
                    continue
                could = {x['id'] for x in self.attack.get('could_attack') or [] if q in x['to']}
                if could >= {x['id'] for x in attackers} and any(n >= life and total - n >= s['life'] for n in some_of):
                    self.once('overkill', p, self.turn, self.me,
                              f"{total} damage to player {p} at {life} life, player {q} at {s['life']} life had no blockers")
                    break

    def bad_attack(self):
        if any(e['e'] in ('cast', 'activate') and e['seat'] != self.me for e in self.events):
            return
        for p, attackers in self.sent.items():
            ids = {x['id'] for x in attackers}
            lost = [e['name'] for e in self.events if e['e'] == 'leave' and e.get('id') in ids
                    and e.get('why') in ('damage', 'destroy') and not GOOD_DEATH.search(text(e['name']))]
            hit = [e.get('to') or {} for e in self.events if e['e'] == 'damage' and e.get('id') in ids]
            hurt = any(e['e'] == 'damage' and e.get('id') in ids and e['amount'] > 0 and (e.get('to') or {}).get('player') == p for e in self.events)
            killed = any(e['e'] == 'leave' and e['seat'] == p for e in self.events)
            if lost and p is not None and not hurt and not killed and not any('planeswalker' in kind(to.get('name')) for to in hit):
                self.game.mistake('bad_attack', self.turn, self.me, f"lost {', '.join(lost)} attacking player {p} with {len(attackers)}")
