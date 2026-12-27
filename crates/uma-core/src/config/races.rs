use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::RunningStyle;
use crate::config_parity::AlarmPhase;

/// From the highest grade down.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RaceGrade {
    G1,
    G2,
    G3,
    Op,
    PreOp,
    Maiden,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RaceScheduleConfig {
    pub enable_optional_g1: bool,
    pub enable_fan_farming: bool,
    pub target_fans: u32,
    pub preferred_style: RunningStyle,
    pub max_alarms_per_run: u8,
    /// One requested catalog race per zero-based career date. A nonempty map
    /// takes precedence over all other optional race requests.
    /// A mandatory scenario race still takes priority on its own date.
    pub target_races_by_turn: BTreeMap<u16, u32>,
    /// Skip the optional senior-year repeat of a verified classic-year win.
    pub skip_won_repeats: bool,
    /// Applies only to the current committed race history.
    #[serde(skip)]
    pub completed_repeats: BTreeMap<u16, u32>,
    /// Zero-based dates already skipped or disqualified by observed trainee aptitudes.
    #[serde(skip)]
    pub skipped_dates: BTreeSet<u16>,
    pub max_alarms_per_race: u8,
    pub alarm_phase: AlarmPhase,
    pub per_race_style_overrides: BTreeMap<u32, RunningStyle>,
    #[serde(deserialize_with = "crate::config::required_option")]
    pub single_front_style: Option<RunningStyle>,
    #[serde(deserialize_with = "crate::config::required_option")]
    pub min_aptitude_grade: Option<char>,
    /// Separate suitability floors for dated requests. Each unspecified floor
    /// inherits min_aptitude_grade.
    #[serde(deserialize_with = "crate::config::required_option")]
    pub min_surface_aptitude_grade: Option<char>,
    #[serde(deserialize_with = "crate::config::required_option")]
    pub min_distance_aptitude_grade: Option<char>,
    #[serde(deserialize_with = "crate::config::required_option")]
    pub debut_style: Option<RunningStyle>,
    #[serde(deserialize_with = "crate::config::required_option")]
    pub finals_style: Option<RunningStyle>,
    pub smart_optional_race: bool,
    pub goal_check_lead_turns: u8,
    /// The goals come from the trainee. Accepted from older files and never written.
    #[serde(default, skip_serializing, deserialize_with = "crate::config::retired_value")]
    pub objective: (),
    pub follow_reservations: bool,
    /// None pauses for the player, false declines. A goal race is run either way.
    #[serde(deserialize_with = "crate::config::required_option")]
    pub allow_consecutive: Option<bool>,
}

impl RaceScheduleConfig {
    pub fn dated_target(&self, day: u16) -> Option<u32> {
        if self.skipped_dates.contains(&day) {
            return None;
        }
        self.target_races_by_turn.get(&day).copied().filter(|id| {
            !self.skip_won_repeats || self.completed_repeats.get(&day) != Some(id)
        })
    }

    /// Match a request after the caller has verified the course runs on this date.
    pub fn requests_race_on(&self, turn0: u16, id: u32) -> bool {
        self.dated_target(turn0) == Some(id)
    }
}

impl Default for RaceScheduleConfig {
    fn default() -> Self {
        Self {
            enable_optional_g1: false,
            enable_fan_farming: false,
            target_fans: 0,
            preferred_style: RunningStyle::Auto,
            max_alarms_per_run: 0,
            target_races_by_turn: BTreeMap::new(),
            skip_won_repeats: false,
            completed_repeats: BTreeMap::new(),
            skipped_dates: BTreeSet::new(),
            max_alarms_per_race: 0,
            alarm_phase: AlarmPhase::All,
            per_race_style_overrides: BTreeMap::new(),
            single_front_style: None,
            min_aptitude_grade: None,
            min_surface_aptitude_grade: None,
            min_distance_aptitude_grade: None,
            debut_style: None,
            finals_style: None,
            smart_optional_race: false,
            goal_check_lead_turns: 3,
            objective: (),
            follow_reservations: false,
            allow_consecutive: Some(true),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dated_schedule_requires_all_fields_and_round_trips_json_date_keys() {
        let mut cfg = RaceScheduleConfig::default();
        let value = serde_json::to_value(&cfg).unwrap();
        for field in ["target_races_by_turn", "skip_won_repeats", "min_surface_aptitude_grade", "min_distance_aptitude_grade"] {
            let mut partial = value.clone();
            partial.as_object_mut().unwrap().remove(field);
            assert!(serde_json::from_value::<RaceScheduleConfig>(partial).is_err(), "{field}");
        }
        assert!(cfg.target_races_by_turn.is_empty());
        assert!(!cfg.requests_race_on(22, 9));
        cfg.target_races_by_turn.insert(22, 7);
        assert!(cfg.requests_race_on(22, 7));
        assert!(!cfg.requests_race_on(22, 9));
        assert!(!cfg.requests_race_on(23, 7));
        let json = serde_json::to_value(&cfg).unwrap();
        assert_eq!(json["target_races_by_turn"]["22"], 7);
        assert_eq!(serde_json::from_value::<RaceScheduleConfig>(json).unwrap(), cfg);
    }
}
