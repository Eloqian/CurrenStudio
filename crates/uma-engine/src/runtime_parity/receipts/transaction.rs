use crate::CommittedSnapshot;
use uma_core::{ConsumableKind, SceneId};

/// The clock an action key names: `free-alarm-{turn}` or `alarm-{turn}-{before}`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct AlarmUse {
    pub turn: u16,
    /// Retries of this career before a stored clock. The free one does not say.
    pub before: Option<u8>,
}

impl AlarmUse {
    pub(crate) fn parse(key: &str) -> Option<Self> {
        if let Some(turn) = key.strip_prefix("free-alarm-") {
            return Some(Self { turn: turn.parse().ok()?, before: None });
        }
        let (turn, before) = key.strip_prefix("alarm-")?.split_once('-')?;
        Some(Self { turn: turn.parse().ok()?, before: Some(before.parse().ok()?) })
    }
}

pub(crate) struct ReconciledTx {
    pub kind: ConsumableKind,
    pub action_key: String,
    pub alarm: Option<AlarmUse>,
    pub uaf_consult_key: Option<String>,
    /// Settled by where a restarted session found the game.
    pub sighted: Option<Sighted>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Sighted {
    TurnOver,
    /// The page that offered the tap is still open, so the tap never landed.
    NotApplied,
}

impl ReconciledTx {
    pub(crate) fn on_sight(tx: &crate::ConsumableTx, sighted: Sighted) -> Self {
        Self {
            kind: tx.kind,
            action_key: tx.action_key.clone(),
            alarm: None,
            uaf_consult_key: None,
            sighted: Some(sighted),
        }
    }

    pub(crate) fn for_receipt(tx: &crate::ConsumableTx, game: &CommittedSnapshot, scene: SceneId) -> Option<Self> {
        let key = &tx.action_key;
        let mut receipt = Self {
            kind: tx.kind,
            action_key: tx.action_key.clone(),
            alarm: None,
            uaf_consult_key: (tx.kind == ConsumableKind::UseScenarioItem
                && key.starts_with("uaf-consult-"))
            .then(|| key.clone()),
            sighted: None,
        };
        if tx.kind == ConsumableKind::UseAlarmClock {
            let turn = game.valid_turn()?;
            // Only the lobby can still answer for a race of an earlier date.
            receipt.alarm = Some(AlarmUse::parse(key)
                .filter(|used| used.turn == turn || scene == SceneId::CultivationLobby && used.turn < turn)?);
        }
        Some(receipt)
    }
}
