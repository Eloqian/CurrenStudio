//! A player may have missed the first meeting before following was started.
//! Compare both legal histories without committing either to this career.
use super::*;
use crate::vision_uaf_reading::ReadingNeeds;

#[derive(Debug)]
pub(super) struct Comparison {
    input: UafTurnInput,
    objective: String,
    solver: Arc<UafSolver>,
    answers: Vec<UafDecision>,
}

impl FollowTraining {
    pub(super) fn compare_encounter(
        &mut self, rt: &RuntimeController, input: &UafTurnInput, cfg: &AppConfig,
        solver: Option<&Arc<UafSolver>>, needs: &mut ReadingNeeds, status: &mut FollowStatus,
    ) {
        let v = &rt.vision_tracker;
        let h = &v.uaf.history;
        let Some(solver) = solver else { return };
        if input.friend.kind == 0 || input.friend.stage_known || h.friend_stage.is_some()
            || h.friend_outings_used != Some(0) || !(h.friend_badge == Some(false) || h.friend_unlisted)
            || needs.items.iter().any(|m| m.blocking && m.code != "friend_stage")
        {
            self.comparison = None;
            return;
        }
        let dates = uma_brain::resolve_planned_race_turns(&cfg.races, uma_core::ScenarioKind::Uaf, rt.catalog.as_deref());
        let spec = uma_brain::compile_objective_with_races(&cfg.training, &dates);
        self.comparison.take_if(|pair| pair.input != *input || pair.objective != spec.objective_hash
            || !Arc::ptr_eq(&pair.solver, solver));
        let pair = self.comparison.get_or_insert_with(|| Comparison {
            input: input.clone(), objective: spec.objective_hash.clone(), solver: solver.clone(), answers: vec![],
        });
        // The search worker accepts a single active request. Finish one before asking the other.
        while pair.answers.len() < 2 {
            let mut possibility = input.clone();
            let mut history = h.clone();
            history.friend_stage = Some(pair.answers.len() as u8);
            possibility.friend = history.friend_state(&v.deck_slots, &v.card_bonds, &mut possibility.cards, rt.card_db.as_ref());
            match solver.solve_nn(&possibility, &spec) {
                Ok(decision) => pair.answers.push(decision),
                Err(error) if error == uma_brain::UAF_SEARCH_PENDING => {
                    status.phase = FollowPhase::Searching;
                    needs.items.retain(|m| m.code != "friend_stage");
                    return;
                }
                Err(error) => {
                    needs.model_failure(&error);
                    return;
                }
            }
        }
        needs.items.retain(|m| m.code != "friend_stage");
        status.phase = FollowPhase::Ready;
        let advice = |decision: &UafDecision| {
            let mut a = FollowAdvice::of_decision(decision, input);
            a.options.clear();
            a
        };
        let [a, b] = pair.answers.as_slice() else { unreachable!() };
        if a.action == b.action {
            let agreed = advice(a).because("encounter_agrees", None);
            self.plan = SwapPlan::of(a, &agreed, input);
            status.advice = Some(agreed);
        } else {
            self.plan = None;
            status.encounter_choices = Some([advice(a), advice(b)]);
        }
    }
}
