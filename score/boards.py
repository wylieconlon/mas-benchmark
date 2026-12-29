"""Scores what an engine printed for the prepared boards.

    python3 score/boards.py rules OUTPUT...    the 305 rules boards
    python3 score/boards.py plays OUTPUT...    the 267 decision boards (one that wasn't played counts as wrong)
    ENGINE=forge in front uses engines/forge/exceptions.json, as the published scores do

OUTPUT is the text an engine's loader printed (plain or .gz). docs/output.md explains its lines.
A board is right when every fact in its "expect" holds at the end. boards/README.md lists the facts.
"""
import collections
import gzip
import json
import os
import re
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


def positions(kind):
    """The boards of one test by id: kind is "rules" or "plays"."""
    with open(os.path.join(ROOT, 'boards', kind + '.json')) as f:
        return {p['id']: p for p in json.load(f)}


def front(name):
    """Two-sided cards are compared by their front, and a token by its name alone."""
    return name.split(' // ')[0].replace(' Token', '').lower()


def counters(card, kind):
    """How many counters of one kind: the engine writes them as "[P1P1 x 2, LOYALTY x 3]"."""
    names = {kind.upper(), {'+1/+1': 'P1P1', '-1/-1': 'M1M1'}.get(kind, kind.upper())}
    found = re.finditer(r'(\S+?)(?: x (\d+))?[,\]]', card['counters'])
    return sum(int(m[2] or 1) for m in found if m[1].strip('[').upper() in names)


def value(board, fact, position):
    """What the engine's final board says about one fact."""
    kind = fact['fact']
    seat = board['seats'][fact.get('seat', 0)]
    named = [c for c in seat['battlefield'] if front(c['name']) == front(fact.get('card', ''))]
    if kind in ('life', 'in_game'):
        return seat[kind]
    if kind == 'won':
        return seat['in_game'] and not any(s['in_game'] for s in board['seats'] if s is not seat)
    if kind == 'can_cast':
        return any(front(c) == front(fact['card']) for c in seat['castable'])
    if kind == 'active_player':
        return board['active']
    if kind == 'tokens_made':
        made = (t.split(':', 1) for t in board['tokens'])
        return sum(int(s) == fact['seat'] and front(n) == front(fact['card']) for s, n in made)
    if kind == 'battlefield_count':
        return len(named)
    if kind == 'tapped_count':
        return sum(c['tapped'] for c in named)
    if kind == 'counters':
        return sum(counters(c, fact['kind']) for c in named)
    if kind == 'power_toughness':
        return [named[0]['power'], named[0]['toughness']] if named else None
    if kind == 'creature_count':
        return sum(c['creature'] for c in seat['battlefield'])
    if kind == 'total_power':
        return sum(c['power'] for c in seat['battlefield'] if c['creature'])
    if kind == 'total_life_lost':
        return sum(position['players'][s]['life'] - board['seats'][s]['life'] for s in fact['seats'])
    if kind.endswith('_size'):    # hand_size, library_size, ...
        return len(seat[kind[:-len('_size')]])
    if kind.endswith('_count'):   # hand_count, graveyard_count, ... of one named card
        return sum(front(c) == front(fact['card']) for c in seat[kind[:-len('_count')]])
    raise KeyError(kind)


def holds(board, fact, position):
    if 'any_of' in fact:
        return any(all(holds(board, f, position) for f in facts) for facts in fact['any_of'])
    v = value(board, fact, position)
    return (v is not None and ('is' not in fact or v == fact['is'])
            and v >= fact.get('at_least', v) and v <= fact.get('at_most', v))


def misses(board, position):
    """The expected facts that don't hold, in words. Empty when the board is right."""
    out = []
    for f in position['expect']:
        if holds(board, f, position):
            continue
        if 'any_of' in f:
            out.append('none of the accepted outcomes')
        else:
            want = f.get('is', f.get('at_least', f.get('at_most')))
            out.append(' '.join(str(x) for x in (f['fact'], f.get('card'), 'seat', f.get('seat', 0)) if x is not None)
                       + f': want {want}, got {value(board, f, position)}')
    return out


def read(files):
    """(boards, errors) from an engine's output. Tokens made are put on their board as board["tokens"],
    and board["not_followed"] says which step of the script the engine never took."""
    boards, tokens, errors, skipped = [], {}, {}, {}
    for name in files:
        with (gzip.open if name.endswith('.gz') else open)(name, 'rt', errors='replace') as f:
            for line in f:
                word, _, rest = line.rstrip('\n').partition('\t')
                if word == 'BOARD':
                    boards.append(json.loads(rest))
                elif word == 'TOKENS':
                    id_, seed, *made = rest.split('\t')
                    tokens[id_, int(seed)] = re.split(r',(?=\d:)', made[0]) if made and made[0] else []
                elif word == 'ERROR':
                    id_, _, text = rest.partition('\t')
                    errors[id_] = text.replace('\t', ' ')[:300]
                elif word == 'NOTE' and '\tnot driven: ' in rest:
                    id_, seed, text = rest.split('\t', 2)
                    skipped[id_, int(seed)] = text
    for b in boards:
        b['tokens'] = tokens.get((b['id'], b['seed']), [])
        b['not_followed'] = skipped.get((b['id'], b['seed']))
    return boards, errors


def skipped(board, position):
    """The step of the script the engine never took, unless it's one that the rules must refuse."""
    text = board['not_followed']
    if text and any(s.get('refused') and text.split(': ', 1)[1].split()[0] == s['do'] for s in position.get('script', [])):
        return None
    return text


def score_rules(files):
    """{board id: {"result": "right" | "wrong" | "not run", ...}}"""
    boards, errors = read(files)
    P = positions('rules')
    out = {i: {'result': 'not run', 'why': errors.get(i, 'no board printed')} for i in P}
    for b in boards:
        if b['id'] in P:
            # a board whose script didn't happen can look right by accident
            left_out = skipped(b, P[b['id']])
            wrong = [left_out] if left_out else misses(b, P[b['id']])
            out[b['id']] = {'result': 'wrong', 'differs': wrong} if wrong else {'result': 'right'}
    return out


def score_plays(files):
    """{board id: [tries right, tries that count]}. A try counts only if the opponent made the move the board is about."""
    boards, _ = read(files)
    P = positions('plays')
    out = {i: [0, 0] for i in P}
    for b in boards:
        p = P.get(b['id'])
        if p and all(holds(b, f, p) for f in p.get('counts_if', [])):
            out[b['id']][0] += not misses(b, p)
            out[b['id']][1] += 1
    return out


def measurements():
    """The dates of all measurements, oldest first: each has a folder in results/."""
    return sorted(d for d in os.listdir(os.path.join(ROOT, 'results')) if re.fullmatch(r'\d{4}-\d\d-\d\d', d))


def version():
    """The version of the boards in boards/, and the checksums of the two files as its README lists them."""
    with open(os.path.join(ROOT, 'boards', 'README.md')) as f:
        rows = re.findall(r'^\| (\d+\.\d+), .*\| `([0-9a-f]{16})` \| `([0-9a-f]{16})` \|$', f.read(), re.M)
    return rows[-1]


def version_used(date):
    """The version of the boards that a measurement was run with."""
    with open(os.path.join(ROOT, 'results', date, 'README.md')) as f:
        return re.search(r'^Boards version: \[(\d+\.\d+)\]', f.read(), re.M)[1]


def with_exceptions(scored, path):
    """The scores after an exceptions.json, where there is one. It lists
    "can't play": boards whose right play, done by a script, doesn't work in that engine. They count as wrong.
    "never decides": decision boards where a setting of its player never makes a move, with the reason. They count as wrong for that setting.
    "our own fault": boards that never ran properly because of our loader. They are left out.
    "used to fix the setups": rules boards that score/all.py leaves out.
    "right, checked by hand": rules boards with the reason why the engine is right although its output looks wrong."""
    if not os.path.exists(path):
        return scored
    with open(path) as f:
        listed = json.load(f)
    scored = {i: (0, 0) if i in listed.get("can't play", []) else tuple(v) for i, v in scored.items()}
    scored |= {i: (0, 1) for i in listed.get('never decides', ()) if i in scored and not scored[i][1]}
    return {i: v for i, v in scored.items() if v[1] or i not in listed.get('our own fault', [])}


def share(scored, boards):
    """The score on these boards. Each board counts once, by its share of right tries, and one the engine can't play is wrong."""
    return sum(right / counted for right, counted in (scored.get(i, (0, 0)) for i in boards) if counted) / len(boards)


def main(test, *files):
    if test == 'rules':
        scored = score_rules(files)
        for i, r in scored.items():
            if r['result'] != 'right':
                print(r['result'], i, r.get('differs', r.get('why')), sep='\t')
        print(dict(collections.Counter(r['result'] for r in scored.values())))
    elif test == 'plays':
        scored = with_exceptions(score_plays(files), os.path.join(ROOT, 'engines', os.environ.get('ENGINE', ''), 'exceptions.json'))
        sets = {i: p['set'] for i, p in positions('plays').items()}
        ran = sorted({sets[i] for i, (_, counted) in scored.items() if counted})
        chosen = [i for i in scored if sets[i] in ran]
        for i in chosen:
            print('%d of %d' % tuple(scored[i]) if scored[i][1] else "can't play", i, sep='\t')
        if chosen:
            print(f'{share(scored, chosen):.1%} right of {len(chosen)} boards ({", ".join(ran)}), '
                  f"{sum(not scored[i][1] for i in chosen)} it can't play")
    else:
        sys.exit(__doc__)


if __name__ == '__main__':
    main(*sys.argv[1:]) if len(sys.argv) > 2 else sys.exit(__doc__)
