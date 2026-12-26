"""index-to-status.py BULK/index.json: which cards the engine reads in full"""
import json, sys
for r in json.load(open(sys.argv[1]))['rows']:
    ok=r['status']=='lowered_validated'
    print(r['oracle_id'],'supported' if ok else r['status'],r.get('reason_code') or '',sep='\t')
