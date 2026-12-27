//! A download may take as long as its counter keeps rising.
use super::RecoveryMonitor;
use crate::watchdog::{DOWNLOAD_STALL_MS, elapsed_ms};

/// The 5 GB of a new game version take about two hours at 6 Mbit/s.
const DOWNLOAD_LIMIT_MS: u64 = 2 * 60 * 60_000;

pub(super) struct Download {
    started_ms: u64,
    since_ms: u64,
    shown: Option<u16>,
}

impl Download {
    pub(super) fn new(now_ms: u64) -> Self {
        Self { started_ms: now_ms, since_ms: now_ms, shown: None }
    }

    /// The dialog of a lost connection ends the load it interrupts. The next
    /// attempt gets the whole time without a rise again.
    pub(super) fn interrupted(&mut self, now_ms: u64, gap_ms: u64) {
        self.started_ms += gap_ms;
        self.since_ms = now_ms;
    }

    pub(super) fn stalled(&self, now_ms: u64) -> bool {
        now_ms.saturating_sub(self.since_ms) >= DOWNLOAD_STALL_MS
            || now_ms.saturating_sub(self.started_ms) >= DOWNLOAD_LIMIT_MS
    }
}

impl RecoveryMonitor {
    /// Only a rise proves movement. A lower number is the next file or a
    /// misread, so the count goes on from there.
    pub(crate) fn note_download_progress(&mut self, shown: u16, now_ms: u64) -> bool {
        let now_ms = elapsed_ms(self.bound_since, now_ms);
        let download = self.download.get_or_insert_with(|| Download::new(now_ms));
        let rose = download.shown.replace(shown).is_some_and(|previous| shown > previous);
        if rose {
            download.since_ms = now_ms;
        }
        rose
    }
}
