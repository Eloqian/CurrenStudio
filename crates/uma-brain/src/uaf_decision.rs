//! What the network or the search chose for a turn, and with which numbers.

use serde::{Deserialize, Serialize};
use uma_core::UafAction;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum UafDecisionSource {
    OnnxModel {
        provider: String,
        track: String,
        contract_version: String,
        schema_version: String,
    },
    /// The separate search program, which plays the coming turns out.
    Search {
        revision: String,
        rollouts: u32,
    },
}

impl UafDecisionSource {
    pub fn engine_label(&self) -> String {
        match self {
            Self::OnnxModel { provider, track, .. } => format!("uaf_onnx_{provider}_{track}"),
            Self::Search { revision, .. } => format!("uaf_search_{revision}"),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct UafCandidate {
    pub action: UafAction,
    pub policy_prob: f32,
    pub score: f64,
    /// Points the search puts it behind its own choice. None for what it never played out.
    pub behind: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct UafDecision {
    pub forecast: Option<crate::uaf_search::UafForecast>,
    pub source: UafDecisionSource,
    pub action: UafAction,
    pub value_mean: f64,
    pub value_stdev: f64,
    pub value: f64,
    pub top_candidates: Vec<UafCandidate>,
    pub elapsed_ms: f64,
}
