# patch.py ENGINE
import sys
p=sys.argv[1]+'/crates/simulator/src/local_game.rs'
s=open(p).read()
if 'pub fn resume(' not in s:
    s+='''
impl LocalGame<crate::legal_actions::StubProvider> {
    /// Not part of scutemob: a game going on from a prepared position, every seat answered from outside.
    pub fn resume(state: GameState, seed: u64) -> Self {
        let human_seats = state.players().keys().copied().collect();
        LocalGame {
            prev_turn: state.turn().turn_number,
            state,
            seed,
            provider: crate::legal_actions::StubProvider,
            bots: HashMap::new(),
            human_seats,
            limits: LocalGameLimits { max_turns: 200, max_commands: 20000, max_consecutive_passes: 5000, record_journal: false },
            consecutive_passes: 0,
            command_count: 0,
            decision_seq: 0,
            pending: None,
            journal: Vec::new(),
            command_history: VecDeque::new(),
            commands_dropped_from_history: 0,
            rejections: Vec::new(),
            rejection_count: 0,
            violations: Vec::new(),
            transient_violations: Vec::new(),
            departed_active_first_turn: std::collections::BTreeMap::new(),
            check_invariants: false,
            mechanics: MechanicsTally::default(),
            waste: WasteTally::default(),
            waste_run: None,
            decisions: DecisionCoverage::default(),
        }
    }
    /// Not part of scutemob: a command given whole, paid for by the engine's own payer first.
    pub fn submit_command(&mut self, command: Command, player: PlayerId, tap: bool) -> Result<Vec<GameEvent>, LocalGameError> {
        let mut commands = Vec::new();
        if tap {
            commands.extend(self.auto_tap_commands_for(&command, player).unwrap_or_default());
        }
        commands.push(command);
        let events = self.apply_sequence(commands)?;
        self.pending = None;
        Ok(events)
    }
}
'''
    open(p,'w').write(s)
c=sys.argv[1]+'/crates/simulator/Cargo.toml'
t=open(c).read()
import re
t=re.sub(r'mtg-engine = \{ path = "../engine" \}','mtg-engine = { path = "../engine", features = ["test-util"] }',t,1)
open(c,'w').write(t)
