"""Every engine's folder is complete, and names only boards and settings that exist."""
import glob
import json
import os
import re
import sys
import unittest

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, os.path.join(ROOT, 'score'))
import boards

ENGINES = sorted(os.path.basename(os.path.dirname(p)) for p in glob.glob(os.path.join(ROOT, 'engines', '*', '')))


def load(*parts):
    with open(os.path.join(ROOT, *parts)) as f:
        return json.load(f)


class Engines(unittest.TestCase):
    def test_folders(self):
        known = {k: set(boards.positions(k)) for k in ('rules', 'plays')}
        for engine in ENGINES:
            here = os.path.join(ROOT, 'engines', engine)
            with self.subTest(engine=engine):
                info = load('engines', engine, 'engine.json')
                for key in ('name', 'url', 'commit', 'language', 'license', 'license of the files here', 'cards from', 'settings'):
                    self.assertIn(key, info)
                self.assertRegex(info['commit'], r'^[0-9a-f]{40}$')
                self.assertTrue(os.path.exists(os.path.join(here, 'README.md')), 'no README.md')
                printed = {re.match(r'plays-(.*)\.txt\.gz', os.path.basename(p))[1] for p in glob.glob(os.path.join(here, 'output', 'plays-*.txt.gz'))}
                self.assertEqual(printed, set(info['settings']))
                for kind in known:
                    for path in glob.glob(os.path.join(here, 'output', f'{kind}*.txt.gz')):
                        self.assertLessEqual({b['id'] for b in boards.read([path])[0]}, known[kind], path)
                for name in ('exceptions.json', 'stand_ins.json'):
                    if os.path.exists(os.path.join(here, name)):
                        listed = load('engines', engine, name)
                        ids = listed['boards'] if name == 'stand_ins.json' else [i for v in listed.values() for i in v]
                        self.assertLessEqual(set(ids), known['rules'] | known['plays'])


class Boards(unittest.TestCase):
    def test_tables_and_decks(self):
        tables = load('tables', 'tables.json')
        self.assertEqual(sum(t['open'] for t in load('tables', 'all-160.json')['tables']), len(tables['tables']))
        for t in tables['tables']:
            self.assertLessEqual(set(t['seats']), set(tables['decks']))


if __name__ == '__main__':
    unittest.main()
