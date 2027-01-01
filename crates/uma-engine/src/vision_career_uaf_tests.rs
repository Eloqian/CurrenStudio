use uma_core::{
    ActionIntent, ConsumableKind, ScenarioKind, SceneId, SourceEpoch, StateSource,
    UAF_TOURNAMENT_TURNS_1BASED, UafAction, UafConsultationKind, UafSportColor,
    uaf_completed_tournaments, uaf_is_summer_camp,
};
use uma_vision::{
    ScreenSnapshot, UAF_SUBPAGE_CONSULT_CONFIRM, UafConsultationObservation, UafLobbyObservation,
    UafSportOverviewObservation, UafTrainingObservation, VisionTurnObservation,
};

use crate::scenarios::uaf::{
    PendingConsultStep, UafObservation, VisionUafConsultController, match_consult_receipt,
    parse_uaf_consult_key,
};
use crate::vision_career::VisionCareerTracker;
use crate::vision_sweep::{SweepAction, VisionTrainingSweeper};
use crate::vision_uaf_state::VisionUafHistory;
use crate::{ObservedControls, ScenarioContext, StateCommitter, StateProposal, VisionObservationValidity};

fn committed(run_id: &str, turn: u16, scene: SceneId, input_rev: u64) -> crate::CommittedSnapshot {
    let mut c = StateCommitter::new("vm2", StateSource::Vision);
    c.commit(StateProposal {
        run_id: run_id.into(),
        source: StateSource::Vision,
        source_epoch: c.current_epoch(),
        scenario: ScenarioKind::Uaf,
        scene,
        turn,
        max_turn: 78,
        input_rev,
        vital: 70,
        mood: 4,
        skill_pt: 200,
        five_status: [800; 5],
        has_illness: false,
        conversion_phase: format!("{scene:?}|obs=3ff"),
        conversion_ready: true,
        validity: Some(VisionObservationValidity::ALL),
    })
    .unwrap()
}

fn snap(scene: SceneId, stable: bool) -> ScreenSnapshot {
    ScreenSnapshot { frame_id: 42, scene, confidence: if stable { 1.0 } else { 0.0 }, stable }
}

#[test]
fn calendar_and_heat_up_crossing_invalidate_only_uncertain_color() {
    use UafSportColor::{Blue, Red};
    assert_eq!(UAF_TOURNAMENT_TURNS_1BASED, [24, 36, 48, 60, 72]);
    assert_eq!(uaf_completed_tournaments(24), 0);
    assert_eq!(uaf_completed_tournaments(25), 1);
    assert_eq!(uaf_completed_tournaments(73), 5);
    assert!(uaf_is_summer_camp(37) && uaf_is_summer_camp(40) && !uaf_is_summer_camp(41));
    assert!(uaf_is_summer_camp(61) && uaf_is_summer_camp(64));

    let mut h = VisionUafHistory::default();
    h.init_turn1();
    assert_eq!(h.sport_levels, [Some(1); 15]);
    assert_eq!(h.color_totals, [Some(5); 3]);
    assert_eq!(h.consultations_remaining, Some(3));
    assert_eq!(h.buff_num, [Some(0); 3]);
    assert_eq!(h.last_turn_not_train, Some(false));

    // Raise Blue total to 48 (still < 50), then 54 (+2 charges!).
    let mut lvs = [None; 15];
    for slot in &mut lvs[..4] { *slot = Some(10); }
    lvs[4] = Some(8);
    h.apply_sport_levels(10, lvs, false);
    assert_eq!(h.color_totals[0], Some(48));
    assert_eq!(h.buff_num[0], Some(0));
    lvs[4] = Some(14);
    h.apply_sport_levels(11, lvs, false);
    assert_eq!(h.color_totals[0], Some(54));
    assert_eq!(h.buff_num[0], Some(2));
    assert_eq!(h.heat_active[0], Some(true));

    // Unchanged stats cannot distinguish failure from an unobserved gain.
    h.sync_heat_and_buff([None; 3], [None, Some(2), None]);
    h.pending_action = Some(crate::vision_uaf_state::PendingUafAction {
        turn1: 11,
        kind: crate::vision_uaf_state::PendingUafActionKind::Train {
            slot: 0,
            color: Some(Blue),
            training_colors: [Some(Blue), Some(Red), Some(Red), Some(Red), Some(Red)],
            level_gains: [Some(4); 5],
            fail_rate: Some(40),
            stat_before: Some(500), friend_on_tile: Some(false),
        },
    });
    h.on_turn_advance(11, 12, [Some(500); 5]);
    assert_eq!(h.buff_num, [None, Some(1), Some(0)]);
    assert_eq!(h.heat_active, [None, Some(true), Some(false)]);
    assert!(h.level_drift_dirty); // did not fabricate +4 gain on uncertain training!
    assert_eq!(h.sport_levels[0], Some(10));
    // A verified race preserves charges while the calendar resets consultations.
    h.pending_action = Some(crate::vision_uaf_state::PendingUafAction {
        turn1: 12,
        kind: crate::vision_uaf_state::PendingUafActionKind::ObservedRace,
    });
    h.consultations_remaining = Some(1);
    h.on_turn_advance(12, 13, [Some(500); 5]);
    assert_eq!(h.consultations_remaining, Some(3));
    assert_eq!(h.last_turn_not_train, Some(true));
    assert_eq!(h.buff_num[1], Some(1)); // non-training does NOT consume Heat-Up!
}

#[test]
fn unknown_outing_or_unobserved_turn_discards_heat_until_reobserved() {
    use crate::vision_uaf_state::{PendingUafAction, PendingUafActionKind};
    for pending in [None, Some(PendingUafActionKind::Outing { is_friend: None })] {
        let mut h = VisionUafHistory::default();
        h.init_turn1();
        h.sync_heat_and_buff([None; 3], [Some(2); 3]);
        h.pending_action = pending.map(|kind| PendingUafAction { turn1: 1, kind });
        h.on_turn_advance(1, 2, [None; 5]);
        assert_eq!(h.color_totals, [None; 3]);
        assert_eq!(h.buff_num, [None; 3]);
        assert_eq!(h.heat_active, [None; 3]);
        h.apply_color_totals(2, [Some(51); 3]);
        assert_eq!(h.heat_active, [None; 3]);
        h.sync_heat_and_buff([None; 3], [Some(1), Some(0), None]);
        assert_eq!(h.heat_active, [Some(true), Some(false), None]);
    }
}

#[test]
fn mid_career_resume_preserves_unknown_win_history_and_single_peek_anti_thrash() {
    let mut tracker = VisionCareerTracker::default();
    let mut sweeper = VisionTrainingSweeper::default();
    let epoch = SourceEpoch(1);
    let run_id = tracker.resolve_run_id(epoch, ScenarioKind::Uaf, SceneId::CultivationLobby, Some(30));
    assert!(!tracker.started_from_turn1);

    let mut lobby = ObservedControls {
        hud_turn: Some(VisionTurnObservation { turn: Some(30), vital_pct: Some(80.0), mood: Some(4), skill_pt: Some(100), five_status: [Some(600); 5], ..Default::default() }),
        illness: Some(false),
        ..Default::default()
    };
    lobby.uaf.lobby = Some(UafLobbyObservation {
        sport_overview_button: Some((100, 200)),
        color_totals: [Some(60), None, None],
        heat_active: [Some(true), Some(false), None],
        ..Default::default()
    });
    tracker.observe_frame("vm2", epoch, &run_id, ScenarioKind::Uaf, SceneId::CultivationLobby, &lobby);
    // Heat-Up active with unreadable count -> None (not 0 or 1); inactive -> provably Some(0).
    assert_eq!(tracker.uaf.history.buff_num, [None, Some(0), None]);
    // Tournament 1 (turn 24) already completed, levels unknown -> win_history strictly None!
    assert_eq!(tracker.uaf.history.comp_color_wins(30)[0], None);

    // First lobby frame requests overview peek.
    let act = super::drive_uaf_overview_peek(SceneId::CultivationLobby, &lobby, &mut tracker, &mut sweeper, 0);
    assert!(matches!(act, Some(SweepAction::Tap(ActionIntent::Tap { ref reason, .. })) if reason == "peek uaf sport overview"));
    tracker.uaf.overview_peek_active = true;

    // Keep the visible 7 and 15 provisional until the rest of the row confirms them.
    let mut ov = ObservedControls::default();
    let mut lvs = [None; 15];
    lvs[0] = Some(7);
    lvs[1] = Some(15);
    ov.uaf.overview = Some(UafSportOverviewObservation {
        visible: true,
        sport_levels: lvs,
        close_button: Some((300, 900)),
        ..Default::default()
    });
    tracker.observe_frame("vm2", epoch, &run_id, ScenarioKind::Uaf, SceneId::UafSportOverview, &ov);
    assert_eq!(tracker.uaf.history.win_history[0][0], [None; 5]);
    let mut rest = ov.clone();
    let row = &mut rest.uaf.overview.as_mut().unwrap().sport_levels[..5];
    row.copy_from_slice(&[None, None, Some(12), Some(13), Some(13)]);
    tracker.observe_frame("vm2", epoch, &run_id, ScenarioKind::Uaf, SceneId::UafSportOverview, &rest);
    assert_eq!(tracker.uaf.history.win_history[0][0][0], Some(false)); // 7 < 10 provably lost
    assert_eq!(tracker.uaf.history.win_history[0][0][1], None); // 15 >= 10 might have been < 10 at turn 24!
    assert_eq!(tracker.uaf.history.comp_color_wins(30)[0], None);

    // 24 December, turn 61: twice closed on its first picture, with a number still under the flash.
    let mut at = |ov: &ObservedControls, ms| super::drive_uaf_overview_peek(SceneId::UafSportOverview, ov, &mut tracker, &mut sweeper, ms);
    assert!(matches!(at(&ov, 0), Some(SweepAction::Wait(_))));
    assert!(matches!(at(&ov, 1_900), Some(SweepAction::Wait(_))));
    let mut full = ov.clone();
    let page = full.uaf.overview.as_mut().unwrap();
    (page.sport_levels, page.color_totals) = ([Some(20); 15], [Some(100), Some(100), Some(28)]);
    assert!(matches!(at(&full, 1_950), Some(SweepAction::Wait(_))), "a total that does not add up");
    full.uaf.overview.as_mut().unwrap().color_totals[2] = Some(100);
    assert!(matches!(at(&full, 1_950), Some(SweepAction::Tap(_))));
    let close = at(&ov, 2_000);
    assert!(matches!(close, Some(SweepAction::Tap(ActionIntent::Tap { ref reason, .. })) if reason == "close peeked uaf sport overview"));
    tracker.uaf.overview_peek_active = false;

    // Returning to lobby on same (turn=30, consulted=0) must NOT loop-peek again!
    assert!(super::drive_uaf_overview_peek(SceneId::CultivationLobby, &lobby, &mut tracker, &mut sweeper, 0).is_none());
    tracker.uaf.reading.missing = vec![crate::follow::FollowMissing::new("sport_level", Some(2), true)];
    tracker.uaf.history.panel_peek_attempted_key = None;
    tracker.uaf.overview_peek_active = true;
    for (page, ready) in [(&ov, false), (&full, true)] {
        let act = super::drive_uaf_overview_peek(SceneId::UafSportOverview, page, &mut tracker, &mut sweeper, 5_000);
        assert_eq!(matches!(act, Some(SweepAction::Tap(_))), ready);
    }
}

#[test]
fn consultation_receipt_after_restart_requires_the_exact_stored_board() {
    use UafSportColor::{Blue, Red, Yellow};
    let legacy = "uaf-consult-run-pre-1-t20-rem2-red-to-blue";
    let key = format!("{legacy}-pre-ryrbb");
    let game = committed("run-pre-1", 20, SceneId::Training, 1);
    let pre = [Red, Yellow, Red, Blue, Blue];
    let post = [Blue, Yellow, Blue, Blue, Blue];
    let receipt = |key: &str, colors: [UafSportColor; 5], live| {
        let mut controls = ObservedControls::default();
        controls.uaf.training = Some(UafTrainingObservation {
            consultations_remaining: Some(1),
            training_colors: colors.map(Some),
            ..Default::default()
        });
        match_consult_receipt(key, &controls, &game, &snap(game.scene, true), Some(game.scene), live)
    };
    assert!(receipt(legacy, post, None).is_none());
    assert!(receipt(legacy, post, Some(pre)).is_none(), "a key names the cards it was made for");
    assert!(receipt(&key, post, None).is_some());
    assert!(receipt(&key, [Blue; 5], None).is_none());
    assert!(receipt(&key, post, Some([Blue, Yellow, Red, Blue, Blue])).is_none());
    for suffix in ["ryrb", "ryrbbb", "ryrbx"] {
        assert!(receipt(&format!("{legacy}-pre-{suffix}"), post, Some(pre)).is_none());
    }
}

#[test]
fn consultation_receipt_and_two_step_decomposition_and_unowned_fail_closed() {
    use UafSportColor::{Blue, Red, Yellow};
    let pre = [Blue, Red, Yellow, Red, Blue];
    let key = PendingConsultStep::format_key("vision-run-1-7", 20, 2, Red, Blue, pre);
    assert_eq!(key, "uaf-consult-vision-run-1-7-t20-rem2-red-to-blue-pre-bryrb");
    let parsed = parse_uaf_consult_key(&key).unwrap();
    assert_eq!(parsed, ("vision-run-1-7".into(), 20, 2, Red, Blue, pre));

    let game = committed("vision-run-1-7", 20, SceneId::Training, 1);

    // Rejects mere page departure, unchanged colors, partial colors.
    let empty = ObservedControls::default();
    assert_eq!(match_consult_receipt(&key, &empty, &game, &snap(SceneId::CultivationLobby, true), Some(SceneId::CultivationLobby), Some(pre)), None);
    let mut tr = ObservedControls {
        uaf: UafObservation {
            training: Some(UafTrainingObservation {
                consultations_remaining: None,
                training_colors: [Some(Blue), Some(Blue), Some(Yellow), Some(Blue), Some(Blue)],
                ..Default::default()
            }),
            ..Default::default()
        },
        ..Default::default()
    };
    // The dealt board is the proof when the small count is unreadable.
    assert!(match_consult_receipt(&key, &tr, &game, &snap(SceneId::Training, true), Some(SceneId::Training), Some(pre)).is_some());
    tr.uaf.training.as_mut().unwrap().consultations_remaining = Some(2);
    // The count on record can have been misread before the swap. Waiting for it cost a restart of the game.
    assert!(match_consult_receipt(&key, &tr, &game, &snap(SceneId::Training, true), Some(SceneId::Training), Some(pre)).is_some());
    tr.uaf.training.as_mut().unwrap().consultations_remaining = Some(1);
    tr.uaf.training.as_mut().unwrap().training_colors[1] = Some(Red); // from still present
    assert_eq!(match_consult_receipt(&key, &tr, &game, &snap(SceneId::Training, true), Some(SceneId::Training), Some(pre)), None);
    tr.uaf.training.as_mut().unwrap().training_colors[1] = Some(Yellow); // doesn't match expected pre->post
    assert_eq!(match_consult_receipt(&key, &tr, &game, &snap(SceneId::Training, true), Some(SceneId::Training), Some(pre)), None);
    tr.uaf.training.as_mut().unwrap().training_colors[1] = Some(Blue); // exact expected match!
    assert!(match_consult_receipt(&key, &tr, &game, &snap(SceneId::Training, true), Some(SceneId::Training), Some(pre)).is_some());

    // In-modal receipt rejects rem == R - 1 without a complete matching post-swap current board.
    let mut cm = ObservedControls::default();
    cm.uaf.consultation = Some(UafConsultationObservation {
        modal_visible: true,
        remaining: Some(1),
        ..Default::default()
    });
    assert_eq!(match_consult_receipt(&key, &cm, &game, &snap(SceneId::UafConsultation, true), Some(SceneId::UafConsultation), Some(pre)), None);
    cm.uaf.consultation.as_mut().unwrap().current_board = [Some(Blue), Some(Blue), Some(Yellow), Some(Blue), Some(Blue)];
    assert!(match_consult_receipt(&key, &cm, &game, &snap(SceneId::UafConsultation, true), Some(SceneId::UafConsultation), Some(pre)).is_some());

    // A dialog nobody planned is left by its cancel button, and waited for until that is read.
    let mut ctrl = VisionUafConsultController::default();
    let cfg = uma_core::AppConfig::default();
    let sc = snap(SceneId::UafConsultation, true);
    let mut ctx = ScenarioContext::new(&game, &sc, &cfg, 100);
    ctx.scene_subpage = Some(UAF_SUBPAGE_CONSULT_CONFIRM);
    ctx.uaf.consultation = Some(UafConsultationObservation {
        modal_visible: true,
        is_confirm_submodal: true,
        remaining: Some(2),
        confirm_button: Some((400, 800)),
        ..Default::default()
    });
    assert!(matches!(ctrl.decide(&ctx, None), ActionIntent::Wait { .. }));
    ctx.uaf.consultation.as_mut().unwrap().cancel_button = Some((200, 800));
    assert!(matches!(ctrl.decide(&ctx, None), ActionIntent::Tap { x: 200, y: 800, .. }));

    // 2-step decomposition (AllToBlue -> Red->Blue, then Yellow->Blue) + input_rev bump.
    assert!(ctrl.plan_consultation("vision-run-1-7", 20, UafConsultationKind::AllToBlue, 2, pre, 0));
    assert_eq!(ctrl.active.as_ref().unwrap().action_key, key);
    assert_eq!(ctrl.queued, vec![(Yellow, Blue)]);
    ctx.uaf.consultation.as_mut().unwrap().current_board = pre.map(Some);
    ctx.uaf.consultation.as_mut().unwrap().after_board = [Blue, Blue, Yellow, Blue, Blue].map(Some);
    assert!(matches!(
        ctrl.decide(&ctx, None),
        ActionIntent::ConsumableTap { consumable: ConsumableKind::UseScenarioItem, ref action_key, .. }
            if action_key == &key
    ));

    let mut tracker = VisionCareerTracker::default();
    let mut sweeper = VisionTrainingSweeper::default();
    let rid = tracker.resolve_run_id(SourceEpoch(1), ScenarioKind::Uaf, SceneId::Training, Some(20));
    let init_obs = ObservedControls {
        hud_turn: Some(VisionTurnObservation { turn: Some(20), ..Default::default() }),
        ..Default::default()
    };
    tracker.observe_frame("vm2", SourceEpoch(1), &rid, ScenarioKind::Uaf, SceneId::Training, &init_obs);
    tracker.bundle.as_mut().unwrap().sweep_complete = true;
    let rev_before = tracker.bundle.as_ref().unwrap().input_rev;
    let (rem1, cols1) = super::on_consult_reconciled(&mut tracker, &mut sweeper, &tr, &key);
    assert_eq!(tracker.bundle.as_ref().unwrap().input_rev, rev_before + 1);
    assert!(!tracker.bundle.as_ref().unwrap().sweep_complete);
    assert_eq!(tracker.bundle.as_ref().unwrap().uaf_state.as_ref().unwrap().input_rev, rev_before + 1);
    assert_eq!(tracker.uaf.history.consulted_steps_this_turn, 1);

    ctrl.on_reconciled(&key, rem1, cols1);
    let key2 = ctrl.active.as_ref().unwrap().action_key.clone();
    assert_eq!(key2, "uaf-consult-vision-run-1-7-t20-rem1-yellow-to-blue-pre-bbybb");
    ctrl.on_reconciled(&key2, Some(0), Some([Blue; 5]));
    assert!(!ctrl.has_pending());
    // Cap <= 2 prevents a 3rd consultation on the same turn even if rem somehow >= 1.
    assert!(!ctrl.plan_consultation("vision-run-1-7", 20, UafConsultationKind::BlueToRed, 1, [Blue; 5], 2));
    let _ = UafAction::Rest;
}

#[test]
fn levels_read_after_a_tournament_settle_it_only_below_its_target() {
    // The first overview of a program that was started on turn 27.
    let read = |levels| {
        let mut h = VisionUafHistory::default();
        assert!(!h.wins_lost(27), "the overview has not been looked at");
        h.apply_sport_levels(27, levels, true);
        (h.comp_color_wins(27)[0], h.wins_lost(27))
    };
    assert_eq!(read([Some(9); 15]), (Some([0; 3]), false));
    let mut levels = [Some(9); 15];
    levels[7] = Some(10);
    assert_eq!(read(levels), (None, true));
    // Nothing is lost while the first tournament is still to come.
    let mut h = VisionUafHistory::default();
    h.apply_sport_levels(24, [Some(30); 15], true);
    assert!(!h.wins_lost(24));
}

#[test]
fn regression_stale_tournament_loss_sidebar_clobber_receipt_scope_and_non_uaf_gate() {
    use UafSportColor::{Blue, Red};
    // Blocker 2: skipped turn / missing pending / drifted state across tournament 1 (turn 24)
    // must NOT fabricate Some(false) for lv < 10; lv >= 10 still proves Some(true).
    let mut h = VisionUafHistory::default();
    h.init_turn1();
    h.sport_levels[0] = Some(12); // >= 10 -> provably won
    h.sport_levels[1] = Some(8);  // < 10 -> stale, do NOT fabricate Some(false)
    h.on_turn_advance(23, 25, [Some(500); 5]); // skipped turn 24
    assert_eq!(h.win_history[0][0][0], Some(true));
    assert_eq!(h.win_history[0][0][1], None);
    assert_eq!(h.comp_color_wins(25)[0], None);

    let mut h2 = VisionUafHistory::default();
    h2.init_turn1();
    h2.sport_levels[1] = Some(8);
    h2.on_turn_advance(24, 25, [Some(500); 5]); // adjacent turn, missing pending -> drifted
    assert!(h2.level_drift_dirty);
    assert_eq!(h2.last_turn_not_train, None);
    assert_eq!(h2.win_history[0][0][1], None);

    // Exact adjacent turn with deterministic Rest proves Some(false) for lv < 10.
    let mut h3 = VisionUafHistory::default();
    h3.init_turn1();
    h3.sport_levels[1] = Some(8);
    h3.pending_action = Some(crate::vision_uaf_state::PendingUafAction {
        turn1: 24, kind: crate::vision_uaf_state::PendingUafActionKind::Rest,
    });
    h3.on_turn_advance(24, 25, [Some(500); 5]);
    assert_eq!(h3.win_history[0][0][1], Some(false));

    // Blocker 3: partial apply_sport_levels must NOT clobber fresh sidebar color_totals.
    let mut hs = VisionUafHistory::default();
    hs.init_turn1();
    hs.apply_color_totals(10, [Some(72), None, None]);
    assert!(hs.level_drift_dirty);
    let mut partial = [None; 15];
    partial[0] = Some(15); // only 1 of 5 slots observed on turn 10
    hs.apply_sport_levels(10, partial, false);
    assert_eq!(hs.color_totals[0], Some(72));
    assert!(hs.level_drift_dirty);

    // Blocker 5: receipt rejects wrong run_id, wrong turn1, and confirm-submodal from_available.
    let key = PendingConsultStep::format_key("run-x", 20, 2, Red, Blue, [Red; 5]);
    let mut tr = ObservedControls::default();
    tr.uaf.training = Some(UafTrainingObservation {
        consultations_remaining: Some(1),
        training_colors: [Some(Blue); 5],
        ..Default::default()
    });
    assert_eq!(match_consult_receipt(&key, &tr, &committed("run-y", 20, SceneId::Training, 1), &snap(SceneId::Training, true), Some(SceneId::Training), None), None);
    assert_eq!(match_consult_receipt(&key, &tr, &committed("run-x", 21, SceneId::Training, 1), &snap(SceneId::Training, true), Some(SceneId::Training), None), None);
    let mut cm = ObservedControls::default();
    cm.uaf.consultation = Some(UafConsultationObservation {
        modal_visible: true,
        is_confirm_submodal: true,
        remaining: Some(1),
        ..Default::default()
    });
    assert_eq!(match_consult_receipt(&key, &cm, &committed("run-x", 20, SceneId::UafConsultation, 1), &snap(SceneId::UafConsultation, true), Some(SceneId::UafConsultation), None), None);

}

#[test]
fn uaf_static_fields_populate_schedule_bonus_and_other_pal() {
    let mut cat = uma_brain::game_data::GameData::decode(&crate::runtime_tests::game_data_files()).unwrap().catalog;
    cat.set_support_cards_for_test(vec![
        uma_brain::CatalogCard { id: 30160, name: "Mei".into(), nickname: String::new(), character_id: 90, character_name: None, card_type: Some(5), rarity: Some(3) },
        uma_brain::CatalogCard { id: 30188, name: "Ryoka".into(), nickname: String::new(), character_id: 91, character_name: None, card_type: Some(5), rarity: Some(3) },
    ]);
    cat.set_races_for_test(vec![
        uma_brain::CatalogRaceCourse { id: 9000, name: "Minor".into(), grade: "GⅢ".into(), distance: 1600, surface: "草".into(), turns: vec![33], ..Default::default() },
        uma_brain::CatalogRaceCourse { id: 9001, name: "Derby".into(), grade: "GⅠ".into(), distance: 2000, surface: "草".into(), turns: vec![33], ..Default::default() },
        uma_brain::CatalogRaceCourse { id: 9002, name: "G2".into(), grade: "GⅡ".into(), distance: 2500, surface: "泥".into(), turns: vec![34], ..Default::default() },
    ]);
    let mut tr = VisionCareerTracker::default();
    let lobby = ObservedControls {
        hud_turn: Some(uma_vision::VisionTurnObservation { turn: Some(15), ..Default::default() }),
        observed_uma_id: Some(100202),
        deck_slots: Some([
            uma_vision::ObservedDeckSlot { slot: 0, card_id: Some(30160), limit_break: Some(4), live_vector: None },
            uma_vision::ObservedDeckSlot { slot: 1, card_id: Some(30188), limit_break: Some(4), live_vector: None },
            uma_vision::ObservedDeckSlot { slot: 2, card_id: Some(30001), limit_break: Some(4), live_vector: None },
            uma_vision::ObservedDeckSlot { slot: 3, card_id: Some(30002), limit_break: Some(4), live_vector: None },
            uma_vision::ObservedDeckSlot { slot: 4, card_id: Some(30003), limit_break: Some(4), live_vector: None },
            uma_vision::ObservedDeckSlot { slot: 5, card_id: Some(30004), limit_break: Some(4), live_vector: None },
        ]),
        ..Default::default()
    };
    tr.observe_frame("vm", uma_core::SourceEpoch(1), "ruaf", ScenarioKind::Uaf, SceneId::CultivationLobby, &lobby);
    let races = uma_core::RaceScheduleConfig { target_races_by_turn: [(33, 9001), (34, 9002)].into(), ..Default::default() };
    let (inp, _ready, miss) = tr.build_uaf_output_with_static(
        &races, Some(&cat), None, super::UafProfile { trainee_id: Some(100101), goal: None },
    ).unwrap();
    // Observed uma_id (100202) takes precedence over stale cfg_trainee_id (100101).
    assert_eq!(inp.five_status_bonus, [15, 15, 0, 0, 0]);
    assert_eq!((inp.cards[0].guest, inp.cards[1].guest), (Some(uma_brain::UafGuest::Unseen), None));
    assert_eq!(inp.cards[0].card_params, [0.0; 77]);
    assert!(miss.iter().any(|m| m == "game_data_missing"));
    assert!(!miss.iter().any(|m| m == "uaf_five_status_bonus"));
    let sched = inp.schedule.expect("schedule populated");
    assert!(sched.enforce_catalog);
    // Unicode GⅠ beats GⅢ on shared turn 33; GⅡ -> 2, >2400m -> 4, dirt -> 2.
    assert_eq!((sched.slot_type[33], sched.grade[33], sched.distance_type[33], sched.surface[33]), (2, 1, 3, 1));
    assert_eq!((sched.slot_type[34], sched.grade[34], sched.distance_type[34], sched.surface[34]), (2, 2, 4, 2));
    assert_eq!((sched.slot_type[11], sched.grade[11]), (1, 4));
    assert_eq!((sched.slot_type[73], sched.grade[73]), (1, 1));
    assert_eq!((sched.slot_type[75], sched.grade[75]), (1, 1));
    assert_eq!((sched.slot_type[77], sched.grade[77]), (1, 1));
    assert_eq!(super::deck_has_ryoka(&tr.deck_slots), Some(true));
}

#[test]
fn a_tournament_total_settles_the_sports_below_the_fold() {
    use uma_vision::UafTournamentResultObservation as Result;
    let page = |total, first| Result { visible: true, total_wins: Some(total), results: std::array::from_fn(|i| (i == 0).then_some(first)), ..Default::default() };
    let after = |levels: [Option<u8>; 15], page: Result| {
        let mut h = crate::vision_uaf_state::VisionUafHistory { sport_levels: levels, ..Default::default() };
        h.record_tournament_result(24, &page);
        h.win_history[0].concat()
    };
    assert_eq!(after([None; 15], page(15, true)), vec![Some(true); 15]);
    let mut levels = [Some(12); 15];
    levels[7] = Some(9);
    let mut expected = vec![Some(true); 15];
    expected[7] = Some(false);
    assert_eq!(after(levels, page(14, true)), expected);
    // A total the levels cannot explain leaves the unseen sports open.
    let mut seen = vec![None; 15];
    seen[0] = Some(true);
    assert_eq!(after(levels, page(13, true)), seen);
}
