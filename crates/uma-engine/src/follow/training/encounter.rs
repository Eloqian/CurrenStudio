//! An incomplete history can supply an action, never the score of the observed turn.
use super::*;
use crate::vision_uaf_reading::{ReadingNeeds, comparison::{Comparison, choose}};

impl Answer {
    pub(super) fn action(&self) -> Option<UafAction> {
        match self {
            Self::Full(d) => Some(d.action),
            Self::Compared(action, _) => Some(*action),
            Self::Conditional(_) => None,
        }
    }

    fn compared(answers: &[UafDecision], encounter: bool) -> Self {
        if encounter && answers[0].action != answers[1].action {
            return Self::Conditional([answers[0].action, answers[1].action]);
        }
        let code = if encounter { "encounter_agrees" } else { "history_comparison" };
        Self::Compared(choose(answers).action, code)
    }

    fn legal(&self, input: &UafTurnInput) -> bool {
        let legal = |action| uma_brain::is_uaf_action_legal(input, action);
        match self {
            Self::Conditional(pair) => (!input.friend.stage_known || input.friend.stage < 2) && pair.iter().copied().all(legal),
            _ => self.action().is_some_and(legal),
        }
    }
}

impl FollowTraining {
    /// An outing list or a consultation can be the first page after a change.
    /// The answer, partial comparison and any remaining swaps belong together.
    pub(super) fn bind_source(&mut self, cfg: &AppConfig, solver: Option<&Arc<UafSolver>>) {
        let next = solver.filter(|s| s.has_model()).map(|s| Source {
            // The player sets the schedule in follow mode, never the automatic plan.
            objective: uma_brain::compile_objective(&cfg.training),
            settings: cfg.scenario_extras.uaf_search(),
            solver: Arc::clone(s),
        });
        if let Some(old) = &self.source && next.as_ref().is_none_or(|new| {
            new.settings != old.settings || new.objective != old.objective || !Arc::ptr_eq(&new.solver, &old.solver)
        }) {
            self.clear_choice();
        }
        self.source = next;
    }

    pub(super) fn search(
        &mut self, rt: &RuntimeController, input: UafTurnInput,
        needs: &mut ReadingNeeds, status: &mut FollowStatus,
    ) {
        let complete = needs.complete();
        let cases = if complete { None } else {
            rt.vision_tracker.history_cases(&input, needs, rt.card_db.as_ref())
        };
        if cases.is_none() {
            self.comparison = None;
            if !complete {
                let plan = rt.vision_tracker.reading_plan(&needs.items, Some(input.turn), None);
                if needs.has_fault() || plan.tiles != 0 || plan.header {
                    self.clear_choice();
                } else {
                    self.keep_usable(&input);
                }
                return;
            }
        }
        let source = self.source.as_ref().expect("model available");
        let decision = if let Some(boards) = cases {
            let encounter = needs.items.iter().filter(|m| m.blocking).all(|m| m.code == "friend_stage")
                && matches!(boards.as_slice(), [a, b] if a.friend.stage == 0 && b.friend.stage == 1);
            Comparison::poll(&mut self.comparison, boards, &source.solver, &source.objective, source.settings)
                .map(|answers| Answer::compared(answers, encounter))
        } else {
            if self.cached.as_ref().is_some_and(|c| matches!(c.decision, Ok(Answer::Full(_)) | Err(_))
                && c.input == input)
            {
                status.phase = FollowPhase::Ready;
                return;
            }
            source.solver.solve_nn(&input, &source.objective).map(Answer::Full)
        };
        let success = decision.is_ok();
        let answered = self.answered(Cached { input, decision });
        if !complete && (!answered || success) {
            needs.items.retain(|m| !m.blocking);
        }
        status.phase = if answered { FollowPhase::Ready } else { FollowPhase::Searching };
    }

    /// A search without a reply is polled again on the next picture.
    pub(super) fn answered(&mut self, asked: Cached) -> bool {
        if asked.decision.as_ref().is_err_and(|reason| matches!(reason.as_str(),
            uma_brain::UAF_SEARCH_PENDING | "uaf_search_no_answer" | "uaf_search_timeout"))
        {
            self.keep_usable(&asked.input);
            return false;
        }
        self.cached = Some(asked);
        true
    }

    fn keep_usable(&mut self, input: &UafTurnInput) {
        let same_board = |old: &UafTurnInput| old.turn == input.turn && old.consulted_steps == input.consulted_steps
            && old.allowed_train_mask == input.allowed_train_mask && old.locked_training_id == input.locked_training_id
            && old.state.training_colors == input.state.training_colors
            && old.state.consultations_remaining == input.state.consultations_remaining;
        if self.cached.take_if(|c| !same_board(&c.input) || !c.decision.as_ref().is_ok_and(|d| d.legal(input))).is_some() {
            self.plan = None;
        }
    }

    /// A previous answer may still guide the player. Only an exact, completed
    /// search also supplies the decision summary and the luck forecast.
    pub(super) fn show_answer(&mut self, status: &mut FollowStatus, needs: &mut ReadingNeeds) -> Option<&UafDecision> {
        let cached = self.cached.as_ref()?;
        let input = &cached.input;
        let (advice, current) = match &cached.decision {
            Ok(Answer::Full(d)) if status.phase == FollowPhase::Ready => (FollowAdvice::of_decision(d, input), Some(d)),
            Ok(Answer::Full(d)) => (FollowAdvice::of_action(d.action, input).because("last_reading", None), None),
            Ok(Answer::Compared(action, code)) => (FollowAdvice::of_action(*action, input).because(code, None), None),
            Ok(Answer::Conditional(pair)) => {
                self.plan = None;
                status.encounter_choices = Some(pair.map(|action| FollowAdvice::of_action(action, input)));
                return None;
            }
            Err(reason) => {
                self.plan = None;
                status.phase = FollowPhase::Collecting;
                needs.model_failure(reason);
                return None;
            }
        };
        self.plan = SwapPlan::of(&advice, input);
        status.advice = Some(advice);
        current
    }
}
