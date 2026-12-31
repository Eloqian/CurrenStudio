//! Unread pages and verified advances through the same stop policy as a running career.
use super::*;
use crate::runtime_parity::receipts::{ReconciledTx, Sighted};
use uma_core::ConsumableKind;

fn running(turn: u16) -> RuntimeController {
    let mut rt = RuntimeController::from_config(&Default::default());
    rt.recovery.bind_app("game", 0);
    rt.recovery.note_turn("run", turn);
    rt
}

fn prove(rt: &mut RuntimeController, reason: &str, restart: bool) -> FrameOutcome {
    let mut result = FrameOutcome::wait("");
    for n in 1..=5 {
        result = FrameOutcome::simple(None, ActionIntent::Stop { reason: reason.into() }, None);
        settle(rt, &mut result, restart, n * 1_000);
        if n < 5 {
            assert!(matches!(result.intent, ActionIntent::Wait { .. }));
            assert!(result.relaunch_package.is_none());
        }
    }
    result
}

fn missing(rt: &mut RuntimeController, codes: &[&str]) {
    rt.vision_tracker.uaf.reading.missing = codes.iter()
        .map(|code| crate::follow::FollowMissing::new(code, None, true)).collect();
}

#[test]
fn the_page_may_be_read_after_a_restart_but_a_lost_result_cannot() {
    for (turn, code, allowed) in [
        (57, "stat_value", true), (67, "training_slot", true), (25, "tournament_wins", true),
        (30, "blue_factors", true), (31, "blue_factors", false), (26, "tournament_wins_lost", false),
        (70, "model_unavailable", false), (31, "model_inference_failed", false), (11, "no_legal_actions", false),
        (12, "support_card_effects", false), (15, "game_data_missing", false),
    ] {
        let mut rt = running(turn);
        missing(&mut rt, &["training_slot", code]);
        let reason = format!("uaf_input_incomplete:tile_1,{code}");
        let next = prove(&mut rt, &reason, true);
        assert_eq!(next.relaunch_package.is_some(), allowed, "{turn} {code}");
        if !allowed {
            assert!(matches!(next.intent, ActionIntent::Stop { reason: saved } if saved == reason));
        }
    }
}

#[test]
fn a_different_missing_number_on_the_same_board_is_not_another_restart() {
    let mut rt = running(57);
    missing(&mut rt, &["stat_value"]);
    let before = "uaf_input_incomplete:five_status";
    assert!(prove(&mut rt, before, true).relaunch_package.is_some());
    rt.recovery.note_relaunched(true);
    missing(&mut rt, &["training_slot"]);
    let after = "uaf_input_incomplete:tile_2";
    let blocked = prove(&mut rt, after, true);
    assert!(matches!(blocked.intent, ActionIntent::Stop { reason } if reason == after));
    assert!(blocked.relaunch_package.is_none());
}

#[test]
fn only_a_confirmed_receipt_gives_another_restart_on_the_same_turn() {
    let mut rt = running(78);
    let reason = crate::vision_skill_shop::LIST_UNREAD;
    assert!(prove(&mut rt, reason, false).relaunch_package.is_none());
    let first = prove(&mut rt, reason, true);
    assert!(first.relaunch_package.is_some());
    assert_eq!(first.restart_reason, Some("skill_list_unread"));
    rt.recovery.note_relaunched(true);
    // After a return to the lobby a clock may be charged conservatively
    // without proof that the race was replayed.
    rt.on_sighted(&ReconciledTx {
        kind: ConsumableKind::UseAlarmClock, action_key: "clock".into(),
        alarm: None, uaf_consult_key: None, sighted: None,
    });
    assert!(prove(&mut rt, reason, true).relaunch_package.is_none());
    for sighted in [Some(Sighted::NotApplied), Some(Sighted::TurnOver), None] {
        rt.on_sighted(&ReconciledTx {
            kind: ConsumableKind::PurchaseSkill, action_key: "purchase".into(),
            alarm: None, uaf_consult_key: None, sighted,
        });
        assert_eq!(prove(&mut rt, reason, true).relaunch_package.is_some(), sighted.is_none());
    }
    rt.recovery.note_relaunched(true);
    assert!(prove(&mut rt, reason, true).relaunch_package.is_none());
}
