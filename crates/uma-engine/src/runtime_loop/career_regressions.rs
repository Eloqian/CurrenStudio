use super::*;

#[test]
fn an_advanced_alarm_count_cannot_spend_twice_on_one_prompt() {
    let tmp = ScratchDir::new();
    let mut cfg = AppConfig {
        ..Default::default()
    };
    cfg.parity.alarm_date_policy.enabled = true;
    cfg.races.max_alarms_per_run = 3;
    cfg.parity.alarm_date_policy.date_mode = uma_core::AlarmDateMode::Allowlist;
    cfg.parity.alarm_date_policy.allowlist_uaf_tournament = true;
    let svc = EngineService::new(cfg);
    let dev = Arc::new(CountingDevice::default());
    svc.attach_device(dev.clone(), &tmp.0.join("ledger.jsonl"))
        .unwrap();
    svc.set_input_lease(InputLease::Auto);
    svc.try_set_run_status(SessionRunStatus::Running).unwrap();
    svc.set_frame_observer(Some(Arc::new(|f, _, _, _| {
        let mut controls = ObservedControls {
            hud_turn: Some(uma_vision::VisionTurnObservation {
                turn: Some(72),
                ..Default::default()
            }),
            alarm_button: Some((10, 10)),
            ..Default::default()
        };
        controls.alarm.used_in_run = Some(u8::from(f.frame_id > 1));
        controls
    })));
    let bridge = svc.runtime_bridge();
    for id in 1..=3 {
        bridge.step_observation_with_hint(
            &frame(id),
            &mapper(),
            true,
            None,
            id * 100,
            Some((SceneId::AlarmPrompt, None)),
        );
        assert_eq!(
            dev.taps.load(Ordering::Relaxed),
            1,
            "{:?}",
            svc.snapshot().latest_flow_intent
        );
        assert_eq!(svc.snapshot().active_consumable.is_some(), id == 1);
    }
    assert!(
        matches!(svc.snapshot().latest_flow_intent, Some(ActionIntent::Wait { reason, .. })
        if reason == "await alarm replay transition")
    );
}

#[test]
fn skill_completion_is_scoped_to_source_and_current_skill_policy() {
    let svc = EngineService::new(AppConfig::default());
    let game = svc
        .commit_vision(crate::runtime_tests::proposal("skill"))
        .unwrap();
    let mut other = game.identity.clone();
    other.source_epoch.0 += 1;
    let mut cfg = svc.update_config(svc.config_snapshot()).unwrap();
    {
        let mut rt = svc.runtime.lock().unwrap();
        rt.router.mark_skills_finished(&game.identity, game.turn);
        assert!(rt.router.is_skills_finished(&game.identity, game.turn));
        assert!(!rt.router.is_skills_finished(&other, game.turn));
    }
    cfg.skill_prefs.must_buy_skill_ids.push(200052);
    svc.update_config(cfg).unwrap();
    assert!(!svc.runtime.lock().unwrap().router.is_skills_finished(&game.identity, game.turn));
}

#[test]
fn post_contact_training_error_still_updates_uaf_history_once() {
    use uma_core::{ConsumableKind, ScenarioKind::Uaf, SceneId::Training};
    {
        let scenario = Uaf;
        let tmp = ScratchDir::new();
        let cfg = AppConfig::default();
        let svc = EngineService::new(cfg.clone());
        let archive = tmp.0.join("uaf-frames");
        svc.record_uaf_session(&archive).unwrap();
        let dev = Arc::new(CountingDevice { fail_after_tap: Some(1), ..Default::default() });
        svc.attach_device(dev.clone(), &tmp.0.join("ledger.jsonl")).unwrap();
        svc.set_input_lease(InputLease::Auto);
        svc.try_set_run_status(SessionRunStatus::Running).unwrap();
        let mut p = crate::runtime_tests::proposal("train-err");
        p.scenario = scenario;
        p.turn = 12;
        p.scene = Training;
        let game = svc.commit_vision(p).unwrap();
        {
            let mut rt = svc.runtime.lock().unwrap();
            let seed = ObservedControls {
                hud_turn: Some(uma_vision::VisionTurnObservation { turn: Some(12), ..Default::default() }),
                ..Default::default()
            };
            rt.vision_tracker.observe_frame(
                &game.identity.instance_id,
                game.identity.source_epoch,
                &game.identity.run_id,
                scenario,
                Training,
                &seed);
        }
        let intent = ActionIntent::ConsumableTap {
            x: 50, y: 60,
            consumable: ConsumableKind::CommitTraining,
            action_key: "turn-12-action-0".into(),
            reason: "commit training".into(),
        };
        let screen = crate::runtime_tests::screen(Training);
        let dec = crate::FlowDecision {
            identity: game.identity.clone(),
            frame_id: screen.frame_id,
            intent: intent.clone(),
            stall: crate::StallReport {
                level: crate::StallLevel::Healthy,
                elapsed_ms: 0,
                scene: Training,
                reason: String::new(),
            },
        };
        let controls = ObservedControls::default();
        let flow = crate::FlowInput::default();
        let outcome = crate::runtime_loop::dispatch::FrameOutcome::simple(Some(dec), intent, None);
        let bridge = svc.runtime_bridge();
        bridge.finish_frame(
            crate::runtime_loop::dispatch::DispatchFrame {
                receipt: None,
                account: None,
                controls: &controls,
                raw_frame: &frame(1),
                game: Some(&game),
                screen,
                scene_subpage: None,
                daily_obs: None,
                flow_input: &flow,
                cfg: &cfg,
                run_st: SessionRunStatus::Running,
                now_ms: 100,
                started: std::time::Instant::now(),
            },
            outcome,
            false,
        );
        assert_eq!(dev.taps.load(Ordering::Relaxed), 1);
        assert!(svc.snapshot().active_consumable.is_some());
        {
            let rt = svc.runtime.lock().unwrap();
            assert!(rt.vision_tracker.uaf.history.pending_action.is_some());
        }
        // Reviewing the uncertain training as not applied must clear pending scenario history.
        svc.try_set_run_status(SessionRunStatus::paused("review")).unwrap();
        let tx = svc.snapshot().active_consumable.unwrap();
        svc.resolve_pending_transaction(&crate::executor::PendingTxReview {
            tx_id: tx.tx_id,
            action_key: tx.action_key,
            instance_id: game.identity.instance_id.clone(),
            account_id: None,
            outcome: crate::executor::PendingTxResolution::ConfirmedNotApplied,
            evidence: "training did not happen".into(),
        }).unwrap();
        let rt = svc.runtime.lock().unwrap();
        assert!(rt.vision_tracker.uaf.history.pending_action.is_none());
        drop(rt);
        drop(bridge);
        drop(svc);
        let lines = std::fs::read_to_string(archive.join("events.jsonl")).unwrap();
        if scenario == Uaf {
            let event: serde_json::Value = serde_json::from_str(lines.trim()).unwrap();
            assert_eq!(event["dispatch"], "possible_contact");
            assert_eq!(event["intent"]["action_key"], "turn-12-action-0");
            assert!(event["receipt"].is_null());
            assert!(event["advice"].is_null());
            assert!(archive.join(event["image"].as_str().unwrap()).is_file());
        } else {
            assert!(lines.is_empty());
        }
    }
}

#[test]
fn a_retry_waits_from_the_tap_and_not_from_the_picture_it_was_decided_on() {
    use uma_core::SceneId::UafConsultation;
    let tmp = ScratchDir::new();
    let cfg = AppConfig::default();
    let svc = EngineService::new(cfg.clone());
    let dev = Arc::new(CountingDevice::default());
    svc.attach_device(dev.clone(), &tmp.0.join("ledger.jsonl")).unwrap();
    svc.set_input_lease(InputLease::Auto);
    svc.try_set_run_status(SessionRunStatus::Running).unwrap();
    let mut p = crate::runtime_tests::proposal("slow-read");
    p.scenario = uma_core::ScenarioKind::Uaf;
    p.scene = UafConsultation;
    let game = svc.commit_vision(p).unwrap();
    let intent = ActionIntent::Tap { x: 518, y: 1183, reason: "open uaf consultation confirm".into() };
    let screen = crate::runtime_tests::screen(UafConsultation);
    let dec = crate::runtime_loop::observed_decision(&game, &screen, &intent, "test");
    svc.runtime_bridge().finish_frame(
        crate::runtime_loop::dispatch::DispatchFrame {
            receipt: None, account: None, controls: &ObservedControls::default(),
            raw_frame: &frame(1), game: Some(&game), screen, scene_subpage: None, daily_obs: None,
            flow_input: &crate::FlowInput::default(), cfg: &cfg, run_st: SessionRunStatus::Running,
            now_ms: 1_000,
            started: std::time::Instant::now() - std::time::Duration::from_millis(400),
        },
        crate::runtime_loop::dispatch::FrameOutcome::simple(Some(dec), intent, None),
        false,
    );
    assert_eq!(dev.taps.load(Ordering::Relaxed), 1);
    let rt = svc.runtime.lock().unwrap();
    let waiting = |now| rt.router.is_recent_nav_tap_with_frame(UafConsultation, None, 518, 1183, now, None);
    assert!(waiting(2_500));
    assert!(!waiting(10_000));
}
