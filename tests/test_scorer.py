"""python3 -m unittest discover tests: the scorer on small made-up boards and games. The cards are made up too."""
import json
import os
import sys
import tempfile
import unittest
from unittest import mock

sys.path.insert(0, os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), 'score'))
import all as score
import boards
import games
import mistakes

mistakes.CARDS.update({
    'Forest': ['', 0, 'Basic Land — Forest', '({T}: Add {G}.)'],
    'Bear': ['{1}{G}', 2, 'Creature — Bear', ''],
    'Giant': ['{4}{G}{G}', 6, 'Creature — Giant', ''],
    'Parting Gift': ['{3}', 3, 'Creature — Golem', 'When this creature dies, draw a card.'],
    'Slay': ['{2}{B}', 3, 'Instant', 'Destroy target permanent.'],
    'Banish': ['{W}', 1, 'Instant', 'Exile target creature.'],
    'Blink': ['{W}', 1, 'Instant', 'Exile target creature you control, then return it to the battlefield.'],
    'Sweep': ['{2}{W}{W}', 4, 'Sorcery', 'Destroy all creatures.'],
    'Drain X': ['{X}{B}{B}', 2, 'Sorcery', 'Each opponent loses X life.'],
    'Hydra X': ['{X}{X}', 0, 'Creature — Hydra', 'This creature enters with X +1/+1 counters on it.'],
    'Again': ['{3}{R}', 4, 'Sorcery', 'Untap all creatures that attacked this turn. After this main phase, there is an additional combat phase.'],
    'Mist': ['{G}', 1, 'Instant', 'Prevent all combat damage that would be dealt this turn.'],
    'Stone': ['{1}', 1, 'Artifact', '{T}: Add {C}{C}.'],
    'Blade': ['{1}', 1, 'Artifact — Equipment', 'Equip {1}'],
    'Refuse': ['{U}{U}', 2, 'Instant', 'Counter target spell.'],
    'Toll': ['{B}', 1, 'Sorcery', 'As an additional cost, pay X life.'],
    'Victory': ['{U}{U}', 2, 'Creature — Oracle', 'When this creature enters, you win the game.'],
    'Haven': ['{2}{W}', 3, 'Instant', "Until your next turn, your life total can't change."],
})


def permanent(id_, name, power=None, tapped=False, keywords=()):
    return {'id': id_, 'name': name, 'tapped': tapped, 'keywords': list(keywords), **({} if power is None else {'power': power, 'toughness': power})}


def table(*in_play, life=(40, 40, 40, 40)):
    return [{'seat': s, 'life': life[s], 'hand': ['Forest'], 'library': 50, 'board': list(in_play[s]) if s < len(in_play) else []} for s in range(4)]


def turn(n, seat, *events, state=None):
    return [{'e': 'turn', 'n': n, 'seat': seat, 'state': state or table()}, *events]


def cast(seat, name, *targets, **more):
    return {'e': 'cast', 'seat': seat, 'id': 900, 'name': name, 'targets': list(targets), 'from': 'hand', **more}


def use(seat, name, **more):
    return {'e': 'activate', 'seat': seat, 'id': 5, 'name': name, 'targets': [], **more}


def leave(id_, name, seat, by=None, by_seat=None, why='destroy'):
    return {'e': 'leave', 'id': id_, 'name': name, 'seat': seat, 'to': 'graveyard', 'why': why, 'by_name': by, 'by_seat': by_seat}


def main_end(seat, *names, kind='spell'):
    return {'e': 'main_end', 'seat': seat, 'playable': [{'name': n, 'kind': kind} for n in names]}


def lose(seat, why='life', by=None, by_seat=None):
    return {'e': 'lose', 'seat': seat, 'why': why, 'by_name': by, 'by_seat': by_seat}


def attack(seat, state, *sent):
    mine = {b['id']: b for b in state[seat]['board']}
    return {'e': 'attack', 'seat': seat, 'state': state, 'attackers': [{**mine[i], 'to': to} for i, to in sent],
            'could_attack': [{'id': i, 'to': [s for s in range(4) if s != seat]} for i in mine]}


def damage(id_, seat, to, amount):
    return {'e': 'damage', 'id': id_, 'name': 'Giant', 'seat': seat, 'to': {'player': to}, 'amount': amount, 'combat': True}


def block(seat, *pairs, could=()):
    return {'e': 'block', 'seat': seat, 'blocks': [{'blocker': b, 'attacker': a} for b, a in pairs],
            'could_block': [{'id': b, 'name': 'Bear', 'power': 2, 'toughness': 2, 'attackers': list(a)} for b, a in could]}


OWN, THEIRS = {'id': 1, 'name': 'Bear', 'seat': 0}, {'id': 2, 'name': 'Giant', 'seat': 1}
GIANT, BEAR = permanent(1, 'Giant', 6), permanent(2, 'Bear', 2)
FACING = table([GIANT], [BEAR])
LOW = table([GIANT], [BEAR], life=(40, 5, 40, 40))
OPEN = table([GIANT], life=(40, 5, 40, 40))
TOUGH = table([], [permanent(2, 'Giant', 6, keywords=['indestructible'])])


def two_giants(life):
    state = table([GIANT, permanent(3, 'Giant', 6)], life=(40, 5, life, 40))
    return turn(1, 0, attack(0, state, (1, 1), (3, 1)), damage(1, 0, 1, 6), damage(3, 0, 1, 6), lose(1))


def open_to_attack(tapped):
    before = table([GIANT], [permanent(2, 'Giant', 9)], life=(8, 40, 40, 40))
    after = table([{**GIANT, 'tapped': tapped}], [permanent(2, 'Giant', 9)], life=(8, 40, 40, 40))
    return turn(1, 0, attack(0, before, (1, 1))) + turn(2, 1, attack(1, after, (2, 0)), block(0), damage(2, 1, 0, 9), lose(0))


# rule, a game with the mistake, and one that looks like it and has none
CASES = [
    ('own_target', turn(1, 0, cast(0, 'Slay', OWN)), turn(1, 0, cast(0, 'Slay', THEIRS))),
    ('own_target', turn(1, 0, cast(0, 'Banish', OWN)), turn(1, 0, cast(0, 'Blink', OWN))),
    ('self_kill', turn(1, 0, {'e': 'life', 'seat': 0, 'amount': -40, 'name': 'Toll', 'by_seat': 0, 'paid': True}, lose(0, by='Toll', by_seat=0)),
     turn(1, 0, damage(2, 1, 0, 40), lose(0, by='Giant', by_seat=1))),
    ('own_wipe', turn(1, 0, cast(0, 'Sweep'), leave(1, 'Giant', 0, 'Sweep', 0), leave(2, 'Bear', 1, 'Sweep', 0)),
     turn(1, 0, cast(0, 'Sweep'), leave(1, 'Giant', 1, 'Sweep', 0), leave(2, 'Bear', 0, 'Sweep', 0))),
    ('cannot_die', turn(1, 0, cast(0, 'Slay', THEIRS), state=TOUGH), turn(1, 0, cast(0, 'Banish', THEIRS), state=TOUGH)),
    ('x_zero', turn(1, 0, cast(0, 'Drain X', x=0)), turn(1, 0, cast(0, 'Drain X', x=3))),
    ('x_zero', turn(1, 0, cast(0, 'Hydra X', x=0)), turn(1, 0, cast(0, 'Hydra X', x=0, copy=True))),
    ('extra_combat', turn(1, 0, cast(0, 'Again'), main_end(0)),
     turn(1, 0, attack(0, FACING, (1, 1)), cast(0, 'Again', phase='main2'), attack(0, FACING, (1, 1)), main_end(0))),
    ('fog', turn(1, 1, cast(0, 'Mist')), turn(1, 1, attack(1, FACING, (2, 0)), cast(0, 'Mist'))),
    ('loop', turn(1, 0, *[use(0, 'Stone')] * 12) + turn(2, 1), turn(1, 0, *[use(0, 'Stone')] * 12) + turn(2, 1, state=table(life=(40, 28, 40, 40)))),
    ('no_land', turn(1, 0, main_end(0, 'Forest', kind='land')), turn(1, 0, main_end(0))),
    ('idle', turn(1, 0, main_end(0, 'Stone')) + turn(2, 0, main_end(0, 'Stone')), turn(1, 0, main_end(0, 'Refuse')) + turn(2, 0, main_end(0, 'Refuse'))),
    ('discard', turn(1, 0, main_end(0, 'Stone'), {'e': 'discard', 'seat': 0, 'name': 'Stone', 'why': 'hand size'}),
     turn(1, 0, main_end(0), {'e': 'discard', 'seat': 0, 'name': 'Stone', 'why': 'hand size'})),
    ('never_equips', sum((turn(n, 0, main_end(0, 'Blade', kind='equip')) for n in (1, 2, 3)), []),
     sum((turn(n, 0, main_end(0, 'Blade', kind='equip')) for n in (1, 2, 3)), []) + turn(4, 0, use(0, 'Blade', equip=True))),
    ('missed_kill', turn(1, 0, attack(0, OPEN)), turn(1, 0, attack(0, LOW))),
    ('missed_kill', turn(1, 0, attack(0, OPEN)), turn(1, 1, cast(1, 'Haven')) + turn(2, 0, attack(0, OPEN))),
    ('no_block', turn(1, 0, attack(0, LOW, (1, 1)), block(1, could=[(2, [1])]), damage(1, 0, 1, 6), lose(1)),
     turn(1, 0, attack(0, LOW, (1, 1)), block(1), damage(1, 0, 1, 6), lose(1))),
    ('overkill', two_giants(6), two_giants(30)),
    ('bad_attack', turn(1, 0, attack(0, FACING, (1, 1)), block(1, (2, 1)), leave(1, 'Giant', 0, why='damage')),
     turn(1, 0, attack(0, FACING, (1, 1)), block(1, (2, 1)), leave(1, 'Parting Gift', 0, why='damage'))),
    ('held_answer', turn(1, 0, cast(0, 'Victory', could_respond={'1': ['Refuse']}), lose(1, 'card', 'Victory', 0)),
     turn(1, 0, cast(0, 'Victory', could_respond={'1': ['Refuse']}), cast(1, 'Refuse'), lose(1, 'card', 'Victory', 0))),
    ('left_open', open_to_attack(True), open_to_attack(False)),
]


def recorded(folder, events):
    path = os.path.join(folder, 'game.jsonl')
    with open(path, 'w') as f:
        for e in [{'e': 'game', 'table': 't', 'players': [{'seat': s, 'commanders': []} for s in range(4)]}, *events, {'e': 'end', 'end': 'time', 'winner': None}]:
            f.write(json.dumps(e) + '\n')
    return path


class Mistakes(unittest.TestCase):
    def test_every_rule_fires_and_stays_quiet_on_its_twin(self):
        self.assertEqual({rule for rule, *_ in CASES}, set(mistakes.RULES))
        with tempfile.TemporaryDirectory() as folder:
            for i, (rule, wrong, fine) in enumerate(CASES):
                with self.subTest(case=i, rule=rule):
                    self.assertEqual({m['rule'] for m in mistakes.Game(recorded(folder, wrong)).score()}, {rule})
                    self.assertEqual(mistakes.Game(recorded(folder, fine)).score(), [])

    def test_a_missing_field_is_not_zero(self):
        with tempfile.TemporaryDirectory() as folder:
            found = games.summary([recorded(folder, turn(1, 0, cast(0, 'Slay', OWN)))])
        self.assertIsNone(found['rules']['held_answer'])
        self.assertEqual(found['games'], 1)


class Replayed(unittest.TestCase):
    def test_a_changed_board_counts_as_it_was_played_again(self):
        with tempfile.TemporaryDirectory() as root:
            old, again = (os.path.join(root, 'results', *p) for p in (('2026-12-26', 'output', 'x'), ('2027-01-02', 'replayed', 'x')))
            for folder in (old, again):
                os.makedirs(folder)
                open(os.path.join(folder, 'plays-default.txt.gz'), 'w').close()
            tries = {old: {'a': [10, 10], 'b': [0, 10]}, again: {'a': [0, 0], 'b': [7, 10]}}
            with mock.patch.object(score, 'ROOT', root), mock.patch.object(boards, 'measurements', lambda: ['2026-12-26', '2027-01-02']), \
                    mock.patch.object(boards, 'score_plays', lambda files: tries[os.path.dirname(files[0])]):
                with mock.patch.object(score, 'measured', '2026-12-26'):
                    self.assertEqual(score.plays_of(old, 'default'), {'a': (10, 10), 'b': (0, 10)})
                with mock.patch.object(score, 'measured', '2027-01-02'):
                    self.assertEqual(score.plays_of(old, 'default'), {'a': (10, 10), 'b': (7, 10)})


class KnockOuts(unittest.TestCase):
    def test_only_players_who_are_out_count(self):
        class Recorded:
            head = {'table': 'same-000'}
            turns = [{'lost': {1: {}}}, {'lost': {2: {}, 3: {}}}]
            found = [{'rule': 'no_block', 'seat': 1}, {'rule': 'left_open', 'seat': 1}, {'rule': 'no_land', 'seat': 2}]
            events = [{'e': e, **{field: [1] for field in fields}} for e, fields in games.NEED.items()]
        self.assertEqual(games.knock_out_rows('x', 'default', [Recorded]), [['x', 'default', 'same-000', 3, 1]])
        Recorded.events = []
        self.assertEqual(games.knock_out_rows('x', 'default', [Recorded])[0][4], '')

    def test_half_of_the_full_games_score(self):
        played = {'games': 160, 'finished': 120, 'mistakes': 30, 'turns': 1000}
        self.assertEqual(score.full_score(played), 72)
        self.assertEqual(score.full_score({**played, 'knocked out': 400, 'avoidable': 40}), 82.5)
        self.assertEqual(score.full_score({**played, 'finished': 0, 'knocked out': 0, 'avoidable': 0}), 0)


class Boards(unittest.TestCase):
    def setUp(self):
        self.board = {'id': 'b', 'seed': 1, 'active': 1, 'tokens': ['0:Soldier', '1:Bear'], 'seats': [
            {'in_game': True, 'life': 31, 'hand': ['Bear'], 'library': [], 'graveyard': ['Giant // Dwarf'], 'exile': [], 'command': [], 'castable': ['Bear'],
             'battlefield': [{'name': 'Giant', 'counters': '[P1P1 x 2, LOYALTY x 3]', 'tapped': True, 'creature': True, 'power': 8, 'toughness': 8}]},
            {'in_game': False, 'life': 0, 'hand': [], 'library': [], 'graveyard': [], 'exile': [], 'command': [], 'castable': [], 'battlefield': []}]}
        self.position = {'players': [{'life': 40}, {'life': 12}]}

    def test_facts(self):
        for fact in ({'fact': 'life', 'is': 31}, {'fact': 'won', 'is': True}, {'fact': 'in_game', 'seat': 1, 'is': False}, {'fact': 'hand_size', 'at_most': 1},
                     {'fact': 'graveyard_count', 'card': 'Giant // Dwarf', 'is': 1}, {'fact': 'counters', 'card': 'Giant', 'kind': '+1/+1', 'is': 2},
                     {'fact': 'tokens_made', 'seat': 0, 'card': 'Soldier', 'is': 1}, {'fact': 'power_toughness', 'card': 'Giant', 'is': [8, 8]},
                     {'fact': 'tapped_count', 'card': 'Giant', 'is': 1}, {'fact': 'can_cast', 'card': 'Bear', 'is': True}, {'fact': 'total_power', 'is': 8},
                     {'fact': 'total_life_lost', 'seats': [0, 1], 'at_least': 21}, {'fact': 'active_player', 'is': 1},
                     {'any_of': [[{'fact': 'life', 'is': 1}], [{'fact': 'life', 'is': 31}]]}):
            with self.subTest(fact=fact):
                self.assertTrue(boards.holds(self.board, fact, self.position))
        self.assertFalse(boards.holds(self.board, {'fact': 'life', 'is': 30}, self.position))
        self.assertFalse(boards.holds(self.board, {'fact': 'power_toughness', 'card': 'Bear', 'is': [2, 2]}, self.position))

    def test_a_board_that_cannot_be_played_is_wrong(self):
        self.assertEqual(boards.share({'a': (10, 10), 'b': (5, 10), 'c': (0, 0)}, 'abc'), 0.5)


if __name__ == '__main__':
    unittest.main()
