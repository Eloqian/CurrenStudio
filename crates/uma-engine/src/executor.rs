//! Durable handoff from a committed observation to a single device input.
use std::fs::{File, OpenOptions};
use std::io::{self, BufRead, BufReader, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use thiserror::Error;
use uma_core::{
    ActionIntent, CommitSeq, ConsumableKind, DeviceError, DevicePort, InputLease, SceneId,
    SnapshotIdentity,
};
use uma_vision::ScreenSnapshot;

use crate::{
    CommitError, ConsumableLedger, ConsumableTx, EngineService, FlowDecision, LedgerError,
    StateCommitter,
};

mod resume;
mod review;
pub use review::{PendingTxResolution, PendingTxReview, ReviewError};

#[derive(Debug, Error)]
pub enum ExecutionError {
    #[error("HUD owns the input lease")]
    HudReadOnly,
    #[error("Review the legacy ADB spend and reconnect to use the canonical VM journal")]
    LegacyReviewOnly,
    #[error("touch target has no settled, recognized screen")]
    Unobserved,
    #[error(transparent)]
    Commit(#[from] CommitError),
    #[error(transparent)]
    Device(#[from] DeviceError),
    #[error(transparent)]
    Ledger(#[from] LedgerError),
    #[error("ledger journal: {0}")]
    Journal(#[from] io::Error),
    #[error("receipt must identify a newer observation of this instance and run")]
    UnverifiedReceipt,
    #[error("device transition in progress")]
    DeviceBusy,
    #[error("device executor is already attached")]
    AlreadyAttached,
    #[error("no device executor attached")]
    Detached,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
enum Record {
    Intended {
        identity: SnapshotIdentity,
        #[serde(default)]
        boot: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        account_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        region: Option<uma_core::ServerRegion>,
        kind: ConsumableKind,
        action_key: String,
    },
    Dispatched {
        tx_id: u64,
        device_error: Option<String>,
    },
    Reconciled {
        tx_id: u64,
        receipt: String,
    },
}

/// The exclusive file lock spans both recovery and dispatch.
pub struct LedgerJournal {
    file: File,
    write_failed: bool,
    origin: Option<SnapshotIdentity>,
    same_boot: bool,
    account_id: Option<String>,
    region: Option<uma_core::ServerRegion>,
}

impl LedgerJournal {
    fn open(path: &Path, ledger: &mut ConsumableLedger) -> Result<Self, ExecutionError> {
        let mut file = OpenOptions::new()
            .read(true)
            .write(true)
            .truncate(false)
            .create(true)
            .open(path)?;
        file.try_lock().map_err(io::Error::from)?;
        let mut reader = BufReader::new(&file);
        let mut bytes = Vec::new();
        let mut offset = 0;
        let mut origin = None;
        let mut same_boot = false;
        let mut account_id = None;
        let mut region = None;
        loop {
            bytes.clear();
            if reader.read_until(b'\n', &mut bytes)? == 0 {
                break;
            }
            if bytes.last() != Some(&b'\n') {
                // Dispatch is permitted only after a whole newline-terminated intent is synced.
                file.set_len(offset)?;
                file.sync_all()?;
                break;
            }
            match serde_json::from_slice(&bytes).map_err(io::Error::other)? {
                Record::Intended {
                    identity,
                    boot,
                    account_id: owner,
                    region: owner_region,
                    kind,
                    action_key,
                } => {
                    ledger.begin_intended(kind, action_key, identity.commit_seq)?;
                    // Older journals and other processes have no proven continuity.
                    // Keep the ledger pending, but never authorize an automatic receipt.
                    same_boot = boot.as_deref() == Some(crate::committer::boot_nonce());
                    origin = Some(identity);
                    account_id = owner;
                    region = owner_region;
                }
                Record::Dispatched { tx_id, .. } => {
                    ledger.mark_dispatched(tx_id)?;
                }
                Record::Reconciled { tx_id, receipt } => {
                    ledger.mark_reconciled(tx_id, receipt)?;
                    origin = None;
                    account_id = None;
                    region = None;
                }
            }
            offset += bytes.len() as u64;
        }
        file.seek(SeekFrom::End(0))?;
        Ok(Self {
            file,
            write_failed: false,
            origin, same_boot, account_id, region,
        })
    }

    fn append(&mut self, record: Record) -> io::Result<()> {
        if self.write_failed {
            return Err(io::Error::other("reopen journal after an incomplete write"));
        }
        let mut line = serde_json::to_vec(&record)?;
        line.push(b'\n');
        let result = self
            .file
            .write_all(&line)
            .and_then(|()| self.file.sync_all());
        self.write_failed = result.is_err();
        result
    }
}

pub struct ActionExecutor<D: DevicePort + ?Sized> {
    device: Arc<D>,
    legacy_review_only: bool,
    unverified_legacy_endpoint: bool,
    ledger: ConsumableLedger,
    journal: LedgerJournal,
    receipt_after: CommitSeq,
    receipt_after_frame: Option<u64>,
    /// The active transaction predates the latest start or attachment.
    resumed: bool,
}

impl<D: DevicePort + ?Sized> ActionExecutor<D> {
    pub fn open(
        device: Arc<D>,
        path: &Path,
        authority: &StateCommitter,
    ) -> Result<Self, ExecutionError> {
        let mut ledger = ConsumableLedger::new();
        let journal = LedgerJournal::open(path, &mut ledger)?;
        // After restart the authority may have a new sequence space. Require an observation
        // committed after recovery, even when an earlier snapshot is already cached.
        let receipt_after = authority
            .latest()
            .map_or(CommitSeq(0), |s| s.identity.commit_seq);
        Ok(Self {
            device,
            resumed: ledger.active().is_some(),
            legacy_review_only: false,
            unverified_legacy_endpoint: false,
            ledger,
            journal,
            receipt_after,
            receipt_after_frame: None,
        })
    }

    pub fn ledger(&self) -> &ConsumableLedger {
        &self.ledger
    }

    pub(crate) fn pending_review_owner(&self) -> Option<(String, bool)> {
        self.ledger.active()?;
        self.journal
            .origin
            .as_ref()
            .map(|id| (id.instance_id.clone(), self.unverified_legacy_endpoint))
    }

    pub(crate) fn ensure_automation(&self) -> Result<(), ExecutionError> {
        if self.legacy_review_only {
            return Err(ExecutionError::LegacyReviewOnly);
        }
        Ok(())
    }

    pub(crate) fn journal_region(&self) -> Option<uma_core::ServerRegion> {
        self.journal.region
    }

    pub(crate) fn verified_close_target(&self) -> Option<(i32,String,i32)> {
        self.device.verified_close_target()
    }

    pub(crate) fn close_connected_app(&self) -> Result<(), DeviceError> {
        self.device.close_connected_app()
    }

    pub(crate) fn device(&self) -> Arc<D> {
        Arc::clone(&self.device)
    }

    pub fn relaunch_app(&self, package: &str) -> Result<(), uma_core::DeviceError> {
        self.device.relaunch_app(package)
    }

    pub fn execute(
        &mut self,
        authority: &StateCommitter,
        expected: &SnapshotIdentity,
        screen: &ScreenSnapshot,
        intent: &ActionIntent,
    ) -> Result<(), ExecutionError> {
        self.execute_for_account(authority, expected, screen, intent, None, None)
    }

    fn should_dispatch(
        &self,
        authority: &StateCommitter,
        expected: &SnapshotIdentity,
        screen: &ScreenSnapshot,
        intent: &ActionIntent,
    ) -> Result<bool, ExecutionError> {
        self.ensure_automation()?;
        if authority.input_lease() != InputLease::Auto {
            return Err(ExecutionError::HudReadOnly);
        }
        if matches!(
            intent,
            ActionIntent::Wait { .. } | ActionIntent::Stop { .. }
        ) {
            return Ok(false);
        }
        authority.current(expected)?;
        if !screen.stable || screen.scene == SceneId::Unknown {
            return Err(ExecutionError::Unobserved);
        }
        Ok(true)
    }

    pub(crate) fn execute_for_account(
        &mut self,
        authority: &StateCommitter,
        expected: &SnapshotIdentity,
        screen: &ScreenSnapshot,
        intent: &ActionIntent,
        account: Option<&str>,
        region: Option<uma_core::ServerRegion>,
    ) -> Result<(), ExecutionError> {
        if !self.should_dispatch(authority, expected, screen, intent)? {
            return Ok(());
        }
        let dispatch = || {
            self.device
                .dispatch_frame_input(screen.frame_id, intent, &authority.cancel_input)
        };
        if let ActionIntent::ConsumableTap {
            consumable,
            action_key,
            ..
        } = intent
        {
            let origin = expected;
            let tx = self
                .ledger
                .begin_intended(*consumable, action_key, origin.commit_seq)?;
            let tx_id = tx.tx_id;
            self.journal.append(Record::Intended {
                identity: origin.clone(),
                boot: Some(crate::committer::boot_nonce().to_owned()),
                account_id: account.map(str::to_owned),
                region,
                kind: tx.kind,
                action_key: tx.action_key.clone(),
            })?;
            self.journal.origin = Some(origin.clone());
            self.journal.same_boot = true;
            self.journal.account_id = account.map(str::to_owned);
            self.journal.region = region;
            self.receipt_after = origin.commit_seq;
            self.receipt_after_frame = Some(screen.frame_id);
            self.resumed = false;
            let result = match dispatch() {
                Err(err) if err.is_definitive_pre_contact() => {
                    // A proven non-delivery resolves the intent without a dispatch record.
                    self.commit_reconciled(tx_id, &err.to_string())?;
                    return Err(err.into());
                }
                result => result,
            };
            // A device error can follow delivery. Persist the attempt and await reconciliation.
            self.ledger.mark_dispatched(tx_id)?;
            self.journal.append(Record::Dispatched {
                tx_id,
                device_error: result.as_ref().err().map(ToString::to_string),
            })?;
            result?;
        } else {
            dispatch()?;
        }
        Ok(())
    }

    fn matches_origin(&self, observed: &SnapshotIdentity) -> bool {
        self.journal.same_boot && self.journal.origin.as_ref().is_some_and(|id| {
            id.instance_id == observed.instance_id
                && id.run_id == observed.run_id
                && id.source_epoch == observed.source_epoch
        })
    }

    fn commit_reconciled(
        &mut self,
        tx_id: u64,
        receipt: &str,
    ) -> Result<ConsumableTx, ExecutionError> {
        self.journal.append(Record::Reconciled {
            tx_id,
            receipt: receipt.into(),
        })?;
        self.journal.origin = None;
        self.journal.account_id = None;
        self.journal.region = None;
        self.receipt_after_frame = None;
        Ok(self.ledger.mark_reconciled(tx_id, receipt)?)
    }

    /// The caller verifies the game-specific outcome on this observation (e.g. learned skill ID).
    pub fn reconcile(
        &mut self,
        authority: &StateCommitter,
        observed: &SnapshotIdentity,
        tx_id: u64,
        receipt: &str,
    ) -> Result<ConsumableTx, ExecutionError> {
        authority.current(observed)?;
        if self.ledger.active().map(|tx| tx.tx_id) != Some(tx_id) {
            return Err(LedgerError::InvalidTransition(tx_id).into());
        }
        if !self.matches_origin(observed)
            || observed.commit_seq <= self.receipt_after
            || receipt.trim().is_empty()
        {
            return Err(ExecutionError::UnverifiedReceipt);
        }
        self.commit_reconciled(tx_id, receipt)
    }

    /// Reconciles post-career visual consumables (e.g., SkillPurchase or FactorResult
    /// rerolls after career `commit_seq` stops advancing) once a newer settled frame is observed.
    pub fn reconcile_visual(
        &mut self,
        authority: &StateCommitter,
        observed: &SnapshotIdentity,
        screen: &ScreenSnapshot,
        tx_id: u64,
        receipt: &str,
    ) -> Result<ConsumableTx, ExecutionError> {
        authority.current(observed)?;
        if self.ledger.active().map(|tx| tx.tx_id) != Some(tx_id) {
            return Err(LedgerError::InvalidTransition(tx_id).into());
        }
        if !self.matches_origin(observed)
            || receipt.trim().is_empty()
            || !screen.stable
            || screen.scene == SceneId::Unknown
            || !self
                .receipt_after_frame
                .is_some_and(|after| screen.frame_id > after)
        {
            return Err(ExecutionError::UnverifiedReceipt);
        }
        self.commit_reconciled(tx_id, receipt)
    }
}

impl EngineService {
    pub fn attach_device(
        &self,
        device: Arc<dyn DevicePort>,
        path: &Path,
    ) -> Result<(), ExecutionError> {
        let _lifecycle = self.reserve_device().map_err(|_| ExecutionError::DeviceBusy)?;
        if self.executor.lock().expect("executor mutex poisoned").is_some() {
            return Err(ExecutionError::AlreadyAttached);
        }
        let path = self.device_ledger_path(path)?;
        let next = {
            let authority = self.committer.read().expect("committer rwlock poisoned");
            ActionExecutor::open(device, &path, &authority)?
        };
        let _step = self.frame_step.lock().expect("frame step poisoned");
        self.pause_on_recovered_spend(&next);
        *self.executor.lock().expect("executor mutex poisoned") = Some(next);
        self.notify_state_change();
        Ok(())
    }

    pub fn execute_decision(
        &self,
        decision: &FlowDecision,
        screen: &ScreenSnapshot,
    ) -> Result<(), ExecutionError> {
        if screen.frame_id != decision.frame_id {
            return Err(ExecutionError::Unobserved);
        }
        let _step = self.frame_step.lock().expect("frame step poisoned");
        let region = uma_core::ServerRegion::Cn;
        let account = self.runtime.lock().expect("runtime mutex poisoned").account_id.clone();
        let authority = self.committer.read().expect("committer rwlock poisoned");
        let result = self
            .executor
            .lock()
            .expect("executor mutex poisoned")
            .as_mut()
            .ok_or(ExecutionError::Detached)?
            .execute_for_account(&authority, &decision.identity, screen, &decision.intent, account.as_deref(), Some(region));
        if matches!(decision.intent, ActionIntent::ConsumableTap { .. }) {
            self.notify_state_change();
        }
        result
    }

    pub fn reconcile_action(
        &self,
        observed: &SnapshotIdentity,
        tx_id: u64,
        receipt: &str,
    ) -> Result<ConsumableTx, ExecutionError> {
        let authority = self.committer.read().expect("committer rwlock poisoned");
        let tx = self
            .executor
            .lock()
            .expect("executor mutex poisoned")
            .as_mut()
            .ok_or(ExecutionError::Detached)?
            .reconcile(&authority, observed, tx_id, receipt)?;
        self.notify_state_change();
        Ok(tx)
    }
}

#[cfg(test)]
#[path = "executor_recovery_tests.rs"]
mod recovery_tests;

#[cfg(test)]
#[path = "executor/recovery_tests.rs"]
mod legacy_recovery_tests;

#[cfg(test)]
#[path = "journal_delivery_tests.rs"]
mod delivery_tests;
