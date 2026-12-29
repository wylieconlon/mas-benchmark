"""Downloads Scryfall's card file and keeps what the benchmark needs. No card text is kept in this repository.

    python3 tools/get_cards.py [FILE.jsonl.gz]     give a file you already downloaded to skip the download
    python3 tools/get_cards.py --check TABLES.json     does work/cards.json have every card of these tables' decks?

work/cards.json    Scryfall's entries for every card on the boards and in the open decks; the loaders read it
work/no-tokens.jsonl.gz   the whole file without tokens and art cards, for the engines that read all cards themselves
work/oracle.json   name -> [mana cost, mana value, type, text] of every card; score/games.py reads it
"""
import glob
import gzip
import json
import os
import sys
import urllib.request

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
WORK = os.environ.get('MAS_WORK', os.path.join(ROOT, 'work'))
NOT_CARDS = {'token', 'double_faced_token', 'emblem', 'art_series', 'vanguard', 'scheme', 'planar', 'reversible_card'}
HEADERS = {'User-Agent': 'mas-benchmark/1.0', 'Accept': 'application/json'}


def fetch(url):
    return urllib.request.urlopen(urllib.request.Request(url, headers=HEADERS))


def names_used():
    """Every card name in the boards (scripts and answers too) and in the open decks."""
    names = set()

    def walk(x):
        if isinstance(x, str):
            names.add(x)
            names.add(x.split(':')[-1])    # "spell:Murder", "graveyard:1:Grave Titan"
        elif isinstance(x, list):
            for v in x:
                walk(v)
        elif isinstance(x, dict):
            for k, v in x.items():
                names.add(k)
                walk(v)
    tables = [t for t in [os.environ.get('MAS_TABLES')] if t]    # your own tables, if ./mas plays those
    for f in glob.glob(os.path.join(ROOT, 'boards', '*.json')) + glob.glob(os.path.join(ROOT, 'decks', '*', '*.json')) + tables:
        with open(f) as h:
            walk(json.load(h))
    return names


def entries(card):
    """(name, [mana cost, mana value, type, text]) of a card, and of each face of a two-sided one."""
    faces, value = card.get('card_faces') or [card], card.get('cmc', 0)
    yield card['name'], [faces[0].get('mana_cost', ''), value, card['type_line'], ' // '.join(f.get('oracle_text', '') for f in faces)]
    if len(faces) > 1:
        for f in faces:
            yield f['name'], [f.get('mana_cost', ''), value, f.get('type_line', ''), f.get('oracle_text', '')]


def check(tables):
    """Stops when a deck has a card that the card file lacks: an engine would play it with a hole in it."""
    with open(os.path.join(WORK, 'cards.json')) as f:
        known = {n for c in json.load(f) for n in (c['name'], c['name'].split(' // ')[0])}
    with open(tables) as f:
        decks = json.load(f)['decks'].values()
    lacks = {n for d in decks for n in [*d['commanders'], *(c for c, _ in d['cards'])]} - known
    lacks = [n for n in lacks if n.split(' // ')[0] not in known]
    if lacks:
        sys.exit(f'work/cards.json lacks {len(lacks)} cards of these decks. Run ./mas cards again, with MAS_TABLES set if you play your own tables.')


def main():
    if sys.argv[1:2] == ['--check']:
        return check(sys.argv[2])
    os.makedirs(WORK, exist_ok=True)
    if len(sys.argv) > 1:
        path = sys.argv[1]
    else:
        path = os.path.join(WORK, 'oracle-cards.jsonl.gz')
        with fetch('https://api.scryfall.com/bulk-data/oracle-cards') as r:
            url = json.load(r)['jsonl_download_uri']
        with fetch(url) as r, open(path, 'wb') as out:
            while chunk := r.read(1 << 20):
                out.write(chunk)
    used, cards, oracle = names_used(), {}, {}
    with gzip.open(path, 'rt') as f, gzip.open(os.path.join(WORK, 'no-tokens.jsonl.gz'), 'wt', compresslevel=6) as kept:
        for line in f:
            c = json.loads(line)
            if c['layout'] in NOT_CARDS or 'Token' in c['type_line'].split():
                continue
            kept.write(line)
            playable = c['legalities']['commander'] != 'not_legal'    # wins over a playtest card of the same name
            for name, facts in entries(c):
                if name not in oracle or playable:
                    oracle[name] = facts
            if c['name'] in used or c['name'].split(' // ')[0] in used:
                if c['name'] not in cards or playable:
                    cards[c['name']] = c
    for name, data in (('cards.json', list(cards.values())), ('oracle.json', oracle)):
        with open(os.path.join(WORK, name), 'w') as f:
            json.dump(data, f)
    print(f'{len(cards)} cards for the boards and open decks, {len(oracle)} names in all -> {WORK}')


if __name__ == '__main__':
    main()
