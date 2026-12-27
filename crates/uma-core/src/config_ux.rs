//! Veteran retention and scheduled break settings.

use serde::{Deserialize, Serialize};

fn default_three_u8() -> u8 {
    3
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VeteranRetainConfig {
    pub keep_blue_stats: Vec<u8>,
    pub min_blue_stars: u8,
    pub keep_red_tags: Vec<String>,
    pub min_red_stars: u8,
    #[serde(deserialize_with = "crate::config::required_option")]
    pub min_eval_rank: Option<String>,
    pub protect_favorited: bool,
}

impl VeteranRetainConfig {
    pub fn normalize(&mut self) -> Result<(), &'static str> {
        self.validate()?;
        self.min_eval_rank = self.min_eval_rank.as_deref().map(str::trim)
            .filter(|rank| !rank.is_empty()).map(str::to_owned);
        Ok(())
    }

    pub fn validate(&self) -> Result<(), &'static str> {
        if self.min_blue_stars > 3 || self.min_red_stars > 3 {
            return Err("veteran_retain.min_blue_stars and min_red_stars must be in 0..=3");
        }
        Ok(())
    }
}

impl Default for VeteranRetainConfig {
    fn default() -> Self {
        Self {
            keep_blue_stats: Vec::new(),
            min_blue_stars: default_three_u8(),
            keep_red_tags: Vec::new(),
            min_red_stars: default_three_u8(),
            min_eval_rank: None,
            protect_favorited: true,
        }
    }
}

fn default_run_minutes() -> u16 {
    135
}

fn default_rest_minutes() -> u16 {
    35
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PeriodicBreakConfig {
    pub enabled: bool,
    pub run_minutes: u16,
    pub rest_minutes: u16,
}

impl Default for PeriodicBreakConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            run_minutes: default_run_minutes(),
            rest_minutes: default_rest_minutes(),
        }
    }
}
