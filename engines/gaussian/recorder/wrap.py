# wrap.py TABLE OUT.jsonl.gz PLAYED REPLAYED TABLES.json : adds the game and end lines to kitrec's lines, after checking that the replay ended as the recorded game did
import json,gzip,sys,os
t,out,played,replayed,tables=sys.argv[1:6]; last=lambda p: json.loads(open(p).read().strip().splitlines()[-1])
a=last(f'{played}/{t}.res'); b=last(f'{replayed}/{t}.res')
diff={k:(a[k],b.get(k)) for k in ('end','decisions','casts','turns','life','winners') if a[k]!=b.get(k)}
if diff or b['left']: sys.exit(f'{t}: replay differs {diff} left {b["left"]}')
T=next(x for x in json.load(open(tables))['tables'] if x['table']==t); n=T.get('index',int(t.split('-')[1]))
game=dict(e='game',engine='gaussian',setting='look-ahead, 100 tries',version='d49e9c36a',kind=a['kind'],table=t,seed=1000+n,
  players=[dict(seat=i,deck=d,commanders=b['commanders'][i]) for i,d in enumerate(T['seats'])],missing=a['missing'],commanders_swapped=a['commanders_swapped'],
  note='missing cards were replaced by a similar card the engine has; those that had no similar card are under not_replaced',not_replaced=a['lost'])
w=[i for i in range(4) if a['winners']>>i&1]
end=dict(e='end',end=a['end'],winner=w[0] if len(w)==1 else None,seconds=a['seconds'],turns=a['turns'],left_out=len(a['missing']))
if len(w)>1: end['winners']=w
s='\n'.join([json.dumps(game,ensure_ascii=False)]+open(f'{replayed}/{t}.lines').read().splitlines()+[json.dumps(end)])+'\n'
gzip.open(out,'wt').write(s)
