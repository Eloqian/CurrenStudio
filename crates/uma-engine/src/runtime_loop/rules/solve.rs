use super::*;
use crate::vision_uaf_reading::comparison::{self, Comparison};
use crate::vision_uaf_reading::{Decided, ReadingNeeds};

/// The turn is fully read and the search program is still working on it.
pub(super) const UAF_SEARCHING: &str = "uaf_searching";

/// Asks once everything has been read. The answer is kept as the choice for this board.
pub(super) fn materialize_vision_solve(
    solver: Option<&std::sync::Arc<uma_brain::UafSolver>>,
    rt: &mut crate::runtime_parity::state::RuntimeController,
    game: &CommittedSnapshot,
    cfg: &uma_core::AppConfig,
) -> Option<(crate::VisionParityStatus, ReadingNeeds)> {
    let tracker = &mut rt.vision_tracker;
    tracker.read_previous_turn(rt.card_db.as_ref());
    let profile = crate::vision_career_uaf::UafProfile { trainee_id: cfg.prep.trainee_id, goal: Some(&cfg.skill_prefs) };
    let (input, mut needs) = tracker.assemble_uaf_input(&cfg.races, rt.catalog.as_deref(), rt.card_db.as_ref(), profile)?;
    tracker.uaf.history.keep_friend_stage(&input.friend);
    let solver = solver.filter(|s| s.has_model());
    if solver.is_none() {
        needs.model_failure("uaf_solver_model_unattached");
    }
    let mut searching = false;
    let cases = if needs.complete() { None } else { tracker.history_cases(&input, &needs, rt.card_db.as_ref()) };
    let comparing = cases.is_some();
    if !comparing { tracker.uaf.reading.comparison = None; }
    if (comparing || needs.complete()) && let Some(solver) = solver {
        let spec = uma_brain::compile_objective(&cfg.training);
        let decision = if let Some(boards) = cases {
            Comparison::poll(&mut tracker.uaf.reading.comparison, boards, solver, &spec, cfg.scenario_extras.uaf_search())
                .map(comparison::choose)
        } else {
            solver.solve_nn(&input, &spec)
        };
        match decision {
            Ok(decision) => {
                if comparing {
                    needs.items.retain(|m| !m.blocking);
                } else {
                    tracker.forecast(&input, &spec.objective_hash, &decision);
                }
                let input_rev = tracker.bundle.as_ref()?.input_rev;
                tracker.uaf.reading.decided = Some(Decided { identity: game.identity.clone(), input_rev, decision });
            }
            Err(reason) if reason == uma_brain::UAF_SEARCH_PENDING => {
                searching = true;
                let reading = &mut tracker.uaf.reading;
                // Only the first advance to each further case earns another answer's time.
                if let Some(run) = &reading.comparison && run.answered() > reading.search_progress {
                    reading.search_progress = run.answered();
                    reading.search_ms = 0;
                }
            }
            Err(reason) => {
                tracing::warn!("UAF decision failed: {reason}");
                needs.model_failure(&reason);
            }
        }
    }
    let (tier, reason, missing) = if searching { (UAF_SEARCHING, None, Vec::new()) }
        else if comparing && needs.complete() { (comparison::TIER, None, needs.raw.clone()) }
        else if needs.complete() { ("uaf_nn", None, Vec::new()) }
        else if tracker.retry_plan(&needs).is_none() { ("uaf_stopped", Some("uaf_input_incomplete"), needs.raw.clone()) }
        else { ("uaf_reading", None, needs.raw.clone()) };
    tracker.trace_assembly(&input, tier);
    let mut status = tracker.observation_status(tier, reason, missing);
    status.missing_cards = input.missing_cards;
    Some((status, needs))
}

#[cfg(test)]
#[path = "uaf_install_tests.rs"]
mod uaf_install_tests;
