//! Start the training that was just selected. Everything the decision rests on
//! was read before the tap, so only the selection itself is checked again.
use super::*;
use crate::flow::{Point, TurnOption};
use crate::vision_uaf_reading::UafReading;
use uma_core::{ConsumableKind, SnapshotIdentity, UafAction, UafConsultationKind};

/// After this the ordinary steps read the page and decide again.
const SHOWN_MS: u64 = 1_500;

pub(crate) struct Chosen {
    identity: SnapshotIdentity,
    slot: usize,
    target: Point,
    frame_id: u64,
    sent_ms: u64,
}

fn advised(reading: &UafReading) -> Option<usize> {
    match reading.decided.as_ref()?.decision.action {
        UafAction::Train { slot, consultation: UafConsultationKind::None } => Some(slot.into()),
        _ => None,
    }
}

impl Chosen {
    /// `None` for every other action, which ends an earlier selection.
    pub(super) fn after(
        decision: &FlowDecision, screen: &ScreenSnapshot, options: &[TurnOption],
        reading: &UafReading, now_ms: u64,
    ) -> Option<Self> {
        let ActionIntent::Tap { x, y, reason } = &decision.intent else { return None };
        if reason != "select turn option" || screen.scene != SceneId::Training {
            return None;
        }
        let slot = advised(reading)?;
        options.iter().find(|o| o.target == (*x, *y) && usize::try_from(o.train) == Ok(slot))?;
        Some(Self {
            identity: decision.identity.clone(), slot, target: (*x, *y),
            frame_id: screen.frame_id, sent_ms: now_ms,
        })
    }
}

impl RuntimeFrameBridge {
    /// Returns true while the selection is awaited or once the training is started.
    pub(super) fn step_chosen(
        &self, frame: &Frame, mapper: &ViewportMapper, stable: bool, cfg: &AppConfig, now_ms: u64,
    ) -> bool {
        let started = std::time::Instant::now();
        let running = *self.run_status.read().expect("run status poisoned") == SessionRunStatus::Running;
        let mut rt = self.runtime.lock().expect("runtime mutex poisoned");
        let (Some(chosen), Some(layout)) = (rt.chosen.take(), rt.uaf_layout.clone()) else { return false };
        let game = {
            let authority = self.committer.read().expect("committer rwlock poisoned");
            authority.latest().cloned().filter(|g| {
                g.fresh && g.identity == chosen.identity && authority.input_lease() == InputLease::Auto
            })
        };
        let Some(game) = game.filter(|_| running) else { return false };
        let pending = self.executor.lock().expect("executor mutex poisoned")
            .as_ref().is_none_or(|ex| ex.ledger().active().is_some());
        if pending || now_ms.saturating_sub(chosen.sent_ms) >= SHOWN_MS
            || advised(&rt.vision_tracker.uaf.reading) != Some(chosen.slot)
        {
            return false;
        }
        let shown = frame.frame_id > chosen.frame_id && stable
            && uma_vision::uaf_selected_training(frame, mapper, &layout) == Some(chosen.slot)
            && uma_vision::uaf_preview_landed(frame, mapper, &layout, chosen.slot);
        if !shown {
            rt.chosen = Some(chosen);
            return true;
        }
        let account = rt.account_id.clone();
        drop(rt);
        let screen = ScreenSnapshot { frame_id: frame.frame_id, scene: SceneId::Training, confidence: 1.0, stable };
        let intent = crate::scenarios::spend(
            chosen.target, ConsumableKind::CommitTraining, format!("turn-{}-action-{}", game.turn, chosen.slot),
        );
        let decision = observed_decision(&game, &screen, &intent, "chosen training is selected");
        let stall = decision.stall.clone();
        let controls = crate::ObservedControls::default();
        self.finish_frame(DispatchFrame {
            controls: &controls, receipt: None, account: account.as_deref(),
            raw_frame: frame, game: Some(&game), screen, scene_subpage: None, daily_obs: None,
            flow_input: &FlowInput::default(), cfg, run_st: SessionRunStatus::Running, now_ms, started,
        }, FrameOutcome::simple(Some(decision), intent, Some(stall)), false);
        true
    }
}

#[cfg(test)]
#[path = "confirm_tests.rs"]
mod tests;
