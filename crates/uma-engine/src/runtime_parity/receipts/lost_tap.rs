use super::TurnEvidence;
use crate::{CommittedSnapshot, ConsumableTx, ObservedControls};
use uma_core::{ConsumableKind, SceneId};
use uma_vision::{RerollCost, ScreenSnapshot, UniversalScreenHit as Modal};

/// The same patience as for a skill payment. Recorded rerolls were answered within 5 s.
const ANSWER_MS: u64 = 20_000;

/// A still page is read every 0.1 s, in recorded careers every 1.2 s at the slowest, and the lowest
/// capture rate is one picture a second. A longer gap was not watched: the computer slept, for example.
const PICTURE_GAP_MS: u64 = 2_000;

/// How long a page has stood still. Time without pictures does not count.
#[derive(Clone, Copy)]
pub(crate) struct Watched {
    since_ms: u64,
    last_ms: u64,
}

impl Watched {
    pub(crate) fn next(before: Option<Self>, at_ms: u64) -> Self {
        let since_ms = before
            .filter(|w| at_ms.checked_sub(w.last_ms).is_some_and(|gap| gap <= PICTURE_GAP_MS))
            .map_or(at_ms, |w| w.since_ms);
        Self { since_ms, last_ms: at_ms }
    }

    pub(crate) fn ms(self) -> u64 {
        self.last_ms - self.since_ms
    }
}

/// The counts a dialog prints: what is left or used, and the number of the attempt.
type Printed = (Option<u32>, Option<u32>);

/// A reroll for TP, an alarm or a drink that the game never took: the dialog that offered it
/// has stood still, with the same count, for as long as the server may need.
#[derive(Default)]
pub(crate) struct LostTaps {
    /// Transaction, what its dialog prints, and how long every picture has shown that.
    open: Option<(u64, Printed, Watched)>,
    /// Run and key of the tap that was already found lost. It is repeated once, a drink as often as
    /// its dialog shows the old stock.
    repeated: Option<(String, String)>,
}

/// The dialog on which this tap could still be made.
fn offered(tx: &ConsumableTx, scene: SceneId, controls: &ObservedControls) -> Option<Printed> {
    match (tx.kind, scene) {
        (ConsumableKind::RerollFactor, SceneId::FactorConfirm) => {
            // The question still prints what would be taken.
            let Some(Modal::FactorConfirmReroll { cost: RerollCost::Tp(tp), .. }) = controls.factor_modal else { return None };
            tx.action_key.strip_prefix("tp-reroll-")?.ends_with(&format!("-{tp}")).then_some((Some(tp), None))
        }
        (ConsumableKind::UseAlarmClock, SceneId::AlarmPrompt) => {
            let unused = match super::AlarmUse::parse(&tx.action_key)?.before {
                None => controls.alarm.free_daily_available,
                before => controls.alarm.used_in_run == before,
            };
            let open = unused && controls.alarm_button.is_some() && controls.continue_button.is_some();
            open.then(|| (controls.alarm.used_in_run.map(u32::from), None))
        }
        (ConsumableKind::UseStaminaItem, SceneId::StaminaRecovery) => {
            let (count, tp, stock) = controls.drink_offer?;
            tx.action_key.starts_with(&format!("prep-tp-drink-{count}-tp{tp}-")).then_some((Some(stock.into()), Some(count.into())))
        }
        _ => None,
    }
}

impl LostTaps {
    /// Any other picture starts the wait again, and so does time without pictures.
    pub(crate) fn observe(
        &mut self, tx: &ConsumableTx, game: &CommittedSnapshot, screen: &ScreenSnapshot,
        controls: &ObservedControls, at_ms: u64,
    ) -> Option<TurnEvidence> {
        let before = self.open.take();
        let printed = offered(tx, screen.scene, controls).filter(|_| screen.stable && game.fresh)?;
        let same = before.filter(|&(id, was, _)| (id, was) == (tx.tx_id, printed)).map(|(.., watched)| watched);
        let watched = Watched::next(same, at_ms);
        self.open = Some((tx.tx_id, printed, watched));
        let owner = (game.identity.run_id.clone(), tx.action_key.clone());
        if watched.ms() < ANSWER_MS || (tx.kind != ConsumableKind::UseStaminaItem && self.repeated.as_ref() == Some(&owner)) {
            return None;
        }
        self.repeated = Some(owner);
        Some(TurnEvidence::LostTap(tx.action_key.clone()))
    }
}
