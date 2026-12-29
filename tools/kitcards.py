"""kitcards.py cards.json KITCARDS.tsv [XCARDS.txt]: name, oracle id, layout, then each face's name and text. Decks may name a card
by its front face, so those names get a line too. XCARDS.txt gets the names of the cards with X in their cost."""
import json
import sys

with open(sys.argv[1]) as f:
    cards = {c['name']: c for c in json.load(f) if c['layout'] != 'front_card'}
for name, c in list(cards.items()):
    cards.setdefault(name.split(' // ')[0], c)


def esc(text):
    return text.replace('\\', '\\\\').replace('\n', '\\n').replace('\t', ' ')


with open(sys.argv[2], 'w') as f:
    for name, c in cards.items():
        faces = c.get('card_faces') or [c]
        f.write('\t'.join([name, c['oracle_id'], c['layout'], *(x for face in faces for x in (face['name'], esc(face.get('oracle_text') or '')))]) + '\n')
if len(sys.argv) > 3:
    with open(sys.argv[3], 'w') as f:
        for name, c in cards.items():
            if any('{X}' in (face.get('mana_cost') or '') for face in c.get('card_faces') or [c]):
                f.write(name + '\n')
