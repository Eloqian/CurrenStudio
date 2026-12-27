//! Alarm counters are run-scoped, even when a retry modal hides the turn HUD.

use super::VisionCareerTracker;
use crate::AlarmControls;
use crate::runtime_parity::receipts::AlarmUse;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(super) struct RaceUsage {
    pub(super) turn: u16,
    used: u8,
}

impl VisionCareerTracker {
    pub(crate) fn note_alarm_dispatched(&mut self, key: &str) {
        self.pending_alarm = Some(key.to_owned());
    }

    pub(crate) fn review_alarm(&mut self, key: &str, completed: bool) {
        if self.pending_alarm.as_deref() != Some(key) {
            return;
        }
        self.pending_alarm = None;
        if completed && let Some(used) = AlarmUse::parse(key) {
            self.note_alarm_receipt(used);
        }
    }

    /// The ledger settles a clock once, so each one adds one retry to its race. The key holds
    /// the career's count before the tap, while this page may already print the new one.
    pub(crate) fn note_alarm_receipt(&mut self, used: AlarmUse) {
        self.pending_alarm = None;
        self.alarm_prompt_consumed = self.last_scene == uma_core::SceneId::AlarmPrompt;
        if let Some(before) = used.before {
            self.alarms_used_in_run = self.alarms_used_in_run.max(before.saturating_add(1));
        } else {
            self.free_alarms_in_run = self.free_alarms_in_run.saturating_add(1);
        }
        if used.turn == self.last_turn {
            let race = self.race_usage(used.turn);
            race.used = race.used.saturating_add(1);
        }
    }

    /// No page prints how often a race was run again. The count starts when this program
    /// registers it. A race that was opened again keeps the clocks it already took.
    pub(crate) fn note_race_registered(&mut self, turn: u16) {
        self.race_usage(turn);
        self.alarm_race_verified = true;
    }

    fn race_usage(&mut self, turn: u16) -> &mut RaceUsage {
        if self
            .alarm_race
            .as_ref()
            .is_some_and(|race| race.turn != turn)
        {
            self.alarm_race = None;
        }
        self.alarm_race.get_or_insert(RaceUsage { turn, used: 0 })
    }

    pub(super) fn observe_alarm_counts(&mut self, alarm: &AlarmControls) {
        if let Some(used) = alarm.used_in_run {
            self.alarms_used_in_run = self.alarms_used_in_run.max(used);
            self.alarm_run_verified = true;
        }
    }

    /// Preserve the minima, but manual actions may have raised either count.
    pub fn on_alarm_handoff(&mut self) {
        self.alarm_run_verified = false;
        self.alarm_race_verified = false;
        self.alarm_declined_turn = None;
    }

    pub fn verified_alarms_used_in_run(&self) -> Option<u8> {
        self.alarm_run_verified.then_some(self.alarms_used_in_run)
    }

    pub fn verified_alarms_used_for_turn(&self, turn: u16) -> Option<u8> {
        (self.alarm_race_verified && turn > 0 && turn == self.last_turn)
            .then(|| self.alarms_used_for_turn(turn))
    }

    pub fn alarms_used_for_turn(&self, turn: u16) -> u8 {
        self.alarm_race
            .as_ref()
            .filter(|race| race.turn == turn)
            .map_or(0, |race| race.used)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ObservedControls;
    use uma_core::{ScenarioKind::Uaf, SceneId::*, SourceEpoch};

    fn observe(tracker: &mut VisionCareerTracker, run: Option<u8>) {
        let epoch = SourceEpoch(1);
        let id = tracker.resolve_run_id(epoch, Uaf, AlarmPrompt, None);
        let mut controls = ObservedControls::default();
        controls.alarm.used_in_run = run;
        tracker.observe_frame("test", epoch, &id, Uaf, AlarmPrompt, &controls);
    }

    #[test]
    fn every_clock_adds_one_to_its_race_and_a_stored_one_to_the_career() {
        let mut tracker = VisionCareerTracker::default();
        let epoch = SourceEpoch(1);
        tracker.resolve_run_id(epoch, Uaf, RaceEntry, Some(24));
        tracker.note_race_registered(24);
        observe(&mut tracker, Some(0));
        tracker.note_alarm_receipt(AlarmUse { turn: 24, before: None });
        assert_eq!(tracker.verified_alarms_used_in_run(), Some(0));
        assert_eq!(tracker.verified_alarms_used_for_turn(24), Some(1));
        // The page may already print the new count when the receipt is found.
        for shown in [1, 2] {
            observe(&mut tracker, Some(shown));
        }
        tracker.note_alarm_receipt(AlarmUse { turn: 24, before: Some(1) });
        assert_eq!(tracker.verified_alarms_used_in_run(), Some(2));
        assert_eq!(tracker.verified_alarms_used_for_turn(24), Some(2));
        // Settled by the lobby of the next turn.
        tracker.resolve_run_id(epoch, Uaf, CultivationLobby, Some(25));
        tracker.note_alarm_receipt(AlarmUse { turn: 24, before: Some(2) });
        assert_eq!(tracker.verified_alarms_used_in_run(), Some(3));
        assert_eq!(tracker.free_alarms_in_run, 1);
        assert_eq!(tracker.verified_alarms_used_for_turn(25), Some(0));
        tracker.resolve_run_id(epoch, Uaf, PrepScenario, None);
        tracker.resolve_run_id(epoch, Uaf, CultivationLobby, Some(1));
        assert_eq!(tracker.free_alarms_in_run, 0);
    }

    #[test]
    fn a_handoff_voids_both_counts_and_a_registration_or_a_page_brings_each_back() {
        let mut tracker = VisionCareerTracker::default();
        let epoch = SourceEpoch(1);
        let id = tracker.resolve_run_id(epoch, Uaf, CultivationLobby, Some(1));
        tracker.resolve_run_id(epoch, Uaf, RaceResult, Some(24));
        observe(&mut tracker, Some(2));
        tracker.note_alarm_receipt(AlarmUse { turn: 24, before: Some(2) });
        assert_eq!(tracker.verified_alarms_used_in_run(), Some(3));
        tracker.note_alarm_declined(24);
        tracker.on_alarm_handoff();
        observe(&mut tracker, None);
        assert!(!tracker.is_alarm_declined(24));
        assert_eq!(tracker.verified_alarms_used_in_run(), None);
        assert_eq!(tracker.verified_alarms_used_for_turn(24), None);
        observe(&mut tracker, Some(4));
        assert_eq!(tracker.verified_alarms_used_in_run(), Some(4));
        assert_eq!(tracker.verified_alarms_used_for_turn(24), None);
        // The same race again keeps what it took. Another one starts at zero.
        tracker.note_race_registered(24);
        assert_eq!(tracker.verified_alarms_used_for_turn(24), Some(1));
        tracker.resolve_run_id(epoch, Uaf, CultivationLobby, Some(25));
        tracker.note_race_registered(25);
        assert_eq!(tracker.verified_alarms_used_for_turn(25), Some(0));
        assert_ne!(tracker.resolve_run_id(epoch, Uaf, PrepScenario, None), id);
        tracker.resolve_run_id(epoch, Uaf, CultivationLobby, Some(1));
        assert_eq!(tracker.verified_alarms_used_in_run(), Some(0));
        assert_eq!(tracker.verified_alarms_used_for_turn(1), Some(0));
    }
}

#[cfg(test)]
#[test]
fn reviewed_alarm_counts_once_and_a_receipted_prompt_requires_a_transition() {
    use uma_core::{ScenarioKind::Uaf, SceneId::*, SourceEpoch};
    for completed in [false, true] {
        let mut tracker = VisionCareerTracker::default();
        let frame = |tracker: &mut VisionCareerTracker, scene| {
            tracker.resolve_run_id(SourceEpoch(1), Uaf, scene, Some(74));
        };
        frame(&mut tracker, AlarmPrompt);
        tracker.note_alarm_dispatched("alarm-74-0");
        tracker.review_alarm("alarm-74-1", true);
        tracker.review_alarm("alarm-74-0", completed);
        tracker.review_alarm("alarm-74-0", true);
        tracker.on_alarm_handoff();
        frame(&mut tracker, AlarmPrompt);
        assert_eq!(tracker.alarms_used_in_run, u8::from(completed));
        assert_eq!(tracker.alarm_prompt_consumed, completed);
        frame(&mut tracker, RaceEntry);
        frame(&mut tracker, AlarmPrompt);
        assert!(!tracker.alarm_prompt_consumed);
    }
}
