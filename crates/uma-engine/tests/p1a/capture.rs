use super::*;
use crate::runtime_loop::recovery::RecoveryDevice;
use uma_core::{InputLease, StageRect};
use uma_vision::OcrTextBox;

fn frame(id: u64) -> Arc<Frame> {
    Arc::new(Frame {
        frame_id: id,
        width: 90,
        height: 160,
        captured_at_ms: id,
        format: PixelFormat::Rgba8,
        bytes: vec![128; 90 * 160 * 4].into(),
    })
}

fn legacy_header() -> Arc<Vec<OcrTextBox>> {
    Arc::new(vec![OcrTextBox {
        text: "选择继承优俊少女".into(),
        confidence: 1.,
        rect_px: StageRect { x: 10, y: 4, width: 68, height: 9 },
    }])
}

#[test]
fn every_page_owns_its_baseline_and_prep_needs_two_pairs() {
    let mapper = ViewportMapper::from_size(90, 160).unwrap();
    let mut state = Settling::new(SceneId::Unknown);
    let svc = EngineService::new(Default::default());
    let ctx = CaptureWorkerContext {
        stability_rois: Arc::new(|f, _, _| {
            let scene = match f.frame_id {
                1..=2 => SceneId::Home,
                3 => SceneId::PrepTrainee,
                4 => SceneId::SystemModal,
                5 | 8 => SceneId::Unknown,
                _ => SceneId::Training,
            };
            (scene, None, vec![])
        }),
        ..svc.capture_worker_context()
    };
    let header = AnchoredRegion { corners: [0.1, 0.02, 0.9, 0.1], zone: uma_core::AnchorZone::Top };
    ctx.runtime.lock().unwrap().stability_regions.insert(SceneId::PrepLegacy, vec![header]);
    for (i, expected) in [false, true, false, false, true, false, true, false].into_iter().enumerate() {
        let mut frame = frame(i as u64 + 1);
        let id = frame.frame_id;
        if (3..=5).contains(&id) {
            // The trainee moves below a static header. Frame 3 runs a slow animation probe.
            Arc::make_mut(&mut Arc::make_mut(&mut frame).bytes)[90 * 40 * 4..].fill((id * 30) as u8);
        }
        if id == 3 {
            ctx.runtime.lock().unwrap().cached_ocr_frame = Some(((*frame).clone(), legacy_header()));
            let mut probe = FrameStability { settled: false, animation_probe: false, chrome: None };
            state.scene = SceneId::PrepTrainee;
            ctx.probe_animation(&frame, &mapper, &mut probe, &mut state);
            assert_eq!(state.prep_override, Some((SceneId::PrepLegacy, vec![header])));
            ctx.runtime.lock().unwrap().cached_ocr_frame = None;
        }
        let (scene, _, rois) = ctx.scene_for_stability(&frame, &mapper, &Default::default(), &mut state);
        assert_eq!(state.update(&frame, &mapper, scene, &rois), expected, "frame {id}");
        if (3..=5).contains(&id) {
            assert_eq!(state.scene, SceneId::PrepLegacy);
        } else {
            assert!(state.prep_override.is_none());
        }
    }
    assert_eq!(state.scene, SceneId::Unknown);
    assert_eq!(ctx.runtime.lock().unwrap().ocr_requests, 1);
}

#[test]
fn animation_notice_seeds_prep_rois_without_reading_ocr_on_following_frames() {
    let svc = EngineService::new(Default::default());
    let ctx = svc.capture_worker_context();
    let mapper = ViewportMapper::from_size(90, 160).unwrap();
    let mut state = Settling::new(SceneId::Unknown);
    let first = frame(1);
    for cached in [None, Some((*frame(1)).clone()), Some(Frame { frame_id: 2, ..(*first).clone() })] {
        ctx.runtime.lock().unwrap().cached_ocr_frame = cached.map(|f| (f, legacy_header()));
        let (scene, _, _) = ctx.scene_for_stability(&first, &mapper, &Default::default(), &mut state);
        assert_eq!(scene, SceneId::Unknown);
        assert!(state.prep_override.is_none());
    }
    assert_eq!(ctx.runtime.lock().unwrap().ocr_requests, 0);
    ctx.runtime.lock().unwrap().cached_ocr_frame = Some(((*first).clone(), legacy_header()));
    let mut probe = FrameStability { settled: false, animation_probe: false, chrome: None };
    ctx.probe_animation(&first, &mapper, &mut probe, &mut state);
    assert!(!probe.settled);
    ctx.runtime.lock().unwrap().cached_ocr_frame = None;
    for id in 2..=4 {
        let f = frame(id);
        let (scene, _, rois) = ctx.scene_for_stability(&f, &mapper, &Default::default(), &mut state);
        assert_eq!(state.update(&f, &mapper, scene, &rois), id == 4);
        assert_eq!(state.scene, SceneId::PrepLegacy);
    }
    // Career chrome (cutscene or active bar) clears the prep override immediately.
    let career_chrome = uma_vision::chrome::ChromeFacts { cutscene_skip: Some((10, 10)), ..Default::default() };
    let _ = ctx.scene_for_stability(&frame(5), &mapper, &career_chrome, &mut state);
    assert!(state.prep_override.is_none());
    assert_eq!(ctx.runtime.lock().unwrap().ocr_requests, 1);
}

#[tokio::test]
async fn launcher_surface_relaunches_through_the_executor_before_first_commit() {
    let mut cfg = uma_core::AppConfig::default();
    cfg.ops.auto_relaunch_game = true;
    let svc = EngineService::new(cfg);
    let dev = Arc::new(RecoveryDevice::default());
    let journal = std::env::temp_dir().join(format!(
        "p1a-crash-{}.jsonl",
        crate::committer::boot_nonce()
    ));
    svc.attach_device(dev.clone(), &journal).unwrap();
    svc.set_frame_observer(Some(Arc::new(|_, _, stable, _| {
        assert!(!stable);
        Default::default()
    })));
    svc.set_input_lease(InputLease::Auto);
    svc.try_set_run_status(SessionRunStatus::Running).unwrap();
    let ctx = svc.capture_worker_context();
    ctx.runtime
        .lock()
        .unwrap()
        .recovery
        .bind_app("org.example.game", 0);
    // The capture mock always returns frame 1. Health changes immediately, but this
    // single picture can never authorize a restart.
    let mut state = svc.subscribe_state_changes();
    let mut worker = spawn_capture_worker(0, "mock".into(), dev.clone(), ctx);
    tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            state.changed().await.unwrap();
            if svc.capture_state.read().unwrap().last_error.as_deref() == Some("unverified capture owner") {
                break;
            }
        }
    }).await.unwrap();
    worker.stop();
    assert_eq!(dev.launches.load(Ordering::Relaxed), 0);

    let ctx = svc.capture_worker_context();
    let mapper = ViewportMapper::from_size(90, 160).unwrap();
    let mut loss = OwnerLoss::default();
    let generation = ctx.generation.load(Ordering::Acquire);
    let start = Instant::now();
    let mut see = |id, elapsed| {
        let f = frame(id);
        if loss.confirmed(generation, Some(id), start + elapsed) {
            ctx.package_lost(&f, &mapper, generation);
        }
    };
    see(1, Duration::ZERO);
    see(2, HEALTH_INTERVAL / 2);
    see(2, HEALTH_INTERVAL);
    assert_eq!(dev.launches.load(Ordering::Relaxed), 0);
    see(3, HEALTH_INTERVAL);
    assert_eq!(dev.launches.load(Ordering::Relaxed), 1);
    assert_eq!(dev.taps.load(Ordering::Relaxed), 0);
    assert!(svc.committer.read().unwrap().latest().is_none());
    drop(svc);
    std::fs::remove_file(journal).unwrap();
}


#[test]
fn only_network_evidence_crosses_a_portrait_animation_probe() {
    let svc = EngineService::new(Default::default());
    let ctx = svc.capture_worker_context();
    let mapper = ViewportMapper::from_size(90, 160).unwrap();
    for (title, button, expected) in [
        ("选择剧本", "下一步", (false, true)),
        ("连接中...", "", (false, false)),
        ("网络错误", "重试", (true, true)),
    ] {
        let mut f = (*frame(10)).clone();
        f.bytes = [100, 220, 30, 255].repeat(90 * 160).into();
        let label = |text: &str, y| OcrTextBox {
            text: text.into(),
            confidence: 1.,
            rect_px: StageRect {
                x: 56,
                y,
                width: 20,
                height: 8,
            },
        };
        ctx.runtime.lock().unwrap().cached_ocr_frame = Some((
            f.clone(),
            Arc::new(vec![label(title, 8), label(button, 108)]),
        ));
        let mut probe = FrameStability {
            settled: false,
            animation_probe: true,
            chrome: None,
        };
        ctx.probe_animation(&f, &mapper, &mut probe, &mut Settling::new(SceneId::Unknown));
        assert_eq!((probe.settled, probe.animation_probe), expected, "{title}");
        if title == "连接中..." {
            assert!(ctx.runtime.lock().unwrap().universal_loading);
        }
    }
}

#[test]
fn a_tournament_opening_and_the_crane_game_count_although_they_never_rest() {
    let svc = EngineService::new(Default::default());
    let ctx = svc.capture_worker_context();
    let read = |name: &str| std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../resources/vision_refs").join(name)).unwrap();
    {
        let mut rt = ctx.runtime.lock().unwrap();
        rt.uaf_layout = Some(Arc::new(serde_json::from_str(&read("uaf_roi_layout.json")).unwrap()));
        rt.uaf_lexicon = Some(Arc::new(serde_json::from_str(&read("uaf_cn_lexicon.json")).unwrap()));
    }
    let mapper = ViewportMapper::from_size(720, 1280).unwrap();
    for (title, expected) in [("大赛期待值", true), ("最终决赛", false), ("滑动屏幕移动镜头", true)] {
        let f = Frame { width: 720, height: 1280, bytes: [230, 90, 20, 255].repeat(720 * 1280).into(), ..(*frame(10)).clone() };
        let label = OcrTextBox {
            text: title.into(), confidence: 0.99, rect_px: StageRect { x: 311, y: 718, width: 96, height: 26 },
        };
        ctx.runtime.lock().unwrap().cached_ocr_frame = Some((f.clone(), Arc::new(vec![label])));
        let mut probe = FrameStability { settled: false, animation_probe: true, chrome: None };
        ctx.probe_animation(&f, &mapper, &mut probe, &mut Settling::new(SceneId::Unknown));
        assert_eq!(probe.settled, expected, "{title}");
    }
}

#[test]
fn headerless_animation_only_checks_the_network_on_slow_cadence() {
    let mut settling = Settling::new(SceneId::Unknown);
    let start = Instant::now();
    let mut tick = |ms, fast, settled| {
        let now = start + Duration::from_millis(ms);
        let probe = FrameStability::sample(settled, true, SceneId::SystemModal, &mut settling.unsettled_since, now);
        (probe.animation_probe, settling.animation_ocr_due(&probe, true, fast, now))
    };
    assert_eq!(tick(0, false, false), (false, false));
    assert_eq!(tick(1200, false, false), (true, false));
    assert_eq!(tick(1499, false, false), (false, false));
    assert_eq!(tick(1500, false, false), (false, true));
    assert_eq!(tick(2400, true, false), (true, true));
    assert_eq!(tick(3000, false, false), (false, false));
    assert_eq!(tick(3900, false, false), (true, true));
    assert_eq!(tick(4000, false, true), (false, false));
    assert_eq!(tick(6000, false, false), (false, false));
}

#[test]
#[ignore = "4K private references, run with optimized vision probes"]
fn stability_probe_4k_profile() {
    let roots = std::env::var_os("CURREN_CHROME_CORPUS").unwrap();
    let dir = std::env::split_paths(&roots).nth(2).unwrap();
    let svc = EngineService::new(Default::default());
    let bundle = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../resources/vision_refs");
    assert!(svc.load_vision_references_from_dir(&bundle).unwrap() > 0);
    let ctx = svc.capture_worker_context();
    for name in ["career_cutscene_skip", "career_dialogue_skip_off", "event_choice", "prep_confirm"] {
        let frame = uma_device::load_frame_png(&dir.join(format!("{name}.png"))).unwrap();
        let mapper = ViewportMapper::from_size(frame.width, frame.height).unwrap();
        let chrome = uma_vision::chrome::probe_chrome(&frame, &mapper);
        let mut state = Settling::new(SceneId::Unknown);
        let start = Instant::now();
        for _ in 0..100 {
            std::hint::black_box(ctx.scene_for_stability(&frame, &mapper, &chrome, &mut state));
        }
        let per_frame = start.elapsed() / 100;
        println!("{name} {per_frame:?}");
        assert!(per_frame < Duration::from_millis(3));
    }
}

#[test]
fn changed_portrait_count_needs_two_pictures_of_the_new_layout() {
    let mapper = ViewportMapper::from_size(90, 160).unwrap();
    let mut history = Settling::new(SceneId::Unknown);
    let title = AnchoredRegion { corners: [0.02, 0.168, 0.44, 0.208], zone: uma_core::AnchorZone::Scale };
    let portrait = AnchoredRegion { corners: [0.86, 0.17, 0.92, 0.20], ..title };
    let mut stable = |id, regions: &[AnchoredRegion]| history.update(&frame(id), &mapper, SceneId::Unknown, regions);
    assert!(!stable(1, &[title, portrait]));
    assert!(stable(2, &[title, portrait]));
    assert!(!stable(3, &[title]));
    assert!(stable(4, &[title]));
    assert!(!stable(5, &[title, portrait]));
}
