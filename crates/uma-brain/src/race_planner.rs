//! Race entry, running style, and alarm recommendations for a single observed turn.

use std::collections::BTreeMap;
use uma_core::{RaceScheduleConfig, RunningStyle, ScenarioKind};

use crate::GameCatalog;

mod objectives;
pub use objectives::{FirstWinTracker, goal_in_window, needs_first_win};
mod goals;
pub use goals::{
    CareerGoals, FIRST_WIN_FANS, Fans, GoalRace, PlaceGoal, RaceOutlook, StoryRace, catalog_grade,
};
mod dated;
pub use dated::{dated_aptitude, project_won_repeats};

#[cfg(test)]
mod regressions;

pub use uma_core::RaceGrade;

#[derive(Debug, Clone)]
pub struct RaceOffer {
    pub race_id: u32,
    pub name: String,
    pub grade: RaceGrade,
    pub expected_fans: u32,
    pub target: Option<(i32, i32)>,
}

#[derive(Debug, Clone, Default)]
pub struct RaceTurnContext {
    pub turn: u16,
    /// Legacy callers omit this and use the regular three-year calendar.
    pub scenario: Option<ScenarioKind>,
    pub current_fans: u32,
    pub is_goal_race_turn: bool,
    pub goal_race_id: Option<u32>,
    pub needs_first_win: Option<bool>,
    pub available_races: Vec<RaceOffer>,
    /// Front, Pace, Late, End. Grades increase from G (0) to S (7).
    pub aptitudes: [u8; 4],
    pub alarms_used: u8,
    /// Minimum of observed surface and distance aptitudes per offered race, G=0 through S=7.
    pub course_aptitudes: BTreeMap<u32, u8>,
    /// Separate surface and distance readings where a dated request needs them.
    pub surface_distance_aptitudes: BTreeMap<u32, (Option<u8>, Option<u8>)>,
    /// Number of other runners observed using the front style, per race.
    pub other_front_runners: BTreeMap<u32, u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RacePlanDecision {
    pub enter_race: bool,
    pub race_id: Option<u32>,
    pub resolved_style: RunningStyle,
    pub reason: String,
}

/// One-based career calendar, shared by paddock style and alarm phase policy.
pub fn is_finals_turn(scenario: ScenarioKind, turn: u16) -> bool {
    let end = scenario.max_turn();
    turn > end.saturating_sub(6) && turn <= end
}

/// The finals phase includes preparation days and non-URA scenario events.
pub fn alarm_stage(scenario: ScenarioKind, turn: u16) -> Option<uma_core::AlarmStage> {
    use uma_core::AlarmStage::*;
    match (scenario, turn) {
        (ScenarioKind::Uaf, t) if t == 78 || uma_core::UAF_TOURNAMENT_TURNS_1BASED.contains(&t) => {
            Some(UafTournament)
        }
        (ScenarioKind::Unsupported, _) => None,
        (_, t) if (1..=scenario.max_turn()).contains(&t) && !is_finals_turn(scenario, t) => Some(Normal),
        _ => None,
    }
}

/// Whether `scenario` allows entering an optional race on 0-based `turn0`.
pub fn scenario_allows_optional_race_0based(scenario: ScenarioKind, turn0: u16) -> bool {
    match scenario {
        ScenarioKind::Uaf => (13..=71).contains(&turn0),
        ScenarioKind::Unsupported => false,
    }
}

/// Decide whether to inspect today's list, which verifies the actual offers.
/// `known_fans` is the count it printed last. Races only add to it, so it can
/// prove that a target is reached, never that fans are missing for a race.
pub fn optional_race_due(
    scenario: ScenarioKind,
    turn0: u16,
    cfg: &RaceScheduleConfig,
    catalog: Option<&GameCatalog>,
    known_fans: Option<u32>,
) -> bool {
    if !scenario_allows_optional_race_0based(scenario, turn0) {
        return false;
    }
    if !cfg.target_races_by_turn.is_empty() {
        return catalog.is_some_and(|db| scheduled_target(cfg, db, turn0).is_some());
    }
    if cfg.enable_fan_farming && cfg.target_fans > 0 && known_fans.is_none_or(|fans| fans < cfg.target_fans) {
        return true;
    }
    cfg.enable_optional_g1
        && catalog.is_some_and(|catalog| {
            catalog.all_races().any(|race| {
                race.turns.contains(&turn0) && catalog_grade(&race.grade) == Some(RaceGrade::G1)
            })
        })
}

/// Highest configured priority among races actually scheduled on this zero-based day.
pub fn scheduled_target(
    races: &RaceScheduleConfig,
    catalog: &GameCatalog,
    turn0: u16,
) -> Option<u32> {
    let id = races.dated_target(turn0)?;
    catalog.race_by_id(id)?.turns.contains(&turn0).then_some(id)
}

/// Sorted unique catalog-backed request dates permitted in the scenario.
pub fn resolve_planned_race_turns(
    races: &RaceScheduleConfig,
    scenario: ScenarioKind,
    catalog: Option<&GameCatalog>,
) -> Vec<u16> {
    let Some(catalog) = catalog else {
        return Vec::new();
    };
    races.target_races_by_turn.keys().copied().filter(|&turn0| {
        scenario_allows_optional_race_0based(scenario, turn0) && scheduled_target(races, catalog, turn0).is_some()
    }).collect()
}

pub struct RacePlanner;

pub fn grade_value(grade: char) -> Option<u8> {
    "GFEDCBAS".find(grade.to_ascii_uppercase()).map(|i| i as u8)
}

/// An explicit letter floor requires the verified minimum of surface and
/// distance grades. Without a letter floor smart selection also accepts
/// two observed suitability marks if the grades are unavailable.
pub fn meets_aptitude(
    cfg: &RaceScheduleConfig,
    verified_grade: Option<u8>,
    marks: Option<u8>,
) -> bool {
    if let Some(min) = cfg.min_aptitude_grade {
        return grade_value(min)
            .is_some_and(|min| verified_grade.is_some_and(|grade| (min..=7).contains(&grade)));
    }
    !cfg.smart_optional_race
        || verified_grade.map_or(marks == Some(2), |grade| (5..=7).contains(&grade))
}

impl RacePlanner {
    pub fn plan(ctx: &RaceTurnContext, cfg: &RaceScheduleConfig) -> RacePlanDecision {
        Self::plan_with_catalog(ctx, cfg, None)
    }

    pub fn plan_with_catalog(
        ctx: &RaceTurnContext,
        cfg: &RaceScheduleConfig,
        catalog: Option<&GameCatalog>,
    ) -> RacePlanDecision {
        let offers = &ctx.available_races;
        let offered = |id| offers.iter().find(|race| race.race_id == id);
        let eligible = |race: &RaceOffer| {
            meets_aptitude(cfg, ctx.course_aptitudes.get(&race.race_id).copied(), None)
        };
        let (race, reason) = if ctx.is_goal_race_turn {
            let goal = match ctx.goal_race_id {
                Some(id) => offered(id),
                None => offers.first(),
            };
            (
                goal,
                if goal.is_some() {
                    "Mandatory goal race"
                } else {
                    "Awaiting a goal race offer"
                },
            )
        } else if !cfg.target_races_by_turn.is_empty() {
            let race = dated::eligible_offer(ctx, cfg, catalog);
            (race, if race.is_some() { "Dated target race" } else { "No verified dated target" })
        } else if ctx.needs_first_win == Some(true) {
            (
                offers
                    .iter()
                    .find(|r| r.grade == RaceGrade::Maiden && eligible(r)),
                "Outstanding first win",
            )
        } else if cfg.enable_optional_g1
            && let Some(g1) = offers
                .iter()
                .rev()
                .filter(|r| eligible(r) && r.grade == RaceGrade::G1)
                .max_by_key(|r| r.expected_fans)
        {
            (Some(g1), "Optional G1 with the most expected fans")
        } else if cfg.enable_fan_farming && ctx.current_fans < cfg.target_fans {
            (
                offers
                    .iter()
                    .rev()
                    .filter(|r| eligible(r))
                    .max_by_key(|r| r.expected_fans),
                "Below the fan target",
            )
        } else {
            (None, "No scheduled race this turn")
        };
        let override_style = race
            .and_then(|r| cfg.per_race_style_overrides.get(&r.race_id))
            .copied();
        let situational_style = match ctx.turn {
            12 => cfg.debut_style,
            t if is_finals_turn(ctx.scenario.unwrap_or(ScenarioKind::Uaf), t) => cfg.finals_style,
            _ => None,
        };
        let mut resolved_style = match override_style
            .or(situational_style)
            .unwrap_or(cfg.preferred_style)
        {
            RunningStyle::Auto => {
                let styles = [
                    RunningStyle::Front,
                    RunningStyle::Pace,
                    RunningStyle::Late,
                    RunningStyle::End,
                ];
                // max_by_key picks the last tie. Reverse to prefer the earliest slot.
                styles
                    .into_iter()
                    .zip(ctx.aptitudes)
                    .rev()
                    .max_by_key(|(_, grade)| *grade)
                    .unwrap()
                    .0
            }
            style => style,
        };
        if override_style.is_none()
            && resolved_style == RunningStyle::Front
            && race.is_some_and(|r| ctx.other_front_runners.get(&r.race_id) == Some(&0))
            && let Some(style) = cfg.single_front_style.filter(|s| *s != RunningStyle::Auto)
        {
            resolved_style = style;
        }
        RacePlanDecision {
            enter_race: race.is_some(),
            race_id: race.map(|r| r.race_id),
            resolved_style,
            reason: reason.into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waits_when_explicit_goal_race_id_is_not_offered() {
        let ctx = RaceTurnContext {
            turn: 18,
            is_goal_race_turn: true,
            goal_race_id: Some(999),
            available_races: vec![RaceOffer {
                race_id: 1,
                name: "Wrong Race".into(),
                grade: RaceGrade::G1,
                expected_fans: 1000,
                target: Some((10, 10)),
            }],
            ..Default::default()
        };
        let d = RacePlanner::plan(&ctx, &RaceScheduleConfig::default());
        assert!(!d.enter_race);
        assert_eq!(d.race_id, None);
    }

    #[test]
    fn resolves_debut_finals_and_override_running_styles() {
        let offer = |race_id| RaceTurnContext {
            turn: 12,
            is_goal_race_turn: true,
            goal_race_id: Some(race_id),
            available_races: vec![RaceOffer {
                race_id,
                name: "Race".into(),
                grade: RaceGrade::G1,
                expected_fans: 1000,
                target: Some((10, 10)),
            }],
            ..Default::default()
        };
        let mut cfg = RaceScheduleConfig {
            preferred_style: RunningStyle::Late,
            debut_style: Some(RunningStyle::Front),
            finals_style: Some(RunningStyle::End),
            ..Default::default()
        };
        assert_eq!(
            RacePlanner::plan(&offer(1), &cfg).resolved_style,
            RunningStyle::Front
        );
        let mut finals = offer(2);
        finals.turn = 75;
        assert_eq!(
            RacePlanner::plan(&finals, &cfg).resolved_style,
            RunningStyle::End
        );
        cfg.per_race_style_overrides.insert(2, RunningStyle::Pace);
        assert_eq!(
            RacePlanner::plan(&finals, &cfg).resolved_style,
            RunningStyle::Pace
        );
    }
}

#[test]
fn uaf_alarm_stage_requires_an_exact_tournament_day() {
    use uma_core::AlarmStage::*;
    for turn in [24, 36, 48, 60, 72, 78] {
        assert_eq!(alarm_stage(ScenarioKind::Uaf, turn), Some(UafTournament));
    }
    for turn in 73..78 {
        assert!(is_finals_turn(ScenarioKind::Uaf, turn));
        assert_eq!(alarm_stage(ScenarioKind::Uaf, turn), None);
    }
    assert_eq!(alarm_stage(ScenarioKind::Uaf, 12), Some(Normal));
}
