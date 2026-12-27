//! Explicit review of an uncertain dispatch or an intent recovered across boots.
use super::*;
use crate::{SessionRunStatus, TxState};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PendingTxResolution {
    ConfirmedCompleted,
    ConfirmedNotApplied,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PendingTxReview {
    pub tx_id: u64,
    pub action_key: String,
    pub instance_id: String,
    pub account_id: Option<String>,
    pub outcome: PendingTxResolution,
    pub evidence: String,
}

#[derive(Debug, Error)]
pub enum ReviewError {
    #[error("transaction key, instance, account if supplied, and evidence must be nonempty")]
    Invalid,
    #[error("{0}")]
    Conflict(&'static str),
    #[error("daily checkpoint: {0}")]
    Checkpoint(String),
    #[error(transparent)]
    Journal(#[from] ExecutionError),
}

impl<D: DevicePort + ?Sized> ActionExecutor<D> {
    /// Keep the recovered journal locked from owner discovery through adjudication.
    /// Multiple historical aliases are surfaced one at a time until all are resolved,
    /// without altering the physical capture identity of the attached device.
    pub(crate) fn open_legacy_review(
        device: &Arc<D>,
        paths: impl IntoIterator<Item = std::path::PathBuf>,
        authority: &StateCommitter,
        unverified_endpoint: bool,
    ) -> Result<Option<Self>, String> {
        for path in paths {
            let mut ex =
                Self::open(Arc::clone(device), &path, authority).map_err(|e| e.to_string())?;
            if ex.journal.origin.is_some() {
                // A serial-scoped session cannot attest continuity with a VM session.
                ex.journal.same_boot = false;
                ex.legacy_review_only = true;
                ex.unverified_legacy_endpoint = unverified_endpoint;
                return Ok(Some(ex));
            }
        }
        Ok(None)
    }

    fn review(
        &self,
        req: &PendingTxReview,
        instance: &str,
        account: Option<&str>,
    ) -> Result<(), ReviewError> {
        use ReviewError::Conflict;
        let tx = self
            .ledger
            .active()
            .ok_or(Conflict("no pending transaction"))?;
        let reviewable = tx.state == TxState::Dispatched
            || (tx.state == TxState::Intended && !self.journal.same_boot);
        if !reviewable || tx.tx_id != req.tx_id || tx.action_key != req.action_key {
            return Err(Conflict("dispatched transaction mismatch"));
        }
        let expected_owner = self
            .journal
            .origin
            .as_ref()
            .filter(|id| self.legacy_review_only || id.instance_id == instance)
            .map(|id| id.instance_id.as_str());
        if expected_owner != Some(req.instance_id.as_str()) {
            return Err(Conflict("device instance mismatch"));
        }
        if [account, self.journal.account_id.as_deref()]
            .into_iter()
            .flatten()
            .any(|owner| Some(owner) != req.account_id.as_deref())
        {
            return Err(Conflict("account mismatch"));
        }
        Ok(())
    }
}

impl EngineService {
    pub fn resolve_pending_transaction(&self, req: &PendingTxReview) -> Result<(), ReviewError> {
        if req.evidence.trim().is_empty()
            || req.action_key.trim().is_empty()
            || req.instance_id.trim().is_empty()
            || req.account_id.as_ref().is_some_and(|s| s.trim().is_empty())
        {
            return Err(ReviewError::Invalid);
        }
        let _step = self.frame_step.lock().expect("frame step poisoned");
        let region = uma_core::ServerRegion::Cn;
        let mut committer = self.committer.write().expect("committer poisoned");
        let mut rt = self.runtime.lock().expect("runtime mutex poisoned");
        if !matches!(
            *self.run_status.read().expect("status poisoned"),
            SessionRunStatus::Paused { .. } | SessionRunStatus::Idle
        ) {
            return Err(ReviewError::Conflict(
                "pause or stop before reviewing a transaction",
            ));
        }
        let mut scoped;
        let (req, tx_region) = {
            let guard = self.executor.lock().expect("executor poisoned");
            let ex = guard.as_ref().ok_or(ReviewError::Conflict("no connected executor"))?;
            // A Home-only batch has no Trainer ID for the operator to supply.
            // Use only its journal key. Explicit owners and any live scope still have to match.
            let req = if req.account_id.is_none()
                && let Some(key) = ex.journal.account_id.as_deref()
                && key.starts_with(crate::runtime_parity::state::SESSION_OWNER_PREFIX)
            {
                scoped = req.clone();
                scoped.account_id = Some(key.to_owned());
                &scoped
            } else {
                req
            };
            ex.review(req, committer.instance_id(), rt.account_id.as_deref())?;
            (req, ex.journal.region)
        };
        let completed = req.outcome == PendingTxResolution::ConfirmedCompleted;
        let mut same_region = true;
        let checkpoint = if req.action_key.starts_with("daily-") {
            let account = req
                .account_id
                .as_deref()
                .ok_or(ReviewError::Conflict("daily review requires an account"))?;
            let owner_region = tx_region.unwrap_or(region);
            let owner = crate::AccountKey::new(owner_region, account);
            same_region = owner_region == region;
            let progress = rt
                .checkpoint_daily_review(&owner, req, completed, same_region)
                .map_err(ReviewError::Checkpoint)?;
            same_region.then_some(progress)
        } else {
            None
        };
        let outcome = match req.outcome {
            PendingTxResolution::ConfirmedCompleted => "confirmed_completed",
            PendingTxResolution::ConfirmedNotApplied => "confirmed_not_applied",
        };
        let note = format!("operator:{outcome}:{}", req.evidence.trim());
        let tx = self
            .executor
            .lock()
            .expect("executor poisoned")
            .as_mut()
            .expect("executor protected by frame step")
            .commit_reconciled(req.tx_id, &note)
            .inspect_err(|_| {
                // An old, still-pending runner must not overwrite committed usage
                // while the journal needs reopening.
                if checkpoint.is_some() {
                    rt.daily_usage_loaded = false;
                }
            })?;
        let game = committer.latest().cloned();
        committer.require_fresh_observation();
        drop(committer);
        rt.on_transaction_reviewed(&tx, completed);
        if let Some(game) = game {
            rt.persist_reviewed_career(&game);
        }
        let progress = same_region
            .then(|| rt.resolve_daily(&tx.action_key, completed).map(|u| u.progress))
            .flatten()
            .or(checkpoint);
        if let Some(progress) = progress {
            self.runtime_views
                .write()
                .expect("runtime views poisoned")
                .daily_progress = progress;
        }
        drop(rt);
        self.notify_state_change();
        Ok(())
    }
}
