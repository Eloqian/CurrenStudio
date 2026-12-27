//! Monotonic active-time budgets for daily work, independent of scene animation.

use super::RecoveryMonitor;
use crate::DailyTaskKind;

const SUITE_MS: u64 = 60 * 60_000;
const TASK_MS: u64 = 10 * 60_000;
const NO_PROGRESS_MS: u64 = 240_000;

pub(super) struct Deadlines {
    started: u64,
    task: Option<DailyTaskKind>,
    task_started: u64,
    progress_seq: u64,
    last_progress: u64,
}

impl RecoveryMonitor {
    pub(crate) fn start_daily(&mut self) {
        self.daily = None;
    }

    /// Only a verified task successor, reconciled receipt or increased list
    /// coverage may advance progress_seq. Exclude paused/rest time from active_ms.
    pub(crate) fn daily_stall(
        &mut self,
        active_ms: u64,
        task: Option<DailyTaskKind>,
        progress_seq: u64,
    ) -> Option<&'static str> {
        let d = self.daily.get_or_insert(Deadlines {
            started: active_ms,
            task,
            task_started: active_ms,
            progress_seq,
            last_progress: active_ms,
        });
        if d.task != task {
            d.task = task;
            d.task_started = active_ms;
            d.progress_seq = progress_seq;
            d.last_progress = active_ms;
        } else if progress_seq > d.progress_seq {
            d.progress_seq = progress_seq;
            d.last_progress = active_ms;
        }
        if active_ms.saturating_sub(d.started) >= SUITE_MS {
            Some("daily suite deadline reached")
        } else if active_ms.saturating_sub(d.task_started) >= TASK_MS {
            Some("daily task deadline reached")
        } else if active_ms.saturating_sub(d.last_progress) >= NO_PROGRESS_MS {
            Some("daily task made no verified progress")
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DailyTaskKind::{DailyRaces, TeamTrials};
    use uma_core::SceneId;

    #[test]
    fn daily_deadlines_survive_navigation() {
        let mut monitor = RecoveryMonitor::default();
        for n in 0..24 {
            let now = n * 10_000;
            let scene = [SceneId::Home, SceneId::DailyMenu, SceneId::SystemModal][n as usize % 3];
            monitor.note_tap(scene, 1, 2, now);
            assert_eq!(monitor.daily_stall(now, Some(TeamTrials), 0), None);
        }
        monitor.reset_freeze();
        assert_eq!(
            monitor.daily_stall(240_000, Some(TeamTrials), 0),
            Some("daily task made no verified progress")
        );
        monitor.start_daily();
        for n in 0..6 {
            assert_eq!(monitor.daily_stall(n * 100_000, Some(TeamTrials), n), None);
        }
        assert_eq!(
            monitor.daily_stall(TASK_MS, Some(TeamTrials), 6),
            Some("daily task deadline reached")
        );
        assert_eq!(
            monitor.daily_stall(SUITE_MS, Some(DailyRaces), 0),
            Some("daily suite deadline reached")
        );
    }
}
