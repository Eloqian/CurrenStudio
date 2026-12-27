use super::*;
#[tokio::test]
async fn daily_start_returns_conflict_while_consumable_receipt_is_pending() {
    for applied in [true, false] {
        review_daily(applied).await;
    }
}

async fn review_daily(applied: bool) {
    struct MockTap;
    impl DevicePort for MockTap {
        fn tap_device_px(&self, _: i32, _: i32) -> Result<(), DeviceError> {
            Ok(())
        }
        fn swipe_device_px(
            &self,
            _: i32,
            _: i32,
            _: i32,
            _: i32,
            _: u32,
        ) -> Result<(), DeviceError> {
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

    let api = Api::new();
    let rgba: Vec<u8> = (0..40 * 40 * 4).map(|i| (i % 251) as u8).collect();
    let frame = Frame {
        frame_id: 1,
        width: 40,
        height: 40,
        format: PixelFormat::Rgba8,
        captured_at_ms: 1,
        bytes: Arc::from(rgba),
    };
    let mapper = ViewportMapper::from_size(40, 40).unwrap();
    let region = uma_engine::AnchoredRegion {
        corners: [0.05, 0.05, 0.95, 0.95],
        zone: uma_core::AnchorZone::Scale,
    };
    api.engine
        .register_vision_reference(SceneId::StaminaRecovery, region, &frame, &mapper)
        .unwrap();
    api.engine
        .update_config(AppConfig {
            ..Default::default()
        })
        .unwrap();
    api.engine
        .attach_device(Arc::new(MockTap), &api.dir.join("ledger.jsonl"))
        .unwrap();
    use uma_engine::{
        ArenaEvidence, ObservedControls, OwnedDailyObservation, RpQuote,
        daily_flow::DailyChoice,
    };
    let daily_cfg = DailyTaskConfig {
        team_trials: true,
        team_trials_rp_budget: 1,
        rp_recovery: RpRecoveryPolicy::DrinkOnly,
        ..Default::default()
    };
    api.post(
        "/api/control/daily",
        json!({"action":"start","config":daily_cfg}),
    )
    .await;
    api.engine.set_frame_observer(Some(Arc::new(|f, _, _, _| {
        let quote = RpQuote {
            item: 1, quantity: 1,
            balance: 1,
            restored: 1,
        };
        let cue = if f.frame_id == 1 {
            ArenaEvidence::Select {
                quote,
                frame_id: f.frame_id,
            }
        } else {
            ArenaEvidence::Confirm {
                quote,
                frame_id: f.frame_id,
            }
        };
        let mut c = ObservedControls {
            daily: Some(OwnedDailyObservation {
                scene: SceneId::StaminaRecovery,
                stable: true,
                rp_remaining: Some(0),
                ..Default::default()
            }),
            daily_choices: Some(vec![(DailyChoice::Arena(cue), (10, 20))]),
            ..Default::default()
        };
        c.parity.account_id = Some("daily".into());
        c
    })));
    for frame_id in 1..=2 {
        let observed = Frame {
            frame_id,
            captured_at_ms: frame_id,
            ..frame.clone()
        };
        api.engine
            .step_observed_frame(&observed, &mapper, true, frame_id * 1000);
        assert_eq!(
            api.engine.snapshot().active_consumable.is_some(),
            frame_id == 2
        );
    }
    for path in ["/api/control/daily", "/api/control/daily/reset"] {
        let refused = api.request("control", "POST", path, json!({"action":"start"}), StatusCode::CONFLICT).await;
        assert_eq!(refused["code"], "consumable_receipt_pending");
    }
    let path = "/api/control/transactions/resolve";
    let snap = api.engine.snapshot();
    let tx = snap.active_consumable.unwrap();
    let mut request = json!({
        "tx_id":tx.tx_id,"action_key":tx.action_key,
        "instance_id":snap.game.unwrap().identity.instance_id, "account_id":"daily",
        "outcome":if applied {"confirmed_completed"} else {"confirmed_not_applied"},
        "evidence":"receipt checked"
    });
    api.request(
        "reader",
        "POST",
        path,
        request.clone(),
        StatusCode::UNAUTHORIZED,
    )
    .await;
    api.request(
        "control",
        "POST",
        path,
        request.clone(),
        StatusCode::CONFLICT,
    )
    .await;
    api.engine
        .set_run_status(uma_engine::SessionRunStatus::Idle);
    let before = api.engine.handoff_generation();
    for (field, value) in [
        ("tx_id", json!(tx.tx_id + 1)),
        ("action_key", json!("different")),
        ("account_id", Value::Null),
        ("account_id", json!("other")),
        ("instance_id", json!("other")),
    ] {
        let mut rejected = request.clone();
        rejected[field] = value;
        assert_eq!(api.request("control", "POST", path, rejected, StatusCode::CONFLICT)
            .await["code"], "transaction_conflict");
    }
    request["evidence"] = json!("  ");
    api.request(
        "control",
        "POST",
        path,
        request.clone(),
        StatusCode::BAD_REQUEST,
    )
    .await;
    assert_eq!(api.engine.handoff_generation(), before);
    request["evidence"] = json!("checked result");
    api.post(path, request.clone()).await;
    let snap = api.engine.snapshot();
    assert!(snap.active_consumable.is_none());
    assert_eq!(
        snap.daily_progress
            .iter()
            .map(|row| row.consumed_count)
            .sum::<u32>(),
        u32::from(applied)
    );
    assert!(api.engine.handoff_generation() > before);
    api.request("control", "POST", path, request, StatusCode::CONFLICT)
        .await;
    api.engine.disconnect_capture();
}
