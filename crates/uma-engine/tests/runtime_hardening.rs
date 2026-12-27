use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

use uma_core::{
    ActionIntent, AnchorZone, AppConfig, CommitSeq, DailyTaskConfig, DeviceError, DeviceInfo,
    DevicePort, Frame, InputLease,  PixelFormat, ScenarioKind, SceneId,
    SnapshotIdentity, SourceEpoch, StageRect, StateSource, ViewportMapper,
};
use uma_engine::flow::{FlowInput, SkillScreen};
use uma_engine::runtime_observer::is_account_takeover_text;
use uma_engine::scenarios::{ListSwipe, ScenarioContext, ScenarioRouter};
use uma_engine::{
    CommittedSnapshot, DailyObservation, DailyRunner, DailyTaskStatus, EngineService,
    BatchPolicy, OpsDecision, OpsPolicyState,
    SessionRunStatus, Watchdog,
};
use uma_vision::{AnchoredRegion, OcrTextBox, ScreenSnapshot};

struct RecordingDevice {
    frames: AtomicU64,
    taps: AtomicUsize,
}

impl Default for RecordingDevice {
    fn default() -> Self {
        Self {
            frames: AtomicU64::new(0),
            taps: AtomicUsize::new(0),
        }
    }
}

impl RecordingDevice {
    fn textured_frame(&self) -> Frame {
        let (w, h) = (72u32, 128u32);
        let mut bytes = vec![0u8; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                let idx = ((y * w + x) * 4) as usize;
                let stripe = if (x + y) % 8 < 4 { 210 } else { 40 };
                bytes[idx] = stripe;
                bytes[idx + 1] = 150;
                bytes[idx + 2] = 60;
                bytes[idx + 3] = 255;
            }
        }
        let id = self.frames.fetch_add(1, Ordering::Relaxed) + 1;
        Frame {
            frame_id: id,
            width: w,
            height: h,
            format: PixelFormat::Rgba8,
            captured_at_ms: id * 16,
            bytes: Arc::from(bytes),
        }
    }
}

impl DevicePort for RecordingDevice {
    fn device_info(&self) -> DeviceInfo {
        DeviceInfo {
            backend: "mock_hardening".into(),
            instance_index: 2,
            display_id: 0,
            dll_path: None,
            dll_sha256: None,
        }
    }
    fn capture_frame(&self) -> Result<Frame, DeviceError> {
        Ok(self.textured_frame())
    }
    fn tap_device_px(&self, _x: i32, _y: i32) -> Result<(), DeviceError> {
        self.taps.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
    fn swipe_device_px(&self, _: i32, _: i32, _: i32, _: i32, _: u32) -> Result<(), DeviceError> {
        self.taps.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
    fn press_key(&self, _: i32) -> Result<(), DeviceError> {
        Ok(())
    }
}

fn ocr_box(text: &str, confidence: f32) -> OcrTextBox {
    OcrTextBox {
        text: text.into(),
        confidence,
        rect_px: StageRect {
            x: 10,
            y: 10,
            width: 100,
            height: 24,
        },
    }
}

fn game_with_sp(skill_pt: u32) -> CommittedSnapshot {
    CommittedSnapshot {
        identity: SnapshotIdentity {
            instance_id: "inst-h".into(),
            run_id: "run-h".into(),
            source_epoch: SourceEpoch(1),
            commit_seq: CommitSeq(10),
        },
        source: StateSource::Vision,
        input_lease: InputLease::Auto,
        scenario: ScenarioKind::Uaf,
        scene: SceneId::SkillPurchase,
        turn: 78,
        max_turn: ScenarioKind::Uaf.max_turn(),
        input_rev: 1,
        vital: 80,
        mood: 4,
        skill_pt,
        five_status: [200; 5],
        has_illness: false,
        conversion_phase: String::new(),
        conversion_ready: true,
        fresh: true,
        validity: Some(uma_engine::VisionObservationValidity::ALL),
    }
}

fn screen(scene: SceneId) -> ScreenSnapshot {
    ScreenSnapshot {
        frame_id: 1,
        scene,
        confidence: 1.0,
        stable: true,
    }
}

#[test]
fn account_takeover_ocr_triggers_hard_pause_across_ops_larc_daily_and_engine() {
    assert!(is_account_takeover_text(&[ocr_box("账号已在其他设备登录", 0.95)], 0.9));
    assert!(is_account_takeover_text(&[ocr_box("Logged in on ANOTHER DEVICE", 0.92)], 0.9));
    assert!(!is_account_takeover_text(&[ocr_box("已在其他设备登录", 0.85)], 0.9));
    assert!(!is_account_takeover_text(&[ocr_box("网络连接超时，请重试", 0.99)], 0.9));

    let cfg = AppConfig {
        ..Default::default()
    };
    let mut ops = OpsPolicyState::new(&cfg.ops, 0);
    assert_eq!(
        ops.decide_with_takeover("12:00", 1_000, SceneId::ConnectionError, false, false),
        Ok(OpsDecision::Relogin)
    );
    assert_eq!(
        ops.decide_with_takeover("12:00", 2_000, SceneId::ConnectionError, false, true),
        Ok(OpsDecision::AccountTakeoverPaused)
    );

    let g = game_with_sp(100);
    for scene in [SceneId::SystemModal, SceneId::ConnectionError] {
        let s = screen(scene);
        let mut router = ScenarioRouter::new(BatchPolicy::default(), Watchdog::new(2_500, 10_000, 30_000, 0));
        let mut ctx = ScenarioContext::new(&g, &s, &cfg, 100);
        ctx.flow_input = FlowInput {
            continue_button: Some((5, 6)),
            dismiss_notice: Some((7, 8)),
            account_takeover_detected: true,
            ..Default::default()
        };
        assert!(matches!(router.decide(&ctx).intent, ActionIntent::Stop { .. }));
    }

    let mut daily = DailyRunner::new(&DailyTaskConfig { team_trials: true, ..Default::default() });
    let daily_obs = DailyObservation {
        scene: SceneId::SystemModal,
        stable: true,
        dismiss_modal: Some((9, 9)),
        account_takeover_detected: true,
        ..Default::default()
    };
    assert!(matches!(daily.decide(&daily_obs), ActionIntent::Stop { .. }));
    assert!(matches!(daily.progress()[0].status, DailyTaskStatus::Paused { .. }));

    let ledger_dir = std::env::temp_dir().join(format!("uma-takeover-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&ledger_dir);
    let svc = EngineService::new(cfg);
    let device = Arc::new(RecordingDevice::default());
    let frame = device.textured_frame();
    let mapper = ViewportMapper::from_size(frame.width, frame.height).unwrap();
    let region = AnchoredRegion { corners: [0.1, 0.1, 0.8, 0.8], zone: AnchorZone::Scale };
    svc.register_vision_reference(SceneId::ConnectionError, region, &frame, &mapper).unwrap();
    svc.attach_device(device.clone(), &ledger_dir.join("ledger")).unwrap();
    svc.set_run_status(SessionRunStatus::Running);
    svc.step_settled_observation(
        &frame,
        &mapper,
        true,
        &FlowInput {
            continue_button: Some((5, 6)),
            account_takeover_detected: true,
            ..Default::default()
        },
        None,
        5_000,
    );
    let snap = svc.snapshot();
    assert_eq!(snap.run_status.label(), "paused");
    assert_eq!(snap.ops_decision.as_deref(), Some("AccountTakeoverPaused"));
    assert_eq!(device.taps.load(Ordering::SeqCst), 0);
    let _ = std::fs::remove_dir_all(&ledger_dir);
    let _ = PathBuf::from(&ledger_dir);
}

#[test]
fn zero_pt_skill_screen_advances_while_nonzero_waits_and_a_missing_must_buy_goes_on() {
    let cfg = AppConfig::default();
    let s = screen(SceneId::SkillPurchase);
    let mut router = ScenarioRouter::new(BatchPolicy::default(), Watchdog::new(2_500, 10_000, 30_000, 0));

    let g_zero = game_with_sp(0);
    let mut ctx_zero = ScenarioContext::new(&g_zero, &s, &cfg, 100);
    ctx_zero.flow_input.continue_button = Some((10, 20));
    assert_eq!(
        router.decide(&ctx_zero).intent,
        ActionIntent::Tap {
            x: 10,
            y: 20,
            reason: "finish zero-pt skill screen".into(),
        }
    );

    let g_wait = game_with_sp(120);
    let mut ctx_wait = ScenarioContext::new(&g_wait, &s, &cfg, 200);
    ctx_wait.flow_input.continue_button = Some((10, 20));
    assert!(matches!(router.decide(&ctx_wait).intent, ActionIntent::Wait { .. }));

    let mut cfg_must = AppConfig::default();
    cfg_must.skill_prefs.must_buy_skill_ids = vec![99];
    let mut ctx_stop = ScenarioContext::new(&g_zero, &s, &cfg_must, 300);
    ctx_stop.flow_input.continue_button = Some((10, 20));
    ctx_stop.flow_input.skills = Some(SkillScreen {
        purchase_path: &[],
        purchased: &[],
        offers: &[],
        finish: (1, 2),
    });
    assert_eq!(router.decide(&ctx_stop).intent, ActionIntent::Tap { x: 1, y: 2, reason: "finish skill purchases".into() });
}

#[test]
fn skill_evolution_skips_retapping_checked_card_and_scrolls_for_unchecked() {
    let cfg = AppConfig::default();
    let g = game_with_sp(0);
    let s = screen(SceneId::SkillEvolution);
    let mut router = ScenarioRouter::new(BatchPolicy::default(), Watchdog::new(2_500, 10_000, 30_000, 0));

    let mut ctx_checked = ScenarioContext::new(&g, &s, &cfg, 100);
    ctx_checked.flow_input.continue_button = Some((8, 9));
    ctx_checked.skill_list.evolution.insert(42);
    ctx_checked.skill_list.evolution_checked.insert(42);
    assert_eq!(
        router.decide(&ctx_checked).intent,
        ActionIntent::Tap {
            x: 8,
            y: 9,
            reason: "confirm checked evolution".into(),
        }
    );

    let mut ctx_scroll = ScenarioContext::new(&g, &s, &cfg, 200);
    ctx_scroll.flow_input.continue_button = Some((8, 9));
    ctx_scroll.skill_list.evolution.insert(42);
    ctx_scroll.skill_list.scroll = Some(ListSwipe {
        from: (10, 20),
        to: (10, 5),
        duration_ms: 150,
    });
    assert!(matches!(router.decide(&ctx_scroll).intent, ActionIntent::Swipe { .. }));
}
