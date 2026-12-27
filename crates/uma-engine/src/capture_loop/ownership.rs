use super::*;
use crate::{StateProposal, VisionObservationValidity};
use std::sync::atomic::AtomicUsize;
use uma_core::{
    ActionIntent, ConsumableKind, DeviceError, DeviceInfo, DeviceSettings, StateSource,
};
use uma_vision::ScreenSnapshot;

struct TestDevice {
    index: i32,
    taps: AtomicUsize,
}

impl DevicePort for TestDevice {
    fn device_info(&self) -> DeviceInfo {
        DeviceInfo {
            backend: "test".into(),
            instance_index: self.index,
            display_id: 0,
            dll_path: None,
            dll_sha256: None,
        }
    }

    fn capture_frame(&self) -> Result<Frame, DeviceError> {
        // Observations are committed synchronously by the test.
        Err(DeviceError::NotConnected)
    }

    fn tap_device_px(&self, _: i32, _: i32) -> Result<(), DeviceError> {
        self.taps.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }

    fn swipe_device_px(&self, _: i32, _: i32, _: i32, _: i32, _: u32) -> Result<(), DeviceError> {
        unreachable!()
    }

    fn press_key(&self, _: i32) -> Result<(), DeviceError> {
        unreachable!()
    }
}

#[test]
fn switch_is_atomic_and_pending_spend_stays_on_original_device() {
    let service = EngineService::new(Default::default());
    let device = |index| {
        Arc::new(TestDevice {
            index,
            taps: AtomicUsize::new(0),
        })
    };
    let (a, b) = (device(3), device(7));
    let dir = std::env::temp_dir().join(format!("capture-owner-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let attach = |dev: &Arc<TestDevice>, path: &Path| {
        let _lock = service.device_lifecycle.lock().unwrap();
        let cfg = DeviceSettings {
            instance_index: dev.index,
            ..Default::default()
        };
        service.replace_capture_locked(&cfg, format!("test-{}", dev.index), dev.clone(), path)
    };
    let home = || {
        service
            .commit_vision(StateProposal {
                run_id: "same-run".into(),
                source: StateSource::Vision,
                source_epoch: service.snapshot().source_epoch,
                scenario: uma_core::ScenarioKind::Uaf,
                scene: SceneId::Home,
                turn: 1,
                max_turn: 67,
                input_rev: 1,
                vital: 80,
                mood: 3,
                skill_pt: 100,
                five_status: [300; 5],
                has_illness: false,
                conversion_phase: "home".into(),
                conversion_ready: false,
                validity: Some(VisionObservationValidity::ALL),
            })
            .unwrap()
            .identity
    };
    let dispatch = |id: &uma_core::SnapshotIdentity| {
        let authority = service.committer.read().unwrap();
        service.executor.lock().unwrap().as_mut().unwrap().execute(
            &authority,
            id,
            &ScreenSnapshot {
                frame_id: 1,
                scene: SceneId::Home,
                confidence: 1.0,
                stable: true,
            },
            &ActionIntent::ConsumableTap {
                x: 3,
                y: 5,
                consumable: ConsumableKind::BuyShopItem,
                action_key: "pending".into(),
                reason: "fixture".into(),
            },
        )
    };

    let journal_a = dir.join("a.jsonl");
    let journal_b = dir.join("b.jsonl");
    attach(&a, &journal_a).unwrap();
    service.start_daily_suite(None).unwrap();
    let origin = home();
    dispatch(&origin).unwrap();
    assert_eq!(a.taps.load(Ordering::Relaxed), 1);

    assert!(attach(&b, &dir).is_err());
    let before = service.snapshot();
    assert_eq!(before.run_status, SessionRunStatus::Running);
    assert_eq!(before.capture.instance_index, a.index);
    assert_eq!(service.config_snapshot().device.instance_index, a.index);
    assert!(before.active_consumable.is_some());

    attach(&b, &journal_b).unwrap();
    let after = service.snapshot();
    assert_eq!(after.target_instance_index, b.index);
    assert_eq!(after.capture.instance_index, b.index);
    assert!(matches!(after.run_status, SessionRunStatus::Paused { .. }));
    assert!(after.game.is_none() && after.active_consumable.is_none());
    assert!(service.runtime.lock().unwrap().daily.is_none());
    assert_ne!(home().source_epoch, origin.source_epoch);
    assert!(dispatch(&origin).is_err());
    assert_eq!(b.taps.load(Ordering::Relaxed), 0);

    attach(&a, &journal_a).unwrap();
    attach(&a, &journal_a).unwrap();
    assert_eq!(
        service.snapshot().active_consumable,
        before.active_consumable
    );
    service.disconnect_capture();

    // A direct first-stream attach can follow admission. A recovered spend
    // must pause that session before its worker can publish any observations.
    let first = EngineService::new(Default::default());
    first.try_set_run_status(SessionRunStatus::Running).unwrap();
    let cfg = DeviceSettings { instance_index: a.index, ..Default::default() };
    first.replace_capture_locked(&cfg, "test-3".into(), a, &journal_a).unwrap();
    let recovered = first.snapshot();
    assert_eq!(recovered.active_consumable, before.active_consumable);
    assert!(matches!(recovered.run_status, SessionRunStatus::Paused { reason, .. }
        if reason == "consumable receipt pending"));
    first.disconnect_capture();
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn replacing_an_injected_stream_revokes_standalone_and_cached_observations() {
    let service = EngineService::new(Default::default());
    let capture = |index| {
        service.start_capture_with_device(
            index,
            Arc::new(TestDevice {
                index,
                taps: AtomicUsize::new(0),
            }),
        )
    };
    capture(3);
    service.control_tool("story").unwrap();
    service.runtime.lock().unwrap().cached_ocr_frame =
        Some((uma_core::Frame {
            frame_id: 1, width: 4, height: 4, captured_at_ms: 1,
            format: uma_core::PixelFormat::Rgba8, bytes: vec![0; 64].into()
        }, Arc::new(Vec::new())));
    service.try_set_run_status(SessionRunStatus::paused("manual")).unwrap();
    capture(7);
    let snap = service.snapshot();
    assert_eq!(snap.run_status.label(), "paused");
    assert!(snap.active_tool.is_none());
    let rt = service.runtime.lock().unwrap();
    assert!(rt.cached_ocr_frame.is_none());
    assert!(rt.standalone.is_none());
    drop(rt);
    assert!(service.try_set_run_status(SessionRunStatus::Running).is_err());
    service.control_tool("stop").unwrap();
    service.control_tool("story").unwrap();
    service.disconnect_capture();
}

#[test]
fn first_connect_excludes_all_starts_and_overlapping_transitions_until_release() {
    let svc = EngineService::new(Default::default());
    let reservation = svc.begin_connect().unwrap();
    std::thread::scope(|scope| {
        scope.spawn(|| {
            assert!(svc.frame_step.try_lock().is_ok());
            assert_eq!(svc.begin_connect().unwrap_err(), DEVICE_TRANSITION_BUSY);
            assert_eq!(svc.try_disconnect_capture().unwrap_err(), DEVICE_TRANSITION_BUSY);
            for start in [
                svc.try_set_run_status(SessionRunStatus::Running),
                svc.start_daily_suite(None),
                svc.start_daily_then_career(None),
                svc.control_tool("story"),
            ] {
                assert_eq!(start.unwrap_err(), DEVICE_TRANSITION_BUSY);
            }
        });
    });
    drop(reservation);
    assert_eq!(svc.snapshot().run_status, SessionRunStatus::Idle);
    std::thread::scope(|scope| {
        assert!(scope.spawn(|| {
            let _guard = svc.begin_connect().unwrap();
            panic!("preflight failed");
        }).join().is_err());
    });
    svc.try_set_run_status(SessionRunStatus::Running).unwrap();
    assert_eq!(svc.begin_connect().unwrap_err(), CONNECT_WHILE_RUNNING);
    svc.try_set_run_status(SessionRunStatus::Idle).unwrap();
    svc.start_daily_suite(None).unwrap();
}

#[test]
fn switching_vm_transport_reopens_the_dispatched_spend() {
    use crate::device_target::VmTarget;
    let service = EngineService::new(Default::default());
    let dir = std::env::temp_dir().join(format!("transport-{}", std::process::id()));
    service.set_config_path(dir.join("config.json"));
    let index = 91007;
    let connect = |serial: Option<String>| {
        let _lifecycle = service.reserve_device().unwrap();
        let target = VmTarget { index, serial };
        let mock = Arc::new(TestDevice { index, taps: AtomicUsize::new(0) });
        service.attach_vm_locked(DeviceSettings::default(), target, mock).unwrap()
    };
    assert_eq!(connect(None).instance_index, index);
    let mut proposal = crate::runtime_tests::proposal("transport");
    proposal.source = StateSource::Vision;
    proposal.source_epoch = service.snapshot().source_epoch;
    let origin = service.commit_vision(proposal).unwrap().identity;
    assert_eq!(origin.instance_id, format!("mumu-{index}"));
    service.executor.lock().unwrap().as_mut().unwrap().execute(
        &service.committer.read().unwrap(),
        &origin,
        &ScreenSnapshot { frame_id:1, scene:SceneId::Home, confidence:1.0, stable:true },
        &ActionIntent::ConsumableTap { x:3, y:5, consumable:ConsumableKind::BuyShopItem,
            action_key:"pending".into(), reason:"fixture".into() },
    ).unwrap();
    let pending = service.snapshot().active_consumable.unwrap();
    for serial in [Some("127.0.0.1:16480".into()), None] {
        assert_eq!(connect(serial).instance_index, index);
        assert_eq!(service.snapshot().active_consumable.as_ref(), Some(&pending));
        assert!(service.check_pending_spend().is_err());
    }
    service.disconnect_capture();
    std::fs::remove_dir_all(dir).unwrap();
}
