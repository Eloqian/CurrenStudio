#[path = "parity_runtime_wiring/story.rs"]
mod story;
#[path = "parity_runtime_wiring/daily.rs"]
mod daily;

#[test]
fn retained_daily_controls_preserve_task_progress() {
    daily::verify_daily_controls();
}

use std::sync::{Arc, Mutex};

use uma_brain::{UafDecision, UafDecisionSource};
use uma_core::*;
use uma_engine::*;
use uma_vision::{ObservedScrollbar, ScreenSnapshot};

fn frame(id: u64) -> Frame {
    let mut bytes = vec![0u8; 24 * 24 * 4];
    for y in 0..24 {
        for x in 0..24 {
            let i = (y * 24 + x) * 4;
            bytes[i] = ((x * 11 + y * 5) % 251) as u8;
            bytes[i + 1] = ((x * 7 + y * 13) % 251) as u8;
            bytes[i + 2] = ((x * 17 + y * 3) % 251) as u8;
            bytes[i + 3] = 255;
        }
    }
    Frame { frame_id: id, width: 24, height: 24, format: PixelFormat::Rgba8, captured_at_ms: id * 100, bytes: bytes.into() }
}

fn mapper() -> ViewportMapper {
    ViewportMapper::from_size(24, 24).unwrap()
}

fn hud(turn: u16) -> uma_vision::VisionTurnObservation {
    uma_vision::VisionTurnObservation {
        turn: Some(turn),
        five_status: [Some(1000), Some(800), Some(900), Some(600), Some(750)],
        vital_pct: Some(80.0),
        mood: Some(4),
        skill_pt: Some(200),
        ..Default::default()
    }
}

fn bind_scene(svc: &EngineService, scene: SceneId) {
    let f = frame(0);
    let m = mapper();
    svc.register_vision_reference(
        scene,
        uma_vision::AnchoredRegion { corners: [0.0, 0.0, 1.0, 1.0], zone: AnchorZone::Center },
        &f,
        &m,
    )
    .unwrap();
}


#[test]
fn story_scanner_executes_through_service() {
    use story::StoryDevice;
    let cfg = AppConfig::default();
    let svc = EngineService::new(cfg);
    bind_scene(&svc, SceneId::StoryReader);
    let taps = Arc::new(StoryDevice::default());
    let ledger = std::env::temp_dir().join(format!("story-ledger-{}.jsonl", std::process::id()));
    svc.attach_device(taps.clone(), &ledger).unwrap();
    svc.set_input_lease(InputLease::Auto);
    let slot = Arc::new(Mutex::new(ObservedControls::default()));
    let s_ref = Arc::clone(&slot);
    svc.set_frame_observer(Some(Arc::new(move |_, _, _, _| s_ref.lock().unwrap().clone())));

    svc.control_tool("story").unwrap();
    slot.lock().unwrap().parity.side_story = Some(OwnedSideStoryObs {
        frame_id: 1,
        entries: vec![SideStoryEntry { target: (7, 7), has_unclaimed_carrot: true, unread: false, locked: false }],
        ..Default::default()
    });
    svc.step_observed_frame(&frame(1), &mapper(), true, 100);
    assert!(matches!(svc.snapshot().latest_flow_intent, Some(ActionIntent::Tap { x: 7, y: 7, .. })));

    slot.lock().unwrap().parity.side_story = Some(OwnedSideStoryObs {
        frame_id: 2,
        confirm_modal_button: Some((8, 8)),
        ..Default::default()
    });
    svc.step_observed_frame(&frame(2), &mapper(), true, 200);
    assert_eq!(&*taps.0.lock().unwrap(), &[(7, 7), (8, 8)]);
    slot.lock().unwrap().parity.side_story = Some(OwnedSideStoryObs {
        frame_id: 3,
        scrollbar: ObservedScrollbar { has_bar: true, at_top: false, at_bottom: true, thumb_y_norm: Some(0.99) },
        ..Default::default()
    });
    svc.step_observed_frame(&frame(3), &mapper(), true, 300);
    assert_eq!(svc.snapshot().active_tool, None);
    assert_eq!(svc.snapshot().run_status, SessionRunStatus::Complete);

    drop(svc);
    let _ = std::fs::remove_file(ledger);
}

#[test]
fn a_frozen_career_page_asks_for_a_restart() {
    let mut cfg2 = AppConfig::default();
    cfg2.ops.auto_relaunch_game = true;
    let svc2 = EngineService::new(cfg2);
    bind_scene(&svc2, SceneId::PrepLegacy);
    svc2.set_input_lease(InputLease::Auto);
    svc2.set_run_status(SessionRunStatus::Running);
    let slot2 = Arc::new(Mutex::new(ObservedControls { hud_turn: Some(hud(36)), ..Default::default() }));
    let s2 = Arc::clone(&slot2);
    svc2.set_frame_observer(Some(Arc::new(move |_, _, _, _| s2.lock().unwrap().clone())));
    svc2.step_observed_frame(&frame(1), &mapper(), true, 1_000);
    // Identical pixels across 30s steps past 90s trigger RelaunchGame.
    for (idx, ts) in [30_000u64, 60_000, 90_000, 120_000].into_iter().enumerate() {
        slot2.lock().unwrap().hud_turn = Some(hud(37 + idx as u16));
        svc2.step_observed_frame(&frame(3 + idx as u64), &mapper(), true, ts);
    }
    assert_eq!(svc2.snapshot().ops_decision.as_deref(), Some("RelaunchGame"));
}

#[test]
fn uaf_static_fields_ryoka_outing_slot_alarm_used_in_run() {

    // UAF Ryoka friend outing slot 7 vs generic slot 8.
    let mut c = StateCommitter::new("vm", StateSource::Vision);
    c.switch_input_lease(InputLease::Auto);
    let g = c.commit(StateProposal {
        run_id: "u1".into(), source: StateSource::Vision, source_epoch: c.current_epoch(),
        scenario: ScenarioKind::Uaf, scene: SceneId::CultivationLobby, turn: 15, max_turn: 78,
        input_rev: 1, vital: 60, mood: 4, skill_pt: 100, five_status: [500; 5], has_illness: false,
        conversion_phase: "ok".into(), conversion_ready: true, validity: Some(VisionObservationValidity::ALL),
    }).unwrap();
    let scr = ScreenSnapshot { frame_id: 1, scene: SceneId::CultivationLobby, confidence: 1.0, stable: true };
    let cfg = AppConfig::default();
    let dec = UafDecision {
        forecast: None,
        source: UafDecisionSource::OnnxModel { provider: "fixture".into(), track: "breeder".into(), contract_version: "uaf_dual_v1".into(), schema_version: "uaf_nn_v2.1".into() }, action: UafAction::Outing,
        value_mean: 0.0, value_stdev: 0.0, value: 0.0, top_candidates: vec![], elapsed_ms: 0.0,
    };
    let opts = [
        uma_engine::flow::TurnOption { train: 7, target: (70, 70), visual_score: None, consumes: None },
        uma_engine::flow::TurnOption { train: 8, target: (80, 80), visual_score: None, consumes: None },
    ];
    let mut router = ScenarioRouter::new(BatchPolicy::default(), Watchdog::new(10, 20, 30, 0));
    let mut ctx = ScenarioContext::new(&g, &scr, &cfg, 0);
    ctx.uaf_decision = Some(&dec);
    ctx.flow_input.turn_options = &opts;
    ctx.uaf_has_ryoka = true;
    assert!(matches!(router.decide(&ctx).intent, ActionIntent::Tap { x: 70, y: 70, .. }));
    assert!(router.mark_vision_run_completed(&g.identity));
    assert!(!router.mark_vision_run_completed(&g.identity));
    let mut router2 = ScenarioRouter::new(BatchPolicy::default(), Watchdog::new(10, 20, 30, 0));
    ctx.uaf_has_ryoka = false;
    assert!(matches!(router2.decide(&ctx).intent, ActionIntent::Tap { x: 80, y: 80, .. }));

    // RaceResult honors ctx.alarm.used_in_run when vision_alarms_used is None.
    let mut acfg = AppConfig::default();
    acfg.races.max_alarms_per_run = 2;
    let s_rr = ScreenSnapshot { frame_id: 2, scene: SceneId::RaceResult, confidence: 1.0, stable: true };
    let mut rctx = ScenarioContext::new(&g, &s_rr, &acfg, 0);
    rctx.alarm.used_in_run = Some(2);
    rctx.alarm_button = Some((10, 10));
    rctx.flow_input.continue_button = Some((20, 20));
    assert!(matches!(router2.decide(&rctx).intent, ActionIntent::Tap { x: 20, y: 20, .. }));

    // Catalog trainee growth + UAF race schedule.
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../resources/game_data");
    let tables = uma_vision::read_catalog_members(&dir, &uma_brain::game_data::TABLES).unwrap();
    let cat = uma_brain::game_data::GameData::decode(&tables).unwrap().catalog;
    assert_eq!(cat.trainee_five_status_bonus(100101), Some([0, 20, 0, 0, 10]));
    let races = RaceScheduleConfig { target_races_by_turn: [(22, 1022)].into(), ..Default::default() };
    assert_eq!(uma_brain::resolve_planned_race_turns(&races, ScenarioKind::Uaf, Some(&cat)), [22]);
}

#[test]
fn the_start_waits_for_a_verified_multiplier() {
    let svc = EngineService::new(AppConfig::default());
    svc.register_vision_reference(
        SceneId::PrepConfirm,
        uma_vision::AnchoredRegion { corners: [0.0, 0.0, 1.0, 0.5], zone: AnchorZone::Center },
        &frame(1),
        &mapper(),
    ).unwrap();
    svc.set_input_lease(InputLease::Auto);
    svc.set_run_status(SessionRunStatus::Running);
    svc.set_frame_observer(Some(Arc::new(|_, _, _, _| ObservedControls {
        hud_turn: Some(hud(1)),
        prep_ocr_boxes: vec![uma_vision::OcrTextBox {
            text: "活动加速（消耗2倍训练值）".into(), confidence: 0.99,
            rect_px: StageRect { x: 10, y: 17, width: 12, height: 2 },
        }],
        continue_button: Some((20, 20)),
        ..Default::default()
    })));
    let step = |id, color: [u8; 4]| {
        let mut f = frame(id);
        let mut bytes = f.bytes.to_vec();
        for y in 16..20 {
            for x in 8..14 {
                bytes[4 * (24 * y + x)..][..4].copy_from_slice(&color);
            }
        }
        f.bytes = bytes.into();
        svc.step_observed_frame(&f, &mapper(), true, id * 100);
        svc.snapshot().latest_flow_intent.unwrap()
    };
    let dark = [20, 20, 20, 255];
    assert!(matches!(step(1, dark), ActionIntent::Wait { .. }));
    assert!(matches!(step(2, dark), ActionIntent::Wait { reason, .. } if reason.contains("double TP")));
    assert!(matches!(step(3, [60, 210, 40, 255]), ActionIntent::Tap { x: 9, y: 18, reason }
        if reason == "set event TP multiplier"));
    assert!(matches!(step(4, [248, 248, 248, 255]), ActionIntent::Tap { x: 20, y: 20, reason }
        if reason == "confirm preparation"));
}
