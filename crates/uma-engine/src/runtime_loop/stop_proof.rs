//! The one place where an unreadable or unresolved page may end a session.
use super::dispatch::FrameOutcome;
use crate::runtime_parity::state::RuntimeController;
use uma_core::{ActionIntent, SceneId};

/// Page animations settle well within this time.
const PROOF_MS: u64 = 4_000;
const PROOF_FRAMES: u8 = 5;
const STALLED: &str = "critical_stall_requires_restart_or_pause";

#[derive(Debug, Default)]
pub struct StopProof {
    /// Reason, first seen, pictures.
    seen: Option<(String, u64, u8)>,
    /// The causes that already restarted the game since the last confirmed advance.
    restarted: Vec<String>,
    /// Cause of a restart that has not reached the device yet.
    proposed: Option<String>,
}

impl StopProof {
    /// One picture can be mid-animation. A stop counts once fresh pictures
    /// keep giving the same reason and no action resolved it.
    fn proven(&mut self, reason: &str, now_ms: u64) -> bool {
        let same = self.seen.take().filter(|(seen, ..)| seen == reason);
        let (_, since, frames) = same.unwrap_or_else(|| (reason.into(), now_ms, 0));
        let proven = frames + 1 >= PROOF_FRAMES && now_ms.saturating_sub(since) >= PROOF_MS;
        self.seen = (!proven).then(|| (reason.into(), since, frames + 1));
        proven
    }

    /// A restart brings back the same page, so a cause it did not remove needs a person.
    fn may_restart(&self, cause: &str) -> bool {
        !self.restarted.iter().any(|c| c == cause)
    }

    pub(super) fn note_restart(&mut self, sent: bool) {
        if let Some(cause) = self.proposed.take().filter(|_| sent) {
            self.restarted.push(cause);
        }
    }
}

/// A new picture cannot repair missing installation data, a failed search, or history
/// the game no longer displays. Before the first inheritance the caps still tell the stars.
fn can_read_turn(rt: &RuntimeController) -> bool {
    let before_inheritance = rt.recovery.turn().is_some_and(|t| t < crate::vision_aptitudes::INHERITANCE_TURNS[0]);
    rt.vision_tracker.uaf.reading.missing.iter().filter(|m| m.blocking).all(|m| match m.code.as_str() {
        "blue_factors" => before_inheritance,
        crate::vision_uaf_reading::TOURNAMENT_WINS_LOST | "model_unavailable" | "no_legal_actions"
        | "model_inference_failed" | "game_data_missing" | "support_card_effects" => false,
        _ => true,
    })
}

/// Forget previews from a session that is being restarted. The turn, action
/// receipts and skill points already spent still belong to this career.
pub(super) fn reset_for_restart(rt: &mut RuntimeController, cause: &str) {
    rt.vision_skill_shop.restart_scan();
    if cause != "uaf_input_incomplete" {
        return;
    }
    // A conflicting consultation can still have a decision from the old colors.
    rt.router.uaf.clear_uncommitted();
    rt.vision_sweeper.reset();
    let tracker = &mut rt.vision_tracker;
    tracker.forget_board();
    if let Some(board) = &mut tracker.bundle {
        (board.lobby_vital, board.lobby_vital_pct) = (None, None);
    }
    let uaf = &mut tracker.uaf;
    uaf.reading.reread = false;
    uaf.reading.missing.clear();
    uaf.history.panel_peek_attempted_key = None;
    uaf.conditions = Default::default();
    uaf.outing = Default::default();
    uaf.deck_attempts = 0;
    uaf.deck_menu_open = false;
    uaf.overview_peek_active = false;
    uaf.overview_seen_ms = None;
}

/// Look again, then restart the game and resume, and only then pause.
pub(super) fn settle(rt: &mut RuntimeController, outcome: &mut FrameOutcome, restart: bool, now_ms: u64) {
    let reason = match &outcome.intent {
        ActionIntent::Stop { reason } => reason.clone(),
        ActionIntent::Wait { .. } => return,
        _ => {
            rt.recovery.stops.seen = None;
            return;
        }
    };
    let unproven = crate::capture_loop::stop_needs_proof(&reason);
    if unproven && !rt.recovery.stops.proven(&reason, now_ms) {
        rt.router.retract_stop();
        outcome.intent = ActionIntent::Wait { ms: 0, reason: "recheck before stopping".into() };
        outcome.decision = None;
        return;
    }
    if !restart || (!unproven && reason != STALLED) {
        return;
    }
    let code = match reason.as_str() {
        crate::vision_skill_shop::LIST_UNREAD => "skill_list_unread",
        _ => crate::capture_loop::reason_code(&reason),
    };
    let cause = match code {
        // The player's question or a missing trainee, parent or card stays the same.
        "operator_required" | "trainee_missing" | "parent_missing" | "borrow_card_missing" => return,
        // Different missing numbers on one board cannot grant endless restarts.
        "uaf_input_incomplete" if !can_read_turn(rt) => return,
        "uaf_input_incomplete" => code.into(),
        "watchdog_stall" => {
            let page = outcome.stall.as_ref().map(|s| s.scene).or(rt.recovery.previous_scene());
            format!("{reason} on {page:?}")
        }
        _ => reason,
    };
    let next = restart_once(rt, cause, now_ms);
    if matches!(next.intent, ActionIntent::Stop { .. }) {
        return;
    }
    rt.router.retract_stop();
    *outcome = FrameOutcome { daily_progress: outcome.daily_progress.take(), daily_active: outcome.daily_active, restart_reason: Some(code), ..next };
}

/// The same second look for a dialog that only a person can settle. Any other page in between
/// ends the proof, an unread picture does not. A restart would not help, and after a login
/// elsewhere it would take the account back.
pub(super) fn settle_notice(
    rt: &mut RuntimeController, outcome: &mut FrameOutcome, shown: bool, scene: SceneId, now_ms: u64,
) {
    if shown {
        settle(rt, outcome, false, now_ms);
    } else if scene != SceneId::Unknown && rt.recovery.stops.seen.as_ref().is_some_and(|(reason, ..)| crate::HELD_NOTICES.contains(&reason.as_str())) {
        rt.recovery.stops.seen = None;
    }
}

/// Restart unless this cause already restarted the game without progress.
fn restart_once(rt: &mut RuntimeController, cause: String, now_ms: u64) -> FrameOutcome {
    let turn = rt.recovery.turn();
    let next = super::recovery::relaunch_outcome(rt, now_ms);
    // The game is still starting after the last restart.
    if next.relaunch_package.is_none() && matches!(next.intent, ActionIntent::Wait { .. }) {
        return next;
    }
    let helped = rt.recovery.stops.may_restart(&cause);
    if let Some(emulator) = restart_emulator(rt, !helped || next.relaunch_package.is_none()) {
        return emulator;
    }
    if !helped {
        tracing::warn!(%cause, ?turn, "a restart did not help, pausing");
        return FrameOutcome::simple(None, ActionIntent::Stop { reason: STALLED.into() }, None);
    }
    if next.relaunch_package.is_some() {
        tracing::warn!(%cause, ?turn, "restarting the game");
        rt.recovery.stops.proposed = Some(cause);
    }
    next
}

/// The restarted game stood still without a known page, so another restart of it is useless.
fn restart_emulator(rt: &RuntimeController, refused: bool) -> Option<FrameOutcome> {
    rt.recovery.emulator_due(refused).then(|| {
        tracing::warn!(turn = ?rt.recovery.turn(), "the restarted game does not start, restarting the emulator");
        FrameOutcome { restart_emulator: true, ..FrameOutcome::wait(super::emulator::RESTART_EMULATOR) }
    })
}

/// The watchdog found no progress. Daily tasks keep one turn for days and have their own deadlines.
pub(super) fn restart_stalled(rt: &mut RuntimeController, now_ms: u64) -> FrameOutcome {
    if rt.recovery.game_closed() {
        return super::recovery::relaunch_outcome(rt, now_ms);
    }
    if rt.daily.is_some() || rt.standalone.is_some() {
        let next = super::recovery::relaunch_outcome(rt, now_ms);
        let refused = matches!(next.intent, ActionIntent::Stop { .. });
        return restart_emulator(rt, refused).unwrap_or(next);
    }
    let cause = rt.recovery.stall_cause();
    restart_once(rt, cause, now_ms)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reason_needs_time_and_fresh_pictures() {
        let mut stops = StopProof::default();
        for (at, proven) in [(0, false), (100, false), (200, false), (300, false), (3_900, false), (4_000, true)] {
            assert_eq!(stops.proven("page", at), proven, "{at}");
        }
        assert!(!stops.proven("page", 4_100));
        assert!(!stops.proven("other", 9_000));
        assert!(!stops.proven("page", 9_100));
    }

    #[test]
    fn a_search_without_an_answer_pauses_by_name_and_restarts_nothing() {
        let mut rt = RuntimeController::from_config(&uma_core::AppConfig::default());
        rt.recovery.bind_app("game", 0);
        let mut needs = crate::vision_uaf_reading::ReadingNeeds::default();
        needs.model_failure("uaf_search_no_answer");
        let reason = format!("uaf_input_incomplete:{}", needs.raw.join(","));
        assert_eq!(reason, "uaf_input_incomplete:uaf_search_no_answer");
        // Asking again would keep the turn waiting for minutes, so the first picture decides.
        let mut outcome = FrameOutcome::simple(None, ActionIntent::Stop { reason: reason.clone() }, None);
        settle(&mut rt, &mut outcome, true, 1_000);
        assert!(matches!(&outcome.intent, ActionIntent::Stop { reason: kept } if *kept == reason));
        assert!(outcome.relaunch_package.is_none() && !outcome.restart_emulator);
    }

    #[test]
    fn a_question_for_the_player_restarts_nothing() {
        let mut rt = RuntimeController::from_config(&uma_core::AppConfig::default());
        rt.recovery.bind_app("game", 0);
        let reason = crate::vision_race::CONSECUTIVE_UNDECIDED;
        for n in 1..=5 {
            let mut outcome = FrameOutcome::simple(None, ActionIntent::Stop { reason: reason.into() }, None);
            settle(&mut rt, &mut outcome, true, n * 1_000);
            assert!(outcome.relaunch_package.is_none() && !outcome.restart_emulator);
            assert_eq!(matches!(&outcome.intent, ActionIntent::Stop { reason: kept } if kept == reason), n == 5, "{n}");
        }
    }

    #[test]
    fn alternating_causes_get_one_restart_each_per_turn() {
        let mut rt = RuntimeController::from_config(&Default::default());
        rt.recovery.note_turn("run", 7);
        let stops = &mut rt.recovery.stops;
        for cause in ["page", "other"] {
            assert!(stops.may_restart(cause));
            stops.proposed = Some(cause.into());
            // Nothing is spent until the restart is sent.
            assert!(stops.may_restart(cause));
            stops.note_restart(false);
            assert!(stops.proposed.is_none() && stops.may_restart(cause));
            stops.proposed = Some(cause.into());
            stops.note_restart(true);
        }
        assert!(!stops.may_restart("page") && !stops.may_restart("other"));
        rt.recovery.note_turn("run", 8);
        let stops = &mut rt.recovery.stops;
        assert!(stops.may_restart("page") && stops.may_restart("other"));
        stops.proposed = Some("page".into());
        stops.note_restart(true);
        assert!(!stops.may_restart("page") && stops.may_restart("other"));
    }
}

#[cfg(test)]
mod reading_tests;
