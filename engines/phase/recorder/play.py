"""Plays one table with phase's own Commander program and writes the recorded game.

    python3 play.py PROGRAM CARDS TABLES.json TABLE DIFFICULTY SECONDS RAWDIR OUTDIR

The recorder writes line by line, so a game that is stopped at the time limit keeps everything up to there."""
import gzip, json, os, resource, signal, subprocess, sys

program, cards, tables, table, difficulty, limit, raw, out = sys.argv[1:]
limit = int(limit)
with open(tables) as f:
    everything = json.load(f)
with open(os.path.join(cards, 'card-data.json')) as f:
    known = set(json.load(f))
at, t = next((i, t) for i, t in enumerate(everything['tables']) if t['table'] == table)
missing = []


def name(card):
    """phase names a card with two faces by its front."""
    for n in (card, card.split(' // ')[0]):
        if n.lower() in known:
            return n
    missing.append(card)


decks = []
for seat in t['seats']:
    deck = everything['decks'][seat]
    decks.append({'name': seat, 'commander': [n for n in map(name, deck['commanders']) if n],
                  'main': [{'name': name(c), 'count': k} for c, k in deck['cards'] if c not in deck['commanders'] and name(c)]})
base = os.path.join(raw, table)
with open(base + '.decks.json', 'w') as f:
    json.dump({'decks': decks}, f)
with open(base + '.txt', 'w') as f:
    f.write(f'1,{difficulty}\n')    # seed and difficulty
info = {'engine': 'phase', 'setting': difficulty, 'version': 'd027dd9f', 'table': table, 'seed': 1, 'missing': sorted(set(missing))}
with open(base + '.out', 'w') as log:
    done = subprocess.run([program, cards, '--feed', base + '.decks.json', '--games-file', base + '.txt'], stdout=log, stderr=log,
                          env={**os.environ, 'PHASE_AI_MEASUREMENT': '1', 'MAS_GAME': base + '.jsonl', 'MAS_GAME_INFO': json.dumps(info)},
                          preexec_fn=lambda: resource.setrlimit(resource.RLIMIT_CPU, (limit, limit + 5)))
used = resource.getrusage(resource.RUSAGE_CHILDREN)
if not os.path.exists(base + '.jsonl'):
    sys.exit(f'{table}: nothing recorded, exit code {done.returncode}')
with open(base + '.jsonl') as f:
    lines = [line for line in f.read().split('\n') if line]
try:
    last = json.loads(lines[-1])
except ValueError:    # stopped in the middle of a line
    last = json.loads(lines[-2])
    lines.pop()
stopped = done.returncode in (-signal.SIGXCPU, -signal.SIGKILL)
end = lines.pop() and last if last['e'] == 'end' else {
    'e': 'end', 'end': 'time' if stopped else 'crash', 'winner': None, 'why': f'{limit} processor seconds' if stopped else f'exit code {done.returncode}'}
lines.append(json.dumps({**end, 'seconds': min(limit, round(used.ru_utime + used.ru_stime, 1))}))
with gzip.open(os.path.join(out, table + '.jsonl.gz'), 'wt') as f:
    f.write('\n'.join(lines) + '\n')
