use std::sync::atomic::AtomicU64;

use uma_core::{AppConfig, DeviceError, DeviceInfo};

use super::*;

type CaptureScript = fn(&mut Frame) -> Result<bool, DeviceError>;

#[derive(Default)]
struct MockCapDevice {
    frame_id: AtomicU64,
    bump_during_capture: Option<Arc<AtomicU64>>,
    untrusted_ids: &'static [u64],
    script: Option<CaptureScript>,
}

impl DevicePort for MockCapDevice {
    fn device_info(&self) -> DeviceInfo {
        DeviceInfo {
            backend: "mock_nx".into(),
            instance_index: 2,
            display_id: 0,
            dll_path: None,
            dll_sha256: None,
        }
    }

    fn capture_frame(&self) -> Result<Frame, DeviceError> {
        let id = self.frame_id.fetch_add(1, Ordering::Relaxed) + 1;
        let mut bytes = vec![100u8; 72 * 128 * 4];
        for px in bytes.as_chunks_mut::<4>().0 {
            px[3] = 255;
        }
        Ok(Frame {
            frame_id: id,
            width: 72,
            height: 128,
            format: PixelFormat::Rgba8,
            captured_at_ms: id * 16,
            bytes: Arc::from(bytes),
        })
    }

    fn capture_frame_with_trust(&self) -> Result<(Frame, bool), DeviceError> {
        let mut frame = self.capture_frame()?;
        if let Some(script) = self.script {
            let trusted = script(&mut frame)?;
            return Ok((frame, trusted));
        }
        if frame.frame_id == 3
            && let Some(generation) = &self.bump_during_capture
        {
            generation.fetch_add(1, Ordering::Release);
        }
        let trusted = !self.untrusted_ids.contains(&frame.frame_id);
        Ok((frame, trusted))
    }

    fn tap_device_px(&self, _: i32, _: i32) -> Result<(), DeviceError> {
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
fn black_pillarboxes_and_same_size_stage_changes_break_stability() {
    // The second picture waits until the preview of the first has been looked at.
    static LOOKED: std::sync::Barrier = std::sync::Barrier::new(2);
    let svc = EngineService::new(AppConfig::default());
    let preview = svc.frame_broadcaster().subscribe();
    let state = Arc::clone(&svc.capture_state);
    let (tx, rx) = std::sync::mpsc::channel();
    let ctx = CaptureWorkerContext {
        run_status: Arc::new(RwLock::new(SessionRunStatus::Running)),
        stability_rois: Arc::new(|frame, mapper, _| {
            assert!(mapper.pillarbox_verified);
            assert!(!matches!(frame.frame_id, 1 | 8));
            // Identical interior pixels cannot reveal a change of transform.
            let roi = uma_vision::AnchoredRegion {
                corners: [0.25, 0.25, 0.75, 0.75],
                zone: uma_core::AnchorZone::Scale,
            };
            (SceneId::Training, None, vec![roi])
        }),
        on_settled: Arc::new(move |frame, m, stability, _, _| {
            let previous = state.read().unwrap().clone();
            tx.send((frame.frame_id, m.stage, stability.settled, previous)).unwrap();
        }),
        ..svc.capture_worker_context()
    };
    let device = MockCapDevice {
        script: Some(|frame| {
            if frame.frame_id == 2 {
                LOOKED.wait();
            }
            frame.width = 224;
            let mut pixels = vec![0; 224 * 128 * 4];
            let (x, width) = match frame.frame_id {
                1 | 8 => (0, 0),
                2 | 3 => (60, 72),
                4 | 5 => (61, 72),
                _ => (61, 73),
            };
            for row in pixels.as_chunks_mut::<{ 224 * 4 }>().0 {
                row[x * 4..(x + width) * 4].fill(200);
            }
            frame.bytes = pixels.into();
            Ok(true)
        }),
        ..Default::default()
    };
    let mut worker = spawn_capture_worker(0, "mock".into(), Arc::new(device), ctx);
    let deadline = std::time::Instant::now() + Duration::from_secs(2);
    while preview.borrow().is_none() && std::time::Instant::now() < deadline {
        std::thread::yield_now();
    }
    let shown = preview.borrow().as_ref().map(|p| p.header.frame_id);
    LOOKED.wait();
    assert_eq!(shown, Some(1));
    let mut version = 0;
    for (id, x, width) in [(2, 60, 72), (4, 61, 72), (6, 61, 73), (9, 61, 73)] {
        let (seen, stage, stable, previous) = rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!((seen, stage.x, stage.width, stable), (id, x, width, false));
        if id == 2 || id == 9 {
            assert_eq!(previous.last_frame_id, Some(id - 1));
            assert!(!previous.last_frame_stable && previous.last_error.is_some());
        }
        let (seen, _, stable, previous) = rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!((seen, stable), (id + 1, true));
        assert!(previous.viewport_ver > version);
        version = previous.viewport_ver;
    }
    worker.stop();
}

#[tokio::test]
async fn errors_and_untrusted_streams_emit_health_without_observations() {
    let svc = EngineService::new(AppConfig::default());
    let mut health = svc.subscribe_state_changes();
    let (tx, rx) = std::sync::mpsc::channel();
    let ctx = CaptureWorkerContext {
        run_status: Arc::new(RwLock::new(SessionRunStatus::Running)),
        stability_rois: Arc::new(|_, _, _| (SceneId::Training, None, vec![])),
        on_settled: Arc::new(move |frame, _, stability, _, _| {
            tx.send((frame.frame_id, stability.settled, stability.animation_probe)).unwrap();
        }),
        ..svc.capture_worker_context()
    };
    let device = MockCapDevice {
        script: Some(|frame| match frame.frame_id {
            3..=9 => Err(DeviceError::NotConnected),
            id => Ok(id < 12),
        }),
        ..Default::default()
    };
    let mut worker = spawn_capture_worker(0, "mock".into(), Arc::new(device), ctx);
    tokio::time::timeout(Duration::from_secs(6), async {
        let mut failures = 0;
        let mut previews = 0;
        while previews < 2 {
            health.changed().await.unwrap();
            let st = svc.capture_state.read().unwrap().clone();
            if st.last_error.is_some() {
                assert!(!st.last_frame_stable);
                match st.last_frame_id {
                    Some(2) => failures += 1,
                    Some(12..) => previews += 1,
                    id => panic!("unexpected loss after {id:?}"),
                }
            }
        }
        assert!(failures >= 2);
    }).await.unwrap();
    worker.stop();
    assert_eq!(rx.try_iter().collect::<Vec<_>>(), [
        (1, false, false), (2, true, false), (10, false, false), (11, true, false),
    ]);
}

#[test]
fn untrusted_frames_update_preview_only_and_break_stability_pairs() {
    let svc = EngineService::new(AppConfig::default());
    let preview = svc.frame_broadcaster().subscribe();
    let state = Arc::clone(&svc.capture_state);
    let (tx, rx) = std::sync::mpsc::channel();
    let ctx = CaptureWorkerContext {
        run_status: Arc::new(RwLock::new(SessionRunStatus::Running)),
        stability_rois: Arc::new(|_, _, _| (SceneId::Training, None, vec![])),
        on_settled: Arc::new(move |frame, _, stability, _, _| {
            let previous = state.read().unwrap().clone();
            let preview_id = preview.borrow().as_ref().map(|p| p.header.frame_id);
            tx.send((frame.frame_id, stability.settled, previous, preview_id))
                .unwrap();
        }),
        ..svc.capture_worker_context()
    };
    let device = MockCapDevice {
        untrusted_ids: &[1, 4],
        ..Default::default()
    };
    let mut worker = spawn_capture_worker(0, "mock".into(), Arc::new(device), ctx);

    // The identical pixels settle only in uninterrupted pairs of trusted frames.
    for (id, stable) in [(2, false), (3, true), (5, false), (6, true)] {
        let (seen, settled, previous, preview_id) =
            rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!((seen, settled), (id, stable));
        if !stable {
            assert_eq!(previous.last_frame_id, Some(id - 1));
            assert!(!previous.last_frame_stable);
            assert_eq!((previous.width, previous.height), (72, 128));
            assert!(previous.viewport_ver > 0);
        }
        if id == 2 {
            assert_eq!(preview_id, Some(1));
        }
    }
    worker.stop();
}

#[test]
fn capture_worker_streams_live_frames_and_normalizes_policy() {
    let svc = EngineService::new(AppConfig::default());
    let mut rx = svc.frame_broadcaster().subscribe();
    svc.start_capture_with_device(2, Arc::new(MockCapDevice::default()));

    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline {
        let st = svc.snapshot().capture;
        if st.last_frame_stable && st.viewport_ver >= 1 && rx.borrow().is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(15));
    }

    let snap = svc.snapshot();
    assert!(snap.capture.connected);
    assert_eq!(snap.capture.instance_index, 2);
    assert_eq!(snap.capture.width, 72);
    assert_eq!(snap.capture.height, 128);
    assert!(snap.capture.last_frame_stable);
    assert!(rx.borrow_and_update().is_some());

    svc.disconnect_capture();
    assert!(!svc.snapshot().capture.connected);


}

#[test]
fn adaptive_interval_and_zero_subscriber_skip_save_encoding_when_idle() {
    assert_eq!(compute_capture_interval_ms(20, false, false, false, false), 1000);
    assert_eq!(compute_capture_interval_ms(20, false, false, true, true), 333);
    assert_eq!(compute_capture_interval_ms(20, false, false, true, false), 250);
    assert_eq!(compute_capture_interval_ms(20, true, false, false, true), 50);
    assert_eq!(compute_capture_interval_ms(20, true, false, false, false), 50);
    assert_eq!(compute_capture_interval_ms(20, true, false, false, true), 50);
    assert_eq!(compute_capture_interval_ms(30, true, false, false, true), 33);
    assert_eq!(compute_capture_interval_ms(20, true, false, false, false), 50);
    assert_eq!(compute_capture_interval_ms(2, true, false, false, false), 500);
    // Following looks at twenty pictures a second, whether or not anyone watches.
    assert_eq!(compute_capture_interval_ms(30, false, true, true, true), 50);
    assert_eq!(compute_capture_interval_ms(30, false, true, true, false), 50);
    assert_eq!(animation_probe_interval(SceneId::AlarmPrompt), Duration::from_millis(1200));
    assert_eq!(animation_probe_interval(SceneId::SystemModal), Duration::from_millis(1200));
    assert_eq!(animation_probe_interval(SceneId::Training), Duration::from_millis(150));

    let svc = EngineService::new(AppConfig::default());
    svc.start_capture_with_device(2, Arc::new(MockCapDevice::default()));

    // Wait until at least one capture frame landed, with 0 preview subscribers.
    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline {
        if svc.snapshot().capture.last_frame_id.is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    assert!(svc.snapshot().capture.last_frame_id.is_some());
    assert_eq!(svc.frame_broadcaster().metrics().encoded_frames, 0);

    // Subscribing wakes capture within <=50ms and encodes a preview frame immediately.
    let mut rx = svc.frame_broadcaster().subscribe();
    let sub_deadline = Instant::now() + Duration::from_millis(600);
    while Instant::now() < sub_deadline {
        if rx.borrow_and_update().is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    assert!(rx.borrow().is_some());
    assert!(svc.frame_broadcaster().metrics().encoded_frames >= 1);
    svc.disconnect_capture();
}

#[test]
fn animation_timeout_never_promotes_failed_stability() {
    let mut since = None;
    let start = Instant::now();
    for scene in [SceneId::AlarmPrompt, SceneId::Training] {
        let due = start + animation_probe_interval(scene);
        let first = FrameStability::sample(false, true, scene, &mut since, start);
        assert!(!first.settled && !first.animation_probe);
        let probe = FrameStability::sample(false, true, scene, &mut since, due);
        assert!(!probe.settled && probe.animation_probe);
        let stable = FrameStability::sample(true, true, scene, &mut since, due);
        assert!(stable.settled && !stable.animation_probe && since.is_none());
    }
}

#[test]
fn handoff_during_or_between_captures_discards_pixels_and_restarts_stability() {
    let svc = EngineService::new(AppConfig::default());
    let context = svc.capture_worker_context();
    let generation = context.generation.clone();
    let device = MockCapDevice {
        bump_during_capture: Some(generation.clone()),
        ..Default::default()
    };
    let (tx, rx) = std::sync::mpsc::channel();
    let ctx = CaptureWorkerContext {
        run_status: Arc::new(RwLock::new(SessionRunStatus::Running)),
        stability_rois: Arc::new(|_, _, _| (SceneId::Training, None, vec![])),
        on_settled: Arc::new(move |frame, _, stability, _, owner| {
            tx.send((frame.frame_id, stability.settled, owner)).unwrap();
            if frame.frame_id == 5 {
                generation.fetch_add(1, Ordering::Release);
            }
        }),
        ..context
    };
    let mut worker = spawn_capture_worker(0, "mock".into(), Arc::new(device), ctx);
    for expected in [
        (1, false, 0),
        (2, true, 0),
        (4, false, 1),
        (5, true, 1),
        (7, false, 2),
        (8, true, 2),
    ] {
        assert_eq!(rx.recv_timeout(Duration::from_secs(2)).unwrap(), expected);
    }
    worker.stop();
}
