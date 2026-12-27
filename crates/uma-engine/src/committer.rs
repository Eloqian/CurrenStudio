//! Single authoritative state committer per device session.

use std::sync::{OnceLock, atomic::{AtomicBool, AtomicU64, Ordering}};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use thiserror::Error;
use uma_core::{
    CommitSeq, InputLease, InstanceId, RunId, ScenarioKind, SceneId, SnapshotIdentity, SourceEpoch,
    StateSource,
};

#[derive(Debug, Error, PartialEq, Eq)]
pub enum CommitError {
    #[error("stale source epoch: proposal has {proposal}, active is {active}")]
    StaleEpoch { proposal: u64, active: u64 },
    #[error("proposal source {proposal:?} does not match active source {active:?}")]
    SourceMismatch {
        proposal: StateSource,
        active: StateSource,
    },
    #[error("run identity missing in committed proposal")]
    MissingRunId,
    #[error("decision no longer matches the current fresh snapshot")]
    StaleSnapshot,
}

/// Per-field observation validity for pure-vision snapshots.
/// Unobserved scalars remain placeholders (`0`/`false`); `mood == 0` and `turn == 0` sit outside valid ranges.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct VisionObservationValidity {
    pub five_status: [bool; 5],
    pub vital: bool,
    pub mood: bool,
    pub turn: bool,
    pub skill_pt: bool,
    pub illness: bool,
}

impl VisionObservationValidity {
    pub const ALL: Self = Self {
        five_status: [true; 5],
        vital: true,
        mood: true,
        turn: true,
        skill_pt: true,
        illness: true,
    };

    pub fn is_complete(self) -> bool {
        self.five_status.iter().all(|&ok| ok)
            && self.vital
            && self.mood
            && self.turn
            && self.skill_pt
            && self.illness
    }

    pub(crate) fn to_bits(self) -> u16 {
        let s = self
            .five_status
            .into_iter()
            .enumerate()
            .fold(0u16, |b, (i, ok)| b | (u16::from(ok) << i));
        s | (u16::from(self.vital) << 5)
            | (u16::from(self.mood) << 6)
            | (u16::from(self.turn) << 7)
            | (u16::from(self.skill_pt) << 8)
            | (u16::from(self.illness) << 9)
    }

    pub(crate) fn from_bits(b: u16) -> Self {
        Self {
            five_status: std::array::from_fn(|i| (b & (1 << i)) != 0),
            vital: (b & (1 << 5)) != 0,
            mood: (b & (1 << 6)) != 0,
            turn: (b & (1 << 7)) != 0,
            skill_pt: (b & (1 << 8)) != 0,
            illness: (b & (1 << 9)) != 0,
        }
    }

    pub(crate) fn format_phase(self, scene: SceneId) -> String {
        format!("{scene:?}|obs={:03x}", self.to_bits())
    }

    pub(crate) fn parse_phase(phase: &str) -> Option<Self> {
        let (_, hex) = phase.rsplit_once("|obs=")?;
        u16::from_str_radix(hex, 16)
            .ok()
            .filter(|&b| b <= 0x3ff)
            .map(Self::from_bits)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StateProposal {
    pub run_id: RunId,
    pub source: StateSource,
    pub source_epoch: SourceEpoch,
    pub scenario: ScenarioKind,
    pub scene: SceneId,
    pub turn: u16,
    pub max_turn: u16,
    #[serde(default)]
    pub input_rev: u64,
    pub vital: u16,
    pub mood: u8,
    pub skill_pt: u32,
    pub five_status: [u16; 5],
    pub has_illness: bool,
    pub conversion_phase: String,
    pub conversion_ready: bool,
    #[serde(default)]
    pub validity: Option<VisionObservationValidity>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommittedSnapshot {
    pub identity: SnapshotIdentity,
    pub source: StateSource,
    pub input_lease: InputLease,
    pub scenario: ScenarioKind,
    pub scene: SceneId,
    pub turn: u16,
    pub max_turn: u16,
    #[serde(default)]
    pub input_rev: u64,
    pub vital: u16,
    pub mood: u8,
    pub skill_pt: u32,
    pub five_status: [u16; 5],
    pub has_illness: bool,
    pub conversion_phase: String,
    pub conversion_ready: bool,
    pub fresh: bool,
    #[serde(default)]
    pub validity: Option<VisionObservationValidity>,
}

impl CommittedSnapshot {
    pub fn observed_validity(&self) -> Option<VisionObservationValidity> {
        if self.source != StateSource::Vision {
            return None;
        }
        self.validity
            .or_else(|| VisionObservationValidity::parse_phase(&self.conversion_phase))
    }

    pub fn valid_turn(&self) -> Option<u16> {
        (self.observed_validity().is_some_and(|v| v.turn)
            && (1..=self.max_turn).contains(&self.turn))
        .then_some(self.turn)
    }

    pub fn valid_vital(&self) -> Option<u16> {
        self.observed_validity()
            .is_some_and(|v| v.vital)
            .then_some(self.vital)
    }

    pub fn valid_mood(&self) -> Option<u8> {
        (self.observed_validity().is_some_and(|v| v.mood) && (1..=5).contains(&self.mood))
            .then_some(self.mood)
    }

    pub fn valid_skill_pt(&self) -> Option<u32> {
        self.observed_validity()
            .is_some_and(|v| v.skill_pt)
            .then_some(self.skill_pt)
    }

    pub fn valid_five_status(&self) -> Option<[u16; 5]> {
        self.observed_validity()
            .is_some_and(|v| v.five_status.iter().all(|&ok| ok))
            .then_some(self.five_status)
    }

    pub fn valid_illness(&self) -> Option<bool> {
        self.observed_validity()
            .is_some_and(|v| v.illness)
            .then_some(self.has_illness)
    }
}

/// Shared by every tracker and journal in this process, including device reattachments.
pub(crate) fn boot_nonce() -> &'static str {
    static BOOT: OnceLock<String> = OnceLock::new();
    BOOT.get_or_init(|| {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH)
            .expect("system time before Unix epoch").as_nanos();
        format!("{nanos:x}-{:x}", std::process::id())
    })
}

pub(crate) fn new_vision_run_id(epoch: SourceEpoch) -> RunId {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    format!("vision-run-{}-{}-{n}", boot_nonce(), epoch.0)
}

/// Scalar fields actually observed on the current frame.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct ObservedVitals {
    pub stats: [Option<u16>; 5],
    pub vitality: Option<u8>,
    pub mood: Option<u8>,
    pub illness: Option<bool>,
}

#[derive(Debug)]
pub struct StateCommitter {
    instance_id: InstanceId,
    active_source: StateSource,
    source_epoch: SourceEpoch,
    commit_seq: CommitSeq,
    input_lease: InputLease,
    latest: Option<CommittedSnapshot>,
    pub(crate) observed_vitals: ObservedVitals,
    pub(crate) cancel_input: AtomicBool,
}

impl StateCommitter {
    pub fn new(instance_id: impl Into<InstanceId>, initial_source: StateSource) -> Self {
        Self {
            instance_id: instance_id.into(),
            active_source: initial_source,
            source_epoch: SourceEpoch(1),
            commit_seq: CommitSeq(0),
            input_lease: InputLease::Auto,
            latest: None,
            observed_vitals: ObservedVitals::default(),
            cancel_input: AtomicBool::new(false),
        }
    }

    pub fn instance_id(&self) -> &str {
        &self.instance_id
    }

    pub fn current_epoch(&self) -> SourceEpoch {
        self.source_epoch
    }

    pub fn active_source(&self) -> StateSource {
        self.active_source
    }

    pub fn input_lease(&self) -> InputLease {
        self.input_lease
    }

    /// Switching between Auto and HUD only hands over input control; state epoch and snapshot stay intact.
    pub fn switch_input_lease(&mut self, lease: InputLease) {
        self.input_lease = lease;
        if let Some(snap) = &mut self.latest {
            snap.input_lease = lease;
        }
    }

    /// An operator decision invalidates every pre-review preview and receipt.
    pub(crate) fn require_fresh_observation(&mut self) {
        if let Some(snapshot) = &mut self.latest {
            snapshot.fresh = false;
        }
    }

    /// Switching the state provider invalidates old epochs and waits for fresh confirmation.
    pub fn switch_source(&mut self, new_source: StateSource) -> SourceEpoch {
        if new_source != self.active_source {
            self.active_source = new_source;
            self.source_epoch = SourceEpoch(self.source_epoch.0 + 1);
            if let Some(snap) = &mut self.latest {
                snap.fresh = false;
            }
        }
        self.source_epoch
    }

    /// Rebinding to another emulator instance invalidates prior snapshots and updates instance identity.
    pub fn reset_instance(&mut self, instance_id: impl Into<InstanceId>) -> SourceEpoch {
        self.instance_id = instance_id.into();
        self.source_epoch = SourceEpoch(self.source_epoch.0 + 1);
        if let Some(snap) = &mut self.latest {
            snap.fresh = false;
        }
        self.source_epoch
    }

    pub fn commit(&mut self, proposal: StateProposal) -> Result<CommittedSnapshot, CommitError> {
        if proposal.source_epoch != self.source_epoch {
            return Err(CommitError::StaleEpoch {
                proposal: proposal.source_epoch.0,
                active: self.source_epoch.0,
            });
        }
        if proposal.source != self.active_source {
            return Err(CommitError::SourceMismatch {
                proposal: proposal.source,
                active: self.active_source,
            });
        }
        if proposal.run_id.trim().is_empty() {
            return Err(CommitError::MissingRunId);
        }

        self.commit_seq = CommitSeq(self.commit_seq.0 + 1);
        let committed = CommittedSnapshot {
            identity: SnapshotIdentity {
                instance_id: self.instance_id.clone(),
                run_id: proposal.run_id,
                source_epoch: self.source_epoch,
                commit_seq: self.commit_seq,
            },
            source: proposal.source,
            input_lease: self.input_lease,
            scenario: proposal.scenario,
            scene: proposal.scene,
            turn: proposal.turn,
            max_turn: proposal.max_turn,
            input_rev: proposal.input_rev,
            vital: proposal.vital,
            mood: proposal.mood,
            skill_pt: proposal.skill_pt,
            five_status: proposal.five_status,
            has_illness: proposal.has_illness,
            conversion_phase: proposal.conversion_phase,
            conversion_ready: proposal.conversion_ready,
            fresh: true,
            validity: proposal.validity,
        };
        self.observed_vitals = ObservedVitals::default();
        self.latest = Some(committed.clone());
        Ok(committed)
    }

    pub fn latest(&self) -> Option<&CommittedSnapshot> {
        self.latest.as_ref()
    }

    pub fn current(&self, id: &SnapshotIdentity) -> Result<&CommittedSnapshot, CommitError> {
        self.latest()
            .filter(|s| s.fresh && &s.identity == id)
            .ok_or(CommitError::StaleSnapshot)
    }
}

impl crate::EngineService {
    /// Publish a cold vision observation through the single authoritative committer.
    pub fn commit_vision(
        &self,
        mut proposal: StateProposal,
    ) -> Result<CommittedSnapshot, CommitError> {
        let _step = self.frame_step.lock().expect("frame step poisoned");
        proposal.source = StateSource::Vision;
        let game = self
            .committer
            .write()
            .expect("committer rwlock poisoned")
            .commit(proposal)?;
        self.notify_state_change();
        Ok(game)
    }
}

#[cfg(test)]
#[path = "committer_tests.rs"]
mod tests;
