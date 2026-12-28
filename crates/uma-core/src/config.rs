//! Configuration schema for Curren Studio.

mod daily;
mod validate;
mod events;
mod races;
mod retired;

pub use daily::{DailyTaskConfig, RpRecoveryPolicy};
pub use events::EventChoiceConfig;
pub use races::{RaceGrade, RaceScheduleConfig};

use serde::{Deserialize, Serialize};

use crate::config_parity::{
    FactorTargetConfig, OpsConfig, ScenarioExtrasConfig, SkillPrefConfig,
    TrainingRulesConfig,
};
use crate::config_ux::VeteranRetainConfig;
use crate::legacy_filter::LegacyNativeFilterConfig;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunningStyle {
    #[default]
    Auto,
    Front,
    Pace,
    Late,
    End,
    #[serde(rename = "runaway")]
    Runaway,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TpRecoveryPolicy {
    #[default]
    Wait,
    /// Carrots after the last potion never worked. A saved choice of them keeps the potions.
    #[serde(alias = "allow_carrots")]
    DrinkOnly,
}

fn default_max_friend_picker_refreshes() -> u8 {
    10
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PrepConfig {
    #[serde(deserialize_with = "crate::config::required_option")]
    pub trainee_id: Option<u32>,
    #[serde(deserialize_with = "crate::config::required_option")]
    pub borrow_card_id: Option<u32>,
    pub fallback_borrow_card_ids: Vec<u32>,
    #[serde(deserialize_with = "crate::config::required_option")]
    pub deck_preset: Option<u8>,
    pub preserve_current_parents_and_deck: bool,
    pub tp_recovery: TpRecoveryPolicy,
    pub require_mlb_friend: bool,
    pub prefer_friend_only: bool,
    pub max_friend_picker_refreshes: u8,
    pub double_tp_event: bool,
    pub event_difficulty_tier: u8,
    /// Hold at the final confirmation, before TP is spent. Only the headless program offers it.
    pub stop_before_start: bool,
    pub stop_before_skills: bool,
    pub stop_before_factors: bool,
    pub time_saver_mode: bool,
    pub legacy_self_filter: LegacyNativeFilterConfig,
    pub legacy_friend_filter: LegacyNativeFilterConfig,
}

impl Default for PrepConfig {
    fn default() -> Self {
        Self {
            trainee_id: None,
            borrow_card_id: None,
            fallback_borrow_card_ids: Vec::new(),
            deck_preset: None,
            preserve_current_parents_and_deck: false,
            tp_recovery: TpRecoveryPolicy::default(),
            require_mlb_friend: false,
            prefer_friend_only: false,
            max_friend_picker_refreshes: default_max_friend_picker_refreshes(),
            double_tp_event: false,
            event_difficulty_tier: 0,
            stop_before_start: false,
            stop_before_skills: false,
            stop_before_factors: false,
            time_saver_mode: false,
            legacy_self_filter: LegacyNativeFilterConfig::default(),
            legacy_friend_filter: LegacyNativeFilterConfig::default(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CultivationPolicy {
    pub max_runs: u32,
    pub allow_free_factor_reroll: bool,
}

impl CultivationPolicy {
    pub const MAX_RUNS: u32 = 999;
}

impl Default for CultivationPolicy {
    fn default() -> Self {
        Self {
            max_runs: 1,
            allow_free_factor_reroll: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScenarioKind {
    #[default]
    Uaf,
    Unsupported,
}

impl ScenarioKind {
    pub fn from_game_scenario_id(scenario_id: i64) -> Self {
        if scenario_id == 7 { Self::Uaf } else { Self::Unsupported }
    }
    pub fn max_turn(self) -> u16 {
        match self { Self::Uaf => 78, Self::Unsupported => 0 }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeviceSettings {
    pub mumu_root: String,
    pub instance_index: i32,
    #[serde(deserialize_with = "crate::config::required_option")]
    pub instance_player_name: Option<String>,
    pub app_package: String,
    pub app_cloned_index: i32,
    pub capture_fps: u32,
}

impl Default for DeviceSettings {
    fn default() -> Self {
        Self {
            mumu_root: r"C:\Program Files\Netease\MuMuPlayer-12.0".to_string(),
            instance_index: -1,
            instance_player_name: None,
            app_package: "com.bilibili.umamusu".to_string(),
            app_cloned_index: 0,
            capture_fps: 20,
        }
    }
}

fn default_control_api_port() -> u16 {
    18936
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ServerConfig {
    pub control_api_port: u16,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            control_api_port: default_control_api_port(),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AppConfig {
    pub device: DeviceSettings,
    pub server: ServerConfig,
    pub policy: CultivationPolicy,
    pub prep: PrepConfig,
    pub races: RaceScheduleConfig,
    pub events: EventChoiceConfig,
    pub daily: DailyTaskConfig,
    pub training: TrainingRulesConfig,
    pub scenario_extras: ScenarioExtrasConfig,
    pub skill_prefs: SkillPrefConfig,
    pub veteran_retain: VeteranRetainConfig,
    pub factor_targets: FactorTargetConfig,
    pub ops: OpsConfig,
    pub parity: crate::parity_extras::ParityExtrasConfig,
}

/// A setting without any effect left, whatever an older file holds.
pub(crate) fn retired_value<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<(), D::Error> {
    serde::de::IgnoredAny::deserialize(deserializer).map(|_| ())
}

/// Explicit null is valid for a nullable setting. A missing key fails deserialization.
pub(crate) fn required_option<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(deserializer)
}

impl AppConfig {
    /// A shared profile names no emulator and carries no notification settings. It takes those in use here.
    pub fn fill_shared_profile(&mut self, current: &Self) {
        if self.device != DeviceSettings::default() {
            return;
        }
        self.device = current.device.clone();
        self.ops.device_backend = current.ops.device_backend;
        if self.ops.notifications == Default::default() {
            self.ops.notifications = current.ops.notifications.clone();
        }
    }

    pub fn from_json_str(raw: &str) -> Result<Self, String> {
        Self::from_value(serde_json::from_str(raw).map_err(|error| error.to_string())?)
    }

    pub fn from_value(mut value: serde_json::Value) -> Result<Self, String> {
        retired::drop_from(&mut value);
        serde_path_to_error::deserialize(value).map_err(|error| error.to_string())
    }

    pub fn to_json_pretty(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string_pretty(self)
    }
}

#[cfg(test)]
#[path = "config_tests.rs"]
mod tests;
