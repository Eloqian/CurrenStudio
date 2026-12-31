use super::*;

mod plan;

use crate::{StateCommitter, runtime_tests::proposal};
use uma_core::{ScenarioKind, StateSource, UafSportColor};
use uma_vision::{
    ObservedDeckSlot, ObservedTileDetail, UafTrainingObservation, VisionTurnObservation,
};

fn hud(turn: u16) -> ObservedControls {
    ObservedControls {
        hud_turn: Some(VisionTurnObservation {
            turn: Some(turn),
            vital_pct: Some(65.),
            ..Default::default()
        }),
        restriction: Some(uma_brain::TrainingRestriction::Unrestricted),
        ..Default::default()
    }
}

fn tile(turn: u16, slot: usize) -> ObservedControls {
    let mut controls = hud(turn);
    controls.selected_training = Some(slot as i32);
    controls.selected_tile_detail = Some(ObservedTileDetail {
        slot,
        stat_gains: [Some(4); 5],
        skill_pt_gain: Some(3),
        fail_rate: Some(0),
        ..Default::default()
    });
    controls.uaf.training = Some(UafTrainingObservation {
        training_colors: [Some(UafSportColor::Red); 5],
        consultations_remaining: Some(3),
        tile_level_gains: [Some(2); 5],
        ..Default::default()
    });
    controls
}

fn capture(
    follow: &mut FollowTraining,
    rt: &mut RuntimeController,
    instance: &str,
    epoch: SourceEpoch,
    scene: SceneId,
    controls: &ObservedControls,
) -> CommittedSnapshot {
    let turn = controls.hud_turn.as_ref().and_then(|h| h.turn);
    let run = rt
        .vision_tracker
        .resolve_run_id(epoch, ScenarioKind::Uaf, scene, turn);
    rt.vision_tracker
        .observe_frame(instance, epoch, &run, ScenarioKind::Uaf, scene, controls);
    follow.collect(&mut rt.vision_tracker, scene, controls, Default::default());
    let mut p = proposal(&run);
    p.turn = rt.vision_tracker.bundle.as_ref().map_or(0, |b| b.turn);
    p.max_turn = 78;
    p.input_rev = rt.vision_tracker.bundle.as_ref().map_or(0, |b| b.input_rev);
    p.source_epoch = epoch;
    p.scene = scene;
    let mut committer = StateCommitter::new(instance, StateSource::Vision);
    assert_eq!(committer.current_epoch(), epoch);
    committer.commit(p).unwrap()
}

fn assert_missing(status: &FollowStatus, code: &str, slots: &[usize], blocking: bool) {
    let actual: Vec<_> = status
        .missing
        .iter()
        .filter(|m| m.code == code && m.blocking == blocking)
        .map(|m| m.slot.unwrap())
        .collect();
    assert_eq!(actual, slots, "{code}, {status:?}");
}

#[test]
fn manual_slots_follow_the_actual_selection_and_repeat_frames_are_idempotent() {
    let cfg = AppConfig::default();
    let mut rt = RuntimeController::from_config(&cfg);
    let mut follow = FollowTraining::default();
    let epoch = SourceEpoch(1);
    let lobby = hud(24);
    let initial = capture(
        &mut follow,
        &mut rt,
        "test",
        epoch,
        SceneId::CultivationLobby,
        &lobby,
    );
    let (status, advice) =
        follow.observe(&rt, &initial, SceneId::CultivationLobby, &lobby, &cfg, None, None);
    assert!(advice.is_none());
    assert!(
        status
            .missing
            .contains(&FollowMissing::new("deck_overview", None, true))
    );
    assert_missing(&status, "support_card_id", &[0, 1, 2, 3, 4, 5], true);
    assert_missing(&status, "support_limit_break", &[0, 1, 2, 3, 4, 5], true);
    let mut controls = tile(24, 0);
    controls.selected_training = None;
    capture(
        &mut follow,
        &mut rt,
        "test",
        epoch,
        SceneId::Training,
        &controls,
    );
    controls.selected_training = Some(2);
    capture(
        &mut follow,
        &mut rt,
        "test",
        epoch,
        SceneId::Training,
        &controls,
    );
    assert_eq!(rt.vision_tracker.bundle.as_ref().unwrap().swept_mask, 0);
    controls = tile(24, 3);
    controls.selected_tile_detail.as_mut().unwrap().stat_gains[1] = None;
    let game = capture(
        &mut follow,
        &mut rt,
        "test",
        epoch,
        SceneId::Training,
        &controls,
    );
    let (status, advice) = follow.observe(&rt, &game, SceneId::Training, &controls, &cfg, None, None);
    assert!(advice.is_none());
    assert_missing(&status, "training_gain", &[3], true);
    assert_missing(&status, "training_slot", &[0, 1, 2, 4], true);
    assert_missing(&status, "training_level_gain", &[], false);
    let mut mask = 0;
    for slot in [3, 1, 4, 0, 2] {
        let control = tile(24, slot);
        mask |= 1 << slot;
        let read = capture(
            &mut follow,
            &mut rt,
            "test",
            epoch,
            SceneId::Training,
            &control,
        );
        assert_eq!(rt.vision_tracker.bundle.as_ref().unwrap().swept_mask, mask);
        let repeat = capture(
            &mut follow,
            &mut rt,
            "test",
            epoch,
            SceneId::Training,
            &control,
        );
        assert_eq!(repeat.input_rev, read.input_rev);
        assert_eq!(
            rt.vision_tracker
                .uaf
                .observed_state
                .as_ref()
                .unwrap()
                .input_rev,
            read.input_rev
        );
        let (status, advice) =
            follow.observe(&rt, &repeat, SceneId::Training, &control, &cfg, None, None);
        assert!(advice.is_none());
        assert!(
            status
                .missing
                .contains(&FollowMissing::new("model_unavailable", None, true))
        );
        let expected: Vec<_> = (0..5).filter(|i| mask & (1 << i) == 0).collect();
        assert_missing(&status, "training_slot", &expected, true);
    }
    let mut updated = tile(24, 2);
    let live = updated.hud_turn.as_mut().unwrap();
    live.five_status[1] = Some(427);
    live.vital_pct = Some(93.);
    let game = capture(
        &mut follow,
        &mut rt,
        "test",
        epoch,
        SceneId::Training,
        &updated,
    );
    let b = rt.vision_tracker.bundle.as_ref().unwrap();
    assert_eq!(
        (b.stats[1], b.lobby_vital_pct, b.input_rev),
        (Some(427), Some(65.), game.input_rev)
    );

    let next = capture(
        &mut follow,
        &mut rt,
        "test",
        epoch,
        SceneId::CultivationLobby,
        &hud(25),
    );
    assert_ne!(next.turn, game.turn);
    let (stale, advice) = follow.observe(&rt, &game, SceneId::Training, &updated, &cfg, None, None);
    assert!(advice.is_none());
    assert_eq!(stale.missing, [FollowMissing::new("turn_date", None, true)]);
    assert_eq!(rt.vision_tracker.bundle.as_ref().unwrap().swept_mask, 0);
    let mut wrong_instance = next.clone();
    wrong_instance.identity.instance_id = "another".into();
    let (status, advice) = follow.observe(
        &rt,
        &wrong_instance,
        SceneId::Training,
        &updated,
        &cfg,
        None, None);
    assert!(advice.is_none());
    assert_eq!(
        status.missing,
        [FollowMissing::new("turn_date", None, true)]
    );
}

#[test]
fn an_applied_swap_discards_all_previews_and_an_open_window_none() {
    let cfg = AppConfig::default();
    let mut rt = RuntimeController::from_config(&cfg);
    let mut follow = FollowTraining::default();
    let epoch = SourceEpoch(1);
    let train = tile(10, 4);
    capture(
        &mut follow,
        &mut rt,
        "test",
        epoch,
        SceneId::Training,
        &train,
    );
    let mut modal = ObservedControls::default();
    modal.uaf.consultation = Some(uma_vision::UafConsultationObservation {
        modal_visible: true,
        remaining: Some(3),
        projected_remaining: Some(2),
        after_board: [Some(UafSportColor::Blue); 5],
        ..Default::default()
    });
    let game = capture(
        &mut follow,
        &mut rt,
        "test",
        epoch,
        SceneId::UafConsultation,
        &modal,
    );
    let (status, advice) = follow.observe(&rt, &game, SceneId::UafConsultation, &modal, &cfg, None, None);
    assert_eq!((status.phase, status.next.unwrap().code.as_str()), (FollowPhase::Collecting, "close_page"));
    assert!(advice.is_none() && status.advice.is_none());
    // The window can still be closed without a swap, and nothing has to be read again then.
    assert_eq!(rt.vision_tracker.uaf.history.consulted_steps_this_turn, 0);
    assert_eq!(rt.vision_tracker.uaf.history.training_colors, [Some(UafSportColor::Red); 5]);
    assert_eq!(rt.vision_tracker.bundle.as_ref().unwrap().swept_mask, 1 << 4);
    let mut updated = tile(10, 1);
    let t = updated.uaf.training.as_mut().unwrap();
    t.consultations_remaining = Some(2);
    t.training_colors = [None, None, Some(UafSportColor::Yellow), None, None];
    for _ in 0..2 {
        capture(
            &mut follow,
            &mut rt,
            "test",
            epoch,
            SceneId::Training,
            &updated,
        );
    }
    assert_eq!(rt.vision_tracker.uaf.history.consulted_steps_this_turn, 1);
    assert_eq!(rt.vision_tracker.bundle.as_ref().unwrap().swept_mask, 2);
    let mut lobby = hud(10);
    lobby.uaf.lobby = Some(uma_vision::UafLobbyObservation {
        consultations_remaining: Some(1),
        ..Default::default()
    });
    capture(
        &mut follow,
        &mut rt,
        "test",
        epoch,
        SceneId::CultivationLobby,
        &lobby,
    );
    // The lobby shows no cards. The next training page settles it.
    assert_eq!(rt.vision_tracker.uaf.history.consulted_steps_this_turn, 1);
    let mut again = tile(10, 3);
    let t = again.uaf.training.as_mut().unwrap();
    (t.consultations_remaining, t.training_colors) = (Some(1), [Some(UafSportColor::Blue); 5]);
    capture(&mut follow, &mut rt, "test", epoch, SceneId::Training, &again);
    assert_eq!(rt.vision_tracker.uaf.history.consulted_steps_this_turn, 2);
    assert_eq!(rt.vision_tracker.uaf.history.training_colors, [Some(UafSportColor::Blue); 5]);
    assert_eq!(rt.vision_tracker.bundle.as_ref().unwrap().swept_mask, 1 << 3);
}

#[test]
fn same_career_deck_from_partial_formation_and_confirm_survives_turns_then_resets() {
    let cfg = AppConfig::default();
    let mut rt = RuntimeController::from_config(&cfg);
    let package = crate::runtime_tests::data_with_effectless_card();
    assert!(
        package
            .catalog
            .support_card_by_id(crate::runtime_tests::EFFECTLESS_CARD)
            .is_some()
    );
    rt.card_db = Some(package.cards);
    rt.catalog = Some(Arc::new(package.catalog));
    let mut follow = FollowTraining::default();
    let epoch = SourceEpoch(1);
    let mut frame = ObservedControls {
        observed_uma_id: Some(100101),
        formation_summary: true,
        deck_slots: Some(std::array::from_fn(|i| ObservedDeckSlot {
            slot: i,
            card_id: (i != 2).then_some(30188),
            limit_break: (i == 2).then_some(3),
            live_vector: None,
        })),
        ..Default::default()
    };
    let prep = capture(
        &mut follow,
        &mut rt,
        "device",
        epoch,
        SceneId::PrepConfirm,
        &frame,
    );
    assert!(rt.vision_tracker.bundle.is_none());
    let (status, advice) = follow.observe(&rt, &prep, SceneId::PrepConfirm, &frame, &cfg, None, None);
    assert_eq!(status.phase, FollowPhase::Waiting);
    assert_missing(&status, "support_card_id", &[2], true);
    assert_missing(&status, "support_limit_break", &[0, 1, 3, 4, 5], true);
    assert!(advice.is_none());
    let g = capture(
        &mut follow,
        &mut rt,
        "device",
        epoch,
        SceneId::CultivationLobby,
        &hud(24),
    );
    assert_eq!(g.identity.run_id, prep.identity.run_id);
    frame.observed_uma_id = None;
    frame.deck_slots = Some(std::array::from_fn(|i| ObservedDeckSlot {
        slot: i,
        card_id: (i == 2).then_some(crate::runtime_tests::EFFECTLESS_CARD),
        limit_break: (i != 2).then_some(4),
        live_vector: None,
    }));
    let modal = capture(
        &mut follow,
        &mut rt,
        "device",
        epoch,
        SceneId::SystemModal,
        &frame,
    );
    let (status, _) = follow.observe(&rt, &modal, SceneId::SystemModal, &frame, &cfg, None, None);
    assert_missing(&status, "support_card_id", &[], true);
    assert_missing(&status, "support_limit_break", &[], true);
    assert_missing(&status, "support_card_effects", &[2], true);
    let missing = uma_brain::uaf_input::MissingCard {
        card_id: crate::runtime_tests::EFFECTLESS_CARD,
        limit_break: 3,
    };
    assert_eq!(follow.missing_cards, [missing]);
    let game = capture(
        &mut follow,
        &mut rt,
        "device",
        epoch,
        SceneId::CultivationLobby,
        &hud(25),
    );
    let (status, _) = follow.observe(&rt, &game, SceneId::CultivationLobby, &hud(25), &cfg, None, None);
    assert_missing(&status, "support_card_effects", &[2], true);
    assert_eq!(follow.missing_cards, [missing]);
    assert_eq!(rt.vision_tracker.uma_id, Some(100101));
    let scope = rt.vision_tracker.resolve_run_id(
        SourceEpoch(3),
        ScenarioKind::Uaf,
        SceneId::Training,
        Some(25),
    );
    assert_ne!(scope, game.identity.run_id);
    assert!(rt.vision_tracker.deck_slots.iter().all(Option::is_none));
    assert!(rt.vision_tracker.uma_id.is_none());
}

#[test]
fn trainings_the_story_closed_are_optional_for_follow_and_for_automatic_play() {
    let cfg = AppConfig::default();
    let mut rt = RuntimeController::from_config(&cfg);
    let mut follow = FollowTraining::default();
    let mut controls = tile(19, 2);
    controls.restriction = Some(uma_brain::TrainingRestriction::Only(2));
    let game = capture(
        &mut follow,
        &mut rt,
        "test",
        SourceEpoch(1),
        SceneId::Training,
        &controls,
    );
    let (status, _) = follow.observe(&rt, &game, SceneId::Training, &controls, &cfg, None, None);
    assert_missing(&status, "training_slot", &[0, 1, 3, 4], false);
    assert_missing(&status, "training_slot", &[], true);
    for name in ["tile_1", "tile_2", "tile_4", "tile_5"] {
        assert!(!follow.raw.iter().any(|s| s == name));
    }
}

#[test]
fn a_partial_frame_reopens_only_the_slot_with_a_contradictory_reward() {
    let cfg = AppConfig::default();
    let mut rt = RuntimeController::from_config(&cfg);
    let mut follow = FollowTraining::default();
    for slot in 0..5 {
        capture(
            &mut follow,
            &mut rt,
            "test",
            SourceEpoch(1),
            SceneId::Training,
            &tile(7, slot),
        );
    }
    let mut blurred = tile(7, 3);
    blurred.selected_tile_detail.as_mut().unwrap().fail_rate = None;
    capture(
        &mut follow,
        &mut rt,
        "test",
        SourceEpoch(1),
        SceneId::Training,
        &blurred,
    );
    assert!(rt.vision_tracker.bundle.as_ref().unwrap().sweep_complete);
    blurred.selected_tile_detail.as_mut().unwrap().stat_gains[0] = Some(7);
    let game = capture(
        &mut follow,
        &mut rt,
        "test",
        SourceEpoch(1),
        SceneId::Training,
        &blurred,
    );
    let b = rt.vision_tracker.bundle.as_ref().unwrap();
    assert!(!b.sweep_complete);
    assert_eq!(b.swept_mask, 0b10111);
    assert!(b.rule_tiles[3].is_none());
    let (status, advice) = follow.observe(&rt, &game, SceneId::Training, &blurred, &cfg, None, None);
    assert_missing(&status, "training_failure_rate", &[3], true);
    assert!(advice.is_none());
}

#[test]
fn the_board_shows_every_training_as_it_is_seen() {
    let mut follow = FollowTraining::default();
    let mut rt = RuntimeController::from_config(&AppConfig::default());
    let epoch = SourceEpoch(1);
    let game = capture(&mut follow, &mut rt, "one", epoch, SceneId::CultivationLobby, &hud(30));
    let board = |rt: &RuntimeController, game: &CommittedSnapshot, scene| crate::follow::board::Portraits::default().board(rt, game, scene, None);
    assert_eq!(board(&rt, &game, SceneId::CultivationLobby), None);
    let mut page = tile(30, 2);
    let detail = page.selected_tile_detail.as_mut().unwrap();
    detail.vital_delta_pct = Some(-20.6);
    detail.partners = vec![
        uma_vision::ObservedPartner { occupied: true, card_type: Some(2), bond_pct: Some(80), is_rainbow: Some(true), ..Default::default() },
        uma_vision::ObservedPartner::default(),
    ];
    let game = capture(&mut follow, &mut rt, "one", epoch, SceneId::Training, &page);
    let tiles = board(&rt, &game, SceneId::Training).unwrap();
    assert!(tiles.iter().all(|t| t.color == Some(UafSportColor::Red) && t.level_gain == Some(2) && t.open));
    assert_eq!((tiles[2].gains, tiles[2].skill_points, tiles[2].vitality), ([Some(4); 5], Some(3), Some(-21)));
    assert_eq!(tiles[2].partners, [crate::follow::FollowPartner { card_type: Some(2), bond: Some(80), hint: false, friendship: true, name: None, portrait: None }]);
    assert_eq!((tiles[1].gains, tiles[1].failure_rate), ([None; 5], None));
    assert_eq!(board(&rt, &game, SceneId::RaceEntry), None);
}
