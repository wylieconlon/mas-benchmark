# put-source-text-back.py CATALOG_SUBSET PROVENANCE OUT: puts the sidecar's source text back into the subset
import json,sys
c=json.load(open(sys.argv[1]));P={d['oracle_id']:d for d in json.load(open(sys.argv[2]))['definitions']}
for d in c['definitions']:
    p=P[d['oracle_id']];d['provenance']['source_json']=p['source_json'];d['provenance']['abilities_json']=p['abilities_json'][0]
    b=d.get('back_face')
    if b: b['provenance']['source_json']=p['source_json'];b['provenance']['abilities_json']=p['abilities_json'][-1]    # a prototype card has one text for both
json.dump(c,open(sys.argv[3],'w'),separators=(',',':'),ensure_ascii=False)
