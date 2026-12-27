use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use uma_core::{
    AnchorZone, AppConfig, DailyTaskConfig, DeviceError, DeviceInfo, DevicePort, Frame, InputLease,
     PixelFormat, SceneId, ViewportMapper,
};
use uma_engine::{
    DailyObservation, EngineService, FlowInput, ObservedControls, SessionRunStatus, RuntimeResourcePaths,
    flow::TurnOption, load_config_file,
};
use uma_vision::AnchoredRegion;

struct Scratch(PathBuf);

impl Scratch {
    fn new(tag: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("uma-live-{tag}-{}-{id}", std::process::id()));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct MockRuntimeDevice {
    frames: AtomicU64,
    taps: AtomicUsize,
}

impl Default for MockRuntimeDevice {
    fn default() -> Self {
        Self {
            frames: AtomicU64::new(0),
            taps: AtomicUsize::new(0),
        }
    }
}

impl MockRuntimeDevice {
    fn textured_frame(&self, frame_id: u64) -> Frame {
        let (w, h) = (72u32, 128u32);
        let mut bytes = vec![0u8; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                let idx = ((y * w + x) * 4) as usize;
                let stripe = if (x + y) % 8 < 4 { 210 } else { 40 };
                bytes[idx] = stripe;
                bytes[idx + 1] = 160;
                bytes[idx + 2] = 50;
                bytes[idx + 3] = 255;
            }
        }
        Frame {
            frame_id,
            width: w,
            height: h,
            format: PixelFormat::Rgba8,
            captured_at_ms: frame_id * 16,
            bytes: Arc::from(bytes),
        }
    }
}

impl DevicePort for MockRuntimeDevice {
    fn device_info(&self) -> DeviceInfo {
        DeviceInfo {
            backend: "mock_runtime".into(),
            instance_index: 2,
            display_id: 0,
            dll_path: None,
            dll_sha256: None,
        }
    }

    fn capture_frame(&self) -> Result<Frame, DeviceError> {
        let id = self.frames.fetch_add(1, Ordering::Relaxed) + 1;
        Ok(self.textured_frame(id))
    }

    fn tap_device_px(&self, _: i32, _: i32) -> Result<(), DeviceError> {
        self.taps.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }

    fn swipe_device_px(&self, _: i32, _: i32, _: i32, _: i32, _: u32) -> Result<(), DeviceError> {
        Ok(())
    }

    fn press_key(&self, _: i32) -> Result<(), DeviceError> {
        Ok(())
    }
}

#[test]
fn live_capture_loop_enforces_lease_commits_vision_and_executes_only_when_auto_running() {
    let tmp = Scratch::new("cap");
    let mut cfg = AppConfig {
        ..Default::default()
    };
    cfg.device.capture_fps = 60;
    let svc = EngineService::new(cfg);

    let dev = Arc::new(MockRuntimeDevice::default());
    let mapper = ViewportMapper::from_size(72, 128).unwrap();
    let ref_frame = dev.textured_frame(1);
    let region = AnchoredRegion {
        corners: [0.15, 0.15, 0.75, 0.55],
        zone: AnchorZone::Scale,
    };
    svc.register_vision_reference(SceneId::Home, region, &ref_frame, &mapper)
        .unwrap();
    svc.attach_device(Arc::clone(&dev) as Arc<dyn DevicePort>, &tmp.0.join("ledger.jsonl"))
        .unwrap();

    // HudReadOnly prevents taps even while capture settles and Vision commits Home.
    svc.set_input_lease(InputLease::HudReadOnly);
    svc.set_run_status(SessionRunStatus::Running);
    svc.start_capture_with_device(2, Arc::clone(&dev) as Arc<dyn DevicePort>);

    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline {
        if svc.snapshot().game.as_ref().is_some_and(|g| g.scene == SceneId::Home) {
            break;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    assert_eq!(svc.snapshot().capture.last_scene, SceneId::Home);
    assert_eq!(dev.taps.load(Ordering::Relaxed), 0);

    // Explicit step in Auto + Running with observed continue_button dispatches one verified tap.
    svc.set_input_lease(InputLease::Auto);
    let opts = [TurnOption {
        train: 6,
        target: (11, 22),
        visual_score: Some(10),
        consumes: None,
    }];
    let flow = FlowInput {
        continue_button: Some((33, 44)),
        turn_options: &opts,
        ..Default::default()
    };
    let next_frame = dev.textured_frame(999);
    svc.step_settled_observation(&next_frame, &mapper, true, &flow, None, 10_000);
    assert_eq!(dev.taps.load(Ordering::Relaxed), 1);

    let diag = svc.export_diagnostics();
    assert!(!diag["events"].as_array().unwrap().is_empty());
    svc.shutdown_workers();
}

#[test]
fn daily_suite_runs_after_config_is_saved_and_reloaded() {
    let tmp = Scratch::new("e2e");
    let cfg_path = tmp.0.join("curren-studio.config.json");

    let svc = EngineService::new(AppConfig::default());
    svc.set_config_path(cfg_path.clone());

    let mut next_cfg = svc.config_snapshot();
    next_cfg.policy.max_runs = 999;
    svc.update_config(next_cfg.clone()).unwrap();
    assert_eq!(load_config_file(&cfg_path).unwrap().policy.max_runs, 999);
    next_cfg.policy.max_runs = 1000;
    assert!(matches!(svc.update_config(next_cfg), Err(uma_engine::ControlError::InvalidConfig(detail)) if detail.contains("policy.max_runs")));
    assert_eq!(svc.config_snapshot().policy.max_runs, 999);
    assert_eq!(load_config_file(&cfg_path).unwrap().policy.max_runs, 999);

    let dev = MockRuntimeDevice::default();
    let frame = dev.textured_frame(2);
    let mapper = ViewportMapper::from_size(72, 128).unwrap();
    let ref_region = AnchoredRegion {
        corners: [0.15, 0.15, 0.75, 0.55],
        zone: uma_core::AnchorZone::Scale,
    };
    svc.register_vision_reference(SceneId::EventChoice, ref_region, &frame, &mapper)
        .unwrap();
    svc.step_settled_observation(&frame, &mapper, true, &FlowInput::default(), None, 2_000);
    let committed = svc.snapshot().game.unwrap();
    assert_eq!(committed.source, uma_core::StateSource::Vision);
    assert_eq!(committed.scene, SceneId::EventChoice);

    svc.start_daily_suite(Some(DailyTaskConfig {
        team_trials: true,
        daily_races: false,
        legend_race: false,
        club_shoes: false,
        limited_shop: false,
        claim_presents: false, claim_missions: false,
        ..Default::default()
    }))
    .unwrap();
    let obs = DailyObservation {
        scene: SceneId::TeamTrials,
        stable: true,
        tickets_remaining: Some(0),
        home_button: Some((5, 5)),
        ..Default::default()
    };
    svc.step_settled_observation(&frame, &mapper, true, &FlowInput::default(), Some(&obs), 3_000);
    let snap = svc.snapshot();
    assert!(!snap.daily_progress.is_empty());

    // Ensure attach_runtime_resources safely ignores empty optional paths without panic.
    svc.attach_runtime_resources(RuntimeResourcePaths::default());
    svc.stop_daily_suite();
    // Without text recognition nothing starts, and the refusal says so.
    for refused in [svc.validate_start_run(), svc.try_set_run_status(uma_engine::SessionRunStatus::Running), svc.start_daily_suite(None)] {
        assert_eq!(refused.unwrap_err(), "text_recognition_missing: no usable ONNX Runtime");
    }
    svc.shutdown_workers();
}

#[test]
fn live_capture_dispatches_via_frame_observer_and_enforces_audit_hardening() {
    let tmp = Scratch::new("obs");
    let cfg_path = tmp.0.join("curren-studio.config.json");

    let mut cfg = AppConfig {
        ..Default::default()
    };
    cfg.device.capture_fps = 60;
    cfg.policy.max_runs = 2;
    let svc = EngineService::new(cfg);
    svc.set_config_path(cfg_path);

    let dev = Arc::new(MockRuntimeDevice::default());
    let mapper = ViewportMapper::from_size(72, 128).unwrap();
    let ref_frame = dev.textured_frame(1);
    let region = AnchoredRegion {
        corners: [0.15, 0.15, 0.75, 0.55],
        zone: AnchorZone::Scale,
    };
    svc.register_vision_reference(SceneId::Home, region, &ref_frame, &mapper)
        .unwrap();
    svc.attach_device(Arc::clone(&dev) as Arc<dyn DevicePort>, &tmp.0.join("ledger.jsonl"))
        .unwrap();

    svc.set_frame_observer(Some(Arc::new(|_frame, _mapper, _stable, scene| {
        ObservedControls {
            continue_button: (scene == SceneId::Home).then_some((25, 35)),
            ..Default::default()
        }
    })));
    svc.set_run_status(SessionRunStatus::Running);
    svc.start_capture_with_device(2, Arc::clone(&dev) as Arc<dyn DevicePort>);

    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline && dev.taps.load(Ordering::Relaxed) < 1 {
        std::thread::sleep(Duration::from_millis(15));
    }
    assert!(dev.taps.load(Ordering::Relaxed) >= 1, "expected live capture hook to dispatch tap");

    // Pausing stops further dispatches once set_run_status returns.
    svc.set_run_status(SessionRunStatus::paused("hold"));
    let taps_at_pause = dev.taps.load(Ordering::Relaxed);
    std::thread::sleep(Duration::from_millis(80));
    assert_eq!(dev.taps.load(Ordering::Relaxed), taps_at_pause);

    // Unrecognized blank frame stays SceneId::Unknown in PureVision even after Home commit.
    let blank = Frame {
        frame_id: 777,
        width: 72,
        height: 128,
        format: PixelFormat::Rgba8,
        captured_at_ms: 99,
        bytes: Arc::from(vec![0u8; 72 * 128 * 4]),
    };
    svc.disconnect_capture();
    svc.set_run_status(SessionRunStatus::Running);
    svc.step_settled_observation(
        &blank,
        &mapper,
        true,
        &FlowInput {
            continue_button: Some((9, 9)),
            ..Default::default()
        },
        None,
        12_000,
    );
    assert_eq!(svc.snapshot().capture.last_scene, SceneId::Unknown);
    assert_eq!(dev.taps.load(Ordering::Relaxed), taps_at_pause);

    // Unrelated config update keeps source_epoch intact.
    let epoch_before = svc.snapshot().source_epoch;
    let mut cfg_save = svc.config_snapshot();
    cfg_save.prep.max_friend_picker_refreshes = 9;
    svc.update_config(cfg_save).unwrap();
    assert_eq!(svc.snapshot().source_epoch, epoch_before);
    svc.shutdown_workers();
}

#[test]
fn standalone_vision_signature_bundle_and_manifest_verify_without_raw_images() {
    let refs_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../resources/vision_refs");
    let manifest_path = refs_dir.join("manifest.json");
    if !manifest_path.is_file() {
        panic!("missing exported manifest.json at {}", manifest_path.display());
    }
    for entry in fs::read_dir(&refs_dir).unwrap() {
        let p = entry.unwrap().path();
        if let Some(ext) = p.extension().and_then(|e| e.to_str()) {
            assert!(
                !matches!(ext.to_ascii_lowercase().as_str(), "png" | "jpg" | "jpeg" | "webp" | "rgba"),
                "raw image must not reside in standalone vision_refs: {}",
                p.display()
            );
        }
    }
    let svc = EngineService::new(AppConfig::default());
    let loaded = svc.load_vision_references_from_dir(&refs_dir).unwrap();
    assert_eq!(loaded, 65, "retained scene templates");
    let manifest: serde_json::Value = serde_json::from_str(&fs::read_to_string(&manifest_path).unwrap()).unwrap();
    let entries = manifest["entries"].as_array().expect("manifest entries");
    assert!(entries.len() >= 6);
    assert!(entries.iter().any(|e| e["relative_path"] == "scene_signatures.json"));
    for entry in entries {
        let rel = entry["relative_path"].as_str().unwrap();
        let expected = entry["sha256"].as_str().unwrap();
        assert_eq!(uma_engine::sha256_file(&refs_dir.join(rel)).unwrap(), expected, "sha256 mismatch for {rel}");
    }
}

#[test]
fn operations_gate_disallows_taps_until_the_break_ends_and_only_relogs_once() {
    use uma_core::ScheduledBreakConfig;
    for delay in [2, 0] {
        let tmp = Scratch::new("ops");
        let mut cfg = AppConfig { ..Default::default() };
        cfg.ops.scheduled_break = ScheduledBreakConfig {
            enabled: true, start_hhmm: "07:30".into(), end_hhmm: "08:02".into(),
        };
        cfg.ops.network_retry_delay_secs = delay;
        let svc = EngineService::new(cfg);
        let device = Arc::new(MockRuntimeDevice::default());
        let frame = device.textured_frame(1);
        let mapper = ViewportMapper::from_size(frame.width, frame.height).unwrap();
        let region = AnchoredRegion { corners:[0.1,0.1,0.8,0.8], zone: AnchorZone::Scale };
        svc.register_vision_reference(SceneId::ConnectionError,region,&frame,&mapper).unwrap();
        svc.attach_device(device.clone(), &tmp.0.join("ledger")).unwrap();
        svc.set_run_status(SessionRunStatus::Running);
        let step = |ms| svc.step_settled_observation(&frame, &mapper, true,
            &FlowInput { continue_button: Some((5,6)), ..Default::default() }, None, ms);
        step(119_000);
        assert_eq!(svc.snapshot().ops_decision.as_deref(), Some("ScheduledBreak"));
        assert_eq!(device.taps.load(Ordering::SeqCst), 0);
        step(120_000);
        if delay > 0 {
            // Injected wall time must not advance a live monotonic retry interval.
            step(122_000);
            assert!(svc.snapshot().ops_decision.unwrap().starts_with("ReloginCooldown"));
            assert_eq!(device.taps.load(Ordering::SeqCst), 0);
        } else {
            assert_eq!(svc.snapshot().ops_decision.as_deref(), Some("Relogin"));
            step(122_000);
            assert_eq!(svc.snapshot().ops_decision.as_deref(), Some("WaitForGame"));
            assert_eq!(device.taps.load(Ordering::SeqCst), 1);
        }

    }
}

#[test]
fn adb_capture_and_action_executor_share_the_selected_native_device() {
    use std::process::Command;
    use uma_core::DeviceBackend;
    let tmp = Scratch::new("adb");
    let exe = tmp.0.join(format!("adb{}",std::env::consts::EXE_SUFFIX));
    let src = tmp.0.join("mock.rs");
    let dev = MockRuntimeDevice::default();
    let synth = dev.textured_frame(1);
    let synth_mapper = ViewportMapper::from_size(synth.width, synth.height).unwrap();
    uma_device::save_frame_png(&tmp.0.join("frame.png"), &synth).unwrap();
    fs::write(&src,r#"
        use std::{env,fs,io::Write};
        fn main() {
            let exe = env::current_exe().unwrap();
            let dir = exe.parent().unwrap();
            let args:Vec<_> = env::args().skip(1).collect();
            assert_eq!(args[0],"-s");
            assert!(args[1].starts_with("fixture-"));
            match args[2].as_str() {
                "exec-out" => std::io::stdout().write_all(&fs::read(dir.join("frame.png")).unwrap()).unwrap(),
                "shell" if args[3..] == ["dumpsys","window"] => {
                    println!("mTopFocusedDisplayId=0\nDisplay: mDisplayId=0\nmCurrentFocus=Window{{abc u0 local.test_game/.Main}}");
                }
                "shell" if args[3] == "input" => fs::write(dir.join("tap"),args[3..].join(" ")).unwrap(),
                _ => panic!(),
            }
        }"#).unwrap();
    assert!(Command::new("rustc").arg(src).arg("-o").arg(&exe).status().unwrap().success());
    let serial=format!("fixture-{}",std::process::id());
    let mut cfg=AppConfig {..Default::default()};
    let svc=EngineService::new(cfg.clone());
    assert!(svc.connect_adb_capture(exe.clone(),serial.clone()).is_err());
    cfg.ops.device_backend=DeviceBackend::AdbFallback;
    cfg.device.app_package="local.test_game".into();
    cfg.device.app_cloned_index=0;
    svc.update_config(cfg.clone()).unwrap();
    svc.register_vision_reference(
        SceneId::Home,
        AnchoredRegion { corners: [0.15, 0.15, 0.75, 0.55], zone: uma_core::AnchorZone::Scale },
        &synth,
        &synth_mapper,
    ).unwrap();
    svc.set_frame_observer(Some(Arc::new(|_,_,_,scene| ObservedControls {
        continue_button:(scene==SceneId::Home).then_some((9,12)),..Default::default()
    })));
    svc.set_run_status(SessionRunStatus::Running);
    assert_eq!(svc.connect_adb_capture(exe.clone(),serial.clone()).unwrap().backend.as_deref(),Some("adb_fallback"));
    let deadline=Instant::now()+Duration::from_secs(8);
    while !tmp.0.join("tap").exists() && Instant::now()<deadline { std::thread::yield_now(); }
    svc.disconnect_capture();
    assert_eq!(fs::read_to_string(tmp.0.join("tap")).unwrap(),"input -d 0 tap 9 12");
    fs::remove_file(tmp.0.join("tap")).unwrap();
    cfg.device.app_cloned_index = 1;
    let clone = EngineService::new(cfg);
    clone.set_run_status(SessionRunStatus::Running);
    clone.connect_adb_capture(exe.clone(),serial.clone()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(8);
    while clone.snapshot().capture.last_frame_id.is_none() && Instant::now() < deadline {
        std::thread::yield_now();
    }
    assert_eq!(clone.snapshot().capture.last_error.as_deref(), Some("unverified capture owner"));
    assert!(clone.snapshot().game.is_none() && !tmp.0.join("tap").exists());
    clone.disconnect_capture();
    fs::remove_file(tmp.0.join("frame.png")).unwrap();
    assert!(svc.connect_adb_capture(exe,serial.clone()).is_err());
    assert!(!svc.snapshot().capture.connected);
    let dropped_epoch = svc.switch_source(uma_core::StateSource::None);
    assert!(svc.switch_source(uma_core::StateSource::Vision) > dropped_epoch);
    fs::remove_file(std::env::temp_dir().join(format!("uma_studio_ledger_adb_{}.jsonl",hex::encode(serial)))).unwrap();
}
