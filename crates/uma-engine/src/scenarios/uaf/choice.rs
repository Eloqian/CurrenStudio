use super::*;

impl VisionUafConsultController {
    // Attribute a choice only when the final dispatch still matches the route.
    pub(crate) fn action_source(&self, frame: u64, intent: &ActionIntent) -> Option<&'static str> {
        let (id, chosen, source) = self.choice.as_ref()?;
        (*id == frame && chosen == intent).then_some(*source)
    }

    pub(super) fn turn_choice(
        &mut self,
        ctx: &ScenarioContext<'_>,
        state: Option<&UafTurnState>,
        consult_btn: Option<Point>,
    ) -> ActionIntent {
        let (intent, source) = self.choose(ctx, state, consult_btn);
        self.choice = Some((ctx.screen.frame_id, intent.clone(), source));
        intent
    }

    fn choose(
        &mut self,
        ctx: &ScenarioContext<'_>,
        state: Option<&UafTurnState>,
        consult_btn: Option<Point>,
    ) -> (ActionIntent, &'static str) {
        if let Some(kept) = state.and_then(|st| self.promised(
            &ctx.game.identity.run_id, ctx.game.turn, st.training_colors, st.consultations_remaining, ctx.uaf_swaps,
        )) {
            return (career_actions::rule_slot(ctx, RuleAction::Training(kept.slot as u8)), "onnx");
        }
        let Some(dec) = ctx.uaf_decision else {
            return (wait("await uaf decision"), "blocked");
        };
        let source = "onnx";
        let action = match dec.action {
            UafAction::Train { slot, consultation }
                if consultation != UafConsultationKind::None =>
            {
                if let Some(st) = state
                    && let Some(rem) = st.consultations_remaining
                    && let [Some(a), Some(b), Some(c), Some(d), Some(e)] = st.training_colors
                {
                    let arr = [a, b, c, d, e];
                    if self.plan_consultation(
                        &ctx.game.identity.run_id,
                        ctx.game.turn,
                        consultation,
                        rem,
                        arr,
                        ctx.uaf_swaps,
                    ) {
                        self.promise(slot, consultation, ctx.uaf_swaps);
                        return (navigate(consult_btn, "open uaf consultation modal"), source);
                    }
                }
                return (wait("await the cards of the chosen swap"), "blocked");
            }
            UafAction::Train { slot, .. } => RuleAction::Training(slot),
            UafAction::Rest => RuleAction::Rest,
            UafAction::Outing => RuleAction::Outing,
            UafAction::Race => RuleAction::Race,
        };
        (career_actions::rule_slot(ctx, action), source)
    }
}
