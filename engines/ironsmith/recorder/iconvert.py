"""python3 -I iconvert.py SETTING OUTDIR RAW.jsonl...: ironsmith's raw log in the penalty format.
Joins the targets, X and possible answers to the spell they belong to, names cards by id when the engine only gave an id,
says why a permanent left, and keeps only the last main phase of each turn."""
import sys,json,gzip,os
def conv(rows,setting):
    name,seat={},{}                                   # id -> card name and who had it
    for r in rows:
        def learn(d):
            if isinstance(d,dict):
                if isinstance(d.get('id'),int) and d.get('name'):
                    name.setdefault(d['id'],d['name'])
                    if d.get('seat') is not None: seat.setdefault(d['id'],d['seat'])
                for v in d.values(): learn(v)
            elif isinstance(d,list):
                for v in d: learn(v)
        learn(r)
    def by(b):
        if not b: return {}
        o={}; n=b.get('name') or name.get(b.get('id')); s=b.get('seat') if b.get('seat') is not None else seat.get(b.get('id'))
        if n: o['by_name']=n
        if s is not None: o['by_seat']=s
        return o
    seen=set(); uniq=[]
    for r in rows:                                    # the engine tells of one event more than once; the first time counts
        o=r.pop('occ',None); r.pop('prov',None)
        if o is not None:
            if (o,r['k']) in seen: continue
            seen.add((o,r['k']))
        uniq.append(r)
    rows=uniq
    why={}
    for r in rows:
        if r['k'] in('destroy','sacrifice'): why.setdefault(r['id'],r)
    prev=None
    out=[]; cast={}; act={}; main=None; hurt={}; last={}; drawn={}; left=set()
    for at,r in enumerate(rows):
        prev=rows[at-1] if at else None
        k=r['k']; r={a:b for a,b in r.items() if a!='k'}
        if k=='game': out.append({'e':'game','engine':'ironsmith','setting':setting,'version':'272a931',**r})
        elif k=='turn':
            main=None; hurt={}; out.append({'e':'turn',**r})
        elif k=='land': out.append({'e':'land',**r})
        elif k=='cast': c={'e':'cast',**{a:b for a,b in r.items() if b is not None}}; cast[r['id']]=c; out.append(c)
        elif k=='activate':
            s=r.pop('stack',None); x={'e':'activate',**{a:b for a,b in r.items() if b is not None}}; act[s]=x; out.append(x)
        elif k=='stack':
            t=cast.get(r['id']) if not r['ability'] else act.get(r['stack'])
            if t is None or 'targets' in t: continue
            for q in r['targets']:
                if 'id' in q:
                    if not q.get('name'): q['name']=name.get(q['id'])
                    if q.get('seat') is None: q['seat']=seat.get(q['id'])
            t['targets']=[{a:b for a,b in q.items() if b is not None} for q in r['targets']]
            for a in('x','could_respond'):
                if a in r: t[a]=r[a]
        elif k=='countered': out.append({'e':'countered','id':r['id'],'name':r['name'] or name.get(r['id']),'seat':r['seat'],**by((r.get('cause')or{}).get('by'))})
        elif k=='attack': out.append({'e':'attack',**r})
        elif k=='block': r.pop('attackers',None); out.append({'e':'block',**r})
        elif k=='damage':
            b=by(r['by']); to=dict(r['to']); to.pop('left',None)
            if 'player' in to: last[to['player']]={**b,'combat':r['combat'],'id':r['by']['id'],'life':False}
            else:
                to={a:b2 for a,b2 in to.items() if b2 is not None}; to.setdefault('name',name.get(to['id'])); hurt[to['id']]=b
            out.append({'e':'damage','id':r['by']['id'],'name':b.get('by_name'),'seat':b.get('by_seat'),'to':to,'amount':r['amount'],'combat':r['combat']})
        elif k=='life':
            b=by(r['by']); o={'e':'life','seat':r['seat'],'amount':r['amount'],'left':r['left']}
            if 'by_name' in b: o['name']=b['by_name']
            if 'by_seat' in b: o['by_seat']=b['by_seat']
            if r.get('radiation'): o['name']='radiation'
            if r.get('paid'):
                o['paid']=True; o.setdefault('by_seat',r['seat'])
                if 'name' not in o:                    # a cost: the spell or ability it was paid for is the next one written
                    o['_owe']=True
            if r['amount']<0: last[r['seat']]={'by_name':o.get('name'),'by_seat':o.get('by_seat'),'combat':False,'o':o}
            out.append(o)
        elif k in('destroy','sacrifice'): pass
        elif k=='leave':
            c=r['cause']['type']; cb=by(r['cause']['by'])
            for o in r['objects']:
                i=o['id']
                if i in left: continue                 # told again with the others that left at the same time
                left.add(i)
                w=b=None; d=why.get(i)
                if d and d['k']=='destroy': w='damage' if (d.get('cause')or{}).get('type')=='StateBasedAction' else 'destroy'; b=by(d['by']) or by((d.get('cause')or{}).get('by'))
                elif d: w='sacrifice'; b=by(d['by']) or ({'by_seat':d['seat']} if d.get('seat') is not None else {})
                if w is None:
                    b=cb
                    if c=='StateBasedAction' and 'creature' in o.get('types',[]):
                        if (o.get('toughness') or 0)<=0: w='toughness'
                        elif i in hurt: w='damage'
                        else: w='other'
                    elif c=='Cost' and r['to']=='graveyard': w='sacrifice'
                    else: w={'exile':'exile','hand':'bounce'}.get(r['to'],'other')
                if w=='damage': b=hurt.get(i,b)
                x={'e':'leave','id':i,'name':o.get('name') or name.get(i),'seat':o.get('seat',seat.get(i)),'to':r['to'],'why':w,**(b or {})}
                for a in('token','mv','types'):
                    if a in o: x[a]=o[a]
                if o.get('player_lost'): x['player_lost']=True
                out.append(x)
        elif k=='discard':
            c=(r.get('cause')or{}).get('type'); out.append({'e':'discard','seat':r['seat'],'id':r['id'],'name':r['name'] or name.get(r['id']),'why':'cost' if c=='Cost' else 'hand size' if r['phase']=='cleanup' and c in('GameRule','SpecialAction',None) else 'effect'})
        elif k=='draw': drawn[r['seat']]=by(r['by'])
        elif k=='main_end':
            if main is not None: del out[next(i for i in range(len(out)-1,-1,-1) if out[i] is main)]
            main={'e':'main_end',**r}; out.append(main)
        elif k=='lose':
            s=r['seat']; c=r.get('commander') or {}; b=by(r['by']); o={'e':'lose','seat':s,'life':r['life']}
            l={a:v for a,v in last.get(s,{}).items() if a in('by_name','by_seat') and v is not None}
            if r['life']<=0: o['why']='life'; o.update(l)
            elif r['poison']>=10: o['why']='poison'; o.update(l)
            elif c.get('amount',0)>=21: o['why']='commander damage'; o.update(l)
            elif r['empty']: o['why']='library'; o.update(drawn.get(s,{}))
            else:
                o['why']='card'
                if not b and prev and prev['k']=='stack' and prev['seat']==s: b=by({'id':prev['id'],'seat':s})  # its own ability was resolving (an unpaid Pact)
                o.update(b)
            out.append(o)
        elif k=='end':
            if r.get('why')=='one decision never ended': r['why']='time ran out inside one step'
            if r.get('why')=='300 s of computing' and not r.get('cut'):   # the first program finished the turn with nobody doing anything
                at=max(i for i,o in enumerate(out) if o['e']=='turn'); del out[at:]
            out.append({'e':'end','cut':True,'end':r['end'],'winner':r.get('winner'),**{a:r[a] for a in('why','turns','cpu','recording','missing') if r.get(a) not in(None,'',[])}})
    # a life payment takes the name of the next spell, ability or land of that player
    for i,o in enumerate(out):
        if o.pop('_owe',None):
            for n in out[i+1:i+12]:
                if n['e'] in('cast','activate','land') and n['seat']==o['seat']: o['name']=n['name']; break
    return out

if __name__=='__main__':
    setting,out=sys.argv[1:3]; os.makedirs(out,exist_ok=True)
    for f in sys.argv[3:]:
        res=conv([json.loads(l) for l in open(f)],setting)
        with gzip.open(f"{out}/{os.path.basename(f)}.gz",'wt') as g:
            for r in res: g.write(json.dumps(r,separators=(',',':'),ensure_ascii=False)+'\n')
