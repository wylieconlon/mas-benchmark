# wrap.py TABLE OUT.jsonl.gz RECORDED TABLES.json DECKS : adds the game and end lines to the recorder's lines
import json,gzip,sys,os
t,out,recorded,tables,decks=sys.argv[1:6]; b=json.loads(open(f'{recorded}/{t}.res').read().strip().splitlines()[-1])
if not b.get('same_without_recorder'): sys.exit(f'{t}: {b}')
T=next(x for x in json.load(open(tables))['tables'] if x['table']==t); I=next(x for x in json.load(open(decks+'/index.json')) if x['table']==t); n=T.get('index',int(t.split('-')[1]))
game=dict(e='game',engine='mtg-ecosystem',setting='develop',version='409fbc5ce',kind=T['kind'],table=t,seed=n,players=[dict(seat=i,deck=d,commanders=b['commanders'][i]) for i,d in enumerate(T['seats'])],
  missing=I['missing'],commanders_swapped=I['swap'],note='missing cards were replaced by a similar card the engine has')
end=dict(e='end',end=b['end'],winner=b['winner'],seconds=round(b['seconds'],2),turns=b['turns'],left_out=len(I['missing']))
s='\n'.join([json.dumps(game,ensure_ascii=False)]+open(f'{recorded}/{t}.lines').read().splitlines()+[json.dumps(end,ensure_ascii=False)])+'\n'
gzip.open(out,'wt').write(s)
