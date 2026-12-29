//! Only finishes surviving a date change are delivered here. Rebuild counters
//! from those receipts on each solve so changing targets cannot stale the history.
use super::VisionUafHistory;
use uma_brain::race_planner::{CareerGoals, PlaceGoal, StoryRace, catalog_grade};
use uma_brain::{GameCatalog, RaceGrade, UafRaceSchedule, UafTurnInput};
use uma_core::{RaceScheduleConfig, UAF_TOURNAMENT_TARGETS, uaf_completed_tournaments};
use uma_vision::ObservedRaceGrade;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct UafRaceResult {
    pub turn: u16,
    pub entry: Option<(u32, Option<ObservedRaceGrade>)>,
    pub rank: u8,
}

pub(crate) fn race_grade_code(grade: &str) -> u8 {
    match grade.trim().to_ascii_uppercase().as_str() {
        "G1" | "G\u{2160}" | "G\u{2170}" | "GI" => 1,
        "G2" | "G\u{2161}" | "G\u{2171}" | "GII" => 2,
        "G3" | "G\u{2162}" | "G\u{2172}" | "GIII" => 3,
        "OP" | "PRE-OP" | "LISTED" | "L" => 4,
        _ => 0,
    }
}

impl UafRaceResult {
    // Only a real catalog ID scheduled for this date identifies a requested race.
    fn race(&self, catalog: &GameCatalog) -> Option<(u32, u8)> {
        let (id, observed) = self.entry?;
        let race = catalog.race_by_id(id)?;
        let t = self.turn.checked_sub(1)?;
        let today = race.turns.contains(&t);
        let grade = race_grade_code(&race.grade);
        let consistent = match observed {
            Some(ObservedRaceGrade::G1) => grade == 1,
            Some(ObservedRaceGrade::G2) => grade == 2,
            Some(ObservedRaceGrade::G3) => grade == 3,
            Some(ObservedRaceGrade::Op | ObservedRaceGrade::PreOp) => grade == 4,
            Some(ObservedRaceGrade::Maiden | ObservedRaceGrade::Special) => false,
            None => true,
        };
        (today && grade != 0 && consistent).then_some((id, grade))
    }

    fn grade(&self, catalog: &GameCatalog) -> Option<RaceGrade> {
        let (id, printed) = self.entry?;
        match printed {
            Some(grade) => crate::vision_race::observed_grade(grade),
            None => catalog_grade(&catalog.race_by_id(id)?.grade),
        }
    }
}

impl VisionUafHistory {
    pub(crate) fn checkpoint(&self, turn: u16) -> Self {
        // A restart can cross a manual consultation or an action before the
        // next HUD date. Re-read controls, never re-issue an unconfirmed action.
        Self {
            pending_action: self.pending_action.clone().filter(|action| action.turn1 == turn),
            friend_badge: None,
            panel_peek_attempted_key: None,
            training_colors: [None; 5],
            tile_level_gains: [None; 5],
            consultations_remaining: None,
            ..self.clone()
        }
    }

    pub(crate) fn valid_checkpoint(&self, turn: u16) -> bool {
        self.consulted_steps_this_turn <= 2
            && self.pending_action.as_ref().is_none_or(|action| {
                action.turn1 == turn
                    && !matches!(action.kind, super::PendingUafActionKind::Train { slot, .. } if slot > 4)
            })
            && self.friend_stage.is_none_or(|s| s <= 2)
            && self.friend_outings_used.is_none_or(|n| n <= 5)
            && self.doubt.valid(turn)
            && self
                .sport_levels
                .iter()
                .flatten()
                .all(|n| (1..=100).contains(n))
            && self
                .sport_level_last_turn
                .iter()
                .flatten()
                .all(|&t| (1..=turn).contains(&t))
            && self.non_race_turns >> (turn - 1) == 0
            && self.races.iter().all(|(&t, r)| {
                (1..turn).contains(&t)
                    && r.turn == t
                    && (1..=18).contains(&r.rank)
                    && self.non_race_turns & (1u128 << (t - 1)) == 0
            })
    }

    /// A level that has reached the target by now does not tell when it did, and none of the
    /// recorded pages shows the results of an earlier tournament.
    pub(crate) fn wins_lost(&self, turn1: u16) -> bool {
        UAF_TOURNAMENT_TARGETS.iter().zip(&self.win_history).take(uaf_completed_tournaments(turn1))
            .any(|(&target, wins)| wins.iter().flatten().zip(self.sport_levels)
                .any(|(win, lv)| win.is_none() && lv.is_some_and(|lv| lv >= target)))
    }

    pub(crate) fn record_race(&mut self, result: UafRaceResult) {
        self.non_race_turns &= !(1u128 << (result.turn - 1));
        self.races.insert(result.turn, result);
    }

    /// Whether a day (from 0) went to a race. None for a day that was not seen.
    pub(crate) fn raced(&self, day: u16) -> Option<bool> {
        if self.races.contains_key(&(day + 1)) {
            return Some(true);
        }
        (self.non_race_turns & (1u128 << day) != 0).then_some(false)
    }

    /// The story races as this career runs them. The page of today overrules the data.
    pub(crate) fn story(&self, goals: &CareerGoals, turn: u16, race_today: Option<bool>) -> Vec<StoryRace> {
        let today = turn.saturating_sub(1);
        goals.story(today as u8, |day| match u16::from(day).cmp(&today) {
            std::cmp::Ordering::Less => self.raced(u16::from(day)),
            std::cmp::Ordering::Equal => race_today,
            std::cmp::Ordering::Greater => None,
        })
    }

    /// Finishes that count for a goal, and whether each of these turns is known.
    pub(crate) fn placed(&self, goal: &PlaceGoal, turns: std::ops::Range<u16>, catalog: &GameCatalog) -> (u8, bool) {
        let (mut placed, mut known) = (0, true);
        for turn in turns {
            match self.races.get(&turn) {
                None => known &= self.raced(turn - 1) == Some(false),
                Some(result) if result.rank > goal.rank => {}
                Some(result) => match result.grade(catalog) {
                    Some(grade) => placed += u8::from(goal.counts(grade)),
                    None => known = false,
                },
            }
        }
        (placed, known)
    }

    /// The fans of every win whose race is known, without the bonus of the cards.
    pub(crate) fn fans_won(&self, catalog: &GameCatalog) -> u32 {
        self.races.values().filter(|result| result.rank == 1)
            .filter_map(|result| Some(catalog.race_by_id(result.race(catalog)?.0)?.win_fans)).sum()
    }

    pub(crate) fn project_repeat_wins(
        &self, cfg: &mut RaceScheduleConfig, catalog: Option<&GameCatalog>, current_turn: u16,
    ) {
        let wins = self.races.range(..current_turn).filter_map(|(&turn, result)| {
            if result.rank != 1 || result.turn != turn {
                return None;
            }
            let (id, _) = result.race(catalog?)?;
            Some((turn.checked_sub(1)?, id))
        });
        uma_brain::race_planner::project_won_repeats(cfg, wins);
    }

    pub(crate) fn project_races(
        &self,
        input: &mut UafTurnInput,
        schedule: &UafRaceSchedule,
        cfg: &RaceScheduleConfig,
        catalog: Option<&GameCatalog>,
    ) {
        let past = usize::from(input.turn.saturating_sub(1));
        for (t, &slot) in schedule.slot_type.iter().enumerate().take(past) {
            let Some(result) = self.races.get(&(t as u16 + 1)) else {
                if slot == 1 {
                    // A later HUD date proves a mandatory start, not a win.
                    input.consecutive_race_turns += 1;
                } else {
                    input.consecutive_race_turns = 0;
                    if slot == 2 && self.raced(t as u16) == Some(false) {
                        input.requested_races_missed += 1;
                    }
                }
                continue;
            };
            input.consecutive_race_turns += 1;
            if t >= 72 {
                continue; // The three finals never add G1s or affinity.
            }
            let race = catalog.and_then(|cat| result.race(cat));
            if slot == 2
                && let Some((id, _)) = race
            {
                if cfg.requests_race_on(result.turn - 1, id) {
                    input.requested_races_hit += 1;
                } else {
                    input.requested_races_missed += 1;
                }
            }
            if result.rank != 1 {
                input.race_losses += 1;
            } else if let Some((_, grade)) = race {
                match grade {
                    1 => {
                        input.g1_wins += 1;
                        input.affinity_score += 3.;
                    }
                    2 | 3 => {
                        input.g2g3_wins += 1;
                        input.affinity_score += if grade == 2 { 1.5 } else { 1. };
                    }
                    _ => {}
                }
            }
        }
    }
}
