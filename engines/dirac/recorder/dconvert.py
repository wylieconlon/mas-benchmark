"""python3 -I dconvert.py SETTING OUTDIR RAW.jsonl...: dirac's facts (written through gorge) in the penalty format. Keeps only the last main phase of each turn."""
import sys,json,gzip,os
setting,out=sys.argv[1:3]; os.makedirs(out,exist_ok=True)
for f in sys.argv[3:]:
    res=[]; main=None
    for l in open(f):
        r=json.loads(l); e=r['e']
        if e=='game': r={'e':'game','engine':'dirac','setting':setting,'version':'55744c0',**{k:v for k,v in r.items() if k!='e'}}
        elif e=='turn': main=None
        elif e=='main_end':
            if main is not None: del res[next(i for i in range(len(res)-1,-1,-1) if res[i] is main)]
            main=r
        res.append(r)
    with gzip.open(f"{out}/{os.path.basename(f)}.gz",'wt') as g:
        for r in res: g.write(json.dumps(r,separators=(',',':'),ensure_ascii=False)+'\n')
