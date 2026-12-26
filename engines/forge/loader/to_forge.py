"""Scenario files (FORMAT.md) to Forge's own position files. Usage: to_forge.py OUTDIR file.json..."""
import json, sys, os
TOKEN = {'Zombie': 'b_2_2_zombie', 'Saproling': 'g_1_1_saproling', 'Soldier': 'w_1_1_soldier'}
KIND = {'+1/+1': 'P1P1', '-1/-1': 'M1M1', 'loyalty': 'LOYALTY', 'charge': 'CHARGE', 'lore': 'LORE'}
os.makedirs(sys.argv[1], exist_ok=True)
for f in sys.argv[2:]:
    s = json.load(open(f)); L = ['turn=%d' % s['turn'], 'activeplayer=p%d' % s['active'], 'activephase=MAIN1', 'removesummoningsickness=false']
    ids = {}
    for p in s['players']:
        for b in p['battlefield']:
            if b.get('id') is not None: ids.setdefault(str(b['id']), len(ids) + 1)
    for i, p in enumerate(s['players']): # a creature taken by an Aura starts with its owner: the Aura itself takes it
        for b in [b for b in p['battlefield'] if b.get('owner') not in (None, i) and any(a.get('attached_to') is not None and a['attached_to'] == b.get('id') for a in p['battlefield'])]:
            p['battlefield'].remove(b); s['players'][b['owner']]['battlefield'].append(b)
    for i, p in enumerate(s['players']):
        left = list(p.get('commanders', [])); own = lambda n: '|IsCommander' if n in left and (left.remove(n) or True) else ''
        board = []
        for b in p['battlefield']:
            t = 'T:' + TOKEN[b['name']] if b.get('token') else b['name'].split(' // ')[0] + own(b['name'])
            if b.get('id') is not None: t += '|Id:%d' % ids[str(b['id'])]
            if b.get('tapped'): t += '|Tapped'
            if b.get('sick'): t += '|SummonSick'
            if b.get('counters'): t += '|Counters:' + ','.join('%s=%d' % (KIND.get(k, k.upper()), n) for k, n in b['counters'].items())
            if b.get('attached_to') is not None: t += '|AttachedTo:%d' % ids[str(b['attached_to'])]
            if b.get('owner') is not None: t += '|Owner:P%d' % b['owner']
            board.append(t + '|NoETBTrigs')
        z = lambda k: ';'.join(n.split(' // ')[0] for n in p.get(k, []))
        L += ['p%dlife=%d' % (i, p['life']), 'p%dlandsplayed=%d' % (i, p.get('lands_played', 0)), 'p%dbattlefield=%s' % (i, ';'.join(board)), 'p%dhand=%s' % (i, z('hand')),
              'p%dlibrary=%s' % (i, z('library')), 'p%dgraveyard=%s' % (i, z('graveyard')), 'p%dexile=%s' % (i, z('exile')),
              'p%dcommand=%s' % (i, ';'.join(n.split(' // ')[0] + own(n) for n in p.get('command', [])))]
    open(os.path.join(sys.argv[1], s['id'] + '.state'), 'w').write('\n'.join(L) + '\n')
    if s['kind'] == 'rules' or s.get('script') or s['check_at'] != 'end_of_turn':
        T = lambda a: '\t'.join([a['do'], str(a['seat']), a.get('card', '').split(' // ')[0], ','.join(ref(t) for t in a.get('targets', [])), str(a.get('x', 0)), a.get('how', ''),
                                 a.get('in_response_to', ''), a.get('ability', ''), ','.join(pair(x) for x in a.get('attackers', []) + a.get('blocks', [])), '; '.join(a.get('choices', [])), str(a.get('turn', 0)), a.get('step', ''), 'refused' if a.get('refused') else '', a.get('from', '') if a.get('from') != 'command' else ''])
        ref = lambda t: 'id:%d' % ids[t] if t in ids else 'id:%d' % ids[t[3:]] if t.startswith('id:') else t
        pair = lambda x: ref(x['id']) + '>' + ref(x['defender']) if 'id' in x else ref(x['blocker']) + '>' + ref(x['attacker'])
        H = ['casts\t%d\t%d\t%s\t%d' % (i, i, c, n) for i, p in enumerate(s['players']) for c, n in p.get('commander_casts', {}).items()]
        if s.get('choices'): H.append('choices\t'+'; '.join(s['choices']))
        if s['kind'] != 'rules': H.append('decides\t%d' % s['decides'])
        H += ['damage\t%d\t%d\t%s\t%d' % (i, d['from'], d['card'], d['damage']) for i, p in enumerate(s['players']) for d in p.get('commander_damage', [])]
        open(os.path.join(sys.argv[1], s['id'] + '.script'), 'w').write('\n'.join([s['check_at']] + H + [T(a) for a in s.get('script') or []]) + '\n')
