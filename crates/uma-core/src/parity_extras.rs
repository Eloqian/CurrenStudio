//! Extended pure-domain configuration schemas for alarm date allowlists/denylists
//! and daily/standalone parity controls.


use serde::{Deserialize, Serialize};

pub const MAX_ALARM_DATE_SLOTS: usize = 10;
/// Earliest 1-based half-month turn accepted by the alarm date picker (Year 1 Jul late).
pub const ALARM_DATE_MIN_TURN: u16 = 14;
/// Latest 1-based half-month turn accepted by the alarm date picker (Year 3 Dec late).
pub const ALARM_DATE_MAX_TURN: u16 = 72;
/// Default maximum banner scan/retry attempts when searching for a daily free gacha draw.
pub const DEFAULT_FREE_GACHA_MAX_SCANS: u8 = 15;
/// Default bounded retry cap when opening the Daily Legend Race sort dialog.
pub const DEFAULT_LEGEND_SORT_MAX_RETRIES: u8 = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AlarmDateMode {
    #[default]
    Unlimited,
    Denylist,
    Allowlist,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AlarmStage {
    Normal,
    UafTournament,
}

pub const fn is_valid_alarm_date_turn(turn: u16) -> bool {
    turn >= ALARM_DATE_MIN_TURN && turn <= ALARM_DATE_MAX_TURN
}

fn default_free_gacha_max_scans() -> u8 {
    DEFAULT_FREE_GACHA_MAX_SCANS
}

/// Separate denylist and allowlist containers prevent cross-reading between modes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AlarmDatePolicyConfig {
    pub enabled: bool,
    pub date_mode: AlarmDateMode,
    pub denylist_turns: Vec<Option<u16>>,
    pub allowlist_turns: Vec<Option<u16>>,
    pub denylist_uaf_tournament: bool,
    pub allowlist_uaf_tournament: bool,
}

impl Default for AlarmDatePolicyConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            date_mode: AlarmDateMode::Unlimited,
            denylist_turns: Vec::new(),
            allowlist_turns: Vec::new(),
            denylist_uaf_tournament: false,
            allowlist_uaf_tournament: false,
        }
    }
}

impl AlarmDatePolicyConfig {
    pub const fn should_show_date_slots(&self) -> bool {
        !matches!(self.date_mode, AlarmDateMode::Unlimited)
    }

    pub fn sanitized(&self) -> Self {
        let clean = |slots: &[Option<u16>]| -> Vec<Option<u16>> {
            slots
                .iter()
                .take(MAX_ALARM_DATE_SLOTS)
                .map(|slot| slot.filter(|&t| is_valid_alarm_date_turn(t)))
                .collect()
        };
        Self {
            denylist_turns: clean(&self.denylist_turns),
            allowlist_turns: clean(&self.allowlist_turns),
            ..self.clone()
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LegendRunnerSort {
    #[default]
    KeepCurrent,
    EvaluationDesc,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ParfaitPolicy {
    #[default]
    Off,
    OnBoostChance,
    Always,
    OnGiftOpponent,
    BoostOrGift,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DailyParityConfig {
    pub legend_runner_sort: LegendRunnerSort,
    pub free_gacha_max_scans: u8,
    pub team_trials_parfait: ParfaitPolicy,
    pub club_donate_unlimited: bool,
    #[serde(deserialize_with = "crate::config::required_option")]
    pub limited_shop_max_price: Option<u32>,
    #[serde(deserialize_with = "crate::config::required_option")]
    pub limited_shop_max_total_spend: Option<u32>,
}

impl Default for DailyParityConfig {
    fn default() -> Self {
        Self {
            legend_runner_sort: LegendRunnerSort::KeepCurrent,
            free_gacha_max_scans: default_free_gacha_max_scans(),
            team_trials_parfait: ParfaitPolicy::Off,
            club_donate_unlimited: false,
            limited_shop_max_price: None,
            limited_shop_max_total_spend: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EventRewardMode {
    #[default]
    Smart,
    SmartAvoidSkills,
    AlwaysFirst,
    AlwaysSecond,
}

/// 自主训练方针 of the game's own automatic career.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OfficialPolicy {
    /// 重视平衡
    #[default]
    Balanced,
    /// 重视耐力
    Stamina,
    /// 重视短途赛
    Sprint,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OfficialAutoConfig {
    pub policy: OfficialPolicy,
    /// The answer to 要载入这份我的参赛计划吗？
    pub load_race_plan: bool,
    /// Which stored 我的参赛计划 to load before the start, from 1. None keeps what the page has.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub race_plan: Option<u8>,
}

impl Default for OfficialAutoConfig {
    fn default() -> Self {
        Self { policy: OfficialPolicy::Balanced, load_race_plan: true, race_plan: None }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ParityExtrasConfig {
    pub official_auto: bool,
    #[serde(default)]
    pub official: OfficialAutoConfig,
    pub alarm_date_policy: AlarmDatePolicyConfig,
    pub daily: DailyParityConfig,
    /// Neither this nor the race overrides had a page. Read and dropped.
    #[doc(hidden)]
    #[serde(default, skip_serializing, deserialize_with = "crate::config::retired_value")]
    pub skill_checkpoints: (),
    /// Conditions on the trainee before a reroll. Read and dropped.
    #[doc(hidden)]
    #[serde(default, skip_serializing, deserialize_with = "crate::config::retired_value")]
    pub pre_reroll_quality_gate: (),
    pub event_reward_mode: EventRewardMode,
    #[doc(hidden)]
    #[serde(default, skip_serializing, deserialize_with = "crate::config::retired_value")]
    pub race_training_overrides: (),
}

impl ParityExtrasConfig {
    pub fn sanitized(&self) -> Self {
        Self {
            alarm_date_policy: self.alarm_date_policy.sanitized(),
            daily: DailyParityConfig {
                free_gacha_max_scans: self.daily.free_gacha_max_scans.clamp(1, 50),
                ..self.daily.clone()
            },
            ..self.clone()
        }
    }
}
