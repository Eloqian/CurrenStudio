//! Persist daily progress and reconcile receipts for the observed account.
use super::*;
use crate::runtime_parity::daily_persistence::{DailyStore, DailyUsage, server_day};
use crate::AccountKey;

pub(crate) const SESSION_OWNER_PREFIX: &str = "session:";

/// Map ephemeral `session:<nonce>:<instance>:<epoch>` owners to a durable
/// `(region, instance)` checkpoint key so daily spend caps survive restarts on CN Home.
pub(crate) fn daily_store_owner(region: ServerRegion, id: &str) -> AccountKey {
    if let Some(rest) = id.strip_prefix(SESSION_OWNER_PREFIX)
        && let Some((_, tail)) = rest.split_once(':')
        && let Some((instance, _)) = tail.rsplit_once(':')
        && !instance.is_empty()
    {
        return AccountKey::new(region, format!("{SESSION_OWNER_PREFIX}instance:{instance}"));
    }
    AccountKey::new(region, id)
}

impl RuntimeController {
    /// Called before considering any receipt from this frame.
    pub(crate) fn observe_account(
        &mut self,
        observed: Option<&str>,
        utc: u64,
        running: bool,
        capture: Option<(&str, uma_core::SourceEpoch)>,
    ) -> Result<(), String> {
        let observed = observed.map(str::trim).filter(|s| !s.is_empty());
        if let Some(id) = observed
            && self.account_id.as_deref().is_some_and(|owner| owner != id)
        {
            return Err("verified account changed; stop and review the session".into());
        }
        if observed.is_some() {
            self.account_error = None;
        } else if running && let Some(error) = self.account_error.take() {
            return Err(error);
        }
        let club_audit = matches!(self.standalone, Some(crate::StandaloneFlow::Club(_)));
        if let Some(owner) = &self.account_id {
            if club_audit && owner.starts_with(SESSION_OWNER_PREFIX) {
                return Err("verified account required for continuation".into());
            }
            return Ok(());
        }
        let id = if let Some(id) = observed {
            id.to_owned()
        } else if running && self.standalone.is_none()
            && (self.daily.is_some() || capture.is_some())
        {
            let Some((instance, epoch)) = capture.filter(|_| self.detached_daily.is_none()) else {
                return Err("verified account required for continuation".into());
            };
            // CN Home has no Trainer ID. Scope the batch and its journal to this
            // capture, never to a guessed ID or another launch's checkpoint.
            format!("{SESSION_OWNER_PREFIX}{}:{instance}:{}", crate::committer::boot_nonce(), epoch.0)
        } else {
            return Ok(());
        };
        if let Some(base) = self.config_path.as_ref().and_then(|p| p.parent()) {
            let owner = daily_store_owner(ServerRegion::Cn, &id);
            self.daily_store = Some(DailyStore::open(base, &owner, utc)?);
        }
        self.account_id = Some(id);
        Ok(())
    }

    /// Nothing can be stopped while no automation runs, so the next run reports the
    /// error. A capture-scoped owner was never a verified account.
    pub(crate) fn hold_account_error(&mut self, error: String) {
        if !self.account_id.as_deref().is_some_and(|owner| owner.starts_with(SESSION_OWNER_PREFIX)) {
            self.account_error = Some(error);
        }
    }

    pub(crate) fn save_daily_usage(&mut self) -> Result<(), String> {
        if self.daily_usage_loaded
            && let (Some(store), Some(daily)) = (&mut self.daily_store, &self.daily)
        {
            let usage = DailyUsage::capture(daily);
            store.commit(|s| {
                s.usage = usage;
                Ok(())
            })?;
        }
        Ok(())
    }

    pub(crate) fn checkpoint_daily_review(
        &mut self,
        owner: &AccountKey,
        req: &crate::executor::PendingTxReview,
        completed: bool,
        attach_live: bool,
    ) -> Result<Vec<DailyTaskProgress>, String> {
        if attach_live && let Some(store) = &mut self.daily_store {
            return store.review(req, completed);
        }
        let base = self
            .config_path
            .as_deref()
            .and_then(|p| p.parent())
            .ok_or("daily review requires a profile directory")?;
        let store_owner = daily_store_owner(owner.server, &owner.account_id);
        let mut store = DailyStore::open(base, &store_owner, unix_now_ms())?;
        let progress = store.review(req, completed)?;
        if attach_live && self.account_id.is_some() {
            self.daily_store = Some(store);
        }
        Ok(progress)
    }

    pub(crate) fn resolve_daily(&mut self, key: &str, completed: bool) -> Option<DailyUsage> {
        let runner = self.daily.as_mut().or(self.detached_daily.as_mut())?;
        if !runner.resolve_pending(key, completed) {
            return None;
        }
        let usage = DailyUsage::capture(runner);
        self.detached_daily = None;
        Some(usage)
    }

    pub(crate) fn resolve_daily_receipt(&mut self, key: &str) -> Option<Vec<DailyTaskProgress>> {
        let usage = self.resolve_daily(key, true)?;
        if let Some(store) = &mut self.daily_store
            && let Err(error) = store.commit(|s| {
                s.usage = usage.clone();
                Ok(())
            })
        {
            self.persistence_error = Some(error);
        }
        Some(usage.progress)
    }

    /// Reconcile yesterday's last dispatch before moving the server-day boundary.
    /// Returns whether this frame has to be observed again: the day rolled over, or the
    /// saved progress moved the suite to a task the frame was not read for.
    pub(crate) fn sync_continuation(
        &mut self,
        cfg: &AppConfig,
        utc: u64,
        pending: bool,
    ) -> Result<bool, String> {
        if let Some(reason) = self.persistence_error.take() {
            return Err(reason);
        }
        if pending {
            return Ok(false);
        }
        let today = server_day(ServerRegion::Cn, utc);
        let day = i64::try_from(today).map_err(|e| e.to_string())?;
        if let Some(daily) = self.daily.as_mut() {
            if !self.daily_usage_loaded
                && let Some(store) = &self.daily_store
            {
                daily.rollover(
                    i64::try_from(store.state().day).map_err(|e| e.to_string())?,
                    false,
                );
            }
            daily.rollover(day, false);
        }
        let Some(store) = &mut self.daily_store else {
            self.daily_usage_loaded = self.daily.is_some();
            return Ok(false);
        };
        if self.forget_daily_progress {
            store.forget_progress()?;
            self.forget_daily_progress = false;
        }
        let mut rolled = store.sync(cfg, utc, false)?;
        if rolled {
            self.daily_usage_loaded = false;
        }
        if let Some(daily) = self.daily.as_mut()
            && !self.daily_usage_loaded
        {
            let read_for = daily.active_task();
            daily.restore_usage(&store.state().usage);
            rolled |= daily.active_task() != read_for;
            self.daily_usage_loaded = true;
        }
        Ok(rolled)
    }

    pub(crate) fn apply_career_profile(&mut self, cfg: &AppConfig) {
        self.router.set_policy(BatchPolicy {
            max_runs: cfg.policy.max_runs,
        });
    }

}
