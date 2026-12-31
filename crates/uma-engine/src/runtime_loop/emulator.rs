//! Restarts the emulator beside the frame loop. It takes minutes, and a stop has to win at once.
use super::*;
use crate::runtime_loop::recovery::RestartTicket;
use uma_core::{DeviceError, DevicePort};

/// What the script waits for meanwhile.
pub(super) const RESTART_EMULATOR: &str = "restart the emulator";
pub(crate) const EMULATOR_RESTART_FAILED: &str = "emulator restart failed: ";

impl RuntimeFrameBridge {
    fn owns_input(&self) -> bool {
        *self.run_status.read().expect("run status poisoned") == SessionRunStatus::Running
            && self.committer.read().expect("committer poisoned").input_lease() == InputLease::Auto
    }

    /// The page after a restart settles a training or a swap. Real spending needs its own receipt.
    pub(super) fn may_restart(&self, ex: &ActionExecutor<dyn DevicePort>) -> bool {
        self.owns_input() && ex.ledger().active().is_none_or(crate::ConsumableTx::settles_on_sight)
    }

    pub(super) fn restart_emulator(&self, now_ms: u64, game: Option<&CommittedSnapshot>, scene: SceneId, cause: &'static str) -> bool {
        let (ticket, device) = {
            let mut rt = self.runtime.lock().expect("runtime mutex poisoned");
            let mut exec = self.executor.lock().expect("executor mutex poisoned");
            let Some(ex) = exec.as_mut().filter(|ex| self.may_restart(ex)) else { return false };
            rt.vision_tracker.trace_interruption(now_ms, scene, "restart_emulator", cause);
            rt.reset_scene_history();
            // The first picture can arrive before the restart thread reports back.
            stop_proof::reset_for_restart(&mut rt, cause);
            ex.note_start();
            rt.ops.note_relaunched();
            (rt.recovery.begin_emulator_restart(), ex.device())
        };
        self.record_diag(now_ms, game, scene, "restart_emulator".into(), StallLevel::Minor, String::new());
        let bridge = self.clone();
        std::thread::Builder::new()
            .name("uma-emulator-restart".into())
            .spawn(move || {
                let result = device.restart_emulator(&|| ticket.wanted() && bridge.owns_input());
                bridge.emulator_restarted(&ticket, result);
            })
            .expect("spawn uma-emulator-restart thread");
        true
    }

    /// The capture call fails, so no picture can ask for the restart.
    pub(super) fn restart_lost_emulator(&self, now_ms: u64) -> bool {
        let started = self.solve.with_config(|cfg| cfg.ops.auto_relaunch_game)
            && self.runtime.lock().expect("runtime mutex poisoned").recovery.lost_emulator_due()
            && self.restart_emulator(now_ms, None, SceneId::Unknown, "capture_disconnected");
        if started {
            tracing::warn!("the emulator gives no picture, restarting it");
            let mut views = self.runtime_views.write().expect("runtime views poisoned");
            views.waiting = None;
            views.latest_flow_intent = Some(ActionIntent::Wait { ms: 0, reason: RESTART_EMULATOR.into() });
        }
        started
    }

    fn emulator_restarted(&self, ticket: &RestartTicket, result: Result<(), DeviceError>) {
        let _step = self.frame_step.lock().expect("frame step poisoned");
        let mut rt = self.runtime.lock().expect("runtime mutex poisoned");
        if !rt.recovery.end_emulator_restart(ticket) || !self.owns_input() {
            tracing::info!("the emulator restart was given up");
            return;
        }
        rt.vision_tracker.trace_restart_result(result.is_ok());
        let Err(error) = result else {
            tracing::info!("the emulator is back");
            return;
        };
        tracing::warn!(%error, "the emulator did not come back, pausing");
        let next = SessionRunStatus::paused(format!("{EMULATOR_RESTART_FAILED}{error}"));
        rt.vision_tracker.trace_interruption(unix_now_ms(), SceneId::Unknown, "auto_pause", "emulator_restart_failed");
        rt.invalidate_selections();
        rt.on_untrusted_handoff(false);
        rt.on_return_status(&next);
        rt.notify_lifecycle(&next, unix_now_ms());
        *self.run_status.write().expect("run_status poisoned") = next;
        drop(rt);
        self.notify();
    }
}
