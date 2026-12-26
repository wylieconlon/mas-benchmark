"""python3 -I convert.py SETTING OUTDIR RAW.jsonl...: gorge's record as a recorded game (docs/games.md).
Keeps only the last main phase of each turn, because gorge reports every one."""
import gzip
import json
import os
import sys

setting, out, *files = sys.argv[1:]
for name in files:
    rows, last_main = [], None
    with open(name) as f:
        for r in map(json.loads, f):
            if r['e'] == 'game':
                r = {'e': 'game', 'engine': 'gorge', 'setting': setting, 'version': '55744c0', **{k: v for k, v in r.items() if k != 'e'}}
            elif r['e'] == 'turn':
                last_main = None
            elif r['e'] == 'main_end':
                if last_main is not None:
                    rows = [x for x in rows if x is not last_main]
                last_main = r
            rows.append(r)
    with gzip.open(f'{out}/{os.path.basename(name)}.gz', 'wt') as g:
        for r in rows:
            g.write(json.dumps(r, separators=(',', ':'), ensure_ascii=False) + '\n')
