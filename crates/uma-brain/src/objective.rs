//! Compile training targets, weights and the race calendar used by UAF inference.

use serde::{Deserialize, Serialize};
use uma_core::TrainingRulesConfig;

pub fn to_display(internal: u16) -> f64 {
    f64::from(internal.min(1200)) + 0.5 * f64::from(internal.saturating_sub(1200))
}

pub fn to_internal_u32(disp: u16) -> u32 {
    u32::from(disp) + u32::from(disp.saturating_sub(1200))
}

/// Internal points of a printed gain. From 1200 on, each printed point counts twice.
pub(crate) fn gain_to_internal(stat_disp: u16, gain: i32) -> i32 {
    let internal = |disp: i32| disp + (disp - 1200).max(0);
    let stat = i32::from(stat_disp);
    internal(stat + gain) - internal(stat)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ObjectiveSpec {
    pub objective_hash: String,
    pub stat_weights: [f64; 5],
    pub requested_targets_disp: [u16; 5],
    pub terminal_priorities: [f64; 5],
    pub deficit_penalty_weight: f64,
    pub overflow_discount: f64,
    pub skill_pt_weight_scale: f64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub planned_race_turns: Vec<u16>,
}

/// FNV-1a over obj_v1, byte mode/preset IDs (0 = no preset), resolved
/// tuning, a u32 stage count, ordered stage contents and u16 milliweights.
/// All multibyte integers are little endian. Labels are UI metadata.
fn canonical_objective_hash(
    cfg: &TrainingRulesConfig,
    skill_pct: u16,
    weights: [f64; 5],
    planned_race_turns: &[u16],
) -> String {
    let mut hash = 0xcbf29ce484222325u64;
    let mut write = |bytes: &[u8]| {
        for &byte in bytes {
            hash = (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3);
        }
    };
    write(b"obj_v1");
    write(&[
        2, // Embedded breeder contract discriminator.
        0, // No training preset.
    ]);
    write(&skill_pct.to_le_bytes());
    write(&cfg.deficit_penalty_x10.to_le_bytes());
    write(&[cfg.overflow_discount_pct]);
    write(&0_u16.to_le_bytes());
    write(&(cfg.groups.len() as u32).to_le_bytes());
    for group in &cfg.groups {
        for target in group.targets {
            write(&target.to_le_bytes());
        }
        write(&group.priorities);
    }
    for weight in weights {
        write(&((weight * 1000.0).round() as u16).to_le_bytes());
    }
    if !planned_race_turns.is_empty() {
        write(b"races_v1");
        write(&(planned_race_turns.len() as u32).to_le_bytes());
        for &turn in planned_race_turns {
            write(&turn.to_le_bytes());
        }
    }
    format!("{hash:016x}")
}

pub fn compile_objective(cfg: &TrainingRulesConfig) -> ObjectiveSpec {
    compile_objective_with_races(cfg, &[])
}

pub fn compile_objective_with_races(
    cfg: &TrainingRulesConfig,
    planned_race_turns: &[u16],
) -> ObjectiveSpec {
    let cfg = cfg.sanitized();
    let mut normalized_turns: Vec<u16> = planned_race_turns
        .iter()
        .copied()
        .filter(|&t| t < 78)
        .collect();
    normalized_turns.sort_unstable();
    normalized_turns.dedup();
    let weights = [1.0; 5];
    let skill_pct = cfg.skill_pt_scale_pct.unwrap_or(135);
    let mut targets = [0; 5];
    let mut priorities = [0; 5];
    for group in &cfg.groups {
        for i in 0..5 {
            if group.targets[i] > targets[i] {
                targets[i] = group.targets[i];
                priorities[i] = group.priorities[i];
            }
        }
    }
    // Normalize the owning priorities against the mean over requested dimensions.
    let sum: u16 = priorities.iter().copied().map(u16::from).sum();
    let count = targets.iter().filter(|&&t| t > 0).count();
    let terminal_priorities = std::array::from_fn(|i| {
        if targets[i] == 0 || sum == 0 {
            1.0
        } else {
            (f64::from(priorities[i]) * count as f64 / f64::from(sum)).clamp(0.5, 2.0)
        }
    });
    ObjectiveSpec {
        objective_hash: canonical_objective_hash(&cfg, skill_pct, weights, &normalized_turns),
        stat_weights: weights,
        requested_targets_disp: targets,
        terminal_priorities,
        deficit_penalty_weight: f64::from(cfg.deficit_penalty_x10) / 10.0,
        overflow_discount: f64::from(cfg.overflow_discount_pct) / 100.0,
        skill_pt_weight_scale: f64::from(skill_pct) / 100.0,
        planned_race_turns: normalized_turns,
    }
}
