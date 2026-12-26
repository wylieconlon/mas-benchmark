# kitcards.py cards.json(.gz) > KITCARDS.tsv: name, oracle id, layout, then each face's name and text
import json,gzip,sys
seen=set()
for c in json.load((gzip.open if sys.argv[1].endswith('gz') else open)(sys.argv[1])):
    if c["layout"]=="front_card" or c["name"] in seen: continue
    seen.add(c['name'])
    esc=lambda t:t.replace('\\','\\\\').replace('\n','\\n').replace('\t',' ')
    f=c.get('card_faces') or [c]
    print('\t'.join([c['name'],c['oracle_id'],c['layout']]+[y for x in f for y in(x['name'],esc(x.get('oracle_text') or ''))]))
