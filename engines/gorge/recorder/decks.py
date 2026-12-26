"""python3 -I decks.py TABLES.json OUTDIR: gorge's deck files, and one schedule line a table in OUTDIR/TABLE.tsv"""
import json
import os
import sys

with open(sys.argv[1]) as f:
    tables = json.load(f)
out = sys.argv[2]
os.makedirs(out, exist_ok=True)
for id_, deck in tables['decks'].items():
    commanders = deck['commanders']
    cards = [{'name': c, 'count': 1} for c in commanders] + [{'name': c, 'count': n} for c, n in deck['cards'] if c not in commanders]
    file = {'name': id_, 'format': 'commander', 'commanders': commanders, 'cards': cards}
    if len(commanders) == 1:
        file['commander'] = commanders[0]
    with open(f'{out}/{id_}.json', 'w') as f:
        json.dump(file, f)
for t in tables['tables']:
    with open(f"{out}/{t['table']}.tsv", 'w') as f:
        f.write(f"1\tcommander\t4\t{','.join(t['seats'])}\t-\t1\n")
    with open(f"{out}/{t['table']}.commanders", 'w') as f:
        json.dump([tables['decks'][s]['commanders'] for s in t['seats']], f)
