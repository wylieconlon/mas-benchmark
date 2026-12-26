"""python3 decks.py TABLES.json OUTDIR: the decks of the tables as HexDek's deck files."""
import json
import os
import sys

tables, out = sys.argv[1:3]
os.makedirs(out, exist_ok=True)
for name, deck in json.load(open(tables))['decks'].items():
    front = [c.split(' // ')[0] for c in deck['commanders']]
    lines = [f'{n} {card}' for card, n in deck['cards'] if card not in deck['commanders'] and card not in front]
    with open(f'{out}/{name}.txt', 'w') as f:
        f.write(''.join(f'COMMANDER: {c}\n' for c in deck['commanders']) + '\n'.join(lines) + '\n')
