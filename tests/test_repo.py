"""Every engine's folder is complete, and names only boards and settings that exist."""
import glob
import hashlib
import json
import os
import re
import subprocess
import sys
import tempfile
import unittest

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, os.path.join(ROOT, 'score'))
import all as score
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
                for name in ('exceptions.json', 'stand_ins.json'):
                    if os.path.exists(os.path.join(here, name)):
                        listed = load('engines', engine, name)
                        ids = listed['boards'] if name == 'stand_ins.json' else [i for v in listed.values() for i in v]
                        self.assertLessEqual(set(ids), known['rules'] | known['plays'])


class Results(unittest.TestCase):
    def test_every_engine_is_measured(self):
        self.assertEqual(ENGINES, list(score.folders(boards.measurements()[-1])))

    def test_output(self):
        known = {k: set(boards.positions(k)) for k in ('rules', 'plays')}
        for here in sorted(glob.glob(os.path.join(ROOT, 'results', '*', 'output', '*'))):
            with self.subTest(folder=os.path.relpath(here, ROOT)):
                info = load(here, 'engine.json')
                printed = {re.match(r'plays-(.*)\.txt\.gz', os.path.basename(p))[1] for p in glob.glob(os.path.join(here, 'plays-*.txt.gz'))}
                self.assertEqual(printed, set(info['settings']))
                for kind in known:
                    for path in glob.glob(os.path.join(here, f'{kind}*.txt.gz')):
                        self.assertLessEqual({b['id'] for b in boards.read([path])[0]}, known[kind], path)

    def test_newest_version(self):
        """The version in engines/ is the one that the last results are from."""
        for engine, folder in score.folders(boards.measurements()[-1]).items():
            self.assertEqual(load('engines', engine, 'engine.json')['commit'], load(folder, 'engine.json')['commit'], engine)


class Cards(unittest.TestCase):
    def test_a_deck_with_a_hole_is_refused(self):
        with tempfile.TemporaryDirectory() as folder:
            tables = os.path.join(folder, 'tables.json')
            with open(tables, 'w') as f:
                json.dump({'decks': {'a': {'commanders': ['Tymna the Weaver'], 'cards': [['Island', 9], ['Wear // Tear', 1]]}}}, f)
            for cards, code in ((['Tymna the Weaver', 'Island', 'Wear // Tear'], 0), (['Tymna the Weaver', 'Island'], 1)):
                with open(os.path.join(folder, 'cards.json'), 'w') as f:
                    json.dump([{'name': n} for n in cards], f)
                done = subprocess.run([sys.executable, os.path.join(ROOT, 'tools', 'get_cards.py'), '--check', tables],
                                      env={**os.environ, 'MAS_WORK': folder}, capture_output=True)
                self.assertEqual(done.returncode, code, cards)


class Boards(unittest.TestCase):
    def test_version(self):
        """A changed board needs a new version, and the newest measurement uses the newest one."""
        number, *listed = boards.version()
        found = []
        for name in ('rules.json', 'plays.json'):
            with open(os.path.join(ROOT, 'boards', name), 'rb') as f:
                found.append(hashlib.sha256(f.read()).hexdigest()[:16])
        self.assertEqual(found, listed, 'boards/ changed: add a version to boards/README.md')
        self.assertEqual(boards.version_used(boards.measurements()[-1]), number)

    def test_tables_and_decks(self):
        tables = load('tables', 'tables.json')
        self.assertEqual(sum(t['open'] for t in load('tables', 'all-160.json')['tables']), len(tables['tables']))
        for t in tables['tables']:
            self.assertLessEqual(set(t['seats']), set(tables['decks']))


if __name__ == '__main__':
    unittest.main()
