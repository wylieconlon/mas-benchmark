# mk.py TABLES.json CARDS.json OUTDIR: deck files and a job list
import json,sys,os,re,zlib
d=json.load(open(sys.argv[1])); o=sys.argv[3]; os.makedirs(o,exist_ok=True)
# Forge knows a two-sided card by its front name, and only a split card (Wear // Tear) by both. It puts a blank card in the deck for a name it doesn't know.
split={c['name'] for c in json.load(open(sys.argv[2])) if c.get('layout')=='split'}
name=lambda n: n if n in split else n.split(' // ')[0]
fn=lambda i: re.sub(r'[^A-Za-z0-9]+','_',i)+'.dck'
used={i for t in d['tables'] for i in t['seats']}
for i in used:
  x=d['decks'][i]; c=list(x['commanders']); m=[(n,q) for n,q in x['cards'] if n not in c]
  s=sum(q for _,q in m)+len(c)
  if s!=100: print(i,s)
  open(f'{o}/{fn(i)}','w').write('[metadata]\nName=%s\n[Commander]\n%s\n[Main]\n%s\n'%(re.sub(r'\W','_',i),'\n'.join('1 '+name(n) for n in c),'\n'.join(f'{q} {name(n)}' for n,q in m)))
open(f'{o}/jobs.tsv','w').write(''.join('\t'.join([t['table'],str(zlib.crc32(t['table'].encode())%100000)]+[os.path.abspath(o)+'/'+fn(i) for i in t['seats']])+'\n' for t in d['tables']))
print(len(used),'decks',len(d['tables']),'tables')
