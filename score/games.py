"""Counts the mistakes in recorded full games.

    python3 score/games.py FOLDER...          one summary for each folder of recorded games (TABLE.jsonl.gz)
    python3 score/games.py --plays FILE...    the same for single files, and every mistake with its turn
    python3 score/games.py --save DATE NAME   puts the games in results/DATE/output/NAME/games-SETTING/ into results/DATE/full-games.csv
                                              and results/DATE/knock-outs.csv

docs/games.md has the format of a recorded game and the 18 rules. A field that an engine never records switches off the
rules that need it: they read "not recorded" and never 0. The cards' printed texts come from work/oracle.json (./mas cards).
"""
import collections
import csv
import glob
import json
import os
import sys

import mistakes
from mistakes import AVOIDABLE, RULES

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
# event -> field -> the rules that need it
NEED = {
    'turn': {'state': 'loop missed_kill overkill'},
    'land': {'seat': 'no_land', 'name': 'no_land'},
    'cast': {'id': 'own_target', 'targets': 'own_target cannot_die', 'could_respond': 'held_answer'},
    'activate': {'seat': 'own_target loop never_equips', 'id': 'loop never_equips', 'name': 'own_target loop never_equips',
                 'targets': 'own_target cannot_die'},
    'attack': {'seat': 'missed_kill no_block overkill bad_attack left_open',
               'attackers': 'extra_combat fog missed_kill no_block overkill bad_attack left_open',
               'could_attack': 'missed_kill', 'state': 'missed_kill no_block overkill left_open'},
    'block': {'seat': 'no_block', 'blocks': 'no_block bad_attack left_open', 'could_block': 'no_block'},
    'damage': {'id': 'bad_attack', 'name': 'self_kill', 'seat': 'self_kill', 'to': 'no_block overkill bad_attack',
               'amount': 'no_block overkill', 'combat': 'no_block bad_attack'},
    'life': {'seat': 'self_kill', 'amount': 'self_kill', 'name': 'self_kill', 'by_seat': 'self_kill'},
    'leave': {'id': 'own_wipe bad_attack', 'name': 'own_wipe', 'seat': 'own_wipe', 'to': 'own_wipe', 'why': 'own_wipe',
              'by_name': 'own_wipe', 'by_seat': 'own_wipe'},
    'discard': {'seat': 'discard', 'name': 'discard', 'why': 'discard'},
    'main_end': {'seat': 'no_land idle discard never_equips', 'playable': 'no_land idle discard never_equips'},
    'lose': {'seat': 'self_kill no_block held_answer left_open', 'why': 'self_kill no_block left_open',
             'by_name': 'self_kill', 'by_seat': 'self_kill'},
}


def not_recorded(games):
    """{rule: the fields it needs that none of the games has}"""
    seen = set()
    for game in games:
        for e in game.events:
            # a list that is empty in every game isn't recorded
            seen |= {(e['e'], field) for field in NEED.get(e['e'], ())
                     if field in e and (e[field] or field not in ('could_attack', 'could_block', 'playable'))}
    out = collections.defaultdict(list)
    for event, fields in NEED.items():
        for field, rules in fields.items():
            if (event, field) not in seen:
                for rule in rules.split():
                    out[rule].append(f'{event}.{field}')
    return out


def read(files):
    """(scored games, [what went wrong with the others])"""
    games, unreadable = [], []
    for path in sorted(files):
        try:
            game = mistakes.Game(path)
            game.score()
            games.append(game)
        except (ValueError, KeyError, IndexError, TypeError, EOFError) as problem:
            unreadable.append(f'{os.path.basename(path)}: {type(problem).__name__} {problem}')
    return games, unreadable


def summary(files):
    games, unreadable = read(files)
    missing = not_recorded(games)
    counts = collections.Counter(m['rule'] for g in games for m in g.found)
    turns = sum(sum(g.own_turns.values()) for g in games)
    rules = {rule: None if rule in missing else counts[rule] for rule in RULES}
    total = sum(n or 0 for n in rules.values())
    return {'games': len(games), 'finished': sum(g.last.get('end') == 'finished' for g in games), 'turns': turns,
            'mistakes': total, 'per 100 turns': round(100 * total / turns, 1) if turns else None,
            'rules': rules, 'not recorded': missing, 'unreadable': unreadable,
            'plays': [{'table': g.head.get('table'), **m} for g in games for m in g.found if m['rule'] not in missing]}


def replaced(game):
    """How many different cards the engine couldn't play, where the recording says so."""
    found = game.last.get('left_out', game.last.get('missing', game.head.get('cards_missing', game.head.get('missing', game.head.get('cards_left_out')))))
    return len(found) if isinstance(found, list) else '' if found is None else found


def table_rows(engine, setting, games):
    """One row of results/full-games.csv for each game."""
    with open(os.path.join(ROOT, 'tables', 'all-160.json')) as f:
        bracket = {t['table']: t['bracket'] for t in json.load(f)['tables']}
    missing, rows = not_recorded(games), []
    for g in games:
        table, seconds = g.head['table'], g.last.get('seconds', g.last.get('cpu'))
        rows.append([engine, setting, table, bracket[table], g.last.get('end', ''), sum(g.own_turns.values()),
                     '' if seconds is None else round(seconds, 1), replaced(g),
                     *('' if rule in missing else sum(m['rule'] == rule for m in g.found) for rule in RULES)])
    return rows


def knock_out_rows(engine, setting, games):
    """One row of results/DATE/knock-outs.csv for each game: how many players were knocked out, and how many of them could have avoided it."""
    missing, rows = not_recorded(games), []
    for g in games:
        out = {seat for t in g.turns for seat in t['lost']}
        own = {m['seat'] for m in g.found if m['rule'] in AVOIDABLE}
        rows.append([engine, setting, g.head['table'], len(out), '' if missing.keys() & set(AVOIDABLE) else len(out & own)])
    return rows


def save(date, engine, rows, name='full-games.csv'):
    """Replaces the engine's rows in a table of results/DATE."""
    path = os.path.join(ROOT, 'results', date, name)
    head, *old = csv.reader(open(path, newline=''))
    kept = [r for r in old if r[0] != engine]
    with open(path, 'w', newline='') as f:
        csv.writer(f, lineterminator='\n').writerows([head, *sorted(kept + [[str(v) for v in r] for r in rows])])


def show(name, s):
    print(f"{name}: {s['games']} games, {s['finished']} finished, {s['turns']} turns of a player, "
          f"{s['mistakes']} mistakes, {s['per 100 turns']} in 100 turns")
    for rule, n in s['rules'].items():
        print(f'  {rule:13}', 'not recorded: ' + ', '.join(s['not recorded'][rule]) if n is None else n)
    for line in s['unreadable']:
        print('  PROBLEM', line)


def main(args):
    cards = os.path.join(os.environ.get('MAS_WORK', os.path.join(ROOT, 'work')), 'oracle.json')
    if not os.path.exists(cards):
        sys.exit('Run ./mas cards first.')
    mistakes.read_cards(cards)
    if args[0] == '--save':
        rows, knocked_out, (date, engine) = [], [], args[1:]
        for folder in glob.glob(os.path.join(ROOT, 'results', date, 'output', engine, 'games-*')):
            games, unreadable = read(glob.glob(os.path.join(folder, '*.jsonl.gz')))
            setting = os.path.basename(folder)[len('games-'):]
            rows += table_rows(engine, setting, games)
            knocked_out += knock_out_rows(engine, setting, games)
            print(*(f'PROBLEM {folder}: {line}' for line in unreadable), sep='\n')
        save(date, engine, rows)
        save(date, engine, knocked_out, 'knock-outs.csv')
        print(len(rows), 'games saved. Now run python3 score/all.py')
    elif args[0] == '--plays':
        s = summary(args[1:])
        show('These games', s)
        for p in s['plays']:
            print(f"  {p['table']} turn {p['turn']} seat {p['seat']}: {p['rule']}, {p['note']}")
    else:
        for folder in args:
            show(os.path.basename(os.path.normpath(folder)), summary(glob.glob(os.path.join(folder, '*.jsonl.gz'))))


if __name__ == '__main__':
    main(sys.argv[1:]) if len(sys.argv) > 1 else sys.exit(__doc__)
