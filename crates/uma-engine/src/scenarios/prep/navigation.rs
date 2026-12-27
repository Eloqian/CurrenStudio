use super::*;
use crate::scenarios::ScenarioRouter;

/// Give the client time to leave a settled page before a fresh confirmation.
pub(super) const CONTINUE_RETRY_FRAMES: u64 = 12;

#[derive(Debug)]
pub(super) enum Dispatch {
    Preset(u8),
    TraineePage(String, bool),
    Trainee(trainee::Pick),
    Support(deck::Pick),
    OpenPicker,
    Refresh,
    Filter(borrow_filter::Step),
    Parent(legacy::ParentAction),
}

impl ScenarioRouter {
    /// True when a search through a list moved on.
    pub fn note_prep_dispatched(&mut self, frame_id: u64, intent: &ActionIntent) -> bool {
        self.prep_deck.note_dispatched(frame_id, intent)
    }
}

impl PrepDeckState {
    pub fn clear_uncommitted(&mut self) {
        *self = Self::default();
    }

    pub(in crate::scenarios) fn note_home(&mut self, run_id: &str) {
        self.home_run = Some(run_id.to_owned());
        self.going_home = false;
    }

    /// From home a start passes every page and leaves none of them without an answer. A session
    /// that begins further on has not seen those answers. A pause or new settings make a run
    /// forget that it was at home.
    fn began_midway(&self) -> bool {
        self.run_id.is_some() && self.run_id != self.home_run
    }

    /// Only the dialog behind the scenario page shows the mode. Outside the event it never opens,
    /// so a run that has been at home and saw none starts as it is.
    pub(super) fn goes_home(&self, cfg: &PrepConfig) -> bool {
        self.began_midway() && (self.going_home || (cfg.event_difficulty_tier != 0 && !self.mode_known))
    }

    /// The final confirmation is left before anything on it is chosen, once, when this run cannot
    /// know the mode or when the page does not name the wanted trainee.
    pub(in crate::scenarios) fn leaves_confirmation(&mut self, cfg: &PrepConfig, obs: &PrepObservation) -> bool {
        self.sync_run(obs.run_id.as_deref());
        self.trainee_known |= cfg.preserve_current_parents_and_deck
            || cfg.trainee_id.is_none_or(|want| obs.observed_trainee_id == Some(want));
        self.going_home |= self.began_midway() && !self.trainee_known;
        self.goes_home(cfg)
    }

    pub(super) fn sync_run(&mut self, run_id: Option<&str>) {
        if self.run_id.as_deref() != run_id {
            // Home is seen before the first page of its run gets here.
            *self = Self {
                run_id: run_id.map(str::to_owned),
                home_run: self.home_run.take(),
                ..Self::default()
            };
        }
    }

    pub(super) fn begin(&mut self, scene: SceneId, cfg: &PrepConfig, obs: &PrepObservation, frame_id: u64) {
        self.sync_run(obs.run_id.as_deref());
        self.frame_id = frame_id;
        self.proposal = None;
        self.mode_unread_ms = None;
        if scene != SceneId::PrepLegacy {
            self.parents = Default::default();
        }
        if !matches!(scene, SceneId::PrepDeck | SceneId::StaminaRecovery) {
            self.picker = Default::default();
        }
        if scene == SceneId::PrepTrainee {
            self.trainee_known |= cfg.trainee_id.is_some() && cfg.trainee_id == obs.observed_trainee_id;
        } else if scene != SceneId::StaminaRecovery {
            self.trainee = Default::default();
        }
    }

    pub(super) fn propose(&mut self, intent: ActionIntent, effect: Dispatch) -> ActionIntent {
        self.proposal = Some((intent.clone(), effect));
        intent
    }

    /// Commit only the matching navigation receipt. A new decision drops unsent proposals.
    /// True when a search moved on to a part of its list it has not seen. Every search is
    /// bounded, so this is progress even if the page stays the same for minutes.
    pub fn note_dispatched(&mut self, frame_id: u64, intent: &ActionIntent) -> bool {
        if frame_id != self.frame_id {
            return false;
        }
        let Some((proposed, effect)) = self.proposal.take() else {
            return false;
        };
        if proposed != *intent {
            return false;
        }
        let searching = matches!(effect, Dispatch::TraineePage(..) | Dispatch::Refresh);
        match effect {
            Dispatch::Preset(old) => self.picker.preset_dispatched(old, frame_id),
            Dispatch::TraineePage(page, rewind) => self.trainee.scrolled(frame_id, page, rewind),
            Dispatch::Trainee(pick) => self.trainee.tapped(frame_id, pick),
            Dispatch::Support(pick) => self.picker.picked(pick),
            Dispatch::OpenPicker => self.picker.picked = None,
            Dispatch::Refresh => self.picker.refreshed(frame_id),
            Dispatch::Filter(step) => self.picker.filtered(frame_id, step),
            Dispatch::Parent(action) => self.parents.dispatched(frame_id, action),
        }
        searching
    }
}
