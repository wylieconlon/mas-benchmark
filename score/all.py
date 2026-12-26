"""Scores every engine's saved output again and writes results/.

    python3 score/all.py            write the tables in results/, results/README.md among them
    python3 score/all.py --check    fail if they don't match the output in engines/

An engine's output is in engines/ENGINE/output: rules.txt.gz, and plays-SETTING.txt.gz for each setting of its player.
A decision board that an engine can't play counts as wrong.
results/full-games.csv, one row for each full game, isn't written here: only 43 of the 160 tables are in this repository. score/games.py --save adds an engine's games to it.
"""
import csv
import glob
import io
import json
import os
import statistics
import sys

import boards

ROOT = boards.ROOT
SETS = ('first', 'second', 'wins', 'third')


def load(engine, name, default):
    path = os.path.join(ROOT, 'engines', engine, name)
    if not os.path.exists(path):
        return default
    with open(path) as f:
        return json.load(f)


SETUPS = 'used to fix the setups'    # rules boards an engine isn't scored on, because its first output was used to find mistakes in them


def rules_of(engine):
    """{board: result}. Scores whose output wasn't kept come from older-scores.json."""
    path = os.path.join(ROOT, 'engines', engine, 'output', 'rules.txt.gz')
    if os.path.exists(path):
        listed = load(engine, 'exceptions.json', {})
        by_hand = {**dict.fromkeys(listed.get('right, checked by hand', ()), 'right'), **dict.fromkeys(listed.get(SETUPS, ()), SETUPS)}
        return {i: by_hand.get(i, r['result']) for i, r in boards.score_rules([path]).items()}
    return load(engine, 'output/older-scores.json', {}).get('rules', {})


# The areas of the boards, in the words of the tables. The 76 win boards name their combo as the area.
KINDS = {'Taking the win': 'winning', 'Reacting to an opponent': 'reacting', 'Using your cards': 'using its cards',
         'Aiming removal': 'removal and wipes', 'Sweepers': 'removal and wipes', 'Staying alive': 'staying alive', 'Combat': 'combat'}


def kind_of(board):
    return KINDS['Taking the win'] if board['set'] == 'wins' else KINDS[board['area']]


def plays_of(engine, setting):
    """{board: (right tries, tries that count)}"""
    path = os.path.join(ROOT, 'engines', engine, 'output', f'plays-{setting}.txt.gz')
    scored = {i: tuple(v) for i, v in boards.score_plays([path]).items()}
    for i, text in load(engine, 'output/older-scores.json', {}).get('plays', {}).get(setting, {}).items():
        if not scored[i][1]:
            scored[i] = tuple(int(n) for n in text.split(' of '))
    return boards.with_exceptions(scored, engine)


def summary_row(scored, plays):
    """Sets nobody ran yet are left out of the score, and named."""
    ran = {plays[i]['set'] for i, (_, counted) in scored.items() if counted}
    of = [i for i in scored if plays[i]['set'] in ran]
    row = [f'{boards.share(scored, of):.1%}', len(of), sum(not scored[i][1] for i in of),
           ' '.join(s for s in SETS if s not in ran)]
    groups = [[i for i in of if kind_of(plays[i]) == k] for k in dict.fromkeys(KINDS.values())] + [[i for i in of if plays[i]['set'] == s] for s in SETS]
    row += [f'{boards.share(scored, some):.1%}' if some else '' for some in groups]
    return row


def tries(scored, i, plays):
    if i not in scored:
        return 'our fault'
    if scored[i][1]:
        return '%d of %d' % scored[i]
    return "can't play" if any(v[1] for j, v in scored.items() if plays[j]['set'] == plays[i]['set']) else ''


def tables():
    folders = sorted(os.path.basename(os.path.dirname(p)) for p in glob.glob(os.path.join(ROOT, 'engines', '*', 'output')))
    rules, plays = boards.positions('rules'), boards.positions('plays')
    R = {e: found for e in folders if (found := rules_of(e))}
    settings = [(e, os.path.basename(p)[len('plays-'):-len('.txt.gz')]) for e in folders
                for p in sorted(glob.glob(os.path.join(ROOT, 'engines', e, 'output', 'plays-*.txt.gz')))]
    D = {(e, s): plays_of(e, s) for e, s in settings}

    yield 'rules.csv', [['set', 'board', 'area', 'about', *R]] + [
        [p['set'], i, p['area'], p['about'], *(R[e].get(i, 'not run') for e in R)] for i, p in rules.items()]
    yield 'plays.csv', [['set', 'board', 'area', 'asks', 'about', *(f'{e} {s}' for e, s in D)]] + [
        [p['set'], i, p['area'], p['asks'], p['about'], *(tries(D[k], i, plays) for k in D)] for i, p in plays.items()]
    summary = [['engine', 'setting', 'rules right', 'rules wrong', 'rules not run', 'plays right', 'of boards',
                "can't play", 'sets not run', *dict.fromkeys(KINDS.values()), *(f'{s} set' for s in SETS)]]
    for e in folders:
        results = list(R.get(e, {}).values())
        count = [results.count('right'), results.count('wrong'), sum(v in ('not run', "couldn't load") for v in results)] if e in R else [''] * 3
        for s in [s for x, s in D if x == e] or ['']:
            summary.append([e, s, *count, *(summary_row(D[e, s], plays) if s else [''] * (len(summary[0]) - 5))])
    yield 'summary.csv', summary


def full_games():
    """[engine, setting, bracket, games, finished, middle seconds, middle cards replaced, turns, mistakes, for 100 turns, each kind]"""
    with open(os.path.join(ROOT, 'results', 'full-games.csv'), newline='') as f:
        rows = list(csv.DictReader(f))
    kinds = list(rows[0])[list(rows[0]).index('cards replaced') + 1:]
    middle = lambda values: round(statistics.median(values), 1) if values else ''
    out = [['engine', 'setting', 'bracket', 'games', 'finished', 'middle seconds', 'middle cards replaced', 'turns', 'mistakes', 'for 100 turns', *kinds]]
    for key in dict.fromkeys((r['engine'], r['setting']) for r in rows):
        for bracket in ('all', '2', '3', '4', '5'):
            some = [r for r in rows if (r['engine'], r['setting']) == key and bracket in ('all', r['bracket'])]
            counts = ['' if all(r[k] == '' for r in some) else sum(int(r[k] or 0) for r in some) for k in kinds]
            turns, total = sum(int(r['turns']) for r in some), sum(n or 0 for n in counts)
            done = [r for r in some if r['end'] == 'finished' and int(r['cards replaced'] or 0) < 10]
            out.append([*key, bracket, len(some), len(done), middle([float(r['seconds']) for r in some if r['seconds']]),
                        middle([int(r['cards replaced']) for r in some if r['cards replaced']]), turns, total, round(100 * total / turns, 1) if turns else '', *counts])
    return out


# the five kinds in which the 18 mistakes are shown
MISTAKES = {'Not attacking for a kill': ('missed_kill', 'overkill'), 'Bad attacks and blocks': ('bad_attack', 'no_block', 'left_open'),
            'Hurting itself': ('self_kill', 'own_target', 'own_wipe'), 'Not using its cards': ('no_land', 'idle', 'discard', 'never_equips', 'held_answer'),
            'Wasting a card': ('x_zero', 'cannot_die', 'extra_combat', 'fog', 'loop')}


def finishes(g):
    """Whether at least 5% of a setting's games finished."""
    return g['finished'] >= 0.05 * g['games']


def overall(summary, games):
    """[(score, row of games, (rules, decisions, full games))], best first: the highest score of each engine's settings that played the full games.
    The score is the average of the three numbers. They are explained in results/README.md."""
    best, boards_of = {}, {(r['engine'], r['setting']): r for r in summary}
    for g in games:
        b = boards_of[g['engine'], g['setting']]
        rules = 100 * b['rules right'] / sum(b[k] for k in ('rules right', 'rules wrong', 'rules not run'))
        full = 100 * g['finished'] / g['games'] - 100 * g['mistakes'] / g['turns'] if finishes(g) else 0
        parts = rules, float(b['plays right'].rstrip('%')), full
        score = sum(parts) / 3
        if g['engine'] not in best or score > best[g['engine']][0]:
            best[g['engine']] = score, g, parts
    return sorted(best.values(), key=lambda b: -b[0])


def by_source(rows, info):
    """The rows of a table in results/README.md, (heading, None) before each group and (first of its engine, row) for the others."""
    for source in dict.fromkeys(i['cards from'] for i in info.values()):
        some = [r for r in rows if info[r['engine']]['cards from'] == source]
        if some:
            yield f'Cards from {source}', None
        for before, r in zip([None, *some], some):
            yield not before or before['engine'] != r['engine'], r


def name_of(first, r, info):
    e = info[r['engine']]
    mark = '†' if 'run by' in e else ''
    return (f"[{e['name']}](../engines/{r['engine']}/)" if first else e['name']) + f", {r['setting']}{mark}"


def readme(summary, games):
    """results/README.md with its tables, each between two marks."""
    as_rows = lambda table: [dict(zip(table[0], r)) for r in table[1:]]
    summary, games = [r for r in as_rows(summary) if r['setting']], [r for r in as_rows(games) if r['bracket'] == 'all']
    info = {r['engine']: load(r['engine'], 'engine.json', {}) for r in summary}
    boards_table = ["| Engine and setting | How it chooses | Rules, right of 305 | Card missing | Decisions right | Can't play |", '|---|---|---|---|---|---|']
    for first, r in by_source(summary, info):
        if r is None:
            boards_table.append(f'| **{first}** | | | | | |')
            continue
        part = '' if r['of boards'] >= 250 else f" of {r['of boards']}*"
        rules = f"{r['rules right']} | {r['rules not run'] or ''} | " if first else '| | '
        boards_table.append(f"| {name_of(first, r, info)} | {info[r['engine']]['settings'][r['setting']]['player']} | {rules}"
                            f"{float(r['plays right'][:-1]):.0f}%{part} | {r["can't play"] or ''} |")
    games_table = ['| Engine and setting | Finished | Middle game | Mistakes for 100 turns | Cards replaced |', '|---|---|---|---|---|']
    for first, r in by_source(games, info):
        if r is None:
            games_table.append(f'| **{first}** | | | | |')
            continue
        seconds = r['middle seconds'] if int(r['middle cards replaced'] or 0) < 10 else ''
        seconds = '' if seconds == '' else 'over 300 s' if seconds >= 300 else f'{seconds if seconds < 10 else round(seconds)} s'
        games_table.append(f"| {name_of(first, r, info)} | {r['finished']} of {r['games']}{'*' if r['games'] < 100 else ''} | {seconds} | {r['for 100 turns']} | "
                           f"{round(r['middle cards replaced']) if r['middle cards replaced'] else ''} |")
    overall_table = ['| | Engine and setting | Overall | Rules | Decisions | Full games |', '|---|---|---|---|---|---|']
    for n, (score, r, parts) in enumerate(overall(summary, games), 1):
        overall_table.append(f"| {n} | {name_of(True, r, info)} | {score:.0f} | " + ' | '.join(f'{p:.0f}' for p in parts) + ' |')
    kinds_table = [f"| Engine and setting | {' | '.join(MISTAKES)} | All |", '|---' * (len(MISTAKES) + 2) + '|']
    for r in sorted(filter(finishes, games), key=lambda r: r['mistakes'] / r['turns']):
        kinds_table.append(f"| {name_of(True, r, info)} | " + ' | '.join(f"{100 * sum(r[k] or 0 for k in kind) / r['turns']:.1f}" for kind in MISTAKES.values())
                           + f" | {r['for 100 turns']} |")
    path = os.path.join(ROOT, 'results', 'README.md')
    with open(path) as f:
        text = f.read()
    for mark, table in (('overall', overall_table), ('boards', boards_table), ('games', games_table), ('kinds', kinds_table)):
        start, end = f'<!-- {mark}: written by score/all.py -->\n', f'<!-- end of {mark} -->'
        text = text[:text.index(start) + len(start)] + '\n'.join(table) + '\n' + text[text.index(end):]
    return text


def main(check):
    files = {}
    made = dict(tables())
    made['full-games-summary.csv'] = full_games()
    for name, rows in made.items():
        text = io.StringIO()
        csv.writer(text, lineterminator='\n').writerows(rows)
        files[os.path.join('results', name)] = text.getvalue()
    files[os.path.join('results', 'README.md')] = readme(made['summary.csv'], made['full-games-summary.csv'])
    stale = []
    for name, text in files.items():
        path = os.path.join(ROOT, name)
        if check:
            with open(path) as f:
                stale += [name] if f.read() != text else []
        else:
            os.makedirs(os.path.dirname(path), exist_ok=True)
            with open(path, 'w') as f:
                f.write(text)
    if stale:
        sys.exit(f'Not what engines/*/output gives: {", ".join(stale)}. Run python3 score/all.py')


if __name__ == '__main__':
    main('--check' in sys.argv)
