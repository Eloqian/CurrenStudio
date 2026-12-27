//! Normalized skill purchases and errors shared by shop observation and planning.
use std::collections::BTreeSet;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use crate::skill_preferences::PurchaseTraits;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PurchaseStep {
    pub skill_id: u32,
    pub cost: u32,
}

#[derive(Clone, Debug)]
pub(crate) struct SkillOption {
    pub traits: PurchaseTraits,
    pub option_id: String,
    pub family_id: String,
    pub final_skill_id: u32,
    pub purchase_path: Vec<PurchaseStep>,
    pub cost: u32,
    pub replaces_skill_ids: BTreeSet<u32>,
}

#[derive(Debug)]
pub(crate) struct SkillSnapshot {
    pub(crate) skill_pt: u32,
    pub(crate) options: Vec<SkillOption>,
}

#[derive(Debug, PartialEq, Error)]
pub enum SkillPlanningError {
    #[error("skill points below configured minimum")]
    BelowMinimum,
    #[error("invalid skill snapshot or selection: {0}")]
    Invalid(&'static str),
    #[error("missing visual aptitude(s): {0:?}")]
    MissingVisualAptitude(Vec<&'static str>),
    #[error(
        "minimum racing-strength floor {floor:.3} infeasible (max achievable: {max_achievable:.3})"
    )]
    InfeasibleFloor { floor: f64, max_achievable: f64 },
    #[error("skill model error: {0}")]
    Model(String),
}

pub fn discounted_cost(base_cost: u32, hint_pct: u8) -> Result<u32, SkillPlanningError> {
    let pct = 100u8
        .checked_sub(hint_pct)
        .ok_or(SkillPlanningError::Invalid("hint_pct"))?;
    Ok((u64::from(base_cost) * u64::from(pct) / 100) as u32)
}
