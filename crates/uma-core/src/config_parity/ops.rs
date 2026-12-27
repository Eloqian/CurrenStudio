use std::num::NonZeroU32;

use serde::{Deserialize, Serialize};

use super::DeviceBackend;
use crate::config_ux::PeriodicBreakConfig;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TerminalAction {
    #[default]
    KeepOpen,
    Idle,
    Pause,
    CloseApp,
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PostRunPolicy {
    #[serde(deserialize_with = "crate::config::required_option")]
    pub stop_at_unix_ms: Option<u64>,
    #[serde(deserialize_with = "crate::config::required_option")]
    pub max_consecutive_errors: Option<NonZeroU32>,
    pub action: TerminalAction,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScheduledBreakConfig {
    pub enabled: bool,
    pub start_hhmm: String,
    pub end_hhmm: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NotificationConfig {
    #[serde(default)]
    pub pushplus_token: Option<String>,
    #[serde(deserialize_with = "crate::config::required_option")]
    pub webhook_url: Option<String>,
    pub notify_3star_factor: bool,
    pub notify_every_run_summary: bool,
    pub notify_lifecycle: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OpsConfig {
    pub scheduled_break: ScheduledBreakConfig,
    #[serde(deserialize_with = "crate::config::required_option")]
    pub sleep_after_minutes: Option<u32>,
    pub network_retry_delay_secs: u64,
    pub post_run: PostRunPolicy,
    pub auto_relaunch_game: bool,
    pub device_backend: DeviceBackend,
    pub notifications: NotificationConfig,
    pub active_profile: String,
    pub periodic_break: PeriodicBreakConfig,
    /// Fetch the pictures of the game once, as a pack of their own.
    #[serde(default = "default_download_pictures")]
    pub download_pictures: bool,
}

fn default_download_pictures() -> bool {
    true
}

fn default_profile_name() -> String {
    "default".to_string()
}

impl Default for OpsConfig {
    fn default() -> Self {
        Self {
            scheduled_break: ScheduledBreakConfig::default(),
            sleep_after_minutes: None,
            network_retry_delay_secs: 0,
            post_run: PostRunPolicy::default(),
            auto_relaunch_game: true,
            device_backend: DeviceBackend::MuMuIpc,
            notifications: NotificationConfig::default(),
            active_profile: default_profile_name(),
            periodic_break: PeriodicBreakConfig::default(),
            download_pictures: default_download_pictures(),
        }
    }
}
