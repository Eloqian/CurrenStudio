//! Without an item to use, a start is asked for again only when the missing points are due.
use super::*;

/// The fixed text of this wait. Both watchdogs and recorders know it by this name.
pub const WAIT_NATURAL_TP_REASON: &str = "await natural TP";

/// The game returns one point every ten minutes, so this many of them are the longest wait.
const POINT_MS: u64 = 10 * 60_000;

#[derive(Debug)]
struct Hold {
    run_id: Option<String>,
    since_ms: u64,
    until_ms: u64,
    missing: Option<u16>,
    /// Balance that ends the wait early, for a page that shows it.
    enough: Option<u16>,
}

#[derive(Debug, Default)]
pub(in crate::scenarios) struct NaturalTp {
    hold: Option<Hold>,
    /// Points the last refusal named. The list of items does not repeat them.
    refused: Option<u16>,
}

/// A wait that is declared, so it is no stall.
pub(crate) fn declared_wait(intent: &ActionIntent) -> Option<&'static str> {
    let ActionIntent::Wait { reason, .. } = intent else { return None };
    [
        WAIT_NATURAL_TP_REASON, crate::scenarios::WAIT_OFFICIAL_AUTO_REASON,
        crate::daily_flow::WAIT_DAILY_DEFERRED, crate::WAIT_SERVER_MAINTENANCE,
    ].into_iter().find(|declared| reason == declared)
}

/// The dialog offers nothing these settings may use, so it is closed.
pub(crate) fn leaves_recovery(cfg: &PrepConfig, obs: &PrepObservation) -> bool {
    match cfg.tp_recovery {
        TpRecoveryPolicy::Wait => true,
        TpRecoveryPolicy::DrinkOnly => obs.drinks_depleted || obs.carrot_item_present,
    }
}

impl NaturalTp {
    /// While the script is paused the player can refill TP.
    pub(in crate::scenarios) fn end_hold(&mut self) {
        self.hold = None;
    }

    fn begin(&mut self, obs: &PrepObservation, missing: Option<u16>, now_ms: u64) {
        // An unread amount is at least one point. The game answers again after that.
        let points = u64::from(missing.unwrap_or(1));
        if self.hold.as_ref().is_none_or(|h| h.missing != missing) {
            tracing::info!(?missing, minutes = points * POINT_MS / 60_000, "waiting for natural TP");
        }
        self.hold = Some(Hold {
            run_id: obs.run_id.clone(),
            since_ms: now_ms,
            until_ms: now_ms + points * POINT_MS,
            missing,
            enough: None,
        });
    }

    /// Every hold ends by itself. The next start then shows whether the points are there.
    pub(in crate::scenarios) fn reason(
        &mut self,
        scene: SceneId,
        cfg: &PrepConfig,
        obs: &PrepObservation,
        now_ms: u64,
    ) -> Option<&'static str> {
        if !matches!(scene, SceneId::StaminaRecovery | SceneId::PrepConfirm | SceneId::PrepDeck) {
            return None;
        }
        // A factor reroll can end a career with the same dialog. It says nothing about the next start.
        if self.hold.as_ref().is_some_and(|hold| hold.run_id != obs.run_id) {
            self.end_hold();
        }
        let pending = |hold: &Hold| (hold.since_ms..hold.until_ms).contains(&now_ms);
        // The game can also open the item list or word this differently. A start that led here was
        // refused in any case, and asking again at once would never end.
        if scene == SceneId::StaminaRecovery {
            if obs.tp_missing.is_some() {
                self.refused = obs.tp_missing;
            }
            if leaves_recovery(cfg, obs)
                && (obs.tp_missing.is_some() || !self.hold.as_ref().is_some_and(pending))
            {
                let missing = self.refused.take();
                self.begin(obs, missing, now_ms);
            }
            return None;
        }
        if let Some(hold) = &mut self.hold
            && let Some((balance, missing)) = obs.current_tp.zip(hold.missing)
            && balance >= *hold.enough.get_or_insert(balance.saturating_add(missing))
        {
            hold.until_ms = hold.since_ms;
        }
        self.hold.as_ref().is_some_and(pending).then_some(WAIT_NATURAL_TP_REASON)
    }
}
