//! Read how far the outings with the scenario friend are when that is not on record.
use crate::vision_career::VisionCareerTracker;
use crate::vision_sweep::SweepAction;
use uma_core::{ActionIntent, SceneId};

pub(crate) const OPEN: &str = "read friend outings";

/// The list fades in, and until then its arrows say nothing. After this long it is closed as it is.
const LIST_READ_MS: u64 = 2_000;

/// The turn and tries of the visit. `open` until an outing is really chosen.
#[derive(Debug, Default)]
pub(crate) struct OutingPeek {
    pub turn: u16,
    pub tries: u8,
    pub open: bool,
    /// Since when the list has been on screen.
    seen_ms: Option<u64>,
}

impl VisionCareerTracker {
    /// The list says how many outings with her are done, whoever opened it.
    pub(crate) fn observe_outing(&mut self, scene: SceneId, controls: &crate::ObservedControls) {
        if scene != SceneId::Outing || crate::vision_uaf_state::friend_slot(&self.deck_slots).is_none() {
            return;
        }
        if let Some(done) = controls.outing.friend_done {
            self.settle_friend(done);
        }
        let history = &mut self.uaf.history;
        if let Some(listed) = controls.outing.friend_listed {
            history.friend_unlisted = !listed;
        }
    }

    pub(crate) fn note_outing_peek(&mut self, turn: u16) {
        let peek = &mut self.uaf.outing;
        peek.tries = if peek.turn == turn { peek.tries + 1 } else { 1 };
        (peek.turn, peek.open, peek.seen_ms) = (turn, true, None);
    }

    /// The badge proves that the button opens a list. Without it the same
    /// button spends the turn, so this never guesses.
    pub(crate) fn drive_outing_peek(
        &mut self, scene: SceneId, controls: &crate::ObservedControls, db: Option<&uma_brain::CardDatabase>, now_ms: u64,
    ) -> Option<SweepAction> {
        let history = &self.uaf.history;
        let turn = self.bundle.as_ref()?.turn;
        match scene {
            SceneId::CultivationLobby => {
                let badge = controls.uaf.lobby.as_ref()?.friend_badge == Some(true);
                let tried = self.uaf.outing.turn == turn && self.uaf.outing.tries >= 2;
                let known = history.friend_outings_used.is_some() && !self.friend_unproven(turn) && !history.badge_unowned(&self.deck_slots, db);
                if !badge || tried || known || history.friend_unlisted
                    || crate::vision_uaf_state::friend_slot(&self.deck_slots).is_none()
                {
                    return None;
                }
                let target = controls.turn_options.iter().find(|o| matches!(o.train, 7 | 8))?.target;
                Some(tap(target, OPEN))
            }
            SceneId::Outing if self.uaf.outing.open => {
                let since = *self.uaf.outing.seen_ms.get_or_insert(now_ms);
                let told = controls.outing.friend_done.is_some() || controls.outing.friend_listed == Some(false);
                if !told && (now_ms.saturating_sub(since) < LIST_READ_MS || self.requested_pages().outing) {
                    return Some(SweepAction::Wait("await outing list"));
                }
                Some(controls.outing.cancel.map_or(
                    SweepAction::Wait("await outing list"), |p| tap(p, "close friend outings"),
                ))
            }
            _ => None,
        }
    }
}

fn tap((x, y): (i32, i32), reason: &str) -> SweepAction {
    SweepAction::Tap(ActionIntent::Tap { x, y, reason: reason.into() })
}
