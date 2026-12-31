//! Search alternatives for history that can no longer be read. Only the
//! chosen action leaves this module. A simulated result is never an observation.
use super::{ReadingNeeds, TOURNAMENT_WINS_LOST, VisionCareerTracker};
use crate::vision_uaf_state::training_bonus;
use uma_brain::{CardDatabase, ObjectiveSpec, UafDecision, UafSolver, UafTurnInput};
use uma_core::{UafAction, UafSearchSettings, uaf_completed_tournaments};

pub(crate) const TIER: &str = "uaf_history_comparison";

#[derive(Debug)]
pub(crate) struct Comparison {
    boards: Vec<UafTurnInput>,
    objective: String,
    settings: UafSearchSettings,
    answers: Vec<UafDecision>,
}

/// If the button can open an outing list, read the actual progress there.
/// Without that badge we may have missed the first meeting (or all five outings).
fn friend_options(v: &VisionCareerTracker, turn: u16, db: Option<&CardDatabase>) -> Option<Vec<(u8, u8)>> {
    let h = &v.uaf.history;
    let camp = uma_core::uaf_is_summer_camp(turn);
    if camp && v.friend_unproven(turn) {
        let before = v.uaf.before_restored_action.as_ref()?;
        let used = before.friend_outings_used?;
        if before.friend_stage == Some(2) && used < 5 {
            return Some(vec![(2, used), (2, used + 1)]);
        }
    }
    if v.friend_unproven(turn) || !(h.friend_badge == Some(false) || h.friend_unlisted || camp) {
        return None;
    }
    let mut options = vec![];
    if h.friend_stage != Some(2) && !(h.friend_badge_seen && h.only_friend(&v.deck_slots, db))
        && h.friend_outings_used.is_none_or(|n| n == 0) {
        if !h.doubt.met && h.friend_stage != Some(1) {
            options.push((0, 0));
        }
        options.push((1, 0));
    }
    if h.friend_outings_used.is_none() && turn > 5 {
        if camp { options.push((2, 0)); }
        options.push((2, 5));
    }
    (!options.is_empty()).then_some(options)
}

/// Compare all still-possible wins with a near miss in the most marginal sport
/// of each colour. A training can raise only one colour per day. A friend outing
/// can instead raise every sport by one. Neither assumption enters win_history.
fn tournaments(v: &VisionCareerTracker, board: &mut UafTurnInput, upper: bool) {
    let held = uaf_completed_tournaments(board.turn);
    for (n, wins) in board.comp_color_wins[..held].iter_mut().enumerate() {
        if wins.is_some() { continue; }
        let rows = v.uaf.history.win_history[n];
        let target = uma_core::UAF_TOURNAMENT_TARGETS[n];
        let mut counts = rows.map(|row| row.iter().filter(|cell| **cell != Some(false)).count() as u8);
        if !upper {
            let start = uma_core::UAF_TOURNAMENT_TURNS_1BASED[n] + 1;
            let free = |day| !board.is_racing_turn[usize::from(day - 1)] && !v.uaf.history.races.contains_key(&day);
            let days = (start..board.turn).filter(|&day| free(day)
                && !(day + 1 == board.turn && board.last_turn_not_train == Some(true))).count();
            let mut marginal: Vec<_> = (0..3).filter_map(|c| {
                rows[c].iter().enumerate().filter(|(_, win)| win.is_none())
                    .filter_map(|(s, _)| board.state.sport_levels[c * 5 + s]).min().map(|lv| (lv, c))
            }).collect();
            marginal.sort_unstable();
            if days == 0 && board.friend.outings_used > 0 && free(board.turn - 1)
                && !uma_core::uaf_is_summer_camp(board.turn - 1) {
                for (c, row) in rows.iter().enumerate() {
                    for (s, win) in row.iter().enumerate() {
                        if win.is_none() && board.state.sport_levels[c * 5 + s] == Some(target) {
                            counts[c] -= 1;
                        }
                    }
                }
            } else {
                for (_, c) in marginal.into_iter().take(days) { counts[c] -= 1; }
            }
        }
        *wins = Some(counts);
    }
    board.training_bonus = training_bonus(&board.comp_color_wins[..held]);
}

impl VisionCareerTracker {
    pub(crate) fn history_cases(
        &self, input: &UafTurnInput, needs: &ReadingNeeds, db: Option<&CardDatabase>,
    ) -> Option<Vec<UafTurnInput>> {
        let mut friends = None;
        let mut stars = None;
        let mut wins = false;
        let mut previous = false;
        for m in needs.items.iter().filter(|m| m.blocking) {
            match m.code.as_str() {
                TOURNAMENT_WINS_LOST => wins = true,
                "previous_turn_action" if input.turn > 1 => previous = true,
                "blue_factors" => {
                    let count = crate::vision_aptitudes::INHERITANCE_TURNS.iter().filter(|&&t| t <= input.turn).count();
                    let [a, b, c, d, e] = input.caps_disp;
                    stars = Some(uma_vision::legacy_factors::star_scenarios([a?, b?, c?, d?, e?], count as u8)?);
                }
                "friend_stage" => friends = Some(friend_options(self, input.turn, db)?),
                _ => return None,
            }
        }
        let mut cases = vec![];
        // Cross both previous actions with both ends of the history range.
        // Cycle the friend alternatives through these boards, covering each at least once.
        let ends = if wins || stars.is_some() { 2 } else { 1 };
        let count = (ends * if previous { 2 } else { 1 }).max(friends.as_ref().map_or(0, Vec::len));
        for i in 0..count {
            let mut board = input.clone();
            // The observer can publish an unchanged board under a fresh revision.
            // The search consumes only the readings, not their publication number.
            board.state.input_rev = Default::default();
            let end = i % ends;
            if let Some(stars) = stars { board.zhong_ma_blue = Some(stars[end]); }
            if previous {
                board.last_turn_not_train = Some(self.uaf.history.races.contains_key(&(input.turn - 1))
                    || input.is_racing_turn[usize::from(input.turn - 2)] || (i / ends) % 2 == 1);
            }
            if let Some(options) = &friends {
                let (stage, used) = options[i % options.len()];
                let mut h = self.uaf.history.clone();
                (h.friend_stage, h.friend_outings_used) = (Some(stage), Some(used));
                board.friend = h.friend_state(&self.deck_slots, &self.card_bonds, &mut board.cards, db);
            }
            if wins { tournaments(self, &mut board, end == 1); }
            if !board.unconfirmed_for_shared().is_empty() { return None; }
            if !cases.contains(&board) { cases.push(board); }
        }
        Some(cases)
    }
}

impl Comparison {
    /// A single background search accepts one question at a time. An input change
    /// also invalidates partial answers, including a newly read tournament column.
    pub(crate) fn poll<'a>(
        active: &'a mut Option<Self>, boards: Vec<UafTurnInput>, solver: &UafSolver,
        spec: &ObjectiveSpec, settings: UafSearchSettings,
    ) -> Result<&'a [UafDecision], String> {
        active.take_if(|old| old.boards != boards || old.objective != spec.objective_hash || old.settings != settings);
        let run = active.get_or_insert_with(|| Self {
            boards, objective: spec.objective_hash.clone(), settings, answers: vec![],
        });
        while let Some(board) = run.boards.get(run.answers.len()) {
            run.answers.push(solver.solve_nn(board, spec)?);
        }
        Ok(&run.answers)
    }
}

/// Compare exact actions (including both swaps), never the display grouping by slot.
/// Minimize the largest loss against each scenario's own best. If the search shortlists
/// are disjoint, rank their winners by worst network probability across all boards.
pub(crate) fn choose(answers: &[UafDecision]) -> UafDecision {
    let mut result = answers[0].clone();
    let losses = |action| answers.iter().map(|d| {
        d.top_candidates.iter().find(|c| c.action == action)?.behind
    }).collect::<Option<Vec<_>>>();
    let common = result.top_candidates.iter().filter(|c| c.action != UafAction::Race).filter_map(|c| {
        let gaps = losses(c.action)?;
        Some((c.action, gaps.iter().copied().fold(0.0, f64::max), gaps.iter().sum::<f64>()))
    }).min_by(|a, b| a.1.total_cmp(&b.1).then(a.2.total_cmp(&b.2)));
    result.action = common.map(|c| c.0).unwrap_or_else(|| {
        let least = |d: &UafDecision| answers.iter().flat_map(|a| &a.top_candidates)
            .filter(|c| c.action == d.action).map(|c| c.policy_prob).fold(1., f32::min);
        answers.iter().max_by(|a, b| least(a).total_cmp(&least(b))).expect("history cases").action
    });
    // No individual score, race comparison or luck forecast describes the real career.
    result.top_candidates.clear();
    result.forecast = None;
    result.elapsed_ms = answers.iter().map(|d| d.elapsed_ms).sum();
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use uma_brain::{UafCandidate, UafDecisionSource};
    use uma_core::UafConsultationKind;

    fn search(best: UafAction, scores: &[(UafAction, Option<f64>, f32)]) -> UafDecision {
        UafDecision {
            action: best, forecast: Some(uma_brain::uaf_search::UafForecast { baseline: 888., gains: vec![] }),
            source: UafDecisionSource::Search { revision: "test".into(), rollouts: 10 },
            top_candidates: scores.iter().map(|&(action, behind, policy_prob)| UafCandidate {
                action, score: 0., behind, policy_prob,
            }).collect(),
            value_mean: 1., value_stdev: 1., value: 1., elapsed_ms: 1.,
        }
    }

    #[test]
    fn the_best_compromise_can_be_second_in_both_searches() {
        use UafAction::*;
        let train = Train { slot: 3, consultation: UafConsultationKind::RedToBlue };
        let a = search(Rest, &[(Rest, Some(0.), 0.7), (train, Some(18.), 0.2),
            (Outing, Some(32.), 0.1), (Race, Some(-60.), 0.)]);
        let b = search(Outing, &[(Outing, Some(0.), 0.5), (train, Some(21.), 0.4),
            (Rest, Some(65.), 0.1), (Race, Some(-80.), 0.)]);
        let d = choose(&[a, b]);
        assert_eq!(d.action, train);
        assert!(d.top_candidates.is_empty() && d.forecast.is_none());
    }

    #[test]
    fn disjoint_searches_compare_the_network_for_the_same_exact_actions() {
        use UafAction::*;
        let a = search(Rest, &[(Rest, Some(0.), 0.7), (Outing, None, 0.3)]);
        let b = search(Outing, &[(Outing, Some(0.), 0.9), (Rest, None, 0.1)]);
        assert_eq!(choose(&[a, b]).action, Outing);
    }
}
