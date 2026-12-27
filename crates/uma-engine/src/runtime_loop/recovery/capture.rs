//! Missing pictures have a separate monotonic clock.
use std::time::Instant;

use super::{FREEZE_THRESHOLD_MS, RecoveryMonitor};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CaptureLoss {
    /// A picture came, but not of the game. The emulator is alive.
    Untrusted,
    /// The capture call itself returned an error.
    Failed,
}

#[derive(Default)]
pub(super) struct Outage {
    since: Option<Instant>,
    failing_since: Option<Instant>,
}

impl RecoveryMonitor {
    /// Whether this loss has lasted long enough to act on it. An outage must not
    /// contribute static frames or semantic time to the next healthy interval.
    pub(crate) fn capture_unavailable(&mut self, loss: Option<CaptureLoss>, now: Instant) -> bool {
        let Some(loss) = loss.filter(|_| !self.emulator.covers_outage(now)) else {
            self.outage = Default::default();
            return false;
        };
        if self.outage.since.is_none() {
            self.reset_freeze();
        }
        let since = *self.outage.since.get_or_insert(now);
        let since = match loss {
            CaptureLoss::Untrusted => {
                self.outage.failing_since = None;
                since
            }
            // A game that closed shortly before says nothing about the emulator.
            CaptureLoss::Failed => *self.outage.failing_since.get_or_insert(now),
        };
        now.saturating_duration_since(since).as_millis() >= u128::from(FREEZE_THRESHOLD_MS)
    }
}
