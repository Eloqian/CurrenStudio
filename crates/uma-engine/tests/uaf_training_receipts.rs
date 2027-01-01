//! End-to-end Pure-Vision MC parity, one-outstanding-selection, and receipt reconciliation tests.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use uma_brain::TrainingRestriction;
use uma_core::{
    ActionIntent, AnchorZone, AppConfig, ConsumableKind, DeviceError, DeviceInfo, DevicePort,
    Frame, PixelFormat, SceneId,
    ViewportMapper,
};
use uma_engine::{EngineService, ObservedControls, SessionRunStatus, flow::TurnOption};
use uma_vision::{
    AnchoredRegion, ObservedTileDetail,
    VisionTurnObservation,
};

#[derive(Default)]
struct RecordingDevice {
    taps: Mutex<Vec<(i32, i32)>>,
}

impl RecordingDevice {
    fn taps(&self) -> Vec<(i32, i32)> {
        self.taps.lock().expect("taps poisoned").clone()
    }
}

impl DevicePort for RecordingDevice {
    fn tap_device_px(&self, x: i32, y: i32) -> Result<(), DeviceError> {
        self.taps.lock().expect("taps poisoned").push((x, y));
        Ok(())
    }
    fn swipe_device_px(&self, _: i32, _: i32, _: i32, _: i32, _: u32) -> Result<(), DeviceError> {
        Ok(())
    }
    fn press_key(&self, _: i32) -> Result<(), DeviceError> {
        Ok(())
    }
    fn device_info(&self) -> DeviceInfo {
        DeviceInfo {
            backend: "test".into(),
            instance_index: 0,
            display_id: 0,
            dll_path: None,
            dll_sha256: None,
        }
    }
    fn capture_frame(&self) -> Result<Frame, DeviceError> {
        unreachable!("harness pushes frames via step_observed_frame")
    }
}

fn scene_frame(frame_id: u64, seed: u8) -> Frame {
    let (w, h) = (720usize, 1280usize);
    let mut bytes = vec![0u8; w * h * 4];
    let colors: [[u8; 3]; 6] = [
        [230, 30, 30],   // 0: red
        [30, 220, 40],   // 1: green
        [40, 60, 235],   // 2: blue
        [235, 210, 30],  // 3: yellow
        [210, 40, 225],  // 4: magenta
        [30, 220, 220],  // 5: cyan
    ];
    let hi = colors[usize::from(seed) % 6];
    let stripe_x = 30 + usize::from(seed) * 23;
    let stripe_y = 35 + usize::from(seed) * 19;
    for y in 0..h {
        for x in 0..w {
            let off = (y * w + x) * 4;
            let on = ((x / stripe_x) ^ (y / stripe_y)) & 1 == 0;
            let rgb = if on { hi } else { [20, 20, 20] };
            bytes[off..off + 3].copy_from_slice(&rgb);
            bytes[off + 3] = 255;
        }
    }
    Frame {
        frame_id,
        width: w as u32,
        height: h as u32,
        captured_at_ms: frame_id * 100,
        format: PixelFormat::Rgba8,
        bytes: Arc::from(bytes),
    }
}

const DETAIL: (i32, i32) = (646, 773);
const CLOSE: (i32, i32) = (360, 1183);

type ControlsMap = Arc<Mutex<HashMap<SceneId, ObservedControls>>>;

fn test_harness(
    cfg: AppConfig,
    scenes: &[(SceneId, u8)],
) -> (EngineService, ViewportMapper, Arc<RecordingDevice>, ControlsMap, PathBuf) {
    let svc = EngineService::new(cfg);
    let mapper = ViewportMapper::from_size(720, 1280).expect("720p mapper");
    let region = AnchoredRegion {
        corners: [0.05, 0.05, 0.95, 0.95],
        zone: AnchorZone::Scale,
    };
    for &(scene, seed) in scenes {
        svc.register_vision_reference(scene, region, &scene_frame(1, seed), &mapper)
            .expect("register scene");
    }
    let dev = Arc::new(RecordingDevice::default());
    let journal = std::env::temp_dir().join(format!(
        "uma-vp-{}-{:?}-{}.jsonl",
        std::process::id(),
        std::thread::current().id(),
        scenes.len()
    ));
    let _ = std::fs::remove_file(&journal);
    svc.attach_device(dev.clone(), &journal).expect("attach device");
    let map: ControlsMap = Arc::new(Mutex::new(HashMap::new()));
    let map_obs = Arc::clone(&map);
    svc.set_frame_observer(Some(Arc::new(move |_, _, _, scene| {
        map_obs.lock().unwrap().get(&scene).cloned().unwrap_or_default()
    })));
    svc.set_run_status(SessionRunStatus::Running);
    (svc, mapper, dev, map, journal)
}

fn opts_training() -> Vec<TurnOption> {
    (0..5)
        .map(|s| TurnOption { train: s, target: (100 + s * 80, 1050), visual_score: None, consumes: None })
        .collect()
}

fn opts_lobby() -> Vec<TurnOption> {
    vec![
        TurnOption { train: 6, target: (140, 920), visual_score: None, consumes: None },
        TurnOption { train: 7, target: (240, 920), visual_score: None, consumes: None },
        TurnOption { train: 8, target: (340, 920), visual_score: None, consumes: None },
        TurnOption { train: 9, target: (560, 920), visual_score: None, consumes: None },
    ]
}

fn tile_detail(slot: usize, gains: [u16; 5], fail: u8, vital_delta: f32) -> ObservedTileDetail {
    ObservedTileDetail {
        slot,
        stat_gains: gains.map(Some),
        skill_pt_gain: Some(4),
        fail_rate: Some(fail),
        facility_level: Some(2),
        vital_delta_pct: Some(vital_delta),
        partners: vec![],
    }
}

fn hud(turn: u16, vital_pct: f32) -> VisionTurnObservation {
    VisionTurnObservation {
        turn: Some(turn),
        five_status: [Some(300); 5],
        vital_pct: Some(vital_pct),
        mood: Some(4),
        skill_pt: Some(120),
        ..Default::default()
    }
}

fn lobby_controls(turn: u16, vital: f32, restriction: Option<TrainingRestriction>) -> ObservedControls {
    ObservedControls {
        hud_turn: Some(hud(turn, vital)),
        observed_caps: Some([1200; 5]),
        observed_max_vital: Some(100),
        illness: Some(false),
        observed_is_qie_zhe: Some(false),
        training_entry: Some((220, 1020)),
        turn_options: opts_lobby(),
        restriction,
        ..Default::default()
    }
}

fn set_tile(
    map: &ControlsMap,
    turn: u16,
    vital: f32,
    selected: Option<i32>,
    detail: Option<ObservedTileDetail>,
    restriction: Option<TrainingRestriction>,
) {
    let c = ObservedControls {
        hud_turn: Some(hud(turn, vital)),
        observed_caps: Some([1200; 5]),
        observed_max_vital: Some(100),
        illness: Some(false),
        observed_is_qie_zhe: Some(false),
        turn_options: opts_training(),
        dismiss_notice: Some((50, 1180)),
        selected_training: selected,
        selected_tile_detail: detail,
        restriction: Some(restriction.unwrap_or(TrainingRestriction::Unrestricted)),
        ..Default::default()
    };
    map.lock().unwrap().insert(SceneId::Training, c);
}

/// The turn begins with the trainee's conditions. Ends with one more lobby frame.
fn read_conditions(frames: [Frame; 4], mapper: &ViewportMapper, svc: &EngineService, map: &Mutex<HashMap<SceneId, ObservedControls>>) {
    let mut pages = map.lock().unwrap();
    pages.get_mut(&SceneId::CultivationLobby).unwrap().uaf.lobby =
        Some(uma_vision::UafLobbyObservation { ability_button: Some(DETAIL), ..Default::default() });
    pages.insert(SceneId::SystemModal, ObservedControls {
        trainee_status: Some(uma_vision::aptitude_status::TraineeStatus { close_button: Some(CLOSE), ..Default::default() }),
        trainee_conditions: Some(uma_vision::trainee_conditions::ConditionPage {
            ids: vec![], at_top: true, at_bottom: true, drag: [(360, 1024), (360, 832)],
        }),
        ..Default::default()
    });
    drop(pages);
    for frame in frames {
        svc.step_observed_frame(&frame, mapper, true, frame.captured_at_ms);
    }
}

#[test]
fn commit_training_live_reconciliation_protects_single_tap_and_closes_on_turn_advance() {
    let cfg = AppConfig::default();
    let scenes = [
        (SceneId::PrepDeck, 0), (SceneId::CultivationLobby, 1), (SceneId::Training, 2),
        (SceneId::EventChoice, 3), (SceneId::RaceResult, 4), (SceneId::FactorResult, 5),
    ];
    let (svc, mapper, dev, map, journal) = test_harness(cfg, &scenes);
    // This regression exercises the receipt owner with a known model-selected training.
    // A separate regression below covers an incomplete input being denied at the chooser.
    let commit = |turn: u16, frame_id| {
        let cfg = AppConfig::default();
        let model = uma_brain::UafDecision {
            forecast: None,
            source: uma_brain::UafDecisionSource::OnnxModel {
                provider: "fixture".into(), track: "shared".into(),
                contract_version: "uaf_dual_v2".into(), schema_version: "uaf_nn_v2.1".into(),
            },
            action: uma_core::UafAction::Train { slot: 0, consultation: uma_core::UafConsultationKind::None },
            value_mean: 0., value_stdev: 0., value: 0., top_candidates: vec![], elapsed_ms: 0.,
        };
        let game = svc.snapshot().game.unwrap();
        assert_eq!(game.turn, turn);
        let screen = uma_vision::ScreenSnapshot { frame_id, scene: SceneId::Training, confidence: 1., stable: true };
        let options = opts_training();
        let mut context = uma_engine::ScenarioContext::new(&game, &screen, &cfg, frame_id * 100);
        context.uaf_decision = Some(&model);
        context.flow_input.turn_options = &options;
        context.flow_input.selected_training = Some(0);
        let mut router = uma_engine::ScenarioRouter::new(Default::default(), uma_engine::Watchdog::new(5000, 20000, 60000, 0));
        let decision = router.decide(&context);
        assert!(matches!(decision.intent, ActionIntent::ConsumableTap { consumable: ConsumableKind::CommitTraining, .. }));
        svc.execute_decision(&decision, &screen).unwrap();
    };
    let mut fid = 10u64;
    let step = |svc: &EngineService, f: &mut u64, seed: u8| {
        *f += 1;
        svc.step_observed_frame(&scene_frame(*f, seed), &mapper, true, *f * 100);
    };

    map.lock().unwrap().insert(SceneId::CultivationLobby, lobby_controls(10, 75.0, Some(TrainingRestriction::Only(0))));
    set_tile(&map, 10, 75.0, Some(0), Some(tile_detail(0, [25, 0, 10, 0, 0], 0, -20.0)), Some(TrainingRestriction::Only(0)));
    step(&svc, &mut fid, 1);
    assert_eq!(dev.taps().len(), 1);

    step(&svc, &mut fid, 2);
    commit(10, fid);
    let tx = svc.snapshot().active_consumable.expect("CommitTraining tx pending");
    assert_eq!((tx.kind, tx.action_key.as_str()), (ConsumableKind::CommitTraining, "turn-10-action-0"));
    let taps_at_commit = dev.taps().len();

    // Delayed same-turn Training frame + EventChoice + RaceResult keep tx open with NO re-tap.
    for seed in [2u8, 3, 4] {
        step(&svc, &mut fid, seed);
        assert!(svc.snapshot().active_consumable.is_some());
        assert_eq!(dev.taps().len(), taps_at_commit);
    }
    svc.set_run_status(SessionRunStatus::Running);

    // Verified turn advance to turn 11 closes CommitTraining cleanly.
    map.lock().unwrap().insert(SceneId::CultivationLobby, lobby_controls(11, 55.0, Some(TrainingRestriction::Only(0))));
    step(&svc, &mut fid, 1);
    assert!(svc.snapshot().active_consumable.is_none());

    // Final turn (78) CommitTraining reconciles upon reaching settlement screen (FactorResult).
    map.lock().unwrap().insert(SceneId::CultivationLobby, lobby_controls(78, 70.0, Some(TrainingRestriction::Only(0))));
    set_tile(&map, 78, 70.0, Some(0), Some(tile_detail(0, [30, 0, 10, 0, 0], 0, -20.0)), Some(TrainingRestriction::Only(0)));
    step(&svc, &mut fid, 1);
    step(&svc, &mut fid, 2);
    commit(78, fid);
    assert!(svc.snapshot().active_consumable.is_some());
    step(&svc, &mut fid, 5);
    assert!(svc.snapshot().active_consumable.is_none());

    // Second career from PrepDeck resets cleanly.
    map.lock().unwrap().insert(SceneId::PrepDeck, ObservedControls::default());
    step(&svc, &mut fid, 0);
    assert!(svc.snapshot().active_consumable.is_none());
    let _ = std::fs::remove_file(journal);
}

#[test]
fn vision_sweeper_one_outstanding_selection_blocks_double_tap_on_stale_frame() {
    let cfg = AppConfig::default();
    let scenes = [(SceneId::SystemModal, 0), (SceneId::CultivationLobby, 1), (SceneId::Training, 2)];
    let (svc, mapper, dev, map, journal) = test_harness(cfg, &scenes);

    map.lock().unwrap().insert(SceneId::CultivationLobby, lobby_controls(5, 80.0, None));
    read_conditions([(7, 1), (8, 0), (9, 0), (10, 1)].map(|(id, page)| scene_frame(id, page)), &mapper, &svc, &map);
    assert_eq!(dev.taps(), vec![DETAIL, CLOSE, (220, 1020)]);

    // On Training with slot 0 selected, sweeper records slot 0 and taps preview slot 1 once.
    set_tile(&map, 5, 80.0, Some(0), Some(tile_detail(0, [15, 0, 5, 0, 0], 0, -20.0)), None);
    svc.step_observed_frame(&scene_frame(11, 2), &mapper, true, 1100);
    assert_eq!(dev.taps().len(), 4);
    let slot1_tap = dev.taps()[3];

    // Stale frames still showing selected_training=Some(0) must NOT double-tap slot 1!
    for fid in [12u64, 13] {
        svc.step_observed_frame(&scene_frame(fid, 2), &mapper, true, fid * 100);
        assert_eq!(dev.taps().len(), 4);
        assert!(matches!(
            svc.snapshot().latest_flow_intent,
            Some(ActionIntent::Wait { ref reason, .. }) if reason.contains("settlement")
        ));
    }

    // Once slot 1 settles, sweeper captures slot 1 and advances to preview slot 2!
    set_tile(&map, 5, 80.0, Some(1), Some(tile_detail(1, [0, 15, 0, 5, 0], 0, -20.0)), None);
    svc.step_observed_frame(&scene_frame(14, 2), &mapper, true, 1400);
    assert_eq!(dev.taps().len(), 5);
    assert_ne!(dev.taps()[4], slot1_tap);
    let _ = std::fs::remove_file(journal);
}

#[test]
fn goldship_only_k_sweeps_single_slot_and_requires_the_model_before_spending() {
    let cfg = AppConfig::default();
    let scenes = [(SceneId::SystemModal, 0), (SceneId::CultivationLobby, 1), (SceneId::Training, 2)];
    let (svc, mapper, dev, map, journal) = test_harness(cfg, &scenes);

    map.lock().unwrap().insert(SceneId::CultivationLobby, lobby_controls(15, 75.0, Some(TrainingRestriction::Only(3))));
    read_conditions([(1, 1), (2, 0), (3, 0), (4, 1)].map(|(id, page)| scene_frame(id, page)), &mapper, &svc, &map);
    set_tile(&map, 15, 75.0, Some(3), Some(tile_detail(3, [0, 0, 5, 22, 0], 0, -18.0)), Some(TrainingRestriction::Only(3)));
    svc.step_observed_frame(&scene_frame(5, 2), &mapper, true, 500);

    let snap = svc.snapshot();
    let vp = snap.vision_parity.as_ref().expect("vision parity set");
    assert_eq!((vp.target_slots, vp.swept_slots), (1, 1));
    assert_eq!(vp.solver_tier, "uaf_reading");
    assert!(vp.missing_fields.iter().any(|m| m == "uaf_solver_model_unattached"));
    assert!(snap.latest_ai_advice.is_none());
    assert!(snap.active_consumable.is_none());
    assert_eq!(dev.taps(), vec![DETAIL, CLOSE, (220, 1020)]);

    // A second look may repair the readings but cannot supply a missing model.
    for (id, page) in [(6, 2), (7, 1), (8, 2)] {
        svc.step_observed_frame(&scene_frame(id, page), &mapper, true, id * 100);
    }
    let checked = svc.snapshot();
    let vp = checked.vision_parity.unwrap();
    assert_eq!(vp.solver_tier, "uaf_stopped", "{:?}", checked.latest_flow_intent);
    assert!(vp.missing_fields.iter().any(|m| m == "uaf_solver_model_unattached"));
    assert!(checked.latest_ai_advice.is_none() && checked.active_consumable.is_none());
    assert!(dev.taps()[3..].iter().all(|p| matches!(p, (50, 1180) | (220, 1020))));
    let _ = std::fs::remove_file(journal);
}
