//! Search alternatives for history that can no longer be read. Only the
//! chosen action leaves this module. A simulated result is never an observation.
use super::{ReadingNeeds, TOURNAMENT_WINS_LOST, VisionCareerTracker};
use crate::vision_uaf_state::{MAX_SPORT_GAIN, training_bonus};
use std::sync::{Arc, Weak};
use uma_brain::{CardDatabase, ObjectiveSpec, UafDecision, UafSolver, UafTurnInput};
use uma_core::{UafAction, UafSearchSettings, uaf_completed_tournaments};

pub(crate) const TIER: &str = "uaf_history_comparison";

#[derive(Debug)]
pub(crate) struct Comparison {
    boards: Vec<UafTurnInput>,
    solver: Weak<UafSolver>,
    objective: ObjectiveSpec,
    settings: UafSearchSettings,
    answers: Vec<UafDecision>,
}

/// If the button can open an outing list, read the actual progress there.
/// Without that badge we may have missed the first meeting (or all five outings).
fn friend_options(v: &VisionCareerTracker, turn: u16, db: Option<&CardDatabase>) -> Option<Vec<(u8, u8)>> {
    let h = &v.uaf.history;
    let camp = uma_core::uaf_is_summer_camp(turn);
    if !(h.friend_badge == Some(false) || h.friend_unlisted || camp) {
        return None;
    }
    // When the last outing is unproved, start from what was certain *before*
    // that turn. The saved action can change the count by at most one.
    let before = v.uaf.before_restored_action.as_deref().filter(|_| v.friend_unproven(turn));
    let known = before.unwrap_or(h);
    let unlocked = known.friend_stage == Some(2) || (known.friend_badge_seen && known.only_friend(&v.deck_slots, db));
    let mut options = vec![];
    if !unlocked && known.friend_outings_used.is_none_or(|n| n == 0) {
        if !known.doubt.met && known.friend_stage != Some(1) {
            options.push((0, 0));
        }
        options.push((1, 0));
    }
    // A camp hides the list. Outside camp, a missing name is evidence
    // of completion only when the earlier count allows that.
    let (least, most) = match known.friend_outings_used {
        Some(used) => (used, (used + u8::from(before.is_some())).min(5)),
        None => (0, turn.saturating_sub(1).min(5) as u8),
    };
    // A shared list can miss her portrait. It cannot prove completion
    // when even one more outing would still leave at least one.
    if camp || (unlocked && most < 5) {
        options.push((2, least));
        if most > least { options.push((2, most)); }
    } else if most == 5 {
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
            let last = board.turn - 1;
            let no_training = board.last_turn_not_train == Some(true);
            let mut days = (start..board.turn).filter(|&day| free(day) && !(day == last && no_training)).count();
            let outing = no_training && board.friend.outings_used > 0 && free(last)
                && !uma_core::uaf_is_summer_camp(last);
            let mut marginal: Vec<_> = (0..3).filter_map(|c| {
                rows[c].iter().enumerate().filter(|(_, win)| win.is_none())
                    .filter_map(|(s, _)| board.state.sport_levels[c * 5 + s]).min().map(|lv| (lv, c))
            }).collect();
            marginal.sort_unstable();
            if days == 0 && outing {
                for (c, row) in rows.iter().enumerate() {
                    for (s, win) in row.iter().enumerate() {
                        if win.is_none() && board.state.sport_levels[c * 5 + s] == Some(target) {
                            counts[c] -= 1;
                        }
                    }
                }
            } else {
                // A loss ended at most at target - 1. Days needed to reach the
                // observed level cannot be spent again on a different colour.
                for (lv, c) in marginal {
                    let gain = lv.saturating_sub(target - 1 + u8::from(outing));
                    let needed = usize::from(gain.div_ceil(MAX_SPORT_GAIN));
                    if needed > days { break; }
                    days -= needed;
                    counts[c] -= 1;
                }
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
                "blue_factors" => stars = Some(needs.star_cases?),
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
    pub(crate) fn answered(&self) -> usize {
        self.answers.len()
    }

    /// A single background search accepts one question at a time. An input change
    /// also invalidates partial answers, including a newly read tournament column.
    pub(crate) fn poll<'a>(
        active: &'a mut Option<Self>, mut boards: Vec<UafTurnInput>, solver: &Arc<UafSolver>,
        spec: &ObjectiveSpec, settings: UafSearchSettings,
    ) -> Result<&'a [UafDecision], String> {
        // Only the HUD rounds to a percentage. Keep vital, max_vital and the action restrictions.
        for board in &mut boards {
            board.rule_turn.vitality = None;
        }
        let owner = Arc::downgrade(solver);
        active.take_if(|old| !old.solver.ptr_eq(&owner) || old.settings != settings
            || old.objective != *spec || old.boards != boards);
        let run = active.get_or_insert_with(|| Self {
            boards, solver: owner, objective: spec.clone(), settings, answers: vec![],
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

    #[test]
    fn one_free_turn_cannot_turn_a_loss_into_level_forty_one() {
        let mut tracker = VisionCareerTracker::default();
        let mut board = UafTurnInput { turn: 26, last_turn_not_train: Some(false), ..Default::default() };
        tracker.uaf.history.win_history[0] = [[Some(true); 5]; 3];
        tracker.uaf.history.win_history[0][0][3] = Some(false);
        tracker.uaf.history.win_history[0][1][4] = None;
        let check = |mut b: UafTurnInput, current| {
            b.state.sport_levels[9] = Some(current);
            tournaments(&tracker, &mut b, false);
            b.comp_color_wins[0]
        };
        assert_eq!(check(board.clone(), 41), Some([4, 5, 5]));
        assert_eq!(check(board.clone(), 10), Some([4, 4, 5]));
        board.last_turn_not_train = Some(true);
        assert_eq!(check(board.clone(), 10), Some([4, 5, 5]));
        board.friend.outings_used = 1;
        assert_eq!(check(board, 10), Some([4, 4, 5]));
        assert_eq!(tracker.uaf.history.win_history[0][1][4], None);
    }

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
