//! Three-state recovery ledger strictly scoped to irreversible consumable actions (P0-5).

use serde::{Deserialize, Serialize};
use thiserror::Error;
use uma_core::{CommitSeq, ConsumableKind};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TxState {
    Intended,
    Dispatched,
    Reconciled,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConsumableTx {
    pub tx_id: u64,
    pub kind: ConsumableKind,
    pub action_key: String,
    pub commit_seq: CommitSeq,
    pub state: TxState,
    pub receipt_note: Option<String>,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum LedgerError {
    #[error("consumable transaction #{tx_id} ({action_key}) is still pending reconciliation; refuse duplicate dispatch")]
    PendingConflict { tx_id: u64, action_key: String },
    #[error("transaction #{0} not found or invalid state transition")]
    InvalidTransition(u64),
}

#[derive(Debug, Default)]
pub struct ConsumableLedger {
    next_id: u64,
    active: Option<ConsumableTx>,
    history: Vec<ConsumableTx>,
}

impl ConsumableTx {
    /// A training or a sport swap costs nothing outside its own turn, so the
    /// game's next page tells everything a restarted session has to know.
    pub(crate) fn settles_on_sight(&self) -> bool {
        match self.kind {
            ConsumableKind::CommitTraining => true,
            ConsumableKind::UseScenarioItem => self.action_key.starts_with("uaf-consult-"),
            _ => false,
        }
    }
}

impl ConsumableLedger {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn active(&self) -> Option<&ConsumableTx> {
        self.active.as_ref()
    }

    pub fn history(&self) -> &[ConsumableTx] {
        &self.history
    }

    pub fn begin_intended(
        &mut self,
        kind: ConsumableKind,
        action_key: impl Into<String>,
        commit_seq: CommitSeq,
    ) -> Result<&ConsumableTx, LedgerError> {
        if let Some(existing) = &self.active {
            return Err(LedgerError::PendingConflict {
                tx_id: existing.tx_id,
                action_key: existing.action_key.clone(),
            });
        }
        self.next_id += 1;
        let tx = ConsumableTx {
            tx_id: self.next_id,
            kind,
            action_key: action_key.into(),
            commit_seq,
            state: TxState::Intended,
            receipt_note: None,
        };
        self.active = Some(tx);
        Ok(self.active.as_ref().expect("just inserted"))
    }

    pub fn mark_dispatched(&mut self, tx_id: u64) -> Result<&ConsumableTx, LedgerError> {
        let Some(tx) = &mut self.active else {
            return Err(LedgerError::InvalidTransition(tx_id));
        };
        if tx.tx_id != tx_id || tx.state != TxState::Intended {
            return Err(LedgerError::InvalidTransition(tx_id));
        }
        tx.state = TxState::Dispatched;
        Ok(tx)
    }

    pub fn mark_reconciled(
        &mut self,
        tx_id: u64,
        receipt_note: impl Into<String>,
    ) -> Result<ConsumableTx, LedgerError> {
        let Some(mut tx) = self.active.take() else {
            return Err(LedgerError::InvalidTransition(tx_id));
        };
        if tx.tx_id != tx_id {
            self.active = Some(tx);
            return Err(LedgerError::InvalidTransition(tx_id));
        }
        tx.state = TxState::Reconciled;
        tx.receipt_note = Some(receipt_note.into());
        self.history.push(tx.clone());
        Ok(tx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_duplicate_consumable_until_reconciled() {
        let mut ledger = ConsumableLedger::new();
        let tx_id = ledger
            .begin_intended(ConsumableKind::PurchaseSkill, "skill_batch_1", CommitSeq(5))
            .unwrap()
            .tx_id;
        ledger.mark_dispatched(tx_id).unwrap();

        let dup = ledger.begin_intended(ConsumableKind::PurchaseSkill, "skill_batch_1", CommitSeq(5));
        assert!(matches!(dup, Err(LedgerError::PendingConflict { .. })));

        let done = ledger
            .mark_reconciled(tx_id, "PT dropped 420 -> 180; 2 skills learned")
            .unwrap();
        assert_eq!(done.state, TxState::Reconciled);
        assert!(ledger.active().is_none());

        assert!(
            ledger
                .begin_intended(ConsumableKind::CommitTraining, "train_speed", CommitSeq(6))
                .is_ok()
        );
    }
}
