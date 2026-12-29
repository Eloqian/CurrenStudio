//! An optional single-file store, owned by the serialized career tracker.
//! A pending file has no authority until an active HUD confirms its scope.
mod model;

use super::{VisionCareerTracker, diagnostics::Trace};
use crate::runtime_parity::state::RuntimeController;
use crate::{CommittedSnapshot, EngineService, ObservedControls};
use model::{Restored, VisionCareerCheckpoint};
use serde_json::{Value, json};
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
    pending_checkpoint: Option<(VisionCareerCheckpoint, &'static str)>,
    saved: Option<VisionCareerCheckpoint>,
    awaiting_start: bool,
    delete_pending: bool,
}

impl VisionCareerCheckpoint {
    fn save_to(&self, path: &Path) -> Result<(), String> {
        let json = serde_json::to_string(self).map_err(|e| e.to_string())?;
        uma_device::write_file_atomic(path, &json)
    }
}

impl Store {
    fn open(dir: &Path, trace: &mut Trace) -> Self {
        let path = dir.join(FILE);
        let mut store = Self {
            path,
            pending_checkpoint: None,
            saved: None,
            awaiting_start: false,
            delete_pending: false,
        };
        let mut invalid = None;
        let result = match fs::read(&store.path) {
            Ok(raw) => match serde_json::from_slice::<VisionCareerCheckpoint>(&raw)
                .map_err(|_| "malformed")
                .and_then(|saved| saved.validate().map(|()| saved))
            {
                Ok(saved) => {
                    store.pending_checkpoint = Some((saved, "startup"));
                    store.awaiting_start = true;
                    "loaded"
                }
                Err(why) => {
                    warn!("Setting aside an unreadable career checkpoint");
                    if let Err(e) = fs::rename(&store.path, store.path.with_extension("json.bak")) {
                        warn!("Cannot set the career checkpoint aside: {e}");
                    }
                    if why == "malformed" { "malformed" } else {
                        invalid = Some(why);
                        "invalid"
                    }
                }
            },
            Err(e) if e.kind() == io::ErrorKind::NotFound => "absent",
            Err(e) => {
                warn!("Cannot read career checkpoint: {e}");
                "read_error"
            }
        };
        trace.checkpoint_open = Some(json!({
            "ts_ms": crate::runtime_loop::unix_now_ms(), "result": result, "reason_code": invalid,
            "saved_turn": store.pending_checkpoint.as_ref().map(|(saved, _)| saved.last_turn),
        }));
        store
    }

    pub(super) fn diagnostic_state(&self) -> Value {
        json!({
            "enabled": true, "saved_turn": self.saved.as_ref().map(|s| s.last_turn),
            "pending_turn": self.pending_checkpoint.as_ref().map(|(saved, _)| saved.last_turn),
            "pending_source": self.pending_checkpoint.as_ref().map(|(_, source)| source),
            "delete_pending": self.delete_pending,
        })
    }

    /// What is on record waits for the numbers of the next turn page.
    fn set_aside(&mut self, source: &'static str) {
        if let Some(saved) = self.saved.take() {
            self.pending_checkpoint = Some((saved, source));
        }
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

    fn write(&mut self, next: VisionCareerCheckpoint, trace: &mut Trace) {
        if self.saved.as_ref() == Some(&next) {
            return;
        }
        if let Err(why) = next.validate() {
            // A new date can show through a transition before the stats.
            // This frame cannot replace the last dated reading or refute it.
            if why == "missing_stats" {
                trace.write_result(next.last_turn, "skipped", Some(why), None);
            } else {
                trace.write_result(next.last_turn, "invalid", Some(why), self.saved.as_ref().map(|s| s.last_turn));
                self.discard();
            }
            return;
        }
        match next.save_to(&self.path) {
            Ok(()) => {
                trace.write_result(next.last_turn, "saved", None, None);
                self.delete_pending = false;
                self.saved = Some(next);
            }
            Err(e) => {
                trace.write_result(next.last_turn, "write_error", None, None);
                warn!("Cannot update career checkpoint: {e}");
            }
        }
    }
}

impl EngineService {
    /// Explicit opt-in for the desktop host. Library users never probe disk by default.
    pub fn set_vision_checkpoint_dir(&self, dir: &Path) {
        let _step = self.frame_step.lock().expect("frame step poisoned");
        let mut rt = self.runtime.lock().expect("runtime mutex poisoned");
        let tracker = &mut rt.vision_tracker;
        tracker.checkpoint = Some(Box::new(Store::open(dir, &mut tracker.trace)));
        rt.parity.archive = crate::career_report::Archive::open(dir);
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

/// Only an identified slot on the in-career formation page can contradict a
/// saved card. The deck can still change on the setup pages.
fn another_deck(controls: &ObservedControls, saved: impl Fn(usize) -> Option<u32>) -> bool {
    controls.formation_summary && controls.deck_slots.iter().flatten().any(|live| {
        saved(live.slot).zip(live.card_id).is_some_and(|(old, new)| old != new)
    })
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
            store.pending_checkpoint = Some((saved, "start"));
            self.trace_event("revalidate_on_start");
            self.reset_all();
        }
    }

    /// The picture is gone and may come back with another career. What is on record waits for the
    /// numbers of the next one, as after a restart of the program.
    pub(crate) fn suspend(&mut self) {
        self.trace_event("suspended");
        self.set_record_aside("suspended");
        self.reset_all();
    }

    pub(super) fn set_record_aside(&mut self, source: &'static str) {
        if let Some(store) = self.checkpoint.as_mut() {
            store.set_aside(source);
        }
    }

    /// Manual review can precede the first dated screen after a restart.
    /// Attach the receipt to the matching file only. The HUD still decides whether it belongs here.
    pub(crate) fn settle_saved_order(&mut self, key: &str, paid: Option<&[crate::career_report::LearnedSkill]>) {
        if let Some(store) = self.checkpoint.as_mut()
            && let Some((saved, _)) = store.pending_checkpoint.as_mut()
            && saved.log.settle_order(key, false, paid)
            && let Err(e) = saved.save_to(&store.path)
        {
            self.trace.write_result(saved.last_turn, "write_error", None, None);
            warn!("Cannot save the reviewed skill purchase: {e}");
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
        let (pending, source) = store.pending_checkpoint.as_mut()?;
        let conflict = if scenario != ScenarioKind::Uaf {
            Some("scenario_mismatch")
        } else if !pending.matches_instance(instance) {
            Some("instance_mismatch")
        } else if another_deck(controls, |slot| pending.card_id(slot)) {
            Some("deck_mismatch")
        } else if controls.observed_uma_id.is_some_and(|id| pending.uma_id != Some(id)) {
            Some("trainee_mismatch")
        } else {
            None
        };
        if let Some(reason) = conflict {
            self.trace.check(source, scene, reason, pending.evidence(instance, controls));
            store.discard();
            return None;
        }
        // A replay can be visible before a readable HUD. Persist the
        // retraction before yielding, even across two consecutive restarts.
        if scene == SceneId::RaceEntry && pending.uaf_finish.take().is_some()
            && let Err(e) = pending.save_to(&store.path)
        {
            warn!("Cannot retract provisional race result: {e}");
            self.trace.write_result(pending.last_turn, "retraction_error", None, None);
            store.remove_file();
            return None;
        }
        if !active(scene) {
            return None;
        }
        let hud = controls.hud_turn.as_ref()?;
        let turn = hud.turn.filter(|&t| t > 0)?;
        // The turn after the setup pages is the first one of another career.
        let conflict = if turn == 1 && self.prep_seen {
            Some("new_preparation")
        } else if turn < pending.last_turn {
            Some("turn_earlier")
        } else if turn > scenario.max_turn() {
            Some("invalid_turn")
        } else if !pending.matches_hud(hud)? {
            Some("stats_mismatch")
        } else {
            None
        };
        self.trace.check(source, scene, conflict.unwrap_or("restored"), pending.evidence(instance, controls));
        if conflict.is_some() {
            store.discard();
            return None;
        }
        let (saved, _) = store.pending_checkpoint.take()?;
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
            store.write(next, &mut self.trace);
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
        let deck = another_deck(controls, |slot| v.deck_slots.get(slot)?.as_ref()?.card_id);
        let fell = controls.uaf.overview.as_ref().filter(|page| crate::vision_career_uaf::overview_complete(page))
            .and_then(|page| Some((v.uaf.levels_before_gap.take()?, page.sport_levels)))
            .is_some_and(|(before, now)| before.iter().zip(&now).any(|(before, now)| now < before));
        if !super::is_prep(scene) && v.last_turn > 0 && (trainee || deck || fell) {
            let reason = if trainee { "trainee_changed" } else if deck { "deck_changed" } else { "sport_level_fell" };
            v.trace.transition(reason, v.last_turn, controls.hud_turn.as_ref().and_then(|hud| hud.turn));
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
        self.vision_tracker.log.note_order(intent);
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
