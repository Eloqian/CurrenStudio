//! Batch boundary policy. Evaluate after reconciliation and before authorizing another launch.

use uma_core::InputLease;
pub(crate) use uma_core::{PostRunPolicy, TerminalAction};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StopReason {
    Target,
    BatchComplete,
    Time,
    ErrorLimit,
    CloseUnauthorized,
}

/// Supplied only by the connected session after checking the live owner and
/// clone-specific lifecycle support. A saved profile is not proof of ownership.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct VerifiedApp<'a> {
    pub instance_index: i32,
    pub package: &'a str,
    pub clone_index: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PostRunDecision<'a> {
    WaitForReceipt,
    Continue,
    Finish(StopReason, TerminalAction),
    Close(StopReason, VerifiedApp<'a>),
    AlreadyFinished,
}

#[derive(Default)]
pub(crate) struct PostRunState {
    last_run: Option<u64>,
    errors: u32,
    finished: bool,
}

pub(crate) struct RunBoundary<'a> {
    pub receipt_pending: bool,
    /// Batch-local completion sequence and committed success flag.
    pub committed: Option<(u64, bool)>,
    pub target_reached: bool,
    pub batch_complete: bool,
    pub unix_ms: u64,
    pub lease: InputLease,
    pub verified_app: Option<VerifiedApp<'a>>,
}

impl PostRunState {
    pub(crate) fn decide<'a>(
        &mut self,
        policy: &PostRunPolicy,
        boundary: &RunBoundary<'a>,
    ) -> PostRunDecision<'a> {
        use PostRunDecision::*;
        use StopReason::*;
        if self.finished {
            return AlreadyFinished;
        }
        if boundary.receipt_pending {
            return WaitForReceipt;
        }
        if let Some((seq, success)) = boundary.committed
            && self.last_run.is_none_or(|prev| seq > prev)
        {
            self.last_run = Some(seq);
            self.errors = if success {
                0
            } else {
                self.errors.saturating_add(1)
            };
        }
        let reason = if boundary.target_reached {
            Target
        } else if boundary.batch_complete {
            BatchComplete
        } else if policy
            .stop_at_unix_ms
            .is_some_and(|t| boundary.unix_ms >= t)
        {
            Time
        } else if policy
            .max_consecutive_errors
            .is_some_and(|n| self.errors >= n.get())
        {
            ErrorLimit
        } else {
            return Continue;
        };
        self.finished = true;
        match policy.action {
            TerminalAction::CloseApp => match (boundary.lease, boundary.verified_app) {
                (InputLease::Auto, Some(app)) => Close(reason, app),
                _ => Finish(CloseUnauthorized, TerminalAction::Pause),
            },
            action => Finish(reason, action),
        }
    }
}
