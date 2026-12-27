//! Public input/output/error types for the breeding skill utility optimizer.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::aptitudes::{MissingAptitudePolicy, ObservedAptitudes};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DedupMode {
    #[default]
    DiminishingCoverage,
    MarginalInspirationProb,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CareerTier {
    Classic,
    #[default]
    Senior,
}

#[derive(Debug, Error, PartialEq)]
pub enum BreederError {
    #[error("failed to read breeder priors: {0}")]
    Io(String),
    #[error("failed to parse breeder priors JSON: {0}")]
    Json(String),
    #[error("invalid breeder input: {0}")]
    Invalid(&'static str),
    #[error("missing visual aptitude(s): {0:?}")]
    MissingVisualAptitude(Vec<&'static str>),
    #[error(
        "minimum racing-strength floor {floor:.3} bashin is infeasible (max achievable within budget: {max_achievable:.3} bashin)"
    )]
    InfeasibleFloor { floor: f64, max_achievable: f64 },
}

#[derive(Clone, Debug)]
pub struct BreederOption {
    pub option_id: String,
    pub family_id: String,
    pub final_skill_id: u32,
    pub group_id: u32,
    pub rarity: u8,
    pub cost: u32,
    pub is_double_circle: bool,
    pub is_inherited_unique: bool,
    pub is_negative: bool,
    /// Optional caller override; when `None`, falls back to oracle-calibrated career bashin.
    pub race_bashin: Option<f64>,
}

#[derive(Clone, Debug)]
pub struct BreederContext {
    pub budget_pt: u32,
    pub eval_rank_tier: String,
    pub base_affinity: f64,
    pub shared_g1_wins: u32,
    pub career_tier: CareerTier,
    /// `1` = turf, `2` = dirt.
    pub surface: u8,
    pub min_bashin_floor: f64,
    pub dedup_mode: DedupMode,
    pub parent_copy_decay: f64,
    pub grandparent_copy_decay: f64,
    pub target_group_weights: HashMap<u32, f64>,
    pub default_factor_weight: f64,
    pub parent_owned_copies: HashMap<u32, u8>,
    pub grandparent_owned_copies: HashMap<u32, u8>,
    pub aptitudes: ObservedAptitudes,
    pub missing_aptitude_policy: MissingAptitudePolicy,
}

impl Default for BreederContext {
    fn default() -> Self {
        Self {
            budget_pt: 0,
            eval_rank_tier: "ug_plus".into(),
            base_affinity: 120.0,
            shared_g1_wins: 0,
            career_tier: CareerTier::Senior,
            surface: 1,
            min_bashin_floor: 0.0,
            dedup_mode: DedupMode::DiminishingCoverage,
            parent_copy_decay: 0.35,
            grandparent_copy_decay: 0.15,
            target_group_weights: HashMap::new(),
            default_factor_weight: 1.0,
            parent_owned_copies: HashMap::new(),
            grandparent_owned_copies: HashMap::new(),
            aptitudes: ObservedAptitudes::default(),
            missing_aptitude_policy: MissingAptitudePolicy::FailClosed,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct BreederItemBreakdown {
    pub option_id: String,
    pub skill_id: u32,
    pub group_id: u32,
    pub tier: &'static str,
    pub cost: u32,
    pub drop_prob: f64,
    pub factor_utility: f64,
    pub utility_per_100pt: f64,
    pub race_bashin: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BreederPlan {
    pub option_ids: Vec<String>,
    pub final_skill_ids: Vec<u32>,
    pub total_cost: u32,
    pub total_breeder_utility: f64,
    pub total_race_bashin: f64,
    pub floor_satisfied: bool,
    pub warnings: Vec<String>,
    pub item_breakdown: Vec<BreederItemBreakdown>,
}
