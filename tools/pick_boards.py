"""Writes the decision boards one engine plays.

    python3 tools/pick_boards.py ENGINE OUT.json [SET or BOARD]

SET is first, second, wins or third; without it, all four. Boards where a setting of the engine never makes a move
("never decides" in engines/ENGINE/exceptions.json) are left out and printed, so that ./mas can give them a time limit. An engine that can't read a board's commander can have
engines/ENGINE/stand_ins.json: on the boards it lists, where that commander only waits in the command zone, another one takes its place."""
import json
import os
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


def endless(engine):
    path = os.path.join(ROOT, 'engines', engine, 'exceptions.json')
    if not os.path.exists(path):
        return []
    with open(path) as f:
        return list(json.load(f).get('never decides', ()))


def pick(engine, wanted=None):
    with open(os.path.join(ROOT, 'boards', 'plays.json')) as f:
        boards = [b for b in json.load(f) if wanted in (None, '', b['set'], b['id'])]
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
    later = [b['id'] for b in chosen if b['id'] in endless(sys.argv[1]) and b['id'] not in sys.argv[3:4]]
    with open(sys.argv[2], 'w') as out:
        json.dump([b for b in chosen if b['id'] not in later], out)
    print(*later)
