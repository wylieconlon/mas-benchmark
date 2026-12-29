"""Scores the saved output and writes the tables of the newest measurement, and results/README.md. Earlier measurements stay as they were.

    python3 score/all.py            write them, the ones in the README.md files among them
    python3 score/all.py --check    fail if they don't match the saved output

results/DATE holds one measurement. A board or an answer that changes later counts from the next measurement on. results/DATE/output/ENGINE has what an engine printed: rules.txt.gz, and plays-SETTING.txt.gz for
each setting of its player, with the engine.json and exceptions.json of that day. An engine that wasn't run on that date keeps its last
result in the tables, marked with the date it is from. Where a decision board has changed since, results/DATE/replayed/ENGINE has its new tries. A decision board that an engine can't play counts as wrong.
results/DATE/full-games.csv and knock-outs.csv, one row for each full game, aren't written here: only 43 of the 160 tables are in this repository. score/games.py --save adds an engine's games to them.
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
corrected_before = ''    # measurements before this date count with the output and full games in results/DATE/corrections, where our own programs had been wrong
BY_KNOCK_OUTS = '2027-01-02'    # from this measurement on, avoidable knock-outs are half of the full games score, and mistakes for 100 turns don't count
SETS = ('first', 'second', 'wins', 'third')
measured = ''    # the measurement that is being scored. Decision boards that changed up to then count as replayed, from results/DATE/replayed


def folders(date):
    """{engine: the folder of its last output, from this measurement or an earlier one}"""
    found = {}
    for day in boards.measurements():
        if day <= date:
            found |= {os.path.basename(p): p for p in glob.glob(os.path.join(ROOT, 'results', day, 'output', '*'))}
    return dict(sorted(found.items()))


def day_of(folder):
    return folder.split(os.sep)[-3]


def file_of(folder, name):
    """A file of an engine, or its correction."""
    better = folder.replace(f'{os.sep}output{os.sep}', f'{os.sep}corrections{os.sep}')
    return os.path.join(better if day_of(folder) < corrected_before and os.path.exists(os.path.join(better, name)) else folder, name)


def load(folder, name, default):
    path = file_of(folder, name)
    if not os.path.exists(path):
        return default
    with open(path) as f:
        return json.load(f)


SETUPS = 'used to fix the setups'    # rules boards an engine isn't scored on, because its first output was used to find mistakes in them


def rules_of(folder):
    """{board: result}. Scores whose output wasn't kept come from older-scores.json."""
    path = file_of(folder, 'rules.txt.gz')
    if os.path.exists(path):
        listed = load(folder, 'exceptions.json', {})
        by_hand = {**dict.fromkeys(listed.get('right, checked by hand', ()), 'right'), **dict.fromkeys(listed.get(SETUPS, ()), SETUPS)}
        return {i: by_hand.get(i, r['result']) for i, r in boards.score_rules([path]).items()}
    return load(folder, 'older-scores.json', {}).get('rules', {})


# The areas of the boards, in the words of the tables. The 76 win boards name their combo as the area.
KINDS = {'Taking the win': 'winning', 'Reacting to an opponent': 'reacting', 'Using your cards': 'using its cards',
         'Aiming removal': 'removal and wipes', 'Sweepers': 'removal and wipes', 'Staying alive': 'staying alive', 'Combat': 'combat'}


def kind_of(board):
    return KINDS['Taking the win'] if board['set'] == 'wins' else KINDS[board['area']]


def plays_of(folder, setting):
    """{board: (right tries, tries that count)}"""
    path = file_of(folder, f'plays-{setting}.txt.gz')
    scored = {i: tuple(v) for i, v in boards.score_plays([path]).items()}
    for day in boards.measurements():
        again = os.path.join(ROOT, 'results', day, 'replayed', os.path.basename(folder), f'plays-{setting}.txt.gz')
        if day_of(folder) < day <= measured and os.path.exists(again):
            scored |= {i: tuple(v) for i, v in boards.score_plays([again]).items() if v[1]}
    for i, text in load(folder, 'older-scores.json', {}).get('plays', {}).get(setting, {}).items():
        if not scored[i][1]:
            scored[i] = tuple(int(n) for n in text.split(' of '))
    return boards.with_exceptions(scored, file_of(folder, 'exceptions.json'))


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


def tables(date):
    """rules.csv and plays.csv hold the engines run on that date, summary.csv every engine measured so far."""
    engines = folders(date)
    today = {e for e, folder in engines.items() if day_of(folder) == date}
    rules, plays = boards.positions('rules'), boards.positions('plays')
    R = {e: found for e, folder in engines.items() if (found := rules_of(folder))}
    settings = [(e, os.path.basename(p)[len('plays-'):-len('.txt.gz')]) for e, folder in engines.items()
                for p in sorted(glob.glob(os.path.join(folder, 'plays-*.txt.gz')))]
    D = {(e, s): plays_of(engines[e], s) for e, s in settings}
    ran, played = [e for e in R if e in today], [k for k in D if k[0] in today]

    yield 'rules.csv', [['set', 'board', 'area', 'about', *ran]] + [
        [p['set'], i, p['area'], p['about'], *(R[e].get(i, 'not run') for e in ran)] for i, p in rules.items()]
    yield 'plays.csv', [['set', 'board', 'area', 'asks', 'about', *(f'{e} {s}' for e, s in played)]] + [
        [p['set'], i, p['area'], p['asks'], p['about'], *(tries(D[k], i, plays) for k in played)] for i, p in plays.items()]
    summary = [['engine', 'setting', 'rules right', 'rules wrong', 'rules not run', 'plays right', 'of boards',
                "can't play", 'sets not run', *dict.fromkeys(KINDS.values()), *(f'{s} set' for s in SETS)]]
    for e in engines:
        results = list(R.get(e, {}).values())
        count = [results.count('right'), results.count('wrong'), sum(v in ('not run', "couldn't load") for v in results)] if e in R else [''] * 3
        for s in [s for x, s in D if x == e] or ['']:
            summary.append([e, s, *count, *(summary_row(D[e, s], plays) if s else [''] * (len(summary[0]) - 5))])
    yield 'summary.csv', summary


def played_on(day, table='full-games.csv'):
    """The rows of results/DAY/full-games.csv or knock-outs.csv. An engine's rows in corrections/ count instead of its own there."""
    def rows(*name):
        path = os.path.join(ROOT, 'results', day, *name)
        if not os.path.exists(path):
            return []
        with open(path, newline='') as f:
            return list(csv.DictReader(f))
    better = rows('corrections', table) if day < corrected_before else []
    again = {r['engine'] for r in better}
    return [r for r in rows(table) if r['engine'] not in again] + better


def full_games(date):
    """[engine, setting, bracket, games, finished, middle seconds, middle cards replaced, turns, mistakes, for 100 turns, each kind],
    and from BY_KNOCK_OUTS on the players knocked out and those who could have avoided it"""
    engines, rows, knock_outs = folders(date), [], {}
    for day in boards.measurements():
        if day <= date:
            rows += [r for r in played_on(day) if day_of(engines[r['engine']]) == day]
            knock_outs |= {(r['engine'], r['setting'], r['table']): r for r in played_on(day, 'knock-outs.csv') if day_of(engines[r['engine']]) == day}
    rows.sort(key=lambda r: (r['engine'], r['setting'], r['table']))
    kinds = list(rows[0])[list(rows[0]).index('cards replaced') + 1:]
    middle = lambda values: round(statistics.median(values), 1) if values else ''
    out = [['engine', 'setting', 'bracket', 'games', 'finished', 'middle seconds', 'middle cards replaced', 'turns', 'mistakes', 'for 100 turns', *kinds, *(['knocked out', 'avoidable'] if date >= BY_KNOCK_OUTS else [])]]
    for key in dict.fromkeys((r['engine'], r['setting']) for r in rows):
        for bracket in ('all', '2', '3', '4', '5'):
            some = [r for r in rows if (r['engine'], r['setting']) == key and bracket in ('all', r['bracket'])]
            counts = ['' if all(r[k] == '' for r in some) else sum(int(r[k] or 0) for r in some) for k in kinds]
            turns, total = sum(int(r['turns']) for r in some), sum(n or 0 for n in counts)
            done = [r for r in some if r['end'] == 'finished' and int(r['cards replaced'] or 0) < 10]
            out.append([*key, bracket, len(some), len(done), middle([float(r['seconds']) for r in some if r['seconds']]),
                        middle([int(r['cards replaced']) for r in some if r['cards replaced']]), turns, total, round(100 * total / turns, 1) if turns else '', *counts])
            if date >= BY_KNOCK_OUTS:
                counted = [k for r in some if (k := knock_outs.get((r['engine'], r['setting'], r['table'])))]
                out[-1] += [sum(int(k[column]) for k in counted) for column in ('knocked out', 'avoidable')]
    return out


# the five kinds in which the 18 mistakes are shown
MISTAKES = {'Not attacking for a kill': ('missed_kill', 'overkill'), 'Bad attacks and blocks': ('bad_attack', 'no_block', 'left_open'),
            'Hurting itself': ('self_kill', 'own_target', 'own_wipe'), 'Not using its cards': ('no_land', 'idle', 'discard', 'never_equips', 'held_answer'),
            'Wasting a card': ('x_zero', 'cannot_die', 'extra_combat', 'fog', 'loop')}


def finishes(g):
    """Whether at least 5% of a setting's games finished."""
    return g['finished'] >= 0.05 * g['games']


def full_score(g):
    """The full games score of a row of full-games-summary.csv: 0 for a setting that hardly finishes a game."""
    if not finishes(g):
        return 0
    finished = 100 * g['finished'] / g['games']
    if 'knocked out' not in g:
        return finished - 100 * g['mistakes'] / g['turns']
    return (finished + 100 - avoidable(g)) / 2


def avoidable(g):
    """The percentage of the knocked-out players who could have avoided it."""
    return 100 * g['avoidable'] / g['knocked out']


def overall(summary, games):
    """[(score, row of games, (rules, decisions, full games))], best first: the highest score of each engine's settings that played the full games.
    The score is the average of the three numbers. They are explained in results/README.md."""
    best, boards_of = {}, {(r['engine'], r['setting']): r for r in summary}
    for g in games:
        b = boards_of[g['engine'], g['setting']]
        rules = 100 * b['rules right'] / sum(b[k] for k in ('rules right', 'rules wrong', 'rules not run'))
        parts = rules, float(b['plays right'].rstrip('%')), full_score(g)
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
    return (f"[{e['name']}](../../engines/{r['engine']}/)" if first else e['name']) + f", {r['setting']}{mark}"


def filled(path, tables):
    """A page with its tables, each between two marks."""
    with open(path) as f:
        text = f.read()
    for mark, table in tables:
        start, end = f'<!-- {mark}: written by score/all.py -->\n', f'<!-- end of {mark} -->'
        text = text[:text.index(start) + len(start)] + '\n'.join(table) + '\n' + text[text.index(end):]
    return text


def saved(date):
    """The two summaries of an earlier measurement."""
    for name in ('summary.csv', 'full-games-summary.csv'):
        with open(os.path.join(ROOT, 'results', date, name), newline='') as f:
            yield [[int(v) if v.isdigit() else v for v in r] for r in csv.reader(f)]


def ranked(summary, games):
    """overall() from the tables of a measurement as they are written"""
    as_rows = lambda table: [dict(zip(table[0], r)) for r in table[1:]]
    return overall([r for r in as_rows(summary) if r['setting']], [r for r in as_rows(games) if r['bracket'] == 'all'])


def corrections(date):
    """{engine: ((place, score, parts) as measured, the same after the corrections)} of a measurement whose output was partly wrong because of our own programs"""
    global corrected_before
    places = []
    kept = corrected_before
    for corrected_before in ('', 'later than any date'):
        found = ranked(dict(tables(date))['summary.csv'], full_games(date))
        places.append({r['engine']: (n, score, parts) for n, (score, r, parts) in enumerate(found, 1)})
    corrected_before = kept
    return {e: (before, places[1][e]) for e, before in places[0].items() if before != places[1][e]}


def corrections_page(date):
    """The table in results/DATE/corrections/README.md."""
    table = ['| Engine | Rules | Decisions | Full games | Overall | Place |', '|---|---|---|---|---|---|']
    change = lambda a, b: a if a == b else f'{a} to **{b}**'
    for engine, ((place, score, parts), (new_place, new_score, new_parts)) in corrections(date).items():
        name = load(folders(date)[engine], 'engine.json', {})['name']
        table.append(f"| [{name}](../../../engines/{engine}/) | " + ' | '.join(change(f'{a:.1f}%', f'{b:.1f}%') for a, b in zip(parts, new_parts))
                     + f" | {change(f'{score:.0f}', f'{new_score:.0f}')} | {change(place, new_place)} |")
    return filled(os.path.join(ROOT, 'results', date, 'corrections', 'README.md'), [('corrections', table)])


def index(date, summary, games):
    """The table in results/README.md: every engine's overall score on every date."""
    scores = {day: {r['engine']: score for score, r, _ in ranked(*(saved(day) if day != date else (summary, games)))} for day in boards.measurements()}
    better = {d: {e: new[1] for e, (_, new) in corrections(d).items()} if os.path.exists(os.path.join(ROOT, 'results', d, 'corrections')) else {} for d in scores}
    table = ['| Engine | ' + ' | '.join(f'[{d}]({d}/), boards {boards.version_used(d)}' for d in scores) + ' |', '|---' * (len(scores) + 1) + '|']
    for engine in scores[date]:
        info = load(folders(date)[engine], 'engine.json', {})
        cells = [f'{found[engine]:.0f}' if engine in found and day_of(folders(d)[engine]) == d else '' for d, found in scores.items()]
        cells = [f"{c} ([corrected]({d}/corrections/) {better[d][engine]:.0f})" if c and engine in better[d] and f'{better[d][engine]:.0f}' != c else c for d, c in zip(scores, cells)]
        table.append(f"| [{info['name']}](../engines/{engine}/) | " + ' | '.join(cells) + ' |')
    return filled(os.path.join(ROOT, 'results', 'README.md'), [('overall', table)])


def readme(date, summary, games):
    """results/DATE/README.md with its tables."""
    as_rows = lambda table: [dict(zip(table[0], r)) for r in table[1:]]
    summary, games = [r for r in as_rows(summary) if r['setting']], [r for r in as_rows(games) if r['bracket'] == 'all']
    engines = folders(date)
    info = {r['engine']: load(engines[r['engine']], 'engine.json', {}) for r in summary}
    boards_table = ["| Engine and setting | How it chooses | Rules, right of 305 | Card missing | Decisions right | Can't play |", '|---|---|---|---|---|---|']
    for first, r in by_source(summary, info):
        if r is None:
            boards_table.append(f'| **{first}** | | | | | |')
            continue
        part = '' if r['of boards'] >= 250 else f" of {r['of boards']}*"
        rules = f"{r['rules right']} | {r['rules not run'] or ''} | " if first else '| | '
        boards_table.append(f"| {name_of(first, r, info)} | {info[r['engine']]['settings'][r['setting']]['player']} | {rules}"
                            f"{float(r['plays right'][:-1]):.0f}%{part} | {r["can't play"] or ''} |")
    by_knock_outs = 'knocked out' in games[0]
    games_table = [f"| Engine and setting | Finished | {'Avoidable knock-outs | ' if by_knock_outs else ''}Middle game | Mistakes for 100 turns | Cards replaced |",
                   '|---' * (5 + by_knock_outs) + '|']
    for first, r in by_source(games, info):
        if r is None:
            games_table.append(f'| **{first}** |' + ' |' * (4 + by_knock_outs))
            continue
        seconds = r['middle seconds'] if int(r['middle cards replaced'] or 0) < 10 else ''
        seconds = '' if seconds == '' else 'over 300 s' if seconds >= 300 else f'{seconds if seconds < 10 else round(seconds)} s'
        out = f"{r['avoidable']} of {r['knocked out']} ({avoidable(r):.0f}%) | " if by_knock_outs and r['knocked out'] else ' | ' if by_knock_outs else ''
        games_table.append(f"| {name_of(first, r, info)} | {r['finished']} of {r['games']}{'*' if r['games'] < 100 else ''} | {out}{seconds} | {r['for 100 turns']} | "
                           f"{round(r['middle cards replaced']) if r['middle cards replaced'] else ''} |")
    overall_table = ['| | Engine and setting | Overall | Rules | Decisions | Full games | Engine version |', '|---|---|---|---|---|---|---|']
    def version_of(r):
        day = day_of(engines[r['engine']])
        return f"`{info[r['engine']]['commit'][:8]}`" + (f', measured on {day}' if day != date else '')

    for n, (score, r, parts) in enumerate(overall(summary, games), 1):
        overall_table.append(f"| {n} | {name_of(True, r, info)} | {score:.0f} | " + ' | '.join(f'{p:.0f}' for p in parts) + f' | {version_of(r)} |')
    kinds_table = [f"| Engine and setting | {' | '.join(MISTAKES)} | All |", '|---' * (len(MISTAKES) + 2) + '|']
    for r in sorted(filter(finishes, games), key=lambda r: r['mistakes'] / r['turns']):
        kinds_table.append(f"| {name_of(True, r, info)} | " + ' | '.join(f"{100 * sum(r[k] or 0 for k in kind) / r['turns']:.1f}" for kind in MISTAKES.values())
                           + f" | {r['for 100 turns']} |")
    return filled(os.path.join(ROOT, 'results', date, 'README.md'), [('overall', overall_table), ('boards', boards_table), ('games', games_table), ('kinds', kinds_table)])


def main(check):
    global corrected_before, measured
    corrected_before = measured = date = boards.measurements()[-1]    # the carried-over results of earlier measurements are the corrected ones
    files = {}
    made = {**dict(tables(date)), 'full-games-summary.csv': full_games(date)}
    for name, rows in made.items():
        text = io.StringIO()
        csv.writer(text, lineterminator='\n').writerows(rows)
        files[os.path.join('results', date, name)] = text.getvalue()
    summary, games = made['summary.csv'], made['full-games-summary.csv']
    files[os.path.join('results', date, 'README.md')] = readme(date, summary, games)
    files[os.path.join('results', 'README.md')] = index(date, summary, games)
    for day in boards.measurements():
        if os.path.exists(os.path.join(ROOT, 'results', day, 'corrections')):
            files[os.path.join('results', day, 'corrections', 'README.md')] = corrections_page(day)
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
        sys.exit(f'Not what the saved output gives: {", ".join(stale)}. Run python3 score/all.py')


if __name__ == '__main__':
    main('--check' in sys.argv)
