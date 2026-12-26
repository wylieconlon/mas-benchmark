//! Recorder: a log of what happened that is copied with the game, so a copy the player
//! tries things on, or a step that is taken back, keeps its own log and never adds to the real one.
use std::sync::{Arc, Mutex, OnceLock};

struct Node { line: String, before: Option<Arc<Node>>, _event: Option<crate::triggers::TriggerEvent> }
impl Drop for Node {
    fn drop(&mut self) {
        let mut next = self.before.take();
        while let Some(n) = next { match Arc::try_unwrap(n) { Ok(mut n) => next = n.before.take(), Err(_) => break } }
    }
}
#[derive(Default)]
pub struct FactLog(Mutex<Option<Arc<Node>>>);
impl Clone for FactLog { fn clone(&self) -> Self { FactLog(Mutex::new(self.0.lock().unwrap().clone())) } }
impl std::fmt::Debug for FactLog { fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.write_str("FactLog") } }
impl FactLog {
    pub fn push(&self, line: String) { self.add(line, None) }
    /// The event is kept, because one that happens twice is told from a repeat of its publication by where it lives.
    pub fn add(&self, line: String, _event: Option<crate::triggers::TriggerEvent>) { let mut h = self.0.lock().unwrap(); let before = h.take(); *h = Some(Arc::new(Node { line, before, _event })); }
    pub fn lines(&self) -> Vec<String> {
        let mut v = vec![]; let mut n = self.0.lock().unwrap().clone();
        while let Some(x) = n { v.push(x.line.clone()); n = x.before.clone(); }
        v.reverse(); v
    }
}
impl crate::game_state::GameState {
    pub(crate) fn note_fact(&self, event: &crate::triggers::TriggerEvent) {
        if let Some(line) = HOOK.get().and_then(|hook| hook(self, event)) {
            let (key, prov) = (event.occurrence_key(), event.provenance().raw());
            self.facts.add(format!("{{\"occ\":{key},\"prov\":{prov},{}", &line[1..]), Some(event.clone()));
        }
    }
}
/// Turns an event into a line; set by the program that records. Nothing is recorded when it isn't set.
pub static HOOK: OnceLock<fn(&crate::game_state::GameState, &crate::triggers::TriggerEvent) -> Option<String>> = OnceLock::new();
