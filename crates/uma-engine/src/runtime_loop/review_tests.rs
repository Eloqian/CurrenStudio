use super::*;
#[test]
fn reviewed_dispatch_survives_epoch_and_boot_without_another_contact() {
    use crate::executor::{PendingTxResolution as Resolution, PendingTxReview, ReviewError};
    use crate::runtime_tests::{proposal, screen};
    use uma_core::ConsumableKind;
    const CHILD: &str = "CURREN_TEST_PENDING_REVIEW";
    let dir = ScratchDir::new();
    let restart = std::env::var_os(CHILD);
    let path = restart
        .as_ref()
        .map(PathBuf::from)
        .unwrap_or_else(|| dir.0.join("tx.jsonl"));
    let device = Arc::new(CountingDevice::default());
    let svc = EngineService::new(AppConfig::default());
    svc.set_input_lease(InputLease::Auto);
    svc.attach_device(device.clone(), &path).unwrap();
    let origin = svc.commit_vision(proposal("run")).unwrap();
    let page = screen(SceneId::Training);
    let intent = ActionIntent::ConsumableTap {
        action_key: "turn-38-action-1".into(),
        consumable: ConsumableKind::CommitTraining,
        x: 1,
        y: 2,
        reason: "training".into(),
    };
    let decision =
        |game| crate::runtime_loop::dispatch::observed_decision(game, &page, &intent, "test");
    let mut review = PendingTxReview {
        tx_id: 1,
        action_key: "turn-38-action-1".into(),
        instance_id: origin.identity.instance_id.clone(),
        account_id: Some("owner".into()),
        outcome: Resolution::ConfirmedNotApplied,
        evidence: "  checked journal  ".into(),
    };
    if restart.is_some() {
        // Same instance, run and epoch as the previous process, but a new boot.
        let fresh = svc.commit_vision(proposal("run")).unwrap();
        assert!(
            svc.reconcile_action(&fresh.identity, 1, "automatic")
                .is_err()
        );
        assert!(svc.execute_decision(&decision(&fresh), &page).is_err());
        review.account_id = None;
        assert!(matches!(
            svc.resolve_pending_transaction(&review),
            Err(ReviewError::Conflict(_))
        ));
        review.account_id = Some("owner".into());
        svc.resolve_pending_transaction(&review).unwrap();
        assert!(svc.snapshot().active_consumable.is_none());
        assert_eq!(device.taps.load(Ordering::Relaxed), 0);
        return;
    }
    svc.runtime.lock().unwrap().account_id = Some("owner".into());
    svc.execute_decision(&decision(&origin), &page).unwrap();
    svc.disconnect_capture();
    let epoch = svc
        .committer
        .write()
        .unwrap()
        .reset_instance(origin.identity.instance_id.clone());
    let rebound = svc
        .commit_vision(StateProposal {
            source_epoch: epoch,
            ..proposal("run")
        })
        .unwrap();
    svc.attach_device(device.clone(), &path).unwrap();
    assert!(
        svc.reconcile_action(&rebound.identity, 1, "replayed")
            .is_err()
    );
    assert!(svc.execute_decision(&decision(&rebound), &page).is_err());
    // A pending training admits a career start. Only the next page settles it.
    svc.try_set_run_status(SessionRunStatus::Running).unwrap();
    assert!(svc.snapshot().active_consumable.is_some());
    svc.disconnect_capture();
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .arg("reviewed_dispatch_survives_epoch_and_boot_without_another_contact")
        .env(CHILD, &path)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
    svc.attach_device(device.clone(), &path).unwrap();
    assert!(svc.snapshot().active_consumable.is_none());
    svc.disconnect_capture();
    assert!(
        fs::read_to_string(&path)
            .unwrap()
            .contains("operator:confirmed_not_applied:checked journal")
    );
    assert_eq!(device.taps.load(Ordering::Relaxed), 1);
}

#[test]
fn consultation_review_matches_the_dispatched_key_and_discards_the_followup() {
    use uma_core::{ConsumableKind, UafConsultationKind, UafSportColor::*};
    for completed in [true, false] {
        let svc = EngineService::new(Default::default());
        let mut rt = svc.runtime.lock().unwrap();
        assert!(rt.router.uaf.plan_consultation(
            "run", 20, UafConsultationKind::AllToBlue, 2, [Red, Yellow, Blue, Red, Blue], 0,
        ));
        let key = rt.router.uaf.active.as_ref().unwrap().action_key.clone();
        let kind = ConsumableKind::UseScenarioItem;
        rt.router.note_spend_dispatched(kind, &key);
        let mut tx = crate::ConsumableTx {
            tx_id: 1, kind, action_key: "uaf-consult-other".into(),
            commit_seq: uma_core::CommitSeq(1), state: crate::TxState::Dispatched, receipt_note: None,
        };
        rt.on_transaction_reviewed(&tx, completed);
        assert!(rt.router.uaf.active.as_ref().unwrap().dispatched);
        tx.action_key = key;
        rt.on_transaction_reviewed(&tx, completed);
        assert!(!rt.router.uaf.has_pending());
    }
}
