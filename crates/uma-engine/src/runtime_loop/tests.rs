use super::*;
use crate::{ObservedControls, StateProposal};
use uma_brain::{RaceTurnContext, RuleTraining, TrainingRestriction};
use uma_core::{AnchorZone, PixelFormat, SourceEpoch};
use uma_vision::{AnchoredRegion, VisionTurnObservation};

fn vision_snapshot(day: u16) -> CommittedSnapshot {
    let mut committer = StateCommitter::new("test", StateSource::Vision);
    committer
        .commit(StateProposal {
            run_id: "frame-test".into(),
            source: StateSource::Vision,
            source_epoch: SourceEpoch(1),
            scenario: ScenarioKind::Uaf,
            scene: SceneId::Training,
            turn: day,
            max_turn: 67,
            input_rev: 1,
            vital: 77,
            mood: 4,
            skill_pt: 123,
            five_status: [400, 330, 320, 301, 285],
            has_illness: false,
            conversion_phase: "Training|obs=3ff".into(),
            conversion_ready: true,
            validity: Some(crate::VisionObservationValidity::ALL),
        })
        .unwrap()
}

fn vitals() -> crate::committer::ObservedVitals {
    crate::committer::ObservedVitals {
        stats: [Some(400), Some(330), Some(320), Some(301), Some(285)],
        vitality: Some(77),
        mood: Some(4),
        illness: Some(false),
    }
}

fn screen(scene: SceneId) -> ScreenSnapshot {
    ScreenSnapshot {
        frame_id: 10,
        scene,
        confidence: 1.0,
        stable: true,
    }
}

fn tile(failure_rate: u8) -> RuleTraining {
    RuleTraining {
        gains: [1, 2, 3, 4, 5],
        skill_points: 7,
        low_bonds: 1,
        hints: 0,
        rainbows: 0,
        failure_rate: Some(failure_rate),
    }
}

fn synthetic_frame(width: u32, height: u32) -> Frame {
    let mut bytes = vec![0u8; (width * height * 4) as usize];
    for y in 0..height {
        for x in 0..width {
            let v = if ((x / 4) + (y / 4)) % 2 == 0 { 40u8 } else { 220u8 };
            let i = ((y * width + x) * 4) as usize;
            bytes[i..i + 4].copy_from_slice(&[v, v.wrapping_add(25), 255 - v, 255]);
        }
    }
    Frame {
        frame_id: 1,
        width,
        height,
        format: PixelFormat::Rgba8,
        captured_at_ms: 1,
        bytes: Arc::from(bytes),
    }
}

fn vision_proposal(day: u16, run: &str) -> StateProposal {
    StateProposal {
        run_id: run.into(),
        source: StateSource::Vision,
        source_epoch: SourceEpoch(1),
        scenario: ScenarioKind::Uaf,
        scene: SceneId::Training,
        turn: day,
        max_turn: 78,
        input_rev: 1,
        vital: 70,
        mood: 4,
        skill_pt: 50,
        five_status: [300; 5],
        has_illness: false,
        conversion_phase: "Training|obs=3ff".into(),
        conversion_ready: true,
        validity: Some(crate::VisionObservationValidity::ALL),
    }
}

#[test]
fn matching_snapshot_and_frame_populate_the_one_based_rule_turn() {
    let game = vision_snapshot(36);
    let mut controls = ObservedControls {
        ..Default::default()
    };
    controls.trainings[2] = Some(tile(13));
    let tr = screen(SceneId::Training);
    let turn = rules::live_rule_turn(&game, &tr, &controls, None, vitals());
    assert!(turn.fresh);
    assert_eq!(turn.turn, Some(36));
    assert_eq!(turn.remaining_turns, Some(31));
    assert_eq!(turn.stats, game.five_status.map(Some));
    assert_eq!((turn.vitality, turn.mood, turn.illness), (Some(77), Some(4), Some(false)));
    assert_eq!(turn.mandatory_race, Some(false));
    assert!(turn.trainings[1].is_none());
    assert_eq!(turn.trainings[2].as_ref().unwrap().failure_rate, Some(13));
    let mut game = game;
    game.scenario = ScenarioKind::Uaf;
    controls.race_turn = Some(RaceTurnContext {
        turn: 36,
        is_goal_race_turn: true,
        ..Default::default()
    });
    assert_eq!(
        rules::live_rule_turn(&game, &tr, &controls, None, vitals()).mandatory_race,
        Some(true)
    );
}

#[test]
fn incomplete_snapshots_leave_unread_fields_absent() {
    let mut game = vision_snapshot(5);
    game.conversion_ready = false;
    let controls = ObservedControls {
        hud_turn: Some(VisionTurnObservation {
            five_status: [None, Some(12), None, None, Some(10)],
            vital_pct: Some(60.0),
            ..Default::default()
        }),
        ..Default::default()
    };
    let lobby = rules::live_rule_turn(
        &game,
        &screen(SceneId::CultivationLobby),
        &controls,
        None,
        Default::default(),
    );
    assert_eq!(lobby.stats, [None, Some(12), None, None, Some(10)]);
    assert_eq!((lobby.vitality, lobby.mood, lobby.illness), (Some(60), None, None));
    let tr = rules::live_rule_turn(
        &game,
        &screen(SceneId::Training),
        &controls,
        None,
        Default::default(),
    );
    assert_eq!(tr.vitality, None);
    let unsettled = ScreenSnapshot {
        stable: false,
        ..screen(SceneId::Training)
    };
    assert!(!rules::live_rule_turn(&game, &unsettled, &controls, None, Default::default()).fresh);
}

/// The locks on record for the turn of the last commit.
fn restriction(svc: &EngineService) -> Option<TrainingRestriction> {
    let game = svc.committer.read().unwrap().latest().cloned().unwrap();
    svc.runtime.lock().unwrap().vision_tracker.turn_bundle(&game)?.restriction
}

#[test]
fn commit_advancing_during_frame_observation_discards_old_pixels() {
    for (day, run) in [(6, "first"), (5, "second")] {
        let cfg = AppConfig {
            ..Default::default()
        };
        let svc = Arc::new(EngineService::new(cfg));
        svc.commit_vision(vision_proposal(5, "first")).unwrap();
        let previous = svc.snapshot().game.unwrap();
        let frame = synthetic_frame(180, 320);
        let mapper = ViewportMapper::from_size(frame.width, frame.height).unwrap();
        svc.register_vision_reference(
            SceneId::Training,
            AnchoredRegion { corners: [0.05, 0.05, 0.95, 0.95], zone: AnchorZone::Scale },
            &frame,
            &mapper,
        )
        .unwrap();
        let engine = Arc::downgrade(&svc);
        svc.set_frame_observer(Some(Arc::new(move |_, _, _, scene| {
            assert_eq!(scene, SceneId::Training);
            engine.upgrade().unwrap().commit_vision(vision_proposal(day, run)).unwrap();
            ObservedControls {
                restriction: Some(TrainingRestriction::Only(2)),
                ..Default::default()
            }
        })));
        svc.set_run_status(SessionRunStatus::Running);
        svc.settled_hook()(&frame, &mapper, true);
        let snapshot = svc.snapshot();
        let game = snapshot.game.unwrap();
        assert!(game.identity.commit_seq > previous.identity.commit_seq);
        assert_eq!(game.turn, day);
        assert!(snapshot.latest_flow_intent.is_none());
        assert_eq!(restriction(&svc), None);
    }
}

#[test]
fn calibrated_indicators_require_a_unique_positive_hit() {
    use crate::runtime_observer::{DefaultFrameObserver, RuleControlLayout, SceneControlLayout};
    use uma_vision::{ButtonSpec, HsvRange};
    let svc = EngineService::new(AppConfig::default());
    let (width, height) = (180, 320);
    let bytes = (0..width * height)
        .flat_map(|pixel| if pixel % width < width / 2 { [255, 255, 255, 255] } else { [0, 0, 0, 255] })
        .collect::<Vec<_>>();
    let frame = Frame { width, height, bytes: bytes.into(), frame_id: 1, captured_at_ms: 0, format: PixelFormat::Rgba8 };
    let mapper = ViewportMapper::from_size(frame.width, frame.height).unwrap();
    let indicator = ButtonSpec {
        region: AnchoredRegion { corners: [0.05, 0.05, 0.95, 0.95], zone: AnchorZone::Scale },
        background: HsvRange { hue_deg: [0.0, 360.0], saturation: [0.0, 1.0], value: [0.0, 1.0] },
        min_coverage: 0.1,
        min_contrast: 0.05,
        expected_label: None,
    };
    for (only, unrestricted, expected) in [
        (false, false, None),
        (true, false, Some(TrainingRestriction::Only(3))),
        (false, true, Some(TrainingRestriction::Unrestricted)),
        (true, true, None),
    ] {
        let mut rules = RuleControlLayout {
            unrestricted_training: unrestricted.then(|| indicator.clone()),
            race_button: Some(indicator.clone()),
            ..Default::default()
        };
        rules.only_training[3] = only.then(|| indicator.clone());
        let observer = DefaultFrameObserver {
            layouts: [(SceneId::Training, SceneControlLayout { rules, ..Default::default() })].into(),
            ..Default::default()
        }
        .attach(&svc);
        let controls = observer(&frame, &mapper, true, SceneId::Training);
        assert_eq!(controls.restriction, expected);
        assert_eq!(controls.restriction_conflict, only && unrestricted);
        assert!(controls.turn_options.iter().any(|o| o.train == 9));
        assert!(observer(&frame, &mapper, false, SceneId::Training).restriction.is_none());
    }
}

#[test]
fn contradictory_frame_clears_prior_unrestricted_evidence_on_same_turn() {
    let cfg = AppConfig {
        ..Default::default()
    };
    let svc = EngineService::new(cfg);
    let frame = synthetic_frame(180, 320);
    let mapper = ViewportMapper::from_size(frame.width, frame.height).unwrap();
    svc.register_vision_reference(
        SceneId::Training,
        AnchoredRegion { corners: [0.05, 0.05, 0.95, 0.95], zone: AnchorZone::Scale },
        &frame,
        &mapper,
    )
    .unwrap();
    let hook = svc.settled_hook();
    svc.set_frame_observer(Some(Arc::new(|_, _, _, _| ObservedControls {
        hud_turn: Some(VisionTurnObservation { turn: Some(3), ..Default::default() }),
        restriction: Some(TrainingRestriction::Unrestricted),
        ..Default::default()
    })));
    hook(&frame, &mapper, true);
    assert_eq!(restriction(&svc), Some(TrainingRestriction::Unrestricted));
    svc.set_frame_observer(Some(Arc::new(|_, _, _, _| ObservedControls {
        hud_turn: Some(VisionTurnObservation { turn: Some(3), ..Default::default() }),
        restriction_conflict: true,
        ..Default::default()
    })));
    svc.set_run_status(SessionRunStatus::Running);
    hook(&frame, &mapper, true);
    assert_eq!(
        svc.snapshot().latest_flow_intent,
        Some(ActionIntent::Wait {
            ms: 0,
            reason: "await training restriction observation".into()
        })
    );
    assert_eq!(restriction(&svc), None);
}

#[test]
fn unreadable_training_lock_resumes_when_the_next_frame_proves_the_mask() {
    let svc = EngineService::new(AppConfig::default());
    let frame = synthetic_frame(180, 320);
    let mapper = ViewportMapper::from_size(frame.width, frame.height).unwrap();
    svc.register_vision_reference(
        SceneId::Training,
        AnchoredRegion {corners:[0.05,0.05,0.95,0.95], zone:AnchorZone::Scale},
        &frame,&mapper).unwrap();
    let hook=svc.settled_hook();
    let install = |restriction| {
        svc.set_frame_observer(Some(Arc::new(move |_,_,_,_| ObservedControls {
            hud_turn: Some(VisionTurnObservation {turn:Some(3), ..Default::default()}),
            restriction,
            dismiss_notice: Some((21, 32)),
            ..Default::default()
        })));
    };
    svc.set_run_status(SessionRunStatus::Running);
    install(None);
    hook(&frame,&mapper,true);
    let first=svc.snapshot();
    assert!(matches!(first.latest_flow_intent,Some(ActionIntent::Wait{ref reason,..}) if reason == "await training restriction observation"));
    install(Some(TrainingRestriction::Only(2)));
    hook(&frame,&mapper,true);
    let second=svc.snapshot();
    assert_eq!(restriction(&svc), Some(TrainingRestriction::Only(2)));
    assert!(matches!(second.latest_flow_intent,Some(ActionIntent::Tap {x:21,y:32,ref reason}) if reason == "return to lobby for turn baseline"));
}
