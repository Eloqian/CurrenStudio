//! Report-only Watchdog (P0-5): observes stall durations and emits StallReport without touching any device.

use std::time::Instant;

use serde::{Deserialize, Serialize};
use uma_core::{ActionIntent, SceneId};

pub(crate) const DOWNLOAD_STALL_MS: u64 = 90_000;

/// Live work uses a monotonic clock. Simulations supply elapsed time directly.
pub(crate) fn elapsed_ms(origin: Option<Instant>, injected_ms: u64) -> u64 {
    origin.map_or(injected_ms, |t| t.elapsed().as_millis() as u64)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StallLevel {
    Healthy,
    Minor,
    Major,
    Critical,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StallReport {
    pub level: StallLevel,
    pub elapsed_ms: u64,
    pub scene: SceneId,
    pub reason: String,
}

impl StallReport {
    /// Used only in the router's critical inactivity branch, after terminal safety decisions.
    pub(crate) fn critical_intent(&self, auto_relaunch_game: bool) -> ActionIntent {
        if auto_relaunch_game
            && !matches!(self.scene, SceneId::SystemModal | SceneId::ConnectionError | SceneId::DownloadPrompt)
        {
            ActionIntent::Wait { ms: 0, reason: "await freeze recovery".into() }
        } else {
            ActionIntent::Stop { reason: self.reason.clone() }
        }
    }
}

#[derive(Debug, Clone)]
pub struct Watchdog {
    minor_ms: u64,
    major_ms: u64,
    critical_ms: u64,
    last_progress_ms: Option<u64>,
    download_since_ms: Option<u64>,
}

impl Watchdog {
    pub fn new(minor_ms: u64, major_ms: u64, critical_ms: u64, initial_ms: u64) -> Self {
        Self {
            minor_ms,
            major_ms,
            critical_ms,
            last_progress_ms: Some(initial_ms),
            download_since_ms: None,
        }
    }

    pub fn record_progress(&mut self, now_ms: u64) {
        self.last_progress_ms = Some(now_ms);
    }

    /// No picture was actionable while the game or emulator was restarting.
    pub(crate) fn await_first_frame(&mut self) {
        self.last_progress_ms = None;
        self.download_since_ms = None;
    }

    /// Time in which the page could not move.
    pub(crate) fn skip(&mut self, ms: u64) {
        if let Some(last) = &mut self.last_progress_ms { *last += ms; }
    }

    /// Run before rejecting a held intent for inactivity. Reaching the target starts
    /// a fresh decision interval. Cancellation and independent pixel checks still run.
    pub(crate) fn evaluate_held(
        &mut self, now_ms: u64, scene: SceneId, downloading: bool, intent: &ActionIntent,
    ) -> StallReport {
        let Some(reason) = crate::scenarios::declared_wait(intent).filter(|_| !downloading) else {
            return self.evaluate(now_ms, scene, downloading);
        };
        self.record_progress(now_ms);
        self.download_since_ms = None;
        StallReport { level: StallLevel::Healthy, elapsed_ms: 0, scene, reason: reason.to_owned() }
    }

    /// Evaluates stall severity purely as data; never injects clicks or skips scenes.
    pub fn evaluate(&mut self, now_ms: u64, scene: SceneId, downloading: bool) -> StallReport {
        let last = *self.last_progress_ms.get_or_insert(now_ms);
        if downloading {
            let since = *self.download_since_ms.get_or_insert(now_ms);
            let elapsed_ms = now_ms.saturating_sub(since.max(last));
            let stalled = elapsed_ms >= DOWNLOAD_STALL_MS;
            return StallReport {
                level: if stalled { StallLevel::Critical } else { StallLevel::Healthy },
                elapsed_ms,
                scene,
                reason: if stalled { "download_progress_stalled" } else { "download_active" }.into(),
            };
        }
        self.download_since_ms = None;
        let elapsed_ms = now_ms.saturating_sub(last);
        let level = if elapsed_ms >= self.critical_ms {
            StallLevel::Critical
        } else if elapsed_ms >= self.major_ms {
            StallLevel::Major
        } else if elapsed_ms >= self.minor_ms {
            StallLevel::Minor
        } else {
            StallLevel::Healthy
        };
        let reason = match level {
            StallLevel::Healthy => "progressing".to_string(),
            StallLevel::Minor => "short_stall_observed".to_string(),
            StallLevel::Major => "extended_stall_requires_state_machine_recovery".to_string(),
            StallLevel::Critical => "critical_stall_requires_restart_or_pause".to_string(),
        };
        StallReport {
            level,
            elapsed_ms,
            scene,
            reason,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escalates_stall_levels_and_suppresses_during_download() {
        let mut wd = Watchdog::new(2_000, 10_000, 30_000, 1_000);
        assert_eq!(wd.evaluate(2_500, SceneId::CultivationLobby, false).level, StallLevel::Healthy);
        assert_eq!(wd.evaluate(3_500, SceneId::Unknown, false).level, StallLevel::Minor);
        assert_eq!(wd.evaluate(12_000, SceneId::Unknown, false).level, StallLevel::Major);
        assert_eq!(wd.evaluate(35_000, SceneId::Unknown, false).level, StallLevel::Critical);
        assert_eq!(wd.evaluate(35_000, SceneId::Unknown, true).level, StallLevel::Healthy);
        wd.record_progress(35_500);
        assert_eq!(wd.evaluate(36_000, SceneId::Training, false).level, StallLevel::Healthy);
    }

    #[test]
    fn download_needs_verified_progress() {
        let mut wd = Watchdog::new(5_000, 20_000, 60_000, 0);
        assert_eq!(wd.evaluate(1_000, SceneId::Unknown, true).level, StallLevel::Healthy);
        wd.record_progress(80_000);
        assert_eq!(wd.evaluate(169_999, SceneId::Unknown, true).level, StallLevel::Healthy);
        assert_eq!(wd.evaluate(170_000, SceneId::Unknown, true).level, StallLevel::Critical);
    }

    #[test]
    fn only_a_declared_wait_is_no_stall() {
        let mut wd = Watchdog::new(5_000, 20_000, 60_000, 0);
        let wait = |reason: &str| ActionIntent::Wait { ms: 0, reason: reason.into() };
        let (scene, declared) = (SceneId::PrepConfirm, crate::scenarios::WAIT_NATURAL_TP_REASON);
        for intent in [wait("await observed control"), ActionIntent::Stop { reason: declared.into() }] {
            assert_eq!(wd.evaluate_held(61_000, scene, false, &intent).level, StallLevel::Critical);
        }
        let stall = wd.evaluate_held(61_000, scene, false, &wait(declared));
        assert_eq!((stall.level, &*stall.reason), (StallLevel::Healthy, declared));
        assert_eq!(wd.evaluate(61_001, scene, false).level, StallLevel::Healthy);
    }

    #[test]
    fn critical_defers_only_to_configured_recovery() {
        let mut wd = Watchdog::new(5_000, 20_000, 60_000, 0);
        let stall = wd.evaluate(60_000, SceneId::Training, false);
        assert_eq!(stall.level, StallLevel::Critical);
        assert!(matches!(stall.critical_intent(true), ActionIntent::Wait { .. }));
        assert!(matches!(stall.critical_intent(false), ActionIntent::Stop { .. }));
        let modal = wd.evaluate(60_001, SceneId::SystemModal, false);
        assert!(matches!(modal.critical_intent(true), ActionIntent::Stop { .. }));
    }
}

#[test]
fn a_restart_starts_the_next_interval_on_the_first_evaluation() {
    let mut timer = Watchdog::new(10, 20, 60, 0);
    let page = SceneId::CultivationLobby;
    assert_eq!(timer.evaluate(60, page, false).level, StallLevel::Critical);
    timer.await_first_frame();
    timer.skip(80);
    assert_eq!(timer.evaluate(200_000, page, false).elapsed_ms, 0);
    assert_eq!(timer.evaluate(200_060, page, false).level, StallLevel::Critical);
}
