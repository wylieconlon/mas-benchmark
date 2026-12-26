"""python3 -I convert.py ENGINE SETTING VERSION OUTDIR RAW.jsonl...: RustyForge's facts in the penalty format (README of ../penalties).
Fills in what follows from earlier lines: who dealt the damage or the -X/-X that killed something, and what made a player lose."""
import sys,json,gzip,os,collections
eng,setting,ver,out=sys.argv[1:5]; os.makedirs(out,exist_ok=True)
for f in sys.argv[5:]:
    rows=[json.loads(l) for l in open(f)]; rows=[r for r in rows if r['e']!='x']; res=[]; hits=collections.defaultdict(list); shrink=collections.defaultdict(list); last={}; cmd={}; empty={}; main=None
    for r in rows:
        e=r['e']
        if e=='game': r={'e':'game','engine':eng,'setting':setting,'version':ver,**{k:v for k,v in r.items() if k!='e'}}
        elif e=='shrink':
            for i in r['ids']: shrink[i].append((r.get('by_name'),r.get('by_seat')))
            continue
        elif e=='empty': empty[r['seat']]=r; continue
        elif e=='turn': main=None; hits.clear(); shrink.clear()
        elif e=='main_end':
            # only the last main phase of a turn counts
            for p in r['playable']:
                if p.get('from')=='hand': del p['from']
            if main is not None: del res[next(i for i in range(len(res)-1,-1,-1) if res[i] is main)]
            main=r
        elif e=='damage':
            to=r['to']
            if 'player' in to:
                if r['left']<=0 and r['left']+r['amount']>0: last[to['player']]=(r['name'],r['seat'])
            else: hits[to['id']].append((r['name'],r['seat'],r['id']))
        elif e=='life':
            if r['amount']<0 and r['left']<=0 and r['left']-r['amount']>0: last[r['seat']]=(r.get('name'),r.get('by_seat'))
        elif e=='leave':
            db=r.pop('damaged_by',None); by=None
            if r['why']=='damage' and hits[r['id']]: by=hits[r['id']][-1][:2]; r['by_ids']=sorted({h[2] for h in hits[r['id']]})
            if r['why']=='toughness' and shrink[r['id']]: by=shrink[r['id']][-1]
            if by and by[0]: r['by_name'],r['by_seat']=by
            hits.pop(r['id'],None); shrink.pop(r['id'],None)
        elif e=='lose':
            by=None
            if r['why'] in('life','commander damage'): by=last.get(r['seat'])
            if r['why']=='commander damage': by=next(((x['name'],x['seat']) for x in reversed(res) if x['e']=='damage' and x['to'].get('player')==r['seat'] and x['combat']),None)
            if r['why']=='library' and 'by_name' in empty.get(r['seat'],{}): x=empty[r['seat']]; by=(x['by_name'],x['by_seat'])
            if by and by[0]: r['by_name'],r['by_seat']=by
        elif e=='end':
            x=r['end']; r={'e':'end','end':'finished' if x.startswith('Ok(Finished') else 'time' if 'Left' in x or 'Leave' in x or 'Stopped' in x else 'crash','why':x,**{k:v for k,v in r.items() if k not in('e','end')}}
        res.append(r)
    with gzip.open(f"{out}/{os.path.basename(f)}.gz",'wt') as g:
        for r in res: g.write(json.dumps(r,separators=(',',':'),ensure_ascii=False)+'\n')
