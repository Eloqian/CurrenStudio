mod advice;
mod aptitudes;
pub mod breeder_skill_dp;
pub mod breeder_skill_types;
pub mod catalog_ext;
pub mod event_advisor;
mod factor_advisor;
mod factor_names;
pub mod game_catalog;
pub mod game_data;
mod game_catalog_events;
mod catalog_events;
pub use catalog_events::{EventEntry, EventOwner};
mod support_cards;
pub mod objective;
pub mod race_planner;
pub mod rule_eval;
pub mod skill_dp;
pub mod skill_match;
mod skill_preferences;
mod skill_types;
mod breeding_skills;
pub mod uaf_input;
pub mod uaf_decision;
pub mod uaf_search;
pub mod uaf_solver;

pub use catalog_ext::{
    CatalogCard, CatalogRaceCourse,
};
pub use event_advisor::{EventAdvisor, EventDecision, EventQuery, within_one_edit};
pub use factor_advisor::{
    FactorError, FactorKind, FactorPoints, FactorPolicy, FactorRoll, ScoredRoll, compare_rolls, score_roll,
};
pub use factor_names::{CatalogFactor, WhiteFactorCategory, factor_key};
pub use game_catalog::{
    BuffTier, CatalogEvent, CatalogEventChoice, CatalogEventOutcome,
    CatalogSkill, GameCatalog,
};
pub use advice::{DecisionSource, ActionAdvice, DecisionCandidate};
pub use support_cards::{CardDatabase, UafTrainingContext, UafTrainingMember};
pub use objective::{
    ObjectiveSpec, compile_objective, compile_objective_with_races, to_display, to_internal_u32,
};
pub use race_planner::{
    RaceGrade, RaceOffer, RacePlanDecision, RacePlanner,
    RaceTurnContext, resolve_planned_race_turns, scenario_allows_optional_race_0based,
};
pub use rule_eval::{RuleAction, RuleTraining, RuleTurnInput, TrainingRestriction};
pub use breeding_skills::{plan_vision_breeding_skills, SkillShopVisit};
pub use skill_dp::{PurchaseStep, SkillPlanningError, discounted_cost};
pub use skill_types::{ShopSkill, SkillEffect, SkillFit, SkillKind};
pub use skill_match::{
    ScannedSkillOffer, VisionSkillPlan, normalize_skill_name,
};
pub use breeder_skill_dp::{
    BreederContext, BreederError, BreederItemBreakdown, BreederOption, BreederPlan, BreederPriors,
    CareerTier, DedupMode,
};
pub use uaf_input::{
    UAF_NN_V2_CONTRACT_VERSION, UAF_NN_V2_INPUT_DIM, UAF_NN_V2_OUTPUT_DIM, UAF_NN_V2_POLICY_DIM,
    UAF_NN_V2_SCHEMA_VERSION, UAF_NN_V2_VALUE_DIM, UafCardToken, UafFriendState, UafGuest,
    UafNpcObservation, UafTurnInput, UafRaceSchedule, UafTileObservation, encode_uaf_nn_v2, is_uaf_action_legal,
    is_uaf_consultation_legal, legal_action_mask,
};
pub use uaf_decision::{UafCandidate, UafDecision, UafDecisionSource};
pub use uaf_search::{UAF_SEARCH_PENDING, UafSearch, UafSearchMeta, UafSearchReply, UafSearchRequest, refused_training};
pub use uaf_solver::{
    UafContractIo, UafContractSearch, UafOnnxProvider, UafOnnxSolver, UafRewardContract,
    UafSolver, UafSolverError, UafValueNorm,
};
pub use aptitudes::{Aptitude, MissingAptitudePolicy, ObservedAptitudes, ResolvedAptitudes, RunningStrategy};
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrainDecision {
    pub label: String,
    pub source: uma_core::StateSource,
    pub intent: uma_core::ActionIntent,
}
