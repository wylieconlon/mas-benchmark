# mkdecks.py STATUS(oracle_id<TAB>ok|...) TABLES CARDS OUTDIR: one deck file per table for mtg-sim bench-pods.
# A card the engine can't play is replaced by one it can, among the cards of these decks: same main type, within the
# deck's colours, closest mana value, then most played. A commander likewise, with exactly the same colours first.
import json,gzip,sys,os
st=dict(l.rstrip('\n').split('\t')[:2] for l in open(sys.argv[1]))
T=json.load(open(sys.argv[2]));C=json.load(gzip.open(sys.argv[3]));out=sys.argv[4];os.makedirs(out,exist_ok=True)
N={}
for c in C:
    N[c['name']]=c;N.setdefault(c['name'].split(' // ')[0],c)
def typ(c):
    t=c['type_line'].split(' // ')[0]
    for x in('Land','Creature','Planeswalker','Battle','Instant','Sorcery','Artifact','Enchantment'):
        if x in t:return x
    return'?'
def ok(c):return st.get(c['oracle_id'])=='ok'
def head(c):return'Legendary' in c['type_line'].split(' // ')[0] and typ(c)=='Creature'
pool=[c for c in {c['oracle_id']:c for c in C}.values() if ok(c) and c['legalities'].get('commander')=='legal']
decks=T['decks'];decks=decks if isinstance(decks,dict) else {d['id']:d for d in decks}
info={}
for did,d in decks.items():
    miss=[];swap=0;rows=[];used=set();heads=[]
    want=[N[x] for x in d['commanders']];ident=set().union(*[set(c['color_identity']) for c in want])
    good=all(ok(c) for c in want)
    if good:heads=want
    else:
        swap=1;miss+=[c['name'] for c in want if not ok(c)]
        r=lambda c:(set(c['color_identity'])!=ident,-len(set(c['color_identity'])&ident),abs(c['cmc']-want[0]['cmc']),c.get('edhrec_rank') or 99999)
        best=[c for c in pool if head(c) and set(c['color_identity'])<=ident] or [c for c in pool if head(c)]
        heads=[min(best,key=r)]
    ci=set().union(*[set(c['color_identity']) for c in heads])
    used|={c['oracle_id'] for c in heads}
    main=[(N[n],k) for n,k in d['cards'] if n not in d['commanders']]
    keep=[(c,k) for c,k in main if ok(c) and set(c['color_identity'])<=ci and c['oracle_id'] not in used]
    used|={c['oracle_id'] for c,_ in keep}
    rows=[[c['oracle_id'],k] for c,k in keep];kept={id(c) for c,_ in keep}
    for c,k in main:
        if id(c) in kept:continue
        if not ok(c):miss.append(c['name'])
        for _ in range(k):
            f=[x for x in pool if x['oracle_id'] not in used and typ(x)==typ(c) and set(x['color_identity'])<=ci] or [x for x in pool if x['oracle_id'] not in used and set(x['color_identity'])<=ci and typ(x)!='Land']
            x=min(f,key=lambda x:(abs(x['cmc']-c['cmc']),x.get('edhrec_rank') or 99999));used.add(x['oracle_id']);rows.append([x['oracle_id'],1])
    n=sum(k for _,k in rows)+len(heads)
    while n<100:
        f=[x for x in pool if x['oracle_id'] not in used and set(x['color_identity'])<=ci]
        x=min(f,key=lambda x:x.get('edhrec_rank') or 99999);used.add(x['oracle_id']);rows.append([x['oracle_id'],1]);n+=1
    m={}
    for a,k in rows:m[a]=m.get(a,0)+k
    B={c['oracle_id'] for c in C if 'Basic' in c['type_line']}
    rows=sorted((a,k if a in B else 1) for a,k in m.items())
    for _ in range(100-len(heads)-sum(k for _,k in rows)):
        f=[x for x in pool if x['oracle_id'] not in used and set(x['color_identity'])<=ci]
        x=min(f,key=lambda x:x.get('edhrec_rank') or 99999);used.add(x['oracle_id']);rows.append((x['oracle_id'],1))
    info[did]={'miss':sorted(miss),'swap':swap,'n':n,'rows':[{'oracle_id':c['oracle_id'],'quantity':1,'role':'commander'} for c in heads]+[{'oracle_id':a,'quantity':k,'role':'main'} for a,k in rows]}
idx=[]
for t in T['tables']:
    json.dump({'decks':[info[s]['rows'] for s in t['seats']]},open(f"{out}/{t['table']}.json",'w'))
    idx.append({'table':t['table'],'kind':t['kind'],'swap':sum(info[s]['swap'] for s in t['seats']),'missing':sorted({m for s in t['seats'] for m in info[s]['miss']}),'n':[info[s]['n'] for s in t['seats']]})
json.dump(idx,open(out+'/index.json','w'))
whole=sum(not i['miss'] for i in info.values());print(len(info),'decks',whole,'whole; swapped commanders',sum(i['swap'] for i in info.values()),'avg missing',sum(len(i['miss']) for i in info.values())/len(info), 'sizes',sorted({i['n'] for i in info.values()}))
