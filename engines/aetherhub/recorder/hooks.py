"""Puts the recorder's calls into Aetherhub's engine: hooks.py SRC_DIR. Each one is a single call that returns at once in unmarked games."""
import sys, os
S = sys.argv[1]
def sub(f, *pairs):
    p = os.path.join(S, f); t = open(p).read()
    for a, b in pairs:
        assert t.count(a) == 1, (f, t.count(a), a)
        t = t.replace(a, b)
    open(p, 'w').write(t)
sub('lib.rs', ('pub mod prof;', 'pub mod prof;\npub mod rec;'))
sub('state.rs', ('pub struct Game {\n', 'pub struct Game {\n    pub rec: crate::rec::Mark,\n'),
    ('    pub fn emit(&mut self, e: Event) {\n', '    pub fn emit(&mut self, e: Event) {\n        if self.rec.0 { crate::rec::event(self, &e) }\n'))
sub('setup.rs', ('let mut g = Game {\n', 'let mut g = Game {\n            rec: Default::default(),\n'), ('        *self = g;\n', '        g.rec = crate::rec::Mark(self.rec.0);\n        *self = g;\n'))
sub('turn.rs', ('            let run = std::mem::replace(&mut self.run, Run::Over);\n            let flow', '            crate::rec::step(self, &self.run);\n            let run = std::mem::replace(&mut self.run, Run::Over);\n            let flow'),
    ('        match self.step.next() {\n            Some(s) => self.goto_step(s),\n            None => self.begin_next_turn(),', '        if self.step == Step::Main2 { crate::rec::main_end(self) }\n        match self.step.next() {\n            Some(s) => self.goto_step(s),\n            None => self.begin_next_turn(),'))
sub('pay.rs', ('produce: Option<ManaType>) -> Result<(), String> {\n        // Channel', 'produce: Option<ManaType>) -> Result<(), String> {\n        let _rec = crate::rec::mana(self, card, p);\n        // Channel'))
sub('damage.rs', ('        self.lose_life(p, n);\n    }\n\n    /// Destroy a permanent (', '        crate::rec::from_damage(self, true);\n        self.lose_life(p, n);\n        crate::rec::from_damage(self, false);\n    }\n\n    /// Destroy a permanent ('))
sub('combat.rs', ('        for (p, n) in std::mem::take(&mut self.life_batch) {\n            self.emit(Event::Life { player: p, delta: -n });\n        }\n', '        crate::rec::from_damage(self, true);\n        for (p, n) in std::mem::take(&mut self.life_batch) {\n            self.emit(Event::Life { player: p, delta: -n });\n        }\n        crate::rec::from_damage(self, false);\n'),
    ('        let p = self.active;\n        let mut attacks = attacks;\n        // "If this', '        crate::rec::attack_from(self);\n        let p = self.active;\n        let mut attacks = attacks;\n        // "If this'),
    ('        if attacks.is_empty() {\n            if self.delayed.iter()', '        crate::rec::attack(self, &attacks);\n        if attacks.is_empty() {\n            if self.delayed.iter()'),
    ('        if options.is_empty() {\n            self.run = Run::Blockers { idx: idx + 1 };', '        if options.is_empty() {\n            crate::rec::block(self, p, &[], &[]);\n            self.run = Run::Blockers { idx: idx + 1 };'),
    ('            self.note_block_changes(p, &requested, &options, &pairs);\n', '            self.note_block_changes(p, &requested, &options, &pairs);\n            crate::rec::block(self, p, &options, &pairs);\n'))
sub('sba.rs', ('            for id in to_graveyard {\n', '            for id in to_graveyard {\n                crate::rec::sba(self, id, "toughness");\n'), ('            for id in to_destroy {\n', '            for id in to_destroy {\n                crate::rec::sba(self, id, "damage");\n'))
sub('zones.rs', ('            self.players[p as usize].drew_from_empty = true;\n', '            crate::rec::empty_draw(self, p);\n            self.players[p as usize].drew_from_empty = true;\n'))
sub('resolve.rs', ('                    if *lose_at_end {\n                        self.extra_lose_marks', '                    if *lose_at_end {\n                        crate::rec::lose_turn(self, p);\n                        self.extra_lose_marks'))
sub('cast.rs', ('    fn is_equip_for(', '    pub(crate) fn is_equip_for('))
