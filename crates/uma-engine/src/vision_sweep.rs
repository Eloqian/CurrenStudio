//! One-outstanding-selection 5-tile hover sweeper for Pure Vision mode.

use uma_core::{ActionIntent, SceneId, SnapshotIdentity};

use crate::vision_assemble::tile_rewards;
use crate::vision_career::{VisionCareerTracker, VisionTurnBundle};
use crate::{CommittedSnapshot, ObservedControls};

impl VisionTurnBundle {
    /// Apply the restriction to the current board, including same-turn lock changes.
    pub(crate) fn update_training_targets(&mut self, controls: &ObservedControls) -> bool {
        let before = (self.restriction, self.target_mask);
        if controls.restriction_conflict {
            self.restriction = None;
        } else if controls.restriction.is_some() {
            self.restriction = controls.restriction;
        }
        let mut mask = match self.restriction {
            Some(uma_brain::TrainingRestriction::Only(k)) if k < 5 => 1 << k,
            _ => 0b1_1111,
        };
        for (i, enabled) in self.enabled.iter().enumerate() {
            if *enabled == Some(false) {
                mask &= !(1 << i);
            }
        }
        // Clothes, light or a new kind of number can hide one value for a while.
        // The other trainings are read first, then this one gets its second reading.
        // Without it there is no decision: the search needs all five.
        if mask & !self.unread_mask != 0 {
            mask &= !self.unread_mask;
        }
        if self.target_mask != mask {
            self.target_mask = mask;
            self.sweep_complete = self.swept_mask & mask == mask;
        }
        before != (self.restriction, self.target_mask)
    }
}

/// A preview is reversible, but tapping a slot twice can commit a training.
const NO_PROGRESS_MS: u64 = 5_000;

#[derive(Debug)]
struct SweepProgress {
    origin: SnapshotIdentity,
    turn: u16,
    last_progress_ms: u64,
    preview: Preview,
}

#[derive(Debug)]
enum Preview {
    Unseen,
    Reading,
    Awaiting { slot: usize, frame: u64 },
}

pub(crate) enum SweepAction {
    Done,
    Wait(&'static str),
    Tap(ActionIntent),
    /// The page does not show which training is selected, so nothing can be tapped.
    Stuck,
}

#[derive(Debug, Default)]
pub(crate) struct VisionTrainingSweeper {
    progress: Option<SweepProgress>,
}

impl VisionTrainingSweeper {
    #[cfg(test)]
    pub fn pending_target_slot(&self) -> Option<usize> {
        match self.progress.as_ref()?.preview {
            Preview::Awaiting { slot, .. } => Some(slot),
            _ => None,
        }
    }

    pub fn reset(&mut self) {
        self.progress = None;
    }

    // The input revision also changes on incidental HUD updates. Only a new
    // career or turn starts a fresh clock without explicit invalidation.
    fn progress(&mut self, game: &CommittedSnapshot, now_ms: u64) -> &mut SweepProgress {
        if self.progress.as_ref().is_some_and(|p| {
            p.origin.instance_id != game.identity.instance_id
                || p.origin.source_epoch != game.identity.source_epoch
                || p.origin.run_id != game.identity.run_id
                || p.turn != game.turn
        }) {
            self.reset();
        }
        self.progress.get_or_insert_with(|| SweepProgress {
            origin: game.identity.clone(),
            turn: game.turn,
            last_progress_ms: now_ms,
            preview: Preview::Unseen,
        })
    }

    pub fn note_dispatched(
        &mut self,
        frame_id: u64,
        now_ms: u64,
        game: &CommittedSnapshot,
        intent: &ActionIntent,
    ) {
        if let ActionIntent::Tap { reason, .. } = intent
            && let Some(slot_str) = reason.strip_prefix("preview training slot ")
            && let Ok(target_slot) = slot_str.parse::<usize>()
            && target_slot < 5
        {
            self.progress(game, now_ms).preview = Preview::Awaiting { slot: target_slot, frame: frame_id };
        }
    }

    /// Drive at most one outstanding preview selection tap at a time; never re-tap on stale capture.
    #[allow(clippy::too_many_arguments)]
    pub fn step(
        &mut self,
        game: &CommittedSnapshot,
        scene: SceneId,
        frame_id: u64,
        now_ms: u64,
        controls: &ObservedControls,
        tracker: &mut VisionCareerTracker,
        refs: crate::PartnerReferences<'_>,
    ) -> (SweepAction, bool /* newly_captured */) {
        let Some(bundle) = tracker.bundle.as_mut() else {
            return (SweepAction::Wait("await turn baseline"), false);
        };
        if !bundle.has_training_baseline() {
            if scene != SceneId::Training {
                let missing = if bundle.lobby_vital_pct.is_none() {
                    "await lobby vitality for this turn"
                } else {
                    "await lobby infirmary state for this turn"
                };
                return (SweepAction::Wait(missing), false);
            }
            let action = controls.dismiss_notice.map_or(
                SweepAction::Wait("await return control for turn baseline"),
                |(x, y)| {
                    SweepAction::Tap(ActionIntent::Tap {
                        x,
                        y,
                        reason: "return to lobby for turn baseline".into(),
                    })
                },
            );
            return (action, false);
        }

        let remaining = bundle.target_mask & !bundle.swept_mask;
        if remaining != 0 && scene == SceneId::CultivationLobby {
            let entry = controls.training_entry.or_else(|| {
                controls.turn_options.iter().find(|o| (0..5).contains(&o.train)).map(|o| o.target)
            });
            let action = entry.map_or(SweepAction::Wait("await training entry control"), |(x, y)| {
                SweepAction::Tap(ActionIntent::Tap {
                    x, y, reason: "enter training for vision sweep".into(),
                })
            });
            return (action, false);
        }
        if remaining == 0 {
            bundle.sweep_complete = true;
            self.reset();
            return (SweepAction::Done, false);
        }
        if scene != SceneId::Training {
            return (SweepAction::Wait("await lobby or training page"), false);
        }

        // Only a training page with its turn baseline can make preview progress.
        // Navigation and lobby observation have their own watchdog.
        let progress = self.progress(game, now_ms);
        if now_ms.saturating_sub(progress.last_progress_ms) >= NO_PROGRESS_MS {
            let lost_tap = matches!(std::mem::replace(&mut progress.preview, Preview::Unseen), Preview::Awaiting { .. });
            // Without a known selection any tap could start the training under it.
            let shown = controls.selected_training.and_then(|s| usize::try_from(s).ok()).filter(|&slot| slot < 5);
            if lost_tap && shown.is_some_and(|slot| remaining & (1 << slot) == 0) {
                progress.last_progress_ms = now_ms;
                return (preview(controls, remaining), false);
            }
            if let Some(slot) = shown.filter(|&slot| remaining & (1 << slot) != 0)
                && bundle.target_mask & !(1 << slot) != 0
            {
                tracing::warn!(slot, detail = ?controls.selected_tile_detail, "Training stays unread, the others are read first");
                progress.last_progress_ms = now_ms;
                bundle.unread_mask |= 1 << slot;
                bundle.target_mask &= !(1 << slot);
                bundle.input_rev += 1;
                let next = remaining & !(1 << slot);
                if next == 0 {
                    bundle.sweep_complete = true;
                    self.reset();
                    return (SweepAction::Done, true);
                }
                return (preview(controls, next), true);
            }
            return (SweepAction::Stuck, false);
        }
        let selected = controls.selected_training;
        match progress.preview {
            Preview::Awaiting { slot, frame } if frame_id <= frame || selected != Some(slot as i32) => {
                return (SweepAction::Wait("await preview selection settlement"), false);
            }
            Preview::Unseen | Preview::Awaiting { .. } if matches!(selected, Some(0..=4)) => {
                progress.preview = Preview::Reading;
                progress.last_progress_ms = now_ms;
            }
            _ => {}
        }

        let Some(cur @ 0..=4) = selected else {
            return (
                SweepAction::Wait("await positively identified selected training slot"),
                false,
            );
        };
        let slot = cur as usize;
        if remaining & (1 << slot) == 0 {
            return (preview(controls, remaining), false);
        }
        let Some(detail) = controls
            .selected_tile_detail
            .as_ref()
            .filter(|d| d.slot == slot && tile_rewards(d).is_some() && !refs.ring_unsettled(&tracker.deck_slots, d))
        else {
            return (SweepAction::Wait("await selected tile detail"), false);
        };
        tracker.record_swept_tile(
            slot,
            detail.clone(),
            controls.trainings[slot].as_ref(),
            refs,
        );
        progress.last_progress_ms = now_ms;
        let next = remaining & !(1 << slot);
        if next == 0 {
            self.reset();
            return (SweepAction::Done, true);
        }
        (preview(controls, next), true)
    }
}

fn preview(controls: &ObservedControls, legal: u8) -> SweepAction {
    let Some(opt) = controls
        .turn_options
        .iter()
        .filter(|o| o.consumes.is_none() && (0..5).contains(&o.train) && legal & (1 << o.train) != 0)
        .min_by_key(|o| o.train)
    else {
        return SweepAction::Wait("await target training slot button");
    };
    SweepAction::Tap(ActionIntent::Tap {
        x: opt.target.0,
        y: opt.target.1,
        reason: format!("preview training slot {}", opt.train),
    })
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod regressions;

#[cfg(test)]
#[test]
fn uaf_summer_camp_facility_preview_never_changes_permanent_levels() {
    use crate::{StateCommitter, runtime_tests::proposal};
    use uma_core::StateSource;
    use uma_vision::{ObservedTileDetail, VisionTurnObservation};

    let mut tracker = VisionCareerTracker::default();
    tracker.permanent_levels = [Some(2); 5];
    let mut sweeper = VisionTrainingSweeper::default();
    let mut committer = StateCommitter::new("test", StateSource::Vision);
    for turn in (37..=40).chain(61..=64) {
        let mut state = proposal("uaf");
        state.turn = turn;
        let game = committer.commit(state).unwrap();
        let controls = ObservedControls {
            hud_turn: Some(VisionTurnObservation {
                turn: Some(turn), vital_pct: Some(80.), ..Default::default()
            }),
            illness: Some(false),
            selected_training: Some(2),
            selected_tile_detail: Some(ObservedTileDetail {
                slot: 2, facility_level: Some(5), fail_rate: Some(0),
                skill_pt_gain: Some(5), stat_gains: [Some(2); 5], ..Default::default()
            }),
            ..Default::default()
        };
        tracker.observe_frame(
            "test", game.identity.source_epoch, &game.identity.run_id, uma_core::ScenarioKind::Uaf,
            SceneId::CultivationLobby, &controls,
        );
        let (_, captured) = sweeper.step(
            &game, SceneId::Training, turn.into(), turn.into(), &controls, &mut tracker, Default::default(),
        );
        assert!(captured);
        assert_eq!(tracker.permanent_levels, [Some(2); 5]);
    }
}
