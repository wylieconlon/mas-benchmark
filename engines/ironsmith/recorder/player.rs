//! Forge's player with the two things ironsmith's own two-player program adds around it: every call is passed on, and a
//! spell or ability whose payment the player declined counts as failed. The engine takes such an action back without
//! saying so, and the player would offer the same one for ever.
use super::*;
use ironsmith::costs::PaymentReason as Why;
use ironsmith::decisions::context::ViewCardsContext;
use ironsmith::mana_payment::ManaPaymentResponse;

pub struct Player { ai: ForgeController, declined: Option<PlayerId> }
impl Player { pub fn new(seed: u64) -> Self { Player { ai: ForgeController::new(seed), declined: None } } }
impl std::ops::Deref for Player { type Target = ForgeController; fn deref(&self) -> &ForgeController { &self.ai } }
impl std::ops::DerefMut for Player { fn deref_mut(&mut self) -> &mut ForgeController { &mut self.ai } }
macro_rules! fwd { ($($f:ident($t:ty) -> $r:ty;)*) => { $(fn $f(&mut self, g: &GameState, c: &$t) -> $r { self.ai.$f(g, c) })* } }
impl DecisionMaker for Player {
    fn answers_player_choices(&self) -> bool { self.ai.answers_player_choices() }
    fn view_cards(&mut self, g: &GameState, p: PlayerId, ids: &[ObjectId], c: &ViewCardsContext) { self.ai.view_cards(g, p, ids, c) }
    fn on_auto_pass(&mut self, g: &GameState, p: PlayerId) { self.declined = None; self.ai.on_auto_pass(g, p) }
    fn on_action_cancelled(&mut self, g: &GameState, w: &str) { self.declined = None; self.ai.on_action_cancelled(g, w) }
    fn before_priority_context(&mut self, g: &GameState, q: &TriggerQueue, l: &ironsmith::game_loop::PriorityLoopState, c: &DecisionContext) { self.ai.before_priority_context(g, q, l, c) }
    fn decide_priority(&mut self, g: &GameState, c: &PriorityContext) -> LegalAction {
        if self.declined.take() == Some(c.player) { self.ai.on_action_cancelled(g, "payment declined") }
        self.ai.decide_priority(g, c)
    }
    fn decide_mana_payment(&mut self, g: &GameState, c: &ManaPaymentContext) -> ManaPaymentResponse {
        let a = self.ai.decide_mana_payment(g, c);
        if matches!(a, ManaPaymentResponse::Cancel) && matches!(c.request.reason, Why::CastSpell | Why::ActivateAbility | Why::UnlockDoor | Why::TurnFaceUp) { self.declined = Some(c.player) }
        a
    }
    fwd! {
        decide_attackers(AttackersContext) -> Vec<AttackerDeclaration>; decide_blockers(BlockersContext) -> Vec<BlockerDeclaration>;
        decide_boolean(BooleanContext) -> bool; decide_number(NumberContext) -> u32; decide_text(TextInputContext) -> String; decide_objects(SelectObjectsContext) -> Vec<ObjectId>; decide_options(SelectOptionsContext) -> Vec<usize>;
        decide_order(OrderContext) -> Vec<ObjectId>;
        decide_distribute(DistributeContext) -> Vec<(Target, u32)>; decide_colors(ColorsContext) -> Vec<ironsmith::color::Color>; decide_counters(CountersContext) -> Vec<(CounterType, u32)>; decide_partition(PartitionContext) -> Vec<ObjectId>;
        decide_proliferate(ProliferateContext) -> ironsmith::decisions::specs::ProliferateResponse; decide_targets(TargetsContext) -> Vec<Target>;
    }
}
