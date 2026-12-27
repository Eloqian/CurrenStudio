//! The last step of a recovery. A game that never gets past its start is not helped by another
//! start of the game, but by a restart of the emulator it runs in.

use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use uma_core::SceneId;

use super::RecoveryMonitor;

/// For one start of the script, however many careers it plays.
const MAX_RESTARTS: u8 = 3;
/// Every step has its own limit. Only a call that hangs in the emulator's library takes longer.
const HUNG_AFTER: Duration = Duration::from_secs(10 * 60);

#[derive(Default)]
pub(super) struct Emulator {
    /// The connected device can restart its emulator.
    available: bool,
    /// Restarts of the game since it last showed a known page.
    blank_starts: u8,
    /// Already restarted in this stall.
    tried: bool,
    restarts: u8,
    /// Lives as long as the restart in progress is wanted.
    running: Option<(Arc<()>, Instant)>,
}

/// Held by the thread that restarts the emulator.
pub(crate) struct RestartTicket(Weak<()>);

impl RestartTicket {
    pub(crate) fn wanted(&self) -> bool {
        self.0.strong_count() > 0
    }
}

impl Emulator {
    fn may_restart(&self) -> bool {
        self.available && !self.tried && self.restarts < MAX_RESTARTS
    }

    pub(super) fn note_relaunched(&mut self, sent: bool) {
        self.blank_starts = self.blank_starts.saturating_add(sent.into());
    }

    /// The logos show before the game has started anything, so they prove nothing.
    pub(super) fn note_page(&mut self, scene: SceneId, downloading: bool) {
        if downloading || !matches!(scene, SceneId::Unknown | SceneId::StartupLogo) {
            self.blank_starts = 0;
        }
    }

    /// A new turn or a reached main page ends the stall.
    pub(super) fn note_recovered(&mut self) {
        self.tried = false;
    }

    /// Missing pictures belong to the restart and its own limits.
    pub(super) fn covers_outage(&self, now: Instant) -> bool {
        self.running.as_ref().is_some_and(|(_, since)| now.saturating_duration_since(*since) < HUNG_AFTER)
    }
}

impl RecoveryMonitor {
    pub(crate) fn bind_emulator(&mut self, available: bool) {
        self.emulator.available = available;
    }

    /// `refused` when the game may not be restarted again for this stall.
    pub(crate) fn emulator_due(&self, refused: bool) -> bool {
        self.emulator.blank_starts >= if refused { 1 } else { 2 } && self.emulator.may_restart()
    }

    /// Without any picture no start of the game can be tried or counted first.
    pub(crate) fn lost_emulator_due(&self) -> bool {
        self.emulator.may_restart()
    }

    /// The game is closed afterwards and gets opened like any closed game.
    pub(crate) fn begin_emulator_restart(&mut self) -> RestartTicket {
        self.reset_freeze();
        self.consecutive_relaunches = 0;
        let running = Arc::new(());
        let ticket = RestartTicket(Arc::downgrade(&running));
        self.emulator.blank_starts = 0;
        self.emulator.tried = true;
        self.emulator.restarts += 1;
        self.emulator.running = Some((running, Instant::now()));
        ticket
    }

    /// The player took over, or the device is about to change.
    pub(crate) fn drop_emulator_restart(&mut self) {
        self.emulator.running = None;
    }

    /// Whether the restart was wanted until its end.
    pub(crate) fn end_emulator_restart(&mut self, ticket: &RestartTicket) -> bool {
        ticket.wanted() && self.emulator.running.take().is_some()
    }

    #[cfg(test)]
    pub(crate) fn emulator_restarting(&self) -> bool { self.emulator.running.is_some() }

    /// Every start and resume by the player.
    pub(crate) fn start_work(&mut self) {
        self.reset_freeze();
        self.emulator = Emulator { available: self.emulator.available, ..Default::default() };
    }
}
