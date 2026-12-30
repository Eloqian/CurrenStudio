use super::{AppConfig, CultivationPolicy};
use crate::{StarPercent, TrainingRulesConfig as Rules};

impl AppConfig {
    /// Check the configured limits before applying a document from disk or HTTP.
    pub fn validate_values(&self) -> Result<(), String> {
        let limit = CultivationPolicy::MAX_RUNS;
        if !(1..=limit).contains(&self.policy.max_runs) {
            return Err(format!("policy.max_runs must be in 1..={limit}"));
        }
        if self.races.target_races_by_turn.iter().any(|(&day, &id)| day >= 78 || id == 0) {
            return Err("races.target_races_by_turn requires turns in 0..=77 and positive race IDs".into());
        }
        for (name, grade) in [
            ("min_aptitude_grade", self.races.min_aptitude_grade),
            ("min_surface_aptitude_grade", self.races.min_surface_aptitude_grade),
            ("min_distance_aptitude_grade", self.races.min_distance_aptitude_grade),
        ] {
            if grade.is_some_and(|letter| !"GFEDCBAS".contains(letter.to_ascii_uppercase())) {
                return Err(format!("races.{name} must be G, F, E, D, C, B, A, S or null"));
            }
        }
        if self.scenario_extras.uaf_search_threads.is_some_and(|n| !(1..=crate::UafSearchSettings::MAX_THREADS).contains(&n)) {
            return Err(format!("scenario_extras.uaf_search_threads must be null or in 1..={}", crate::UafSearchSettings::MAX_THREADS));
        }
        let rules = &self.training;
        if rules.groups.len() > 5 {
            return Err("training.groups allows at most 5 stages".into());
        }
        for (index, group) in rules.groups.iter().enumerate() {
            if let Some(stat) = group.targets.iter().position(|&target| target > Rules::MAX_TARGET) {
                return Err(format!("training.groups[{index}].targets[{stat}] must be in 0..={}", Rules::MAX_TARGET));
            }
        }
        if rules.deficit_penalty_x10 > Rules::MAX_DEFICIT_PENALTY_X10 {
            return Err(format!("training.deficit_penalty_x10 must be in 0..={}", Rules::MAX_DEFICIT_PENALTY_X10));
        }
        if rules.overflow_discount_pct > 100 {
            return Err("training.overflow_discount_pct must be in 0..=100".into());
        }
        if rules.skill_pt_scale_pct.is_some_and(|pct| !(20..=300).contains(&pct)) {
            return Err("training.skill_pt_scale_pct must be in 20..=300 or null".into());
        }
        let stars = &self.factor_targets.star_percent;
        for (color, percent) in [("blue", stars.blue), ("red", stars.red), ("green", stars.green), ("white", stars.white)] {
            if !percent.is_sorted() || percent[2] > StarPercent::MAX {
                return Err(format!("factor_targets.star_percent.{color} must not fall with more stars and be in 0..={}", StarPercent::MAX));
            }
        }
        let order = &self.factor_targets.order;
        if order.len() > 3
            || order.iter().any(|key| crate::ORDERABLE_FACTORS.iter().all(|(known, _)| known != key))
            || (1..order.len()).any(|i| order[..i].contains(&order[i]))
        {
            return Err("factor_targets.order must hold at most 3 different factors the game can fix".into());
        }
        let parity = &self.parity;
        if parity.official.race_plan.is_some_and(|plan| !(1..=8).contains(&plan)) {
            return Err("parity.official.race_plan must be in 1..=8 or null".into());
        }
        if !(1..=50).contains(&parity.daily.free_gacha_max_scans) {
            return Err("parity.daily.free_gacha_max_scans must be in 1..=50".into());
        }
        for (field, slots) in [("denylist_turns", &parity.alarm_date_policy.denylist_turns),
            ("allowlist_turns", &parity.alarm_date_policy.allowlist_turns)] {
            if slots.len() > crate::MAX_ALARM_DATE_SLOTS {
                return Err(format!("parity.alarm_date_policy.{field} allows at most 10 entries"));
            }
            if let Some(index) = slots.iter().position(|turn| turn.is_some_and(|t| !crate::is_valid_alarm_date_turn(t))) {
                return Err(format!("parity.alarm_date_policy.{field}[{index}] must be in 14..=72 or null"));
            }
        }
        self.skill_prefs.skill_types.validate()?;
        self.veteran_retain.validate().map_err(str::to_owned)
    }
}
