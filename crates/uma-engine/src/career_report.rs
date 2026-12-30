//! Observed results for the home page. A pending choice can never replace a finished career.
mod luck;
mod passive;
pub(crate) use passive::Passive;
pub(crate) use luck::Luck;
use crate::{FactorChoice, runtime_loop::unix_now_ms, vision_career::VisionCareerTracker};
use crate::runtime_parity::state::RuntimeController;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use uma_core::{ConsumableKind, SceneId, SnapshotIdentity};
use uma_device::mumu_probe_report::sha256_bytes;

/// Only the reason for a missing comparison is retained, never the proposed action.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LuckGap {
    Interrupted,
    ActionUnknown,
    ResultUnread,
    PreviewMissing,
    LinkedTrainings,
    ResultConflict,
    ActionNotEvaluated,
    ObjectiveChanged,
    SkillPoints,
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LuckPoint {
    pub turn: u16,
    /// First forecast of the turn, including confirmed skill spending so far.
    /// Independent of whether the preceding action can be identified.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub projected_score: Option<i32>,
    pub total: i32,
    /// False at the first observation and when a comparison could not be made.
    pub joined: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gap: Option<LuckGap>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LearnedSkill {
    pub id: u32,
    pub cost: Option<u32>,
}

/// Only measurements are saved in the career checkpoint, never the open comparison.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct CareerLog {
    started_ms: Option<u64>,
    first_turn: Option<u16>,
    skills: Vec<LearnedSkill>,
    manual_spent: u32,
    /// Binds a later receipt to this report without retaining a run ID or a replayable order.
    #[serde(skip_serializing_if = "Option::is_none")]
    order_digest: Option<String>,
    pub(crate) luck: Vec<LuckPoint>,
}

impl CareerLog {
    pub(crate) fn start_preparation(&mut self) {
        self.started_ms = Some(unix_now_ms());
    }

    pub(crate) fn start(&mut self, turn: u16) {
        if self.first_turn.is_none() {
            self.started_ms.get_or_insert_with(unix_now_ms);
            self.first_turn = Some(turn);
        }
    }

    pub(crate) fn note_order(&mut self, intent: &uma_core::ActionIntent) {
        if let uma_core::ActionIntent::ConsumableTap { consumable: ConsumableKind::PurchaseSkill, action_key, .. } = intent
            && action_key.starts_with("vision-skill-buy-")
        {
            self.order_digest = Some(sha256_bytes(action_key.as_bytes()));
        }
    }

    pub(crate) fn settle_order(&mut self, key: &str, live: bool, paid: Option<&[LearnedSkill]>) -> bool {
        if !live && self.order_digest.as_ref().is_none_or(|s| *s != sha256_bytes(key.as_bytes())) {
            return false;
        }
        self.order_digest = None;
        if let Some(items) = paid {
            self.skills.extend_from_slice(items);
        }
        true
    }

    fn spent(&self) -> u32 {
        self.skills.iter().filter_map(|s| s.cost).fold(self.manual_spent, u32::saturating_add)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CareerReport {
    pub number: Option<u32>,
    pub trainee_id: Option<u32>,
    pub elapsed_ms: Option<u64>,
    pub first_turn: Option<u16>,
    pub finished_ms: u64,
    pub stats: Option<[u16; 5]>,
    pub skills: Vec<LearnedSkill>,
    pub skill_spent: Option<u32>,
    pub factors: Option<FactorChoice>,
    pub luck: Vec<LuckPoint>,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct CareerView {
    pub luck: Vec<LuckPoint>,
    pub previous: Option<CareerReport>,
    pub today: Option<[i32; 2]>,
    pub scoring: bool,
}

/// Keep one result and the two extrema, scoped to the selected emulator.
#[derive(Debug, Default, Serialize, Deserialize)]
pub(crate) struct Archive {
    #[serde(skip)]
    file: Option<PathBuf>,
    instance: String,
    last: Option<CareerReport>,
    range: Option<[i32; 2]>,
}

fn day(ms: u64) -> u64 {
    (ms / 1000 + 8 * 3600) / 86_400
}

impl Archive {
    pub(crate) fn open(dir: &Path) -> Self {
        let path = dir.join("latest_career.json");
        let mut archive = std::fs::read(&path).ok()
            .and_then(|data| serde_json::from_slice::<Self>(&data).ok()).unwrap_or_default();
        archive.file = Some(path);
        archive
    }

    fn today(&self, instance: &str, now: u64) -> Option<[i32; 2]> {
        (self.instance == instance && day(self.last.as_ref()?.finished_ms) == day(now))
            .then_some(self.range).flatten()
    }

    fn finish(&mut self, instance: &str, report: CareerReport) {
        self.range = self.today(instance, report.finished_ms);
        let points = &report.luck;
        if let Some(point) = points.last()
            && points.first().is_some_and(|p| p.turn == 1)
            && points.iter().any(|p| p.joined)
        {
            let now = point.total;
            let [lo, hi] = self.range.unwrap_or([now, now]);
            self.range = Some([lo.min(now), hi.max(now)]);
        }
        self.instance = instance.to_owned();
        self.last = Some(report);
        if let Some(path) = &self.file
            && let Err(error) = serde_json::to_string(&self).map_err(|e| e.to_string())
                .and_then(|s| uma_device::write_file_atomic(path, &s))
        {
            tracing::warn!("Cannot save career report: {error}");
        }
    }
}

impl RuntimeController {
    pub(crate) fn career_view(&self, instance: &str, scene: SceneId) -> CareerView {
        let archive = &self.parity.archive;
        CareerView {
            luck: self.vision_tracker.log.luck.clone(),
            previous: archive.last.as_ref().filter(|_| archive.instance == instance).cloned(),
            today: archive.today(instance, unix_now_ms()),
            scoring: matches!(scene, SceneId::FactorResult | SceneId::FactorConfirm)
                && self.vision_factor_carousel.current_score(&self.vision_tracker),
        }
    }

    pub(crate) fn finish_report(
        &mut self, identity: &SnapshotIdentity, number: Option<u32>, trainee_id: Option<u32>,
        stats: Option<[u16; 5]>, factors: Option<FactorChoice>,
    ) {
        let log = &self.vision_tracker.log;
        let now = unix_now_ms();
        self.parity.archive.finish(&identity.instance_id, CareerReport {
            number, trainee_id, elapsed_ms: log.started_ms.and_then(|t| now.checked_sub(t)),
            first_turn: log.first_turn, finished_ms: now, stats, skills: log.skills.clone(),
            skill_spent: (log.manual_spent > 0 || !log.skills.is_empty()).then(|| log.spent()),
            factors, luck: log.luck.clone(),
        });
    }
}

impl VisionCareerTracker {
    pub(crate) fn forecast(&mut self, input: &uma_brain::UafTurnInput, hash: &str, decision: &uma_brain::UafDecision) {
        self.luck.observe(&mut self.log, input, hash, decision);
    }

    pub(crate) fn record_receipt(&mut self, kind: ConsumableKind, key: &str, applied: bool) {
        if kind == ConsumableKind::CommitTraining {
            if let Some(played) = crate::runtime_parity::receipts::parse_commit_training_key(key) {
                self.luck.training_receipt(played, applied);
            }
        } else if kind == ConsumableKind::PurchaseSkill
            && let Some((owner, batch)) = crate::vision_skill_shop::skill_payment(key)
        {
            let paid = applied.then_some(batch.as_slice());
            if !self.log.settle_order(key, self.owns_run(owner), paid) {
                self.settle_saved_order(key, paid);
            }
        }
    }
}

#[cfg(test)]
mod tests;
