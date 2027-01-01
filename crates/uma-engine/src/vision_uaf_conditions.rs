//! Read the active conditions from the trainee detail page while they are unknown.
use crate::vision_career::VisionCareerTracker;
use crate::vision_sweep::SweepAction;
use uma_core::{ActionIntent, SceneId};
use uma_vision::trainee_conditions::{
    CHARMING, CLUMSY, ConditionPage, POSITIVE, PRACTICE_GOOD, PRACTICE_GREAT,
};

pub(crate) const OPEN: &str = "read trainee conditions";
const UNREAD_MS: u64 = 5_000;
const DRAG_RETRY_MS: u64 = 2_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct UafConditions {
    pub failure_bias: i16,
    pub charming: bool,
    pub positive: bool,
}

impl UafConditions {
    fn from_ids(ids: &[u8]) -> Option<Self> {
        let has = |id| ids.contains(&id);
        // These share one effect group, so two at once is a misread.
        let failure_bias = match (has(CLUMSY), has(PRACTICE_GOOD), has(PRACTICE_GREAT)) {
            (false, false, false) => 0,
            (true, false, false) => 2,
            (false, true, false) => -2,
            (false, false, true) => -5,
            _ => return None,
        };
        Some(Self { failure_bias, charming: has(CHARMING), positive: has(POSITIVE) })
    }
}

/// Joins the pages of a long list. Each page must share an entry with the
/// part already read, so a drag that went too far cannot hide one.
#[derive(Debug, Default)]
pub(crate) struct ConditionScan {
    last: Option<ConditionPage>,
    settled: bool,
    seen: Option<Vec<u8>>,
    /// The turn on which our tap has opened the page.
    opened: Option<u16>,
    opened_ms: Option<u64>,
    dragged: Option<(ConditionPage, u64)>,
}

impl ConditionScan {
    fn leave_page(&mut self) {
        *self = Self { opened: self.opened, ..Self::default() };
    }

    fn observe(&mut self, page: Option<&ConditionPage>) -> Option<UafConditions> {
        // Two equal pictures rule out a fade or a list still in motion.
        self.settled = page.is_some() && self.last.as_ref() == page;
        self.last = page.cloned();
        let page = page.filter(|_| self.settled)?;
        if page.at_top {
            self.seen = Some(page.ids.clone());
        } else if let Some(seen) = &mut self.seen
            && page.ids.iter().any(|id| seen.contains(id))
        {
            seen.extend(&page.ids);
        } else {
            return None;
        }
        page.at_bottom.then(|| UafConditions::from_ids(self.seen.as_deref()?)).flatten()
    }

    pub(crate) fn reopen(&mut self) {
        self.opened = None;
    }
}

impl VisionCareerTracker {
    pub(crate) fn observe_conditions(&mut self, scene: SceneId, controls: &crate::ObservedControls, turn: Option<u16>) {
        let scan = &mut self.uaf.conditions;
        if scene != SceneId::SystemModal || controls.trainee_status.is_none() {
            scan.leave_page();
            self.observe_event_page(scene, turn);
            if scene == SceneId::CultivationLobby {
                self.observe_infirmary(controls.illness);
            }
            return;
        }
        self.uaf.event_text.note_page();
        if let Some(read) = scan.observe(controls.trainee_conditions.as_ref())
            && let Some(b) = &mut self.bundle
        {
            if b.conditions != Some(read) {
                b.conditions = Some(read);
                b.input_rev += 1;
            }
            self.conditions_read();
        }
    }

    pub(crate) fn note_conditions_opened(&mut self, turn: u16) {
        self.uaf.conditions.opened = Some(turn);
    }

    /// Open the page from the lobby before any training is compared.
    pub(crate) fn drive_conditions(
        &mut self, scene: SceneId, controls: &crate::ObservedControls,
    ) -> Option<SweepAction> {
        let b = self.bundle.as_ref()?;
        if b.conditions.is_some() || self.uaf.conditions.opened == Some(b.turn) || controls.goal_race {
            return None;
        }
        let (target, reason) = match scene {
            SceneId::CultivationLobby => (controls.uaf.lobby.as_ref()?.ability_button, OPEN),
            SceneId::Training if b.has_training_baseline() => (controls.dismiss_notice, "return to lobby for trainee conditions"),
            _ => return None,
        };
        Some(target.map_or(SweepAction::Wait("await trainee detail control"), |(x, y)| {
            SweepAction::Tap(ActionIntent::Tap { x, y, reason: reason.into() })
        }))
    }

    /// Scroll to the end of the list, then close the page.
    pub(crate) fn drive_condition_page(
        &mut self, controls: &crate::ObservedControls, now_ms: u64,
    ) -> SweepAction {
        let done = self.bundle.as_ref().is_none_or(|b| b.conditions.is_some());
        let reading = self.requested_pages().conditions;
        let scan = &mut self.uaf.conditions;
        let opened = *scan.opened_ms.get_or_insert(now_ms);
        if done || (!reading && now_ms.saturating_sub(opened) >= UNREAD_MS) {
            return match controls.trainee_status.as_ref().and_then(|s| s.close_button) {
                Some((x, y)) => SweepAction::Tap(ActionIntent::Tap {
                    x, y, reason: "close trainee conditions".into(),
                }),
                None => SweepAction::Wait("await trainee detail close control"),
            };
        }
        let Some(page) = scan.last.clone().filter(|_| scan.settled) else {
            return SweepAction::Wait("await trainee conditions");
        };
        if scan.dragged.as_ref().is_some_and(|(from, at)| {
            *from == page && now_ms.saturating_sub(*at) < DRAG_RETRY_MS
        }) {
            return SweepAction::Wait("await condition list movement");
        }
        let (from, to) = if scan.seen.is_some() { (page.drag[0], page.drag[1]) } else { (page.drag[1], page.drag[0]) };
        scan.dragged = Some((page, now_ms));
        // Movement is progress. Only a list that stays put runs out of time.
        scan.opened_ms = Some(now_ms);
        SweepAction::Tap(crate::scenarios::ListSwipe { from, to, duration_ms: 600 }.intent("scroll trainee conditions"))
    }
}

#[cfg(test)]
#[path = "vision_uaf_conditions_tests.rs"]
mod tests;
