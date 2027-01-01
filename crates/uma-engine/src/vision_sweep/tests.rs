use super::*;
use crate::StateCommitter;
use crate::flow::TurnOption;
use crate::runtime_tests::proposal;
use uma_core::{ScenarioKind, StateSource};
use uma_vision::{ObservedTileDetail, VisionTurnObservation};

#[test]
fn returns_to_lobby_when_turn_baseline_is_missing_on_training() {
    let mut p = proposal("vision-run-1-1");
    p.source = StateSource::Vision;
    p.scenario = ScenarioKind::Uaf;
    p.turn = 25;
    p.max_turn = 78;
    let game = StateCommitter::new("test", StateSource::Vision)
        .commit(p)
        .unwrap();

    let mut tracker = VisionCareerTracker::default();
    let mut controls = ObservedControls {
        hud_turn: Some(VisionTurnObservation {
            turn: Some(25),
            ..Default::default()
        }),
        dismiss_notice: Some((254, 3683)),
        selected_training: Some(4),
        selected_tile_detail: Some(ObservedTileDetail {
            slot: 4,
            fail_rate: Some(0),
            skill_pt_gain: Some(0),
            stat_gains: [Some(0); 5],
            ..Default::default()
        }),
        turn_options: vec![TurnOption {
            train: 0,
            target: (314, 3216),
            visual_score: None,
            consumes: None,
        }],
        ..Default::default()
    };
    tracker.observe_frame("test", game.identity.source_epoch, &game.identity.run_id, game.scenario, SceneId::Training, &controls);
    let mut sweeper = VisionTrainingSweeper::default();
    let (act, captured) = sweeper.step(&game, SceneId::Training, 10, 1000, &controls, &mut tracker, Default::default());
    assert!(!captured);
    assert!(matches!(
        act,
        SweepAction::Tap(ActionIntent::Tap {
            x: 254,
            y: 3683,
            ref reason
        }) if reason == "return to lobby for turn baseline"
    ));

    controls.hud_turn.as_mut().unwrap().vital_pct = Some(37.0);
    controls.illness = Some(false);
    tracker.observe_frame("test", game.identity.source_epoch, &game.identity.run_id, game.scenario, SceneId::CultivationLobby, &controls);
    let (act2, captured2) = sweeper.step(&game, SceneId::Training, 11, 1100, &controls, &mut tracker, Default::default());
    assert!(captured2);
    assert!(matches!(
        act2,
        SweepAction::Tap(ActionIntent::Tap {
            x: 314,
            y: 3216,
            ref reason
        }) if reason == "preview training slot 0"
    ));
}

#[test]
fn preview_timeout_never_retaps_unknown_invalid_or_stale_selection() {
    let mut p = proposal("vision-run-1-1");
    p.source = StateSource::Vision;
    p.scenario = ScenarioKind::Uaf;
    p.turn = 10;
    p.max_turn = 78;
    let game = StateCommitter::new("test", StateSource::Vision).commit(p).unwrap();

    let mut tracker = VisionCareerTracker::default();
    let mut controls = ObservedControls {
        hud_turn: Some(VisionTurnObservation { turn: Some(10), vital_pct: Some(80.0), ..Default::default() }),
        illness: Some(false),
        selected_training: Some(0),
        selected_tile_detail: Some(ObservedTileDetail {
            slot: 0,
            fail_rate: None,
            skill_pt_gain: Some(0),
            stat_gains: [Some(10), Some(0), Some(0), Some(0), Some(0)],
            ..Default::default()
        }),
        turn_options: vec![
            TurnOption { train: 0, target: (100, 1000), visual_score: None, consumes: None },
            TurnOption { train: 1, target: (200, 1000), visual_score: None, consumes: None },
        ],
        ..Default::default()
    };
    tracker.observe_frame("test", game.identity.source_epoch, &game.identity.run_id, game.scenario, SceneId::CultivationLobby, &controls);

    let mut sweeper = VisionTrainingSweeper::default();
    // Incomplete detail waits without setting swept_mask.
    let (w1, cap1) = sweeper.step(&game, SceneId::Training, 1, 1000, &controls, &mut tracker, Default::default());
    assert!(!cap1 && matches!(w1, SweepAction::Wait(_)));
    assert_eq!(tracker.bundle.as_ref().unwrap().swept_mask, 0);

    // Complete detail captures slot 0 and requests preview slot 1.
    controls.selected_tile_detail.as_mut().unwrap().fail_rate = Some(0);
    let (t1, cap2) = sweeper.step(&game, SceneId::Training, 2, 1100, &controls, &mut tracker, Default::default());
    assert!(cap2);
    let tap_intent = match t1 { SweepAction::Tap(i) => i, _ => panic!("expected tap") };
    sweeper.note_dispatched(2, 1100, &game, &tap_intent);

    // An unchanged selection never authorizes another preview.
    let (w2, _) = sweeper.step(&game, SceneId::Training, 3, 2000, &controls, &mut tracker, Default::default());
    assert!(matches!(w2, SweepAction::Wait(_)));
    for (id, selection) in [(2, Some(0)), (4, None), (5, Some(5)), (6, Some(-1))] {
        controls.selected_training = selection;
        let (action, _) = sweeper.step(&game, SceneId::Training, id, 2300, &controls, &mut tracker, Default::default());
        assert!(matches!(action, SweepAction::Wait(_)));
        assert_eq!(sweeper.pending_target_slot(), Some(1));
    }
    controls.selected_training = Some(0);
    let (t2, _) = sweeper.step(&game, SceneId::Training, 7, 2300, &controls, &mut tracker, Default::default());
    assert!(matches!(t2, SweepAction::Wait(_)));
}

#[test]
fn resolve_run_id_ignores_single_frame_turn_glitch_and_resets_on_two_frames() {
    let mut tracker = VisionCareerTracker::default();
    let epoch = uma_core::SourceEpoch(1);
    let r1 = tracker.resolve_run_id(epoch, ScenarioKind::Uaf, SceneId::CultivationLobby, Some(25));
    tracker.permanent_levels[0] = Some(3);
    tracker.note_alarm_receipt(crate::runtime_parity::receipts::AlarmUse { turn: 25, before: Some(0) });
    assert!(!tracker.is_pending_rewind());

    // Single-frame OCR turn glitch (25 -> 2): preserves run_id, levels, alarms, and suppresses observe_frame.
    let r_glitch = tracker.resolve_run_id(epoch, ScenarioKind::Uaf, SceneId::CultivationLobby, Some(2));
    assert_eq!(r_glitch, r1);
    assert!(tracker.is_pending_rewind());
    let controls = ObservedControls {
        hud_turn: Some(VisionTurnObservation { turn: Some(2), ..Default::default() }),
        ..Default::default()
    };
    assert!(!tracker.observe_frame("inst", epoch, &r_glitch, ScenarioKind::Uaf, SceneId::CultivationLobby, &controls));
    assert_eq!(tracker.permanent_levels[0], Some(3));
    assert_eq!(tracker.alarms_used_in_run, 1);

    // Recovery to Turn 25 clears pending rewind without changing run_id.
    let r_rec = tracker.resolve_run_id(epoch, ScenarioKind::Uaf, SceneId::CultivationLobby, Some(25));
    assert_eq!(r_rec, r1);
    assert!(!tracker.is_pending_rewind());

    // Two consecutive frames of Turn 1 advance cleanly to a new run_id.
    let r_hold = tracker.resolve_run_id(epoch, ScenarioKind::Uaf, SceneId::CultivationLobby, Some(1));
    assert_eq!(r_hold, r1);
    let r2 = tracker.resolve_run_id(epoch, ScenarioKind::Uaf, SceneId::CultivationLobby, Some(1));
    assert_ne!(r2, r1);
    assert!(!tracker.is_pending_rewind());
}

#[test]
fn an_unread_training_is_deferred_but_remains_selectable() {
    let mut p = proposal("vision-run-1-1");
    (p.source, p.scenario, p.turn, p.max_turn) = (StateSource::Vision, ScenarioKind::Uaf, 10, 78);
    let game = StateCommitter::new("test", StateSource::Vision).commit(p).unwrap();
    let mut tracker = VisionCareerTracker::default();
    let page = |slot: usize, gain| ObservedControls {
        hud_turn: Some(VisionTurnObservation { turn: Some(10), vital_pct: Some(80.0), ..Default::default() }),
        illness: Some(false),
        selected_training: Some(slot as i32),
        selected_tile_detail: Some(ObservedTileDetail {
            slot, fail_rate: Some(0), skill_pt_gain: Some(3), stat_gains: [gain; 5], ..Default::default()
        }),
        turn_options: (0..5).map(|train| TurnOption {
            train, target: (100 * train, 1000), visual_score: None, consumes: None,
        }).collect(),
        ..Default::default()
    };
    tracker.observe_frame("test", game.identity.source_epoch, &game.identity.run_id, game.scenario,
        SceneId::CultivationLobby, &page(0, None));
    let mut sweeper = VisionTrainingSweeper::default();
    let mut at = |slot, gain, frame: u64, now, tracker: &mut VisionCareerTracker| {
        let (action, _) = sweeper.step(&game, SceneId::Training, frame, now, &page(slot, gain), tracker, Default::default());
        if let SweepAction::Tap(tap) = &action {
            sweeper.note_dispatched(frame, now, &game, tap);
        }
        action
    };
    assert!(matches!(at(0, None, 1, 1_000, &mut tracker), SweepAction::Wait(_)));
    assert!(matches!(at(0, None, 2, 5_900, &mut tracker), SweepAction::Wait(_)));
    let next = at(0, None, 3, 6_100, &mut tracker);
    assert!(matches!(next, SweepAction::Tap(ActionIntent::Tap { x: 100, .. })));
    for slot in 1..5 {
        at(slot, Some(5), 10 + slot as u64, 7_000 + slot as u64, &mut tracker);
    }
    let b = tracker.bundle.as_mut().unwrap();
    assert_eq!((b.sweep_complete, b.swept_mask, b.target_mask), (false, 0b1_1110, 0b1_1111));
    b.update_training_targets(&page(1, Some(5)));
    assert_eq!((b.pending_previews(), b.unread_mask), (0, 1));
    b.enabled[0] = Some(false);
    b.update_training_targets(&page(1, Some(5)));
    assert_eq!((b.target_mask, b.unread_mask), (0b1_1110, 0));
    b.enabled[0] = Some(true);
    b.update_training_targets(&page(1, Some(5)));
    assert_eq!(b.pending_previews(), 1);
    b.clear_sweep();
    assert_eq!(b.pending_previews(), 0b1_1111);
}
