use uma_core::SnapshotIdentity;

pub fn needs_first_win(debut_rank: Option<u8>) -> Option<bool> {
    debut_rank.filter(|&rank| rank > 0).map(|rank| rank != 1)
}

/// Tracks accepted race outcomes and the goal line. A retry prompt is not a final result.
#[derive(Debug, Default)]
pub struct FirstWinTracker {
    result: Option<(SnapshotIdentity, bool)>,
}

impl FirstWinTracker {
    pub fn record_result(&mut self, id: &SnapshotIdentity, turn: u16, rank: Option<u8>) {
        if let Some(pending) = needs_first_win(rank)
            && (turn == 12 || (turn > 12 && !pending))
        {
            self.result = Some((id.clone(), pending));
        }
    }

    /// What the game itself shows, which also covers wins the script did not see.
    pub fn record_known(&mut self, id: &SnapshotIdentity, missing: bool) {
        self.result = Some((id.clone(), missing));
    }

    pub fn outstanding(&self, id: &SnapshotIdentity) -> Option<bool> {
        let (owner, pending) = self.result.as_ref()?;
        (owner.instance_id == id.instance_id
            && owner.run_id == id.run_id
            && owner.source_epoch == id.source_epoch)
            .then_some(*pending)
    }
}

/// Within the configured lead window, a later qualifying opportunity can
/// defer today's inspection until the last five turns.
pub fn goal_in_window(turns_left: u16, lead_turns: u8, has_future_opportunity: bool) -> bool {
    lead_turns > 0
        && turns_left <= u16::from(lead_turns)
        && (!has_future_opportunity || turns_left <= 5)
}
