//! Compare histories without committing one to the player's career.
use super::*;
use crate::vision_uaf_reading::{ReadingNeeds, comparison::{Comparison, choose}};

impl FollowTraining {
    pub(super) fn compare_history(
        &mut self, rt: &RuntimeController, input: &UafTurnInput, cfg: &AppConfig,
        solver: Option<&Arc<UafSolver>>, needs: &mut ReadingNeeds, status: &mut FollowStatus,
    ) {
        self.plan = None;
        let Some(solver) = solver else { return };
        let v = &rt.vision_tracker;
        let Some(boards) = v.history_cases(input, needs, rt.card_db.as_ref()) else {
            self.comparison = None;
            return;
        };
        // Keep both conditional answers when the player can settle the only question.
        let encounter = needs.items.iter().filter(|m| m.blocking).all(|m| m.code == "friend_stage")
            && matches!(boards.as_slice(), [a, b] if a.friend.stage == 0 && b.friend.stage == 1);
        let dates = uma_brain::resolve_planned_race_turns(&cfg.races, uma_core::ScenarioKind::Uaf, rt.catalog.as_deref());
        let spec = uma_brain::compile_objective_with_races(&cfg.training, &dates);
        let answers = match Comparison::poll(&mut self.comparison, boards, solver, &spec, cfg.scenario_extras.uaf_search()) {
            Ok(answers) => answers,
            Err(error) if error == uma_brain::UAF_SEARCH_PENDING => {
                status.phase = FollowPhase::Searching;
                needs.items.retain(|m| !m.blocking);
                return;
            }
            Err(error) => {
                needs.model_failure(&error);
                return;
            }
        };
        needs.items.retain(|m| !m.blocking);
        status.phase = FollowPhase::Ready;
        let advice = |decision: &UafDecision| {
            let mut a = FollowAdvice::of_decision(decision, input);
            a.options.clear();
            a
        };
        if encounter && answers[0].action != answers[1].action {
            status.encounter_choices = Some([advice(&answers[0]), advice(&answers[1])]);
            return;
        }
        let decision = choose(answers);
        let code = if encounter { "encounter_agrees" } else { "history_comparison" };
        let agreed = advice(&decision).because(code, None);
        self.plan = SwapPlan::of(&decision, &agreed, input);
        // Keep the chosen action so an advised outing also guides the player on
        // the next page. Cache the original reading, never a hypothetical board.
        self.cached = Some(Cached {
            input: input.clone(), solver: Arc::clone(solver), objective_hash: spec.objective_hash, decision: Ok(decision),
        });
        status.advice = Some(agreed);
    }
}
