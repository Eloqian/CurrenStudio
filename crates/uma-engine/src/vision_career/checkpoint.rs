//! An optional single-file store, owned by the serialized career tracker.
//! A pending file has no authority until an active HUD confirms its scope.
mod model;

use super::VisionCareerTracker;
use crate::runtime_parity::state::RuntimeController;
use crate::{CommittedSnapshot, EngineService, ObservedControls};
use model::{Restored, VisionCareerCheckpoint};
use std::{
    fs, io,
    path::{Path, PathBuf},
};
use tracing::warn;
use uma_core::{ScenarioKind, SceneId};

const FILE: &str = "vision_career_checkpoint.json";

#[derive(Debug)]
pub(super) struct Store {
    path: PathBuf,
    pending_checkpoint: Option<VisionCareerCheckpoint>,
    saved: Option<VisionCareerCheckpoint>,
    awaiting_start: bool,
    delete_pending: bool,
}

impl Store {
    fn open(dir: &Path) -> Self {
        let path = dir.join(FILE);
        let mut store = Self {
            path,
            pending_checkpoint: None,
            saved: None,
            awaiting_start: false,
            delete_pending: false,
        };
        match fs::read(&store.path) {
            Ok(raw) => match serde_json::from_slice::<VisionCareerCheckpoint>(&raw) {
                Ok(saved) if saved.valid() => {
                    store.pending_checkpoint = Some(saved);
                    store.awaiting_start = true;
                }
                _ => {
                    warn!("Setting aside an unreadable career checkpoint");
                    if let Err(e) = fs::rename(&store.path, store.path.with_extension("json.bak")) {
                        warn!("Cannot set the career checkpoint aside: {e}");
                    }
                }
            },
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => warn!("Cannot read career checkpoint: {e}"),
        }
        store
    }

    /// What is on record waits for the numbers of the next turn page.
    fn set_aside(&mut self) {
        self.pending_checkpoint = self.saved.take().or(self.pending_checkpoint.take());
    }

    fn remove_file(&mut self) {
        match fs::remove_file(&self.path) {
            Ok(()) => self.delete_pending = false,
            Err(e) if e.kind() == io::ErrorKind::NotFound => self.delete_pending = false,
            Err(e) => {
                if !self.delete_pending {
                    warn!("Cannot remove career checkpoint: {e}");
                }
                self.delete_pending = true;
            }
        }
    }

    fn discard(&mut self) {
        if self.pending_checkpoint.is_some() || self.saved.is_some() {
            self.pending_checkpoint = None;
            self.saved = None;
            self.awaiting_start = false;
            self.remove_file();
        }
    }

    fn write(&mut self, next: VisionCareerCheckpoint) {
        if self.saved.as_ref() == Some(&next) {
            return;
        }
        if !next.valid() {
            self.discard();
            return;
        }
        let result = serde_json::to_string(&next)
            .map_err(|e| e.to_string())
            .and_then(|json| uma_device::write_file_atomic(&self.path, &json));
        match result {
            Ok(()) => {
                self.delete_pending = false;
                self.saved = Some(next);
            }
            Err(e) => warn!("Cannot update career checkpoint: {e}"),
        }
    }
}

impl EngineService {
    /// Explicit opt-in for the desktop host. Library users never probe disk by default.
    pub fn set_vision_checkpoint_dir(&self, dir: &Path) {
        let _step = self.frame_step.lock().expect("frame step poisoned");
        let mut rt = self.runtime.lock().expect("runtime mutex poisoned");
        rt.vision_tracker.checkpoint = Some(Box::new(Store::open(dir)));
    }
}

fn active(scene: SceneId) -> bool {
    matches!(
        scene,
        SceneId::CultivationLobby
            | SceneId::Training
            | SceneId::EventChoice
            | SceneId::RaceEntry
            | SceneId::RaceResult
            | SceneId::Outing
            | SceneId::UafConsultation
            | SceneId::UafSportOverview
            | SceneId::SkillPurchase
    )
}

impl VisionCareerTracker {
    /// Desktop attaches while idle. Start is an input handoff, so revalidate
    /// the last observed checkpoint on the next HUD rather than carrying trust
    /// or a partial sweep across the handoff.
    pub(crate) fn revalidate_checkpoint_on_start(&mut self) {
        if let Some(store) = self.checkpoint.as_mut()
            && std::mem::take(&mut store.awaiting_start)
            && let Some(saved) = store.saved.take()
        {
            store.pending_checkpoint = Some(saved);
            self.reset_all();
        }
    }

    /// The picture is gone and may come back with another career. What is on record waits for the
    /// numbers of the next one, as after a restart of the program.
    pub(crate) fn suspend(&mut self) {
        self.set_record_aside();
        self.reset_all();
    }

    pub(super) fn set_record_aside(&mut self) {
        if let Some(store) = self.checkpoint.as_mut() {
            store.set_aside();
        }
    }

    /// The player may act now, so a choice that can be taken back proves nothing any more.
    pub(crate) fn retract_saved_choice(&mut self) {
        if let Some(store) = self.checkpoint.as_mut()
            && let Some(next) = store.saved.as_ref().and_then(VisionCareerCheckpoint::without_choice)
        {
            store.write(next);
        }
    }

    pub(crate) fn discard_checkpoint(&mut self) {
        if let Some(store) = self.checkpoint.as_mut() {
            store.discard();
        }
    }

    /// Called after resolving the fresh run ID and before merging its first
    /// observed HUD. A carried turn from the committer is never sufficient.
    pub(crate) fn restore_checkpoint(
        &mut self,
        instance: &str,
        scenario: ScenarioKind,
        scene: SceneId,
        controls: &ObservedControls,
    ) -> Option<Restored> {
        let store = self.checkpoint.as_mut()?;
        let pending = store.pending_checkpoint.as_mut()?;
        if scenario != ScenarioKind::Uaf
            || (!pending.instance_id.is_empty() && pending.instance_id != instance)
            || controls
                .observed_uma_id
                .is_some_and(|id| pending.uma_id != Some(id))
        {
            store.discard();
            return None;
        }
        // A replay can be visible before a readable HUD. Persist the
        // retraction before yielding, even across two consecutive restarts.
        if scene == SceneId::RaceEntry && pending.uaf_finish.take().is_some()
            && let Err(e) = serde_json::to_string(pending).map_err(|e| e.to_string())
                .and_then(|s| uma_device::write_file_atomic(&store.path, &s))
        {
            warn!("Cannot retract provisional race result: {e}");
            store.remove_file();
            return None;
        }
        if !active(scene) {
            return None;
        }
        let hud = controls.hud_turn.as_ref()?;
        let turn = hud.turn.filter(|&t| t > 0)?;
        // The turn after the setup pages is the first one of another career.
        if turn < pending.last_turn || turn > scenario.max_turn() || turn == 1 && self.prep_seen {
            store.discard();
            return None;
        }
        match pending.matches_hud(hud) {
            Some(true) => {}
            Some(false) => {
                store.discard();
                return None;
            }
            None => return None,
        }
        let saved = store.pending_checkpoint.take()?;
        let restored = saved.apply(self, turn, scene, controls);
        self.checkpoint.as_mut()?.saved = Some(saved);
        Some(restored)
    }

    fn persist(
        &mut self,
        game: &CommittedSnapshot,
        aptitudes: &crate::vision_aptitudes::AptitudeTracker,
        race: &crate::vision_race::VisionRaceController,
    ) {
        if self.last_turn == 0
            || self.run_completed
            || self.uaf.career_doubted
            || self.is_pending_rewind()
            || !game.fresh
            || self
                .checkpoint
                .as_ref()
                .is_none_or(|store| store.pending_checkpoint.is_some())
            || self
                .active_run
                .as_ref()
                .is_none_or(|(epoch, scenario, run)| {
                    game.identity.run_id != *run
                        || game.identity.source_epoch != *epoch
                        || game.scenario != *scenario
                })
        {
            return;
        }
        let next = VisionCareerCheckpoint::capture(self, game, aptitudes, race);
        if let Some(store) = self.checkpoint.as_mut() {
            store.write(next);
        }
    }
}

impl RuntimeController {
    /// A status panel, the formation page or the overview can show that a career resumed by its
    /// numbers is another one. Neither the trainee nor the deck changes during a career and no
    /// level falls, so nothing that was remembered belongs to this one.
    pub(crate) fn check_career_scope(&mut self, scene: SceneId, controls: &ObservedControls) {
        let v = &mut self.vision_tracker;
        // A formation page that does not tell the trainee does not refute what an event has shown.
        let live = controls.observed_uma_id.or(v.uaf.other_trainee.filter(|_| controls.formation_summary));
        let trainee = v.uma_id.zip(live).is_some_and(|(saved, live)| saved != live);
        let deck = controls.formation_summary && controls.deck_slots.iter().flatten().any(|live| {
            v.deck_slots.get(live.slot).and_then(|s| s.as_ref()?.card_id).zip(live.card_id)
                .is_some_and(|(saved, live)| saved != live)
        });
        let fell = controls.uaf.overview.as_ref().filter(|page| crate::vision_career_uaf::overview_complete(page))
            .and_then(|page| Some((v.uaf.levels_before_gap.take()?, page.sport_levels)))
            .is_some_and(|(before, now)| before.iter().zip(&now).any(|(before, now)| now < before));
        if !super::is_prep(scene) && v.last_turn > 0 && (trainee || deck || fell) {
            v.discard_checkpoint();
            v.reset_all();
            self.vision_sweeper.reset();
            self.aptitudes.clear_on_handoff();
        }
    }

    pub(crate) fn persist_reviewed_career(&mut self, game: &CommittedSnapshot) {
        self.vision_tracker
            .persist(game, &self.aptitudes, &self.vision_race);
    }

    /// Save the action that was just sent at once. A crash can follow before the next picture.
    pub(crate) fn note_turn_action(
        &mut self, game: &CommittedSnapshot, intent: &uma_core::ActionIntent, options: &[crate::flow::TurnOption],
    ) {
        crate::vision_career_uaf::note_uaf_dispatched(&mut self.vision_tracker, game.turn, intent, options);
        if matches!(intent, uma_core::ActionIntent::Tap { reason, .. } if reason == crate::vision_race::CONFIRM_REGISTRATION)
            && let Some(turn) = game.valid_turn()
        {
            self.vision_tracker.note_race_registered(turn);
        }
        self.persist_reviewed_career(game);
    }

    /// Fold receipts and the latest sweep into the same snapshot, even if no
    /// HUD fields changed and the committer did not publish another revision.
    pub(crate) fn checkpoint_after_frame(
        &mut self,
        game: Option<&CommittedSnapshot>,
        scene: SceneId,
        tag: Option<u16>,
        controls: &ObservedControls,
    ) {
        let tracker = &mut self.vision_tracker;
        let Some(store) = tracker.checkpoint.as_mut() else {
            return;
        };
        if store.delete_pending {
            store.remove_file();
        }
        match scene {
            SceneId::FactorResult | SceneId::FactorConfirm => return tracker.note_run_completed(),
            SceneId::RaceResult if tag == Some(0xF001) => return tracker.note_run_completed(),
            _ => {}
        }
        let Some(game) = game else { return };
        if !active(scene)
            && controls.trainee_status.is_none()
            && !matches!(scene, SceneId::Inheritance | SceneId::AlarmPrompt)
        {
            return;
        }
        tracker.persist(game, &self.aptitudes, &self.vision_race);
    }
}
