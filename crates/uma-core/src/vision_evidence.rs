//! Pure observations and provenance shared by vision, planning and diagnostics.

use serde::{Deserialize, Serialize};

use crate::{RunId, SourceEpoch};

/// The planner's zero-based scale. An unobserved grade is None, never G.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum AptitudeGrade {
    G = 0,
    F = 1,
    E = 2,
    D = 3,
    C = 4,
    B = 5,
    A = 6,
    S = 7,
}

impl AptitudeGrade {
    pub const fn as_u8(self) -> u8 {
        self as u8
    }

    pub fn from_u8(raw: u8) -> Option<Self> {
        use AptitudeGrade::*;
        [G, F, E, D, C, B, A, S].get(usize::from(raw)).copied()
    }
}

/// Optional canonical grades (G=0 through S=7) in status panel order.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ObservedFullAptitudes {
    /// Turf, dirt.
    pub surface: [Option<u8>; 2],
    /// Sprint, mile, medium, long.
    pub distance: [Option<u8>; 4],
    /// Front (also Runaway), pace, late, end.
    pub strategy: [Option<u8>; 4],
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AptitudeProvenance {
    VisualStatusPanel,
    VisualPrepConfirm,
    ExplicitOverride,
    #[default]
    Unobserved,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AptitudeRevision {
    pub run_id: RunId,
    pub epoch: SourceEpoch,
    pub turn: u16,
    pub revision: u64,
    pub provenance: AptitudeProvenance,
    pub grades: ObservedFullAptitudes,
    pub stale: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WarhorseSkillProvenance {
    pub planner: String,
    pub aptitude_provenance: AptitudeProvenance,
    pub used_mlp: bool,
    pub candidate_count: usize,
    pub table_score: Option<f32>,
    pub mlp_score: Option<f32>,
    pub blended_score: Option<f32>,
    pub degradation_reason: Option<String>,
}
