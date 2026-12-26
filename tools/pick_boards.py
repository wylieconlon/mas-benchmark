"""Writes the decision boards one engine plays.

    python3 tools/pick_boards.py ENGINE OUT.json [SET]

SET is first, second, wins or third; without it, all four. An engine that can't read a board's commander can have
engines/ENGINE/stand_ins.json: on the boards it lists, where that commander only waits in the command zone, another one takes its place."""
import json
import os
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


def pick(engine, wanted=None):
    with open(os.path.join(ROOT, 'boards', 'plays.json')) as f:
        boards = [b for b in json.load(f) if wanted in (None, '', b['set'])]
    path = os.path.join(ROOT, 'engines', engine, 'stand_ins.json')
    if os.path.exists(path):
        with open(path) as f:
            swap = json.load(f)
        for board in boards:
            if board['id'] in swap['boards']:
                for player in board['players']:
                    for zone in ('command', 'commanders'):
                        player[zone] = [swap['commanders'].get(name, name) for name in player.get(zone, [])]
    return boards


if __name__ == '__main__':
    if len(sys.argv) < 3:
        sys.exit(__doc__)
    chosen = pick(sys.argv[1], *sys.argv[3:4])
    if not chosen:
        sys.exit('No boards in set ' + sys.argv[3])
    with open(sys.argv[2], 'w') as out:
        json.dump(chosen, out)
