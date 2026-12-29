"""The files mtg-ecosystem's card reader starts from, as its inputs.lock.json names them.

    python3 inputs.py get LOCK DIR       downloads Scryfall's two card files and the rules
    python3 inputs.py unpack LOCK DIR    writes them to DIR/ready under the names and in the form it expects
    python3 inputs.py paper LOCK         the name of the list of paper printings, which it builds itself"""
import gzip, json, os, re, shutil, sys, urllib.request

command, lock, *rest = sys.argv[1:]
with open(lock) as f:
    inputs = json.load(f)['inputs']


def one(start):
    name, = [n for n in inputs if n.startswith(start)]
    return name


names = [one('oracle-source-'), one('default-cards-'), one('ComprehensiveRules-')]
if command == 'paper':
    print(one('paper-printing-evidence-'))
elif command == 'get':
    os.makedirs(rest[0], exist_ok=True)
    for name in names:
        url, target = re.match(r'https://[^\s,]+', inputs[name]['origin'])[0], os.path.join(rest[0], name)
        if not os.path.exists(target):
            request = urllib.request.Request(url, headers={'User-Agent': 'mas-benchmark/1.0', 'Accept': '*/*'})
            with urllib.request.urlopen(request) as page, open(target + '.part', 'wb') as out:
                shutil.copyfileobj(page, out)
            os.replace(target + '.part', target)
else:
    ready = os.path.join(rest[0], 'ready')
    os.makedirs(ready, exist_ok=True)
    for name in names:
        source, target = os.path.join(rest[0], name), os.path.join(ready, name)
        if name.endswith('.txt'):
            shutil.copyfile(source, target)
            continue
        with gzip.open(source, 'rb') as rows, open(target, 'wb') as out:
            if name.startswith('default-cards-'):
                shutil.copyfileobj(rows, out)
            else:    # its reader wants this one as one JSON list
                out.write(b'[\n' + b',\n'.join(row.rstrip(b'\n') for row in rows) + b'\n]\n')
