use serde::{Deserialize, Serialize};

use crate::config_parity::DailyRaceKind;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RpRecoveryPolicy {
    #[default]
    Wait,
    DrinkOnly,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DailyTaskConfig {
    pub team_trials: bool,
    pub daily_races: bool,
    pub legend_race: bool,
    pub club_shoes: bool,
    pub limited_shop: bool,
    pub rp_recovery: RpRecoveryPolicy,
    pub shop_whitelist: Vec<String>,
    pub team_trials_opponent: u8,
    pub team_trials_rp_budget: u16,
    pub daily_race_kind: DailyRaceKind,
    /// None selects the highest verified eligible daily race difficulty.
    #[serde(deserialize_with = "crate::config::required_option")]
    pub difficulty: Option<u8>,
    /// Maximum tickets per daily race entry.
    pub batch: u8,
    pub legend_race_slot: u8,
    pub limited_legend_race: bool,
    pub club_request_shoes: bool,
    pub club_donate_shoe_types: Vec<u8>,
    pub free_gacha: bool,
    #[serde(deserialize_with = "crate::config::required_option")]
    pub club_request_shoe_type: Option<u8>,
    pub claim_presents: bool,
    pub claim_missions: bool,
}

impl DailyTaskConfig {
    /// Older versions saved choices the CN client has no page for, and the two claims apart.
    /// They load as what the tasks can do.
    pub fn drop_unsupported(&mut self) {
        // No known page offers the drink, so a budget would hold up the suite.
        self.rp_recovery = RpRecoveryPolicy::Wait;
        self.team_trials_rp_budget = 0;
        self.limited_legend_race = false;
        self.limited_shop = false;
        // One entry can take every ticket. Older versions saved one ticket for each entry.
        if self.batch == 1 {
            self.batch = Self::default().batch;
        }
        let claim = self.claim_presents || self.claim_missions;
        self.claim_presents = claim;
        self.claim_missions = claim;
    }
}

impl Default for DailyTaskConfig {
    fn default() -> Self {
        Self {
            team_trials: false,
            daily_races: false,
            legend_race: false,
            club_shoes: false,
            limited_shop: false,
            rp_recovery: RpRecoveryPolicy::Wait,
            shop_whitelist: Vec::new(),
            team_trials_opponent: 1,
            team_trials_rp_budget: 0,
            daily_race_kind: DailyRaceKind::Money,
            difficulty: None,
            batch: 10,
            legend_race_slot: 1,
            limited_legend_race: false,
            club_request_shoes: false,
            club_donate_shoe_types: Vec::new(),
            free_gacha: false,
            club_request_shoe_type: None,
            claim_presents: false,
            claim_missions: false,
        }
    }
}
