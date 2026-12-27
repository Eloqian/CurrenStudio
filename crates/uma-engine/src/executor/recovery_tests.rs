use super::*;
use crate::SessionRunStatus;
use crate::device_target::{VmTarget, adb_journal};
use crate::runtime_tests::{proposal, screen};
use std::fs;
use uma_core::{DeviceInfo, Frame, StateSource};

const INDEX: i32 = 91016;

struct ReviewDevice;

impl DevicePort for ReviewDevice {
    fn device_info(&self) -> DeviceInfo {
        DeviceInfo {
            backend: "fixture".into(),
            instance_index: INDEX,
            display_id: 0,
            dll_path: None,
            dll_sha256: None,
        }
    }
    fn capture_frame(&self) -> Result<Frame, DeviceError> {
        Err(DeviceError::NotConnected)
    }
    fn tap_device_px(&self, _: i32, _: i32) -> Result<(), DeviceError> {
        unreachable!()
    }
    fn swipe_device_px(&self, _: i32, _: i32, _: i32, _: i32, _: u32) -> Result<(), DeviceError> {
        unreachable!()
    }
    fn press_key(&self, _: i32) -> Result<(), DeviceError> {
        unreachable!()
    }
}

fn write_pending(dir: &Path, serial: &str) {
    let mut owner = StateCommitter::new(format!("adb-{serial}"), StateSource::Vision);
    let path = dir.join(adb_journal(serial).file_name().unwrap());
    let mut file = File::create(path).unwrap();
    for record in [
        Record::Intended {
            identity: owner.commit(proposal("prior")).unwrap().identity,
            boot: None,
            account_id: None,
            region: None,
            kind: ConsumableKind::BuyShopItem,
            action_key: "legacy-shop".into(),
        },
        Record::Dispatched {
            tx_id: 1,
            device_error: None,
        },
    ] {
        writeln!(file, "{}", serde_json::to_string(&record).unwrap()).unwrap();
    }
}

fn attach_with_serial(
    svc: &EngineService,
    serial: Option<&str>,
) -> Result<crate::CaptureSessionState, String> {
    let _guard = svc.begin_connect()?;
    let vm = VmTarget {
        index: INDEX,
        serial: serial.map(str::to_owned),
    };
    svc.attach_vm_locked(Default::default(), vm, Arc::new(ReviewDevice))
}

fn attach(svc: &EngineService) -> Result<crate::CaptureSessionState, String> {
    attach_with_serial(svc, Some("127.0.0.1:16416"))
}

#[test]
fn mixed_case_legacy_spend_is_review_only_until_vm_reconnect() {
    let root =
        std::env::temp_dir().join(format!("legacy-review-{}", crate::committer::boot_nonce()));
    let dir = root.join("ledger");
    fs::create_dir_all(&dir).unwrap();
    let svc = EngineService::new(Default::default());
    svc.set_config_path(root.join("config.json"));
    write_pending(&dir, "LOCALHOST:16416");
    write_pending(&dir, "localhost:16417");
    attach(&svc).unwrap();
    let snap = svc.snapshot();
    let tx = snap.active_consumable.unwrap();
    assert_eq!(tx.action_key, "legacy-shop");
    // Physical capture identity stays canonical VM while review owner is exposed explicitly.
    assert_eq!(snap.capture.instance_id.as_deref(), Some("mumu-91016"));
    assert_eq!(
        snap.active_consumable_instance_id.as_deref(),
        Some("adb-LOCALHOST:16416")
    );
    assert!(!snap.active_consumable_unverified_endpoint);
    let assert_review_only = || {
        for result in [
            svc.validate_start_run(),
            svc.try_set_run_status(SessionRunStatus::Running),
            svc.control_tool("story"),
            svc.start_daily_suite(None),
            svc.start_daily_then_career(None),
        ] {
            assert!(result.unwrap_err().contains("legacy ADB spend"));
        }
        svc.set_run_status(SessionRunStatus::Running);
        assert_ne!(svc.snapshot().run_status, SessionRunStatus::Running);
    };
    assert_review_only();
    svc.set_run_status(SessionRunStatus::paused("review"));
    let mut req = PendingTxReview {
        tx_id: tx.tx_id,
        action_key: tx.action_key,
        instance_id: format!("mumu-{INDEX}"),
        account_id: None,
        outcome: PendingTxResolution::ConfirmedCompleted,
        evidence: "verified purchase".into(),
    };
    assert!(matches!(
        svc.resolve_pending_transaction(&req),
        Err(ReviewError::Conflict("device instance mismatch"))
    ));
    req.instance_id = snap.active_consumable_instance_id.unwrap();
    svc.resolve_pending_transaction(&req).unwrap();
    assert!(svc.snapshot().active_consumable.is_none());
    assert_review_only();

    let mut next = proposal("after-review");
    next.source_epoch = svc.snapshot().source_epoch;
    let origin = svc.commit_vision(next).unwrap().identity;
    let result = svc.executor.lock().unwrap().as_mut().unwrap().execute(
        &svc.committer.read().unwrap(),
        &origin,
        &screen(SceneId::Training),
        &ActionIntent::Tap {
            x: 2,
            y: 3,
            reason: "navigate".into(),
        },
    );
    assert!(matches!(result, Err(ExecutionError::LegacyReviewOnly)));
    let canonical = dir.join(format!("curren_studio_ledger_mumu_{INDEX}.jsonl"));
    assert!(!canonical.exists());
    assert_eq!(
        attach(&svc).unwrap().instance_id,
        Some(format!("mumu-{INDEX}"))
    );
    assert!(canonical.is_file());
    assert!(svc.snapshot().active_consumable.is_none());
    svc.try_set_run_status(SessionRunStatus::Running).unwrap();
    svc.disconnect_capture();
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn two_pending_aliases_are_reviewed_sequentially_before_vm_migration() {
    let root = std::env::temp_dir().join(format!(
        "legacy-seq-{}",
        crate::committer::boot_nonce()
    ));
    let dir = root.join("ledger");
    fs::create_dir_all(&dir).unwrap();
    let svc = EngineService::new(Default::default());
    svc.set_config_path(root.join("config.json"));
    write_pending(&dir, "LocalHost:16416");
    write_pending(&dir, "[::1]:16416");
    let mut reviewed = Vec::new();
    for _ in 0..2 {
        let cap = attach(&svc).unwrap();
        assert_eq!(cap.instance_id.as_deref(), Some("mumu-91016"));
        let snap = svc.snapshot();
        let owner = snap.active_consumable_instance_id.unwrap();
        assert!(owner.starts_with("adb-"));
        assert!(!snap.active_consumable_unverified_endpoint);
        assert!(svc.validate_start_run().is_err());
        let tx = snap.active_consumable.unwrap();
        svc.resolve_pending_transaction(&PendingTxReview {
            tx_id: tx.tx_id,
            action_key: tx.action_key,
            instance_id: owner.clone(),
            account_id: None,
            outcome: PendingTxResolution::ConfirmedNotApplied,
            evidence: "operator checked history".into(),
        })
        .unwrap();
        reviewed.push(owner);
    }
    reviewed.sort();
    assert_eq!(reviewed, ["adb-LocalHost:16416", "adb-[::1]:16416"]);
    assert_eq!(
        attach(&svc).unwrap().instance_id,
        Some(format!("mumu-{INDEX}"))
    );
    svc.try_set_run_status(SessionRunStatus::Running).unwrap();
    svc.disconnect_capture();
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn two_vm_unknown_endpoint_keeps_physical_capture_identity_and_flags_unverified_owner() {
    struct LiveFrameDevice(i32);
    impl DevicePort for LiveFrameDevice {
        fn device_info(&self) -> DeviceInfo {
            DeviceInfo {
                backend: "fixture".into(),
                instance_index: self.0,
                display_id: 0,
                dll_path: None,
                dll_sha256: None,
            }
        }
        fn capture_frame(&self) -> Result<Frame, DeviceError> {
            Ok(Frame {
                frame_id: 1,
                captured_at_ms: 100,
                width: 90,
                height: 160,
                format: uma_core::PixelFormat::Rgba8,
                bytes: vec![180u8; 90 * 160 * 4].into(),
            })
        }
        fn tap_device_px(&self, _: i32, _: i32) -> Result<(), DeviceError> {
            unreachable!()
        }
        fn swipe_device_px(&self, _: i32, _: i32, _: i32, _: i32, _: u32) -> Result<(), DeviceError> {
            unreachable!()
        }
        fn press_key(&self, _: i32) -> Result<(), DeviceError> {
            unreachable!()
        }
    }

    let root = std::env::temp_dir().join(format!(
        "legacy-two-vm-{}",
        crate::committer::boot_nonce()
    ));
    let dir = root.join("ledger");
    fs::create_dir_all(&dir).unwrap();
    let svc = EngineService::new(Default::default());
    svc.set_config_path(root.join("config.json"));
    let vm_b = INDEX + 1;
    let attach_b = || {
        let _guard = svc.begin_connect()?;
        svc.attach_vm_locked(
            Default::default(),
            VmTarget { index: vm_b, serial: None },
            Arc::new(LiveFrameDevice(vm_b)),
        )
    };
    write_pending(&dir, "USB-EXTERNAL-99");
    assert_eq!(attach_b().unwrap().instance_id, Some(format!("mumu-{vm_b}")));
    assert!(svc.snapshot().active_consumable.is_none());
    svc.disconnect_capture();

    // VM A's historical local spend blocks VM B's automation without relabeling VM B's frames.
    write_pending(&dir, "LOCALHOST:16416");
    let cap = attach_b().unwrap();
    assert_eq!(cap.instance_id.as_deref(), Some("mumu-91017"));
    let mut live_prop = proposal("vm-b-frame");
    live_prop.source_epoch = svc.snapshot().source_epoch;
    let committed = svc.commit_vision(live_prop).unwrap();
    assert_eq!(committed.identity.instance_id, format!("mumu-{vm_b}"));
    let snap = svc.snapshot();
    assert_eq!(snap.capture.instance_id.as_deref(), Some("mumu-91017"));
    assert_eq!(
        snap.game.as_ref().map(|g| g.identity.instance_id.as_str()),
        Some("mumu-91017")
    );
    assert_eq!(
        snap.active_consumable_instance_id.as_deref(),
        Some("adb-LOCALHOST:16416")
    );
    assert!(snap.active_consumable_unverified_endpoint);
    assert!(svc.validate_start_run().is_err());
    let tx = snap.active_consumable.unwrap();
    assert!(matches!(
        svc.resolve_pending_transaction(&PendingTxReview {
            tx_id: tx.tx_id,
            action_key: tx.action_key.clone(),
            instance_id: format!("mumu-{vm_b}"),
            account_id: None,
            outcome: PendingTxResolution::ConfirmedCompleted,
            evidence: "wrong vm id".into(),
        }),
        Err(ReviewError::Conflict("device instance mismatch"))
    ));
    svc.resolve_pending_transaction(&PendingTxReview {
        tx_id: tx.tx_id,
        action_key: tx.action_key,
        instance_id: "adb-LOCALHOST:16416".into(),
        account_id: None,
        outcome: PendingTxResolution::ConfirmedCompleted,
        evidence: "independently verified VM A spend".into(),
    })
    .unwrap();
    assert_eq!(attach_b().unwrap().instance_id, Some(format!("mumu-{vm_b}")));
    let clean = svc.snapshot();
    assert!(clean.active_consumable.is_none());
    assert!(clean.active_consumable_instance_id.is_none());
    assert!(!clean.active_consumable_unverified_endpoint);
    svc.try_set_run_status(SessionRunStatus::Running).unwrap();
    svc.disconnect_capture();
    fs::remove_dir_all(root).unwrap();
}
