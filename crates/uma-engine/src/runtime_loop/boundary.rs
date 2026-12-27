//! Batch completion belongs to a committed result, never to a preview or a repeated Home frame.
//! Daily tasks that ran alone end here too.
use super::*;
use crate::parity_ops::ops_scheduler::post_run::{
    PostRunDecision, RunBoundary, TerminalAction, VerifiedApp,
};

impl RuntimeFrameBridge {
    pub(super) fn apply_boundary(
        &self,
        frame: &DispatchFrame<'_>,
        outcome: &mut FrameOutcome,
        pending: bool,
    ) {
        let completed = outcome.diag_note.is_some();
        let mut rt = self.runtime.lock().expect("runtime mutex poisoned");
        let finished = match &outcome.intent {
            ActionIntent::Stop { reason } if reason == "batch complete" || rt.dailies_over(reason) => Some(reason.clone()),
            _ => None,
        };
        let batch = finished.is_some();
        let finished = finished.unwrap_or_else(|| "batch complete".into());
        let target = completed && rt.router.target_kept();
        if let Err(reason) = rt.save_daily_usage() {
            *outcome = FrameOutcome::simple(None, ActionIntent::Stop { reason }, None);
            return;
        }
        if pending || !(batch || completed) {
            return;
        }
        if let (Some(note), Some(game)) = (&outcome.diag_note, frame.game) {
            let occurrence = format!("{}-{}", game.identity.instance_id, game.identity.run_id);
            let title = crate::parity_ops::format_run_summary_title(
                rt.parity.run_evidence.rank_str(),
                true,
            );
            rt.notices.send(
                crate::ExtendedAlertTopic::RunSummary,
                occurrence,
                title,
                note.clone(),
                frame.now_ms,
            );
        }
        let policy = &frame.cfg.ops.post_run;
        let lease = self
            .committer
            .read()
            .expect("committer poisoned")
            .input_lease();
        let committed = completed.then(|| {
            rt.boundary_seq += 1;
            (rt.boundary_seq, true)
        });
        let still_running =
            *self.run_status.read().expect("run status poisoned") == SessionRunStatus::Running;
        let executor = self.executor.lock().expect("executor poisoned");
        let ex = executor
            .as_ref()
            .filter(|ex| ex.ledger().active().is_none());
        let connected = if policy.action == TerminalAction::CloseApp && still_running {
            ex.and_then(|ex| ex.verified_close_target())
        } else {
            None
        };
        let verified_app = connected
            .as_ref()
            .map(|(instance_index, package, clone_index)| VerifiedApp {
                instance_index: *instance_index,
                package,
                clone_index: *clone_index,
            });
        let batch_complete = batch || (completed && rt.router.batch_complete());
        let decision = rt.post_run.decide(
            policy,
            &RunBoundary {
                receipt_pending: pending,
                committed,
                target_reached: target,
                batch_complete,
                unix_ms: frame.now_ms,
                lease,
                verified_app,
            },
        );
        let reason = match decision {
            PostRunDecision::Finish(_, TerminalAction::Idle) => "post-run idle".to_string(),
            PostRunDecision::Finish(reason, TerminalAction::Pause) => {
                format!("post-run pause ({reason:?})")
            }
            PostRunDecision::Close(_, _) => {
                match ex.expect("verified executor").close_connected_app() {
                    Ok(()) => finished,
                    Err(err) => format!("post-run close failed ({err})"),
                }
            }
            // A resumed session has finished once already and stops for the next target too.
            PostRunDecision::Finish(_, TerminalAction::KeepOpen) | PostRunDecision::AlreadyFinished if target => {
                "target three-star factors reached".into()
            }
            PostRunDecision::Finish(_, TerminalAction::KeepOpen) => finished,
            _ => return,
        };
        outcome.decision = None;
        outcome.relaunch_package = None;
        outcome.restart_emulator = false;
        outcome.intent = ActionIntent::Stop { reason };
    }
}
