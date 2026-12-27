use super::*;
use crate::runtime_tests::proposal;
use std::fs;
use uma_core::{DeviceInfo, Frame, StateSource};
struct NoDevice;
impl DevicePort for NoDevice {
    fn tap_device_px(&self, _: i32, _: i32) -> Result<(), DeviceError> {
        unreachable!()
    }
    fn swipe_device_px(&self, _: i32, _: i32, _: i32, _: i32, _: u32) -> Result<(), DeviceError> {
        unreachable!()
    }
    fn press_key(&self, _: i32) -> Result<(), DeviceError> {
        unreachable!()
    }
    fn device_info(&self) -> DeviceInfo {
        unreachable!()
    }
    fn capture_frame(&self) -> Result<Frame, DeviceError> {
        unreachable!()
    }
}

#[test]
fn prior_boot_pending_survives_home_and_colliding_identity() {
    let svc = EngineService::new(Default::default());
    let name = format!(
        "curren_studio_ledger_mumu_test_{}.jsonl",
        crate::committer::boot_nonce()
    );
    let dir = std::env::temp_dir().join(&name);
    let legacy = std::env::temp_dir().join(format!("{name}.legacy"));
    let name = legacy.file_name().unwrap();
    let mut comm = StateCommitter::new("device", StateSource::Vision);
    let identity = comm.commit(proposal("same")).unwrap().identity;
    let rec = Record::Intended {
        identity,
        boot: Some("prior".into()),
        account_id: None,
        region: None,
        kind: ConsumableKind::CommitTraining,
        action_key: "turn-38-action-1".into(),
    };
    fs::write(
        &legacy,
        format!("{}\n", serde_json::to_string(&rec).unwrap()),
    )
    .unwrap();
    assert_eq!(svc.device_ledger_path(Path::new(name)).unwrap(), legacy);
    svc.set_config_path(dir.join("config.json"));
    let journal = svc.device_ledger_path(Path::new(name)).unwrap();
    assert_eq!(journal, dir.join("ledger").join(name));
    let review = ActionExecutor::open_legacy_review(
        &Arc::new(NoDevice),
        [journal.clone()],
        &comm,
        false,
    )
    .unwrap()
    .unwrap();
    assert_eq!(review.pending_review_owner(), Some(("device".into(), false)));
    drop(review);
    let mut ex = ActionExecutor::open(Arc::new(NoDevice), &journal, &comm).unwrap();
    for scene in [SceneId::Home, SceneId::CultivationLobby] {
        let mut next = proposal("same");
        next.turn = 39;
        next.scene = scene;
        let id = comm.commit(next).unwrap().identity;
        assert!(matches!(
            ex.reconcile(&comm, &id, 1, "turn advanced"),
            Err(ExecutionError::UnverifiedReceipt)
        ));
        assert!(ex.ledger().active().is_some());
    }
    drop(ex);
    fs::remove_file(legacy).unwrap();
    fs::remove_dir_all(dir).unwrap();
}

fn pending_review(
    path: &Path,
    key: &str,
    kind: ConsumableKind,
    boot: &str,
    dispatched: bool,
) -> (EngineService, PendingTxReview) {
    let svc = EngineService::new(Default::default());
    let identity = svc.commit_vision(proposal("same")).unwrap().identity;
    let req = PendingTxReview {
        tx_id: 1,
        action_key: key.into(),
        instance_id: identity.instance_id.clone(),
        account_id: Some("owner".into()),
        outcome: PendingTxResolution::ConfirmedCompleted,
        evidence: "checked the result".into(),
    };
    let mut records = vec![Record::Intended {
        identity,
        boot: Some(boot.into()),
        account_id: req.account_id.clone(),
        region: None,
        kind,
        action_key: key.into(),
    }];
    if dispatched {
        records.push(Record::Dispatched {
            tx_id: 1,
            device_error: None,
        });
    }
    let mut file = File::create(path).unwrap();
    for record in records {
        writeln!(file, "{}", serde_json::to_string(&record).unwrap()).unwrap();
    }
    drop(file);
    svc.attach_device(Arc::new(NoDevice), path).unwrap();
    (svc, req)
}

#[test]
fn only_cross_boot_intent_accepts_explicit_review() {
    let boot = crate::committer::boot_nonce();
    let path = std::env::temp_dir().join(format!("review-intent-{boot}.jsonl"));
    for origin in [boot, "previous"] {
        let (svc, req) = pending_review(
            &path,
            "turn-38-action-1",
            ConsumableKind::CommitTraining,
            origin,
            false,
        );
        let fresh = svc.commit_vision(proposal("same")).unwrap();
        if origin == boot {
            assert!(matches!(
                svc.resolve_pending_transaction(&req),
                Err(ReviewError::Conflict("dispatched transaction mismatch"))
            ));
            continue;
        }
        assert!(matches!(
            svc.reconcile_action(&fresh.identity, 1, "automatic"),
            Err(ExecutionError::UnverifiedReceipt)
        ));
        for rejected in [
            PendingTxReview {
                tx_id: 2,
                ..req.clone()
            },
            PendingTxReview {
                action_key: "other".into(),
                ..req.clone()
            },
            PendingTxReview {
                instance_id: "other".into(),
                ..req.clone()
            },
            PendingTxReview {
                account_id: None,
                ..req.clone()
            },
            PendingTxReview {
                evidence: "  ".into(),
                ..req.clone()
            },
        ] {
            assert!(svc.resolve_pending_transaction(&rejected).is_err());
        }
        svc.resolve_pending_transaction(&req).unwrap();
        assert!(svc.snapshot().active_consumable.is_none());
        assert!(!svc.committer.read().unwrap().latest().unwrap().fresh);
    }
    fs::remove_file(path).unwrap();
}

#[test]
fn daily_review_survives_both_checkpoint_and_journal_failure_without_duplicate_spend() {
    use crate::runtime_parity::daily_persistence::DailyStore;
    let dir = std::env::temp_dir().join(format!("daily-review-{}", crate::committer::boot_nonce()));
    fs::create_dir(&dir).unwrap();
    let path = dir.join("ledger.jsonl");
    let (svc, req) = pending_review(
        &path,
        "daily-recovery-3-drink-2-1-rp4",
        ConsumableKind::UseStaminaItem,
        "prior",
        true,
    );
    let owner = crate::AccountKey::new(uma_core::ServerRegion::Cn, "owner");
    let open = || DailyStore::open(&dir, &owner, 1).unwrap();
    svc.set_config_path(dir.join("config.json"));
    // The dispatch reached disk before its pending runner did.
    {
        let mut rt = svc.runtime.lock().unwrap();
        rt.account_id.clone_from(&req.account_id);
        rt.daily_store = Some(open());
    }
    let obstruction = dir.join("daily");
    fs::write(&obstruction, "cannot create directory").unwrap();
    assert!(matches!(
        svc.resolve_pending_transaction(&req),
        Err(ReviewError::Checkpoint(_))
    ));
    assert!(svc.snapshot().active_consumable.is_some());
    fs::remove_file(obstruction).unwrap();
    assert!(open().state().usage.progress.is_empty());

    // Now fail after the checkpoint sync and restart with only the old journal.
    svc.executor
        .lock()
        .unwrap()
        .as_mut()
        .unwrap()
        .journal
        .write_failed = true;
    assert!(matches!(
        svc.resolve_pending_transaction(&req),
        Err(ReviewError::Journal(_))
    ));
    assert!(svc.snapshot().active_consumable.is_some());
    assert_eq!(open().state().usage.rp_spent, 4);
    drop(svc);
    let restarted = EngineService::new(Default::default());
    restarted.set_config_path(dir.join("config.json"));
    restarted.attach_device(Arc::new(NoDevice), &path).unwrap();
    assert!(
        restarted
            .resolve_pending_transaction(&PendingTxReview {
                outcome: PendingTxResolution::ConfirmedNotApplied,
                ..req.clone()
            })
            .is_err()
    );
    restarted.resolve_pending_transaction(&req).unwrap();
    assert!(restarted.snapshot().active_consumable.is_none());
    let store = open();
    let usage = &store.state().usage;
    assert_eq!(usage.rp_spent, 4);
    assert_eq!(usage.progress[0].kind, crate::DailyTaskKind::TeamTrials);
    assert_eq!(usage.progress[0].attempts, 3);
    assert_eq!(usage.progress[0].consumed_count, 1);
    drop(restarted);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn daily_review_keeps_reconciled_cost_on_the_origin_account() {
    use crate::runtime_parity::daily_persistence::DailyStore;
    use uma_core::ServerRegion::Cn;
    let dir = std::env::temp_dir().join(format!("daily-region-{}", crate::committer::boot_nonce()));
    fs::create_dir(&dir).unwrap();
    let path = dir.join("ledger.jsonl");
    let mut cfg = uma_core::AppConfig::default();
    let svc = EngineService::new(cfg.clone());
    svc.set_config_path(dir.join("config.json"));
    let identity = svc.commit_vision(proposal("reg")).unwrap().identity;
    let key = "daily-recovery-2-drink-1-1-rp3".to_string();
    let rec = [
        Record::Intended {
            identity: identity.clone(),
            boot: Some(crate::committer::boot_nonce().into()),
            account_id: Some("owner".into()),
            region: Some(Cn),
            kind: ConsumableKind::UseStaminaItem,
            action_key: key.clone(),
        },
        Record::Dispatched { tx_id: 1, device_error: None },
    ];
    let mut file = File::create(&path).unwrap();
    for r in &rec {
        writeln!(file, "{}", serde_json::to_string(r).unwrap()).unwrap();
    }
    drop(file);
    svc.attach_device(Arc::new(NoDevice), &path).unwrap();
    svc.runtime.lock().unwrap().daily = Some(crate::DailyRunner::new(&Default::default()));
    svc.try_set_run_status(crate::SessionRunStatus::paused("manual")).unwrap();
    cfg.daily.claim_presents = !cfg.daily.claim_presents;
    svc.update_config(cfg).unwrap();
    // A changed daily policy requires a new start and keeps the pending debit with its owner.
    assert_eq!(
        svc.try_set_run_status(crate::SessionRunStatus::Running).unwrap_err(),
        crate::runtime_parity::DAILY_POLICY_CHANGED
    );
    // A delayed matching same-boot automatic receipt must leave an orphaned daily tx pending.
    svc.set_frame_observer(Some(Arc::new(|_, _, _, _| crate::ObservedControls {
        daily: Some(crate::OwnedDailyObservation {
            scene: SceneId::SystemModal,
            stable: true,
            receipt: Some("recovery-ok".into()),
            ..Default::default()
        }),
        ..Default::default()
    })));
    let f = uma_core::Frame {
        frame_id: 99, width: 180, height: 320, captured_at_ms: 99,
        format: uma_core::PixelFormat::Rgba8, bytes: vec![0; 180 * 320 * 4].into(),
    };
    let mapper = uma_core::ViewportMapper::from_size(180, 320).unwrap();
    let hook = svc.settled_hook_with_hint();
    hook(
        &f,
        &mapper,
        crate::capture_loop::FrameStability { settled: true, animation_probe: false, chrome: None },
        Some((SceneId::SystemModal, None)),
        svc.handoff_generation(),
    );
    assert!(svc.snapshot().active_consumable.is_some());
    let req = PendingTxReview {
        tx_id: 1,
        action_key: key,
        instance_id: identity.instance_id,
        account_id: Some("owner".into()),
        outcome: PendingTxResolution::ConfirmedCompleted,
        evidence: "checked cn account".into(),
    };
    svc.resolve_pending_transaction(&req).unwrap();
    assert!(svc.snapshot().active_consumable.is_none());
    assert_eq!(svc.snapshot().daily_progress[0].consumed_count, 1);
    let cn_store = DailyStore::open(&dir, &crate::AccountKey::new(Cn, "owner"), 1).unwrap();
    let other_store = DailyStore::open(&dir, &crate::AccountKey::new(Cn, "other"), 1).unwrap();
    assert_eq!(cn_store.state().usage.rp_spent, 3);
    assert_eq!(other_store.state().usage.rp_spent, 0);
    drop(svc);
    fs::remove_dir_all(dir).unwrap();
}
