//! Settle a training or sport swap left over from before the latest start.
use super::*;

impl<D: DevicePort + ?Sized> ActionExecutor<D> {
    /// Input ownership may have changed hands since the pending dispatch,
    /// or the game itself was started again.
    pub(crate) fn note_start(&mut self) {
        self.resumed = self.ledger.active().is_some();
    }

    /// The spinner or the dialog of a lost connection is over the page. The game
    /// may still send the action, so the page behind says nothing until later.
    pub(crate) fn note_request_open(&mut self, frame_id: u64) {
        if let Some(sent) = &mut self.receipt_after_frame {
            *sent = frame_id;
        }
    }

    /// A tap can fall on a dialog that just closed. If the page that offered it
    /// is still open this long afterwards, its state decides as after a restart.
    pub(crate) fn note_unanswered(&mut self, screen: &ScreenSnapshot) {
        let patience = match screen.scene {
            uma_core::SceneId::UafConsultation => 60,
            uma_core::SceneId::Training => 160,
            _ => return,
        };
        self.resumed |= self.receipt_after_frame.is_some_and(|sent| screen.frame_id >= sent + patience);
    }

    pub(crate) fn resumed_on_sight(&self) -> bool {
        self.resumed
            && !self.legacy_review_only
            && self.ledger.active().is_some_and(ConsumableTx::settles_on_sight)
    }

    /// The run and boot may differ. The device and a newer observation may not.
    pub(crate) fn settle_on_sight(
        &mut self,
        authority: &StateCommitter,
        observed: &SnapshotIdentity,
        tx_id: u64,
        receipt: &str,
    ) -> Result<ConsumableTx, ExecutionError> {
        authority.current(observed)?;
        if !self.resumed_on_sight()
            || self.ledger.active().map(|tx| tx.tx_id) != Some(tx_id)
            || self.journal.origin.as_ref().is_none_or(|id| id.instance_id != observed.instance_id)
            || observed.commit_seq <= self.receipt_after
        {
            return Err(ExecutionError::UnverifiedReceipt);
        }
        self.commit_reconciled(tx_id, receipt)
    }
}
