//! One atomic checkpoint per verified account and region. The ledger remains
//! authoritative for anything still awaiting a receipt.
use super::state::region_offset_minutes;
use crate::{DailyRunner, DailyTaskProgress};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use uma_core::{AppConfig, ServerRegion};
use uma_device::{mumu_probe_report::sha256_bytes, write_file_atomic};

/// Whose daily progress it is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct AccountKey {
    pub server: ServerRegion,
    pub account_id: String,
}

impl AccountKey {
    pub fn new(server: ServerRegion, account_id: impl Into<String>) -> Self {
        Self { server, account_id: account_id.into() }
    }
}

pub(crate) fn server_day(region: ServerRegion, utc_ms: u64) -> u64 {
    let offset = (region_offset_minutes(region) - 5 * 60) as u64;
    (utc_ms / 60_000 + offset) / 1440
}

#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub(crate) struct DailyUsage {
    #[serde(deserialize_with = "supported_tasks")]
    pub progress: Vec<DailyTaskProgress>,
    pending: Option<(crate::DailyTaskKind, String)>,
    pub rp_spent: u16,
    pub shop_spent: u32,
}

/// Rows of tasks this version no longer runs have no budget to protect.
fn supported_tasks<'de, D: serde::Deserializer<'de>>(de: D) -> Result<Vec<DailyTaskProgress>, D::Error> {
    Vec::<serde_json::Value>::deserialize(de)?
        .into_iter()
        .filter(|row| {
            !matches!(row["kind"].as_str(), Some("story_and_roulette" | "champions_meeting" | "race_carnival"))
        })
        .map(|row| serde_json::from_value(row).map_err(serde::de::Error::custom))
        .collect()
}

impl DailyUsage {
    /// The ledger can reach disk before the runner records the dispatch.
    /// Recover the task and its attempt from that same immutable key.
    fn restore_dispatch(&mut self, key: &str) -> Result<(), String> {
        use crate::DailyTaskKind::*;
        let mut parts = key
            .strip_prefix("daily-")
            .ok_or("missing daily prefix")?
            .split(['-', ':']);
        let (kind, attempt) = match parts.next() {
            Some("shop") => (LimitedShop, parts.next()),
            Some("recovery" | "parfait") => (TeamTrials, parts.next()),
            Some("race") => match parts.next() {
                Some("DailyRace") => (DailyRaces, parts.next()),
                Some("LegendRace") => (LegendRace, parts.next()),
                _ => return Err("unknown daily race owner".into()),
            },
            _ => return Err("unknown daily spend owner".into()),
        };
        let attempts = attempt
            .and_then(|v| v.parse::<u32>().ok())
            .filter(|&n| n > 0)
            .ok_or("missing daily attempt")?;
        if let Some(row) = self.progress.iter_mut().find(|row| row.kind == kind) {
            row.attempts = row.attempts.max(attempts);
        } else {
            self.progress.push(DailyTaskProgress {
                kind,
                attempts,
                consumed_count: 0,
                status: crate::DailyTaskStatus::Pending,
            });
        }
        self.pending = Some((kind, key.to_owned()));
        Ok(())
    }

    /// A cold restart has no live arena/shop navigation state. Apply the exact
    /// debit recorded in the dispatched key only to its persisted task owner.
    fn resolve_review(&mut self, key: &str, completed: bool) -> Result<bool, String> {
        let Some((kind, pending)) = self.pending.as_ref() else {
            return Ok(false);
        };
        if pending != key {
            return Ok(false);
        }
        if completed {
            let row = self
                .progress
                .iter_mut()
                .find(|task| task.kind == *kind)
                .ok_or("missing daily receipt owner")?;
            row.consumed_count = row
                .consumed_count
                .checked_add(1)
                .ok_or("daily count overflow")?;
            if key.starts_with("daily-recovery-") {
                let restored = key
                    .rsplit_once("-rp")
                    .and_then(|(_, s)| s.parse::<u16>().ok())
                    .filter(|&n| n > 0)
                    .ok_or("missing RP amount")?;
                self.rp_spent = self
                    .rp_spent
                    .checked_add(restored)
                    .ok_or("daily RP overflow")?;
            } else if let Some(rest) = key.strip_prefix("daily-shop-") {
                let total = rest
                    .split_once('-')
                    .and_then(|(owner, _)| owner.split(':').nth(2))
                    .and_then(|n| n.parse::<u32>().ok())
                    .filter(|&n| n > 0)
                    .ok_or("missing shop amount")?;
                self.shop_spent = self
                    .shop_spent
                    .checked_add(total)
                    .ok_or("daily shop overflow")?;
            }
        }
        self.pending = None;
        Ok(true)
    }

    pub fn capture(runner: &DailyRunner) -> Self {
        Self {
            progress: runner.progress(),
            pending: runner
                .active_task()
                .zip(runner.pending_key().map(str::to_owned)),
            rp_spent: runner.rp_spent(),
            shop_spent: runner.parity_state().shop_spent(),
        }
    }
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Checkpoint {
    pub day: u64,
    plan: String,
    pub usage: DailyUsage,
    // Persists independently of snapshots captured from a running suite.
    reviews: BTreeMap<String, bool>,
    pub cooldowns_until_ms: BTreeMap<String, u64>,
    // One receipt per result, irrespective of quantity or remaining balance.
}

fn revision(value: impl Serialize) -> Result<String, String> {
    serde_json::to_vec(&value)
        .map(|v| sha256_bytes(&v))
        .map_err(|e| e.to_string())
}

impl Checkpoint {
    fn new(day: u64) -> Self {
        Self {
            day,
            plan: String::new(),
            usage: DailyUsage::default(),
            reviews: BTreeMap::new(),
            cooldowns_until_ms: BTreeMap::new(),
        }
    }

    fn configure(&mut self, cfg: &AppConfig) -> Result<(), String> {
        let plan = revision((&cfg.daily, &cfg.parity.daily))?;
        if self.plan != plan {
            // Expire task selection, never give back already reconciled resources.
            self.usage.progress.retain(|task| {
                matches!(task.status, crate::DailyTaskStatus::Completed) || task.consumed_count > 0
            });
            self.plan = plan;
        }
        Ok(())
    }

}

pub(crate) struct DailyStore {
    path: PathBuf,
    region: ServerRegion,
    state: Checkpoint,
}

impl DailyStore {
    /// Open on an account handoff before reconciliation. A cold start must
    /// be able to settle the old day even after the clock crossed 05:00.
    pub fn open(base: &Path, owner: &AccountKey, utc_ms: u64) -> Result<Self, String> {
        if owner.account_id.trim().is_empty() {
            return Err("daily continuation requires a verified account".into());
        }
        let path = base
            .join("daily")
            .join(format!("{}.json", revision(owner)?));
        let region = owner.server;
        let state = match std::fs::read(&path) {
            Ok(data) => serde_json::from_slice(&data).map_err(|e| e.to_string())?,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                Checkpoint::new(server_day(region, utc_ms))
            }
            Err(err) => return Err(err.to_string()),
        };
        Ok(Self {
            path,
            region,
            state,
        })
    }

    pub fn state(&self) -> &Checkpoint {
        &self.state
    }

    /// Only publish a receipt, cursor or day change after the whole write succeeds.
    pub fn commit<T>(
        &mut self,
        update: impl FnOnce(&mut Checkpoint) -> Result<T, String>,
    ) -> Result<T, String> {
        let mut next = self.state.clone();
        let result = update(&mut next)?;
        if next != self.state {
            let json = serde_json::to_string(&next).map_err(|err| err.to_string())?;
            write_file_atomic(&self.path, &json)?;
            self.state = next;
        }
        Ok(result)
    }

    /// Start the tasks of today over. What they spent stays spent, and a task that
    /// still awaits a receipt keeps its row for the review.
    pub fn forget_progress(&mut self) -> Result<(), String> {
        self.commit(|state| {
            let DailyUsage { progress, pending, .. } = &mut state.usage;
            progress.retain(|task| pending.as_ref().is_some_and(|(kind, _)| *kind == task.kind));
            Ok(())
        })
    }

    /// Persist the chosen outcome before the journal releases its owner.
    /// A retry after a crash between these writes must agree with that outcome.
    pub fn review(
        &mut self,
        req: &crate::executor::PendingTxReview,
        completed: bool,
    ) -> Result<Vec<DailyTaskProgress>, String> {
        let key = &req.action_key;
        let id = revision((&req.instance_id, req.tx_id, key))?;
        self.commit(|state| {
            if let Some(previous) = state.reviews.get(&id) {
                if *previous != completed {
                    return Err("daily review outcome already recorded".into());
                }
                return Ok(());
            }
            if completed && state.usage.pending.is_none() {
                state.usage.restore_dispatch(key)?;
            }
            if state.usage.pending.is_some() && !state.usage.resolve_review(key, completed)? {
                return Err("daily review does not match the pending task".into());
            }
            state.reviews.insert(id, completed);
            Ok(())
        })?;
        Ok(self.state.usage.progress.clone())
    }

    /// Called at activation, configuration change and on a day boundary. A
    /// delayed date dialog has no independent authority to reset or start work.
    pub fn sync(&mut self, cfg: &AppConfig, utc_ms: u64, pending: bool) -> Result<bool, String> {
        if pending {
            return Err("settle pending receipt before daily continuation".into());
        }
        let day = server_day(self.region, utc_ms);
        self.commit(|state| {
            let rolled = day > state.day;
            if rolled {
                *state = Checkpoint::new(day);
            }
            state.configure(cfg)?;
            Ok(rolled)
        })
    }


}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DailyTaskKind, DailyTaskStatus};

    #[test]
    fn missing_dispatch_recovers_the_keyed_task_attempt_and_cost() {
        use DailyTaskKind::*;
        for (key, kind, rp, coins) in [
            ("daily-shop-3:7:25-Silver Clock", LimitedShop, 0, 25),
            ("daily-recovery-3-carrots-10-rp2", TeamTrials, 2, 0),
            ("daily-parfait-3-1", TeamTrials, 0, 0),
            ("daily-race-DailyRace-3", DailyRaces, 0, 0),
            ("daily-race-LegendRace-3", LegendRace, 0, 0),
        ] {
            let mut usage = DailyUsage::default();
            usage.restore_dispatch(key).unwrap();
            assert!(usage.resolve_review(key, true).unwrap());
            let row = &usage.progress[0];
            assert_eq!((row.kind, row.attempts, row.consumed_count), (kind, 3, 1));
            assert_eq!((usage.rp_spent, usage.shop_spent), (rp, coins));
        }
    }

    #[test]
    fn a_reset_keeps_the_task_that_awaits_its_receipt() {
        let base = std::env::temp_dir().join(format!("curren-forget-{}", crate::committer::boot_nonce()));
        let mut store = DailyStore::open(&base, &AccountKey::new(ServerRegion::Cn, "a"), 1).unwrap();
        let row = |kind| DailyTaskProgress { kind, status: DailyTaskStatus::Active, attempts: 1, consumed_count: 0 };
        store.state.usage.progress = vec![row(DailyTaskKind::TeamTrials), row(DailyTaskKind::LimitedShop)];
        store.state.usage.pending = Some((DailyTaskKind::LimitedShop, "daily-shop-1:4:25-item".into()));
        store.forget_progress().unwrap();
        assert_eq!(store.state.usage.progress, [row(DailyTaskKind::LimitedShop)]);
        store.state.usage.pending = None;
        store.forget_progress().unwrap();
        assert!(store.state.usage.progress.is_empty());
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn fields_and_tasks_of_an_older_version_do_not_hide_todays_spending() {
        let mut state = Checkpoint::new(3);
        state.usage.shop_spent = 25;
        state.usage.progress = vec![DailyTaskProgress {
            kind: DailyTaskKind::LimitedShop,
            status: DailyTaskStatus::Paused { reason: "manual".into() },
            attempts: 1,
            consumed_count: 1,
        }];
        let mut old = serde_json::to_value(&state).unwrap();
        old["queue_plan"] = "".into();
        old["queue"] = serde_json::Value::Null;
        old["drops"] = serde_json::json!([["a", "b"]]);
        let rows = old["usage"]["progress"].as_array_mut().unwrap();
        rows[0]["status"] = serde_json::json!({"status": "paused", "reason": "manual"});
        rows.push(serde_json::json!({
            "kind": "story_and_roulette", "status": {"status": "completed"}, "attempts": 1, "consumed_count": 0
        }));
        assert!(serde_json::from_value::<Checkpoint>(old.clone()).unwrap() == state);
        old["usage"]["progress"][0]["kind"] = "unheard_of".into();
        assert!(serde_json::from_value::<Checkpoint>(old.clone()).is_err());
        old["usage"].as_object_mut().unwrap().remove("shop_spent");
        assert!(serde_json::from_value::<Checkpoint>(old).is_err());
    }

    #[test]
    fn cold_dispatch_credits_only_the_reviewed_effect_once() {
        for (kind, key, rp, coins) in [
            (
                DailyTaskKind::TeamTrials,
                "daily-recovery-1-drink-1-1-rp2",
                2,
                0,
            ),
            (DailyTaskKind::LimitedShop, "daily-shop-1:4:25-item", 0, 25),
        ] {
            let usage = DailyUsage {
                pending: Some((kind, key.into())),
                progress: vec![DailyTaskProgress {
                    kind,
                    status: DailyTaskStatus::Active,
                    attempts: 1,
                    consumed_count: 0,
                }],
                ..Default::default()
            };
            for completed in [true, false] {
                let mut restored: DailyUsage =
                    serde_json::from_slice(&serde_json::to_vec(&usage).unwrap()).unwrap();
                assert!(!restored.resolve_review("unrelated", true).unwrap());
                assert!(restored.resolve_review(key, completed).unwrap());
                assert!(!restored.resolve_review(key, true).unwrap());
                assert_eq!(restored.progress[0].consumed_count, u32::from(completed));
                assert_eq!(
                    (restored.rp_spent, restored.shop_spent),
                    if completed { (rp, coins) } else { (0, 0) }
                );
            }
        }
    }
}
