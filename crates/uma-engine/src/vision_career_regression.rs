use super::*;
use uma_vision::{UafTrainingObservation, VisionTurnObservation};

#[test]
fn restarted_trackers_never_reuse_an_epoch_run() {
    let start = |tracker: &mut VisionCareerTracker| {
        tracker.resolve_run_id(
            SourceEpoch(1),
            ScenarioKind::Uaf,
            SceneId::CultivationLobby,
            Some(1),
        )
    };
    let mut first = VisionCareerTracker::default();
    let id = start(&mut first);
    assert_eq!(start(&mut first), id);
    first.reset_all();
    assert_ne!(start(&mut first), id);
    assert_ne!(start(&mut VisionCareerTracker::default()), id);
}

#[test]
fn percentage_stays_unscaled_until_observed_max_and_same_turn_uaf_refreshes_after_sweep() {
    let mut tracker = VisionCareerTracker::default();
    let mut controls = ObservedControls {
        hud_turn: Some(VisionTurnObservation {
            turn: Some(12),
            vital_pct: Some(30.0),
            ..Default::default()
        }),
        ..Default::default()
    };
    let observe = |t: &mut VisionCareerTracker, scene, c: &ObservedControls| {
        t.observe_frame(
            "device",
            SourceEpoch(1),
            "run",
            ScenarioKind::Uaf,
            scene,
            c)
    };
    observe(&mut tracker, SceneId::CultivationLobby, &controls);
    let b = tracker.bundle.as_ref().unwrap();
    assert_eq!((b.lobby_vital, b.max_vital), (None, None));
    assert_eq!(b.vital_pct_rounded(), Some(30));
    assert_eq!(tracker.build_rule_turn().vitality, Some(30));
    controls.hud_turn = None;
    controls.observed_max_vital = Some(120);
    observe(&mut tracker, SceneId::Training, &controls);
    assert_eq!(tracker.build_rule_turn().vitality, Some(30));
    let b = tracker.bundle.as_mut().unwrap();
    assert_eq!((b.lobby_vital, b.max_vital), (Some(36), Some(120)));
    assert_eq!(b.vital_pct_rounded(), Some(30));
    b.sweep_complete = true;
    let rev = b.input_rev;
    controls.uaf.training = Some(UafTrainingObservation {
        training_colors: [Some(uma_core::UafSportColor::Blue); 5],
        consultations_remaining: Some(2),
        ..Default::default()
    });
    assert!(observe(&mut tracker, SceneId::Training, &controls));
    let b = tracker.bundle.as_ref().unwrap();
    assert_eq!(b.input_rev, rev + 1);
    assert_eq!(b.uaf_state.as_ref().unwrap().input_rev, b.input_rev);
    assert_eq!(tracker.uaf.history.consultations_remaining, Some(2));
    assert_eq!(
        tracker.uaf.history.training_colors,
        [Some(uma_core::UafSportColor::Blue); 5]
    );
    assert!(!observe(&mut tracker, SceneId::Training, &controls));
}

#[test]
fn same_turn_board_and_lock_changes_rebuild_training_targets() {
    use uma_core::UafSportColor::{Blue, Red};

    let mut tracker = VisionCareerTracker::default();
    let mut training = UafTrainingObservation {
        training_colors: [Some(Blue); 5],
        consultations_remaining: Some(3),
        tile_locked: [Some(false); 5],
        tile_level_gains: [Some(3); 5],
        ..Default::default()
    };
    let observe = |tracker: &mut VisionCareerTracker, t: &UafTrainingObservation, restriction| {
        let mut controls = ObservedControls {
            hud_turn: Some(VisionTurnObservation {
                turn: Some(5),
                ..Default::default()
            }),
            restriction,
            ..Default::default()
        };
        controls.uaf.training = Some(t.clone());
        tracker.observe_frame(
            "device",
            SourceEpoch(1),
            "run",
            ScenarioKind::Uaf,
            SceneId::Training,
            &controls)
    };
    let sweep = |tracker: &mut VisionCareerTracker| {
        for slot in 0..5 {
            let tile = ObservedTileDetail {
                slot,
                stat_gains: [Some(1); 5],
                skill_pt_gain: Some(5),
                fail_rate: Some(0),
                ..Default::default()
            };
            tracker.record_swept_tile(slot, tile, None, Default::default());
        }
        let b = tracker.bundle.as_ref().unwrap();
        assert!(b.sweep_complete && b.rule_tiles.iter().all(Option::is_some));
        b.input_rev
    };
    let check = |tracker: &VisionCareerTracker, rev, mask| {
        let b = tracker.bundle.as_ref().unwrap();
        assert_eq!(b.target_mask, mask);
        assert_eq!(b.swept_mask, 0);
        assert!(!b.sweep_complete);
        assert!(b.tiles.iter().all(Option::is_none));
        assert!(b.rule_tiles.iter().all(Option::is_none));
        assert_eq!(b.input_rev, rev + 1);
        assert_eq!(b.uaf_state.as_ref().unwrap().input_rev, b.input_rev);
    };

    assert!(observe(
        &mut tracker,
        &training,
        Some(TrainingRestriction::Unrestricted)
    ));
    // 26 December, turns 17, 24, 46 and 67: the page flashed when the training was started and
    // showed another card without its level. On turn 24 the count was still there.
    sweep(&mut tracker);
    for count in [None, Some(3)] {
        let flash = UafTrainingObservation {
            training_colors: [Blue, Blue, Blue, Red, Blue].map(Some), consultations_remaining: count, ..training.clone()
        };
        assert!(!observe(&mut tracker, &flash, None));
        assert_eq!(tracker.uaf.history.training_colors, [Some(Blue); 5]);
    }
    // A card that was read wrongly first is corrected, and the numbers beside it stay.
    let mut clear = UafTrainingObservation { training_colors: [Blue, Blue, Blue, Red, Blue].map(Some), ..training.clone() };
    clear.tile_sport_levels[3] = Some(9);
    assert!(observe(&mut tracker, &clear, None));
    assert_eq!((tracker.uaf.history.training_colors[3], tracker.bundle.as_ref().unwrap().swept_mask), (Some(Red), 0b1_1111));
    clear.training_colors[3] = Some(Blue);
    assert!(observe(&mut tracker, &clear, None));
    // A swap shows a lower count, on this page or before it in the lobby.
    for (at, count) in [(2, Some(2)), (3, None)] {
        let rev = sweep(&mut tracker);
        if count.is_none() {
            tracker.uaf.history.consultations_remaining = Some(1);
        }
        training.training_colors[at] = Some(Red);
        (training.tile_level_gains, training.consultations_remaining) = ([None; 5], count);
        assert!(observe(&mut tracker, &training, None));
        check(&tracker, rev, 0b1_1111);
        assert_eq!((tracker.uaf.history.tile_level_gains, tracker.uaf.history.training_colors), ([None; 5], training.training_colors));
    }
    // A closed training does not change what the others are worth.
    training.consultations_remaining = Some(1);
    assert!(sweep(&mut tracker) > 0 && !observe(&mut tracker, &training, None));
    training.tile_locked[1] = Some(true);
    assert!(observe(&mut tracker, &training, None));
    let b = tracker.bundle.as_ref().unwrap();
    assert_eq!((b.target_mask, b.swept_mask, b.sweep_complete), (0b1_1101, 0b1_1111, true));
    assert!(!observe(&mut tracker, &training, None));
    assert!(observe(
        &mut tracker,
        &training,
        Some(TrainingRestriction::Only(3))
    ));
    assert_eq!(tracker.bundle.as_ref().unwrap().target_mask, 1 << 3);
}

#[test]
fn a_flashing_gain_neither_invalidates_the_board_nor_outlives_a_swap() {
    use uma_core::UafSportColor::{Blue, Red, Yellow};
    let mut tracker = VisionCareerTracker::default();
    let mut show = |level, color, count| {
        let mut controls = ObservedControls {
            hud_turn: Some(VisionTurnObservation { turn: Some(26), ..Default::default() }),
            ..Default::default()
        };
        controls.uaf.training = Some(UafTrainingObservation {
            training_colors: [Blue, Red, Yellow, color, Blue].map(Some),
            tile_level_gains: [4, 4, 9, level, 11].map(Some),
            consultations_remaining: Some(count),
            ..Default::default()
        });
        tracker.observe_frame("test", SourceEpoch(1), "run", ScenarioKind::Uaf, SceneId::Training, &controls);
        (tracker.uaf.history.tile_level_gains[3], tracker.bundle.as_ref().unwrap().input_rev)
    };
    let first = show(3, Red, 3);
    assert_eq!(first.0, Some(3));
    assert_eq!(show(11, Red, 3), first);
    assert_eq!(show(3, Red, 3), first);
    assert_eq!(show(11, Red, 3), first);
    assert_eq!(show(11, Red, 3).0, Some(11));
    assert_eq!(show(6, Yellow, 2).0, Some(6));
    tracker.uaf.history.tile_level_gains[3] = None;
    let mut next = ObservedControls { hud_turn: Some(VisionTurnObservation { turn: Some(26), ..Default::default() }), ..Default::default() };
    next.uaf.training = Some(UafTrainingObservation { tile_level_gains: [Some(7); 5], ..Default::default() });
    tracker.observe_frame("test", SourceEpoch(1), "run", ScenarioKind::Uaf, SceneId::Training, &next);
    assert_eq!(tracker.uaf.history.tile_level_gains[3], Some(7));
}
