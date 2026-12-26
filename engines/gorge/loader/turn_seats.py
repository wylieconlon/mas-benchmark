"""gorge always lets seat 0 go first, so the boards are turned until the active player is seat 0, and turned back afterwards.

    python3 -I turn_seats.py in BOARDS.json OUT.json
    python3 -I turn_seats.py out BOARDS.json < printed > turned
"""
import json
import re
import sys


def turned(board, by):
    """The board with every seat number moved by `by` places. "me" says where seat 0 went."""
    seat = lambda n: (n - by) % 4

    def walk(x):
        if isinstance(x, str):    # "seat:1", "graveyard:1:Grave Titan"
            return re.sub(r'\b(seat[: ]|graveyard:)(\d)', lambda m: m[1] + str(seat(int(m[2]))), x)
        if isinstance(x, list):
            return [walk(y) for y in x]
        if isinstance(x, dict):
            return {k: seat(v) if k in ('seat', 'owner', 'from') and isinstance(v, int) else walk(v) for k, v in x.items()}
        return x
    out = walk({k: v for k, v in board.items() if k != 'players'})
    players = walk(board['players'])
    out['players'] = players[by:] + players[:by]
    out['active'], out['me'] = 0, seat(0)
    out['check_at'] = re.sub(r'(end_of_seat:)(\d)', lambda m: m[1] + str(seat(int(m[2]))), board['check_at'])
    return out


def main(way, boards, out=None):
    with open(boards) as f:
        boards = json.load(f)
    if way == 'in':
        with open(out, 'w') as f:
            json.dump([turned(b, b['active']) for b in boards], f)
        return
    active = {b['id']: b['active'] for b in boards}
    for line in sys.stdin:
        if line.startswith('BOARD\t'):
            b = json.loads(line[6:])
            by = active[b['id']]
            b['seats'] = b['seats'][-by:] + b['seats'][:-by] if by else b['seats']
            b['active'] = (b['active'] + by) % 4
            line = 'BOARD\t' + json.dumps(b) + '\n'
        elif line.startswith('TOKENS\t'):
            word, id_, seed, made = line.rstrip('\n').split('\t')
            made = ','.join(f'{(int(t[0]) + active[id_]) % 4}:{t[2:]}' for t in re.split(r',(?=\d:)', made) if t)
            line = '\t'.join((word, id_, seed, made)) + '\n'
        sys.stdout.write(line)


if __name__ == '__main__':
    main(*sys.argv[1:])
