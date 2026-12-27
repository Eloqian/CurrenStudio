use super::*;
use uma_vision::VisionTurnObservation;

pub(super) fn session(cfg: AppConfig, dir: &ScratchDir) -> (EngineService, Arc<CountingDevice>) {
    let svc = EngineService::new(cfg);
    let dev = Arc::new(CountingDevice::default());
    svc.attach_device(dev.clone(), &dir.0.join("ledger.jsonl"))
        .unwrap();
    svc.set_input_lease(InputLease::Auto);
    svc.set_run_status(SessionRunStatus::Running);
    (svc, dev)
}

#[test]
fn takeover_pauses_without_relogin_on_any_scene_or_button_state() {
    for (scene, button) in [
        (SceneId::ConnectionError, Some((10, 10))),
        (SceneId::DownloadPrompt, None),
        (SceneId::Home, Some((10, 10))),
        (SceneId::Unknown, None),
    ] {
        let tmp = ScratchDir::new();
        let mut cfg = AppConfig::default();
        cfg.ops.network_retry_delay_secs = 1;
        let (svc, dev) = session(cfg, &tmp);
        let tag = (scene == SceneId::DownloadPrompt)
            .then_some(crate::runtime_parity::state::AUTH_HOLD_SUBPAGE);
        svc.set_frame_observer(Some(Arc::new(move |_, _, _, _| ObservedControls {
            account_takeover_detected: tag.is_none(),
            continue_button: button,
            ..Default::default()
        })));
        let hook = svc.settled_hook_with_hint();
        for id in [1, 20] {
            hook(
                &frame(id),
                &mapper(),
                SETTLED,
                Some((scene, tag)),
                svc.handoff_generation(),
            );
            assert!(
                matches!(svc.snapshot().run_status, SessionRunStatus::Paused { reason, .. }
                if reason == "AccountTakeoverPaused")
            );
        }
        assert_eq!(dev.taps.load(Ordering::Relaxed), 0);
    }
}

#[test]
fn alarm_receipt_counts_once_cancel_marks_decline_and_handoff_revokes_counts() {
    let tmp = ScratchDir::new();
    let mut cfg = AppConfig::default();
    cfg.parity.alarm_date_policy.enabled = true;
    cfg.races.max_alarms_per_run = 3;
    let (svc, dev) = session(cfg, &tmp);
    svc.set_frame_observer(Some(Arc::new(|f, _, _, _| {
        let mut controls = ObservedControls {
            hud_turn: Some(VisionTurnObservation {
                turn: Some(24),
                ..Default::default()
            }),
            ..Default::default()
        };
        controls.alarm.used_in_run = Some(if f.frame_id == 1 { 1 } else { 2 });
        if f.frame_id == 1 {
            controls.alarm_button = Some((15, 12));
        } else if f.frame_id == 3 {
            controls.alarm.purchase_prompt = true;
            controls.alarm.cancel_button = Some((4, 12));
        }
        controls
    })));
    let hook = svc.settled_hook_with_hint();
    for id in 1..=3 {
        hook(
            &frame(id),
            &mapper(),
            SETTLED,
            Some((SceneId::AlarmPrompt, None)),
            svc.handoff_generation(),
        );
        let snap = svc.snapshot();
        assert_eq!(
            snap.active_consumable
                .as_ref()
                .map(|tx| tx.action_key.as_str()),
            (id == 1).then_some("alarm-24-1"),
            "{:?}",
            snap.latest_flow_intent
        );
    }
    assert_eq!(dev.taps.load(Ordering::Relaxed), 2);
    let mut rt = svc.runtime.lock().unwrap();
    assert_eq!(rt.vision_tracker.verified_alarms_used_in_run(), Some(2));
    // Nobody saw this race being registered.
    assert_eq!(rt.vision_tracker.verified_alarms_used_for_turn(24), None);
    assert_eq!(rt.vision_tracker.alarms_used_for_turn(24), 1);
    assert!(rt.vision_tracker.is_alarm_declined(24));
    rt.invalidate_selections();
    assert_eq!(rt.vision_tracker.verified_alarms_used_in_run(), None);
    assert_eq!(rt.vision_tracker.verified_alarms_used_for_turn(24), None);
    assert!(!rt.vision_tracker.is_alarm_declined(24));
}

/// 23 December, 23:04 to 23:32: the session stopped on an outing list it had opened itself.
#[test]
fn an_outing_list_nobody_chose_is_closed_and_waited_for_while_its_button_is_unread() {
    let tmp = ScratchDir::new();
    let (svc, dev) = session(AppConfig::default(), &tmp);
    let show = |n: u64, cancel| {
        svc.set_frame_observer(Some(Arc::new(move |_, _, _, _| ObservedControls {
            continue_button: Some((6, 7)),
            outing: uma_vision::ObservedOutingModal {
                buttons: vec![(0, (6, 7))], trainee_tap: Some((6, 7)), cancel, ..Default::default()
            },
            ..Default::default()
        })));
        let hint = Some((SceneId::Outing, None));
        svc.runtime_bridge().step_observation_with_hint(&frame(n), &mapper(), true, None, n * 1000, hint);
        svc.snapshot().latest_flow_intent.unwrap()
    };
    for n in 1..8 {
        assert!(matches!(show(n, None), uma_core::ActionIntent::Wait { .. }));
    }
    assert_eq!(svc.snapshot().run_status, SessionRunStatus::Running);
    assert_eq!(dev.taps.load(Ordering::Relaxed), 0);
    assert!(matches!(show(8, Some((3, 4))), uma_core::ActionIntent::Tap { x: 3, y: 4, .. }));
}

#[test]
fn pre_race_visit_survives_shop_and_restores_the_mandatory_race() {
    let tmp = ScratchDir::new();
    let mut cfg = AppConfig::default();
    cfg.skill_prefs.pre_race_min_sp = Some(100);
    cfg.skill_prefs.buy_timing = uma_core::SkillBuyTiming::BeforeRaces;
    cfg.skill_prefs.buy_rule = uma_core::SkillBuyRule::BestValue;
    let (svc, _) = session(cfg, &tmp);
    svc.set_frame_observer(Some(Arc::new(|f, _, _, _| ObservedControls {
        hud_turn: Some(VisionTurnObservation {
            turn: Some(30),
            skill_pt: Some(150),
            ..Default::default()
        }),
        skill_open: Some((4, 4)),
        goal_race: f.frame_id == 1,
        turn_options: vec![crate::flow::TurnOption {
            train: 9,
            target: (12, 12),
            visual_score: None,
            consumes: None,
        }],
        ..Default::default()
    })));
    for id in 1..=3 {
        let scene = if id == 2 {
            SceneId::SkillPurchase
        } else {
            SceneId::CultivationLobby
        };
        svc.runtime_bridge().step_observation_with_hint(
            &frame(id),
            &mapper(),
            true,
            None,
            id,
            Some((scene, None)),
        );
        let intent = svc.snapshot().latest_flow_intent;
        if id != 2 {
            let expected = if id == 1 { 4 } else { 12 };
            assert!(
                matches!(intent, Some(ActionIntent::Tap { x, .. }) if x == expected),
                "{id}: {intent:?}"
            );
        }
    }
}

#[test]
fn non_sweep_scenes_reset_stale_sweeper_deadline() {
    let tmp = ScratchDir::new();
    let (svc, _) = session(AppConfig::default(), &tmp);
    svc.set_frame_observer(Some(Arc::new(|f, _, _, _| ObservedControls {
        hud_turn: Some(VisionTurnObservation { turn: Some(36), vital_pct: Some(70.0), ..Default::default() }),
        illness: Some(false),
        training_entry: Some((10, 20)),
        continue_button: (f.frame_id == 2).then_some((30, 40)),
        ..Default::default()
    })));
    let b = svc.runtime_bridge();
    b.step_observation_with_hint(&frame(1), &mapper(), true, None, 1_000, Some((SceneId::CultivationLobby, None)));
    b.step_observation_with_hint(&frame(2), &mapper(), true, None, 12_000, Some((SceneId::RaceResult, None)));
    b.step_observation_with_hint(&frame(3), &mapper(), true, None, 20_000, Some((SceneId::CultivationLobby, None)));
    assert_eq!(svc.snapshot().run_status, SessionRunStatus::Running);
    assert!(matches!(svc.snapshot().latest_flow_intent, Some(ActionIntent::Tap { x: 10, y: 20, .. })));
}

#[test]
fn safe_close_waits_for_evolution_receipt_only() {
    for scenario in [ScenarioKind::Uaf] {
        for key in ["evolve-200652,201902", "skill-200652-160"] {
            let tmp = ScratchDir::new();
            let (svc, dev) = session(AppConfig::default(), &tmp);
            let mut proposal = uaf_proposal("close");
            proposal.scenario = scenario;
            proposal.scene = SceneId::SkillEvolution;
            let game = svc.commit_vision(proposal).unwrap();
            let screen = crate::runtime_tests::screen(SceneId::SkillEvolution);
            let spend = crate::scenarios::spend((10, 20), uma_core::ConsumableKind::PurchaseSkill, key.into());
            let authority = svc.committer.read().unwrap();
            svc.executor.lock().unwrap().as_mut().unwrap()
                .execute(&authority, &game.identity, &screen, &spend).unwrap();
            drop(authority);
            svc.set_frame_observer(Some(Arc::new(|_, _, _, _| ObservedControls {
                dismiss_notice: Some((10, 15)),
                ..Default::default()
            })));
            let hook = svc.settled_hook_with_hint();
            let safe_close = Some((SceneId::SystemModal, Some(0xF100 + 20)));
            for id in 1..=2 {
                hook(&frame(screen.frame_id + id), &mapper(), SETTLED, safe_close, svc.handoff_generation());
                let snap = svc.snapshot();
                assert_eq!(snap.active_consumable.unwrap().action_key, key);
                if key.starts_with("evolve-") {
                    assert!(matches!(snap.latest_flow_intent, Some(ActionIntent::Wait { reason, .. })
                        if reason == "await evolution receipt reconciliation"));
                    assert_eq!(dev.taps.load(Ordering::Relaxed), 1);
                } else if id == 1 {
                    assert!(matches!(snap.latest_flow_intent, Some(ActionIntent::Tap { .. })));
                }
            }
        }
    }
}

#[test]
fn close_app_policy_without_a_verified_target_pauses_at_a_committed_boundary() {
    let tmp = ScratchDir::new();
    let mut cfg = AppConfig::default();
    cfg.policy.max_runs = 1;
    cfg.ops.post_run.action = uma_core::TerminalAction::CloseApp;
    let (svc, dev) = session(cfg, &tmp);
    svc.set_frame_observer(Some(Arc::new(|_, _, _, _| ObservedControls {
        continue_button: Some((10, 10)),
        ..Default::default()
    })));
    let bridge = svc.runtime_bridge();
    bridge.step_observation_with_hint(
        &frame(1),
        &mapper(),
        true,
        None,
        100,
        Some((SceneId::RaceResult, Some(0xF001))),
    );
    bridge.step_observation_with_hint(
        &frame(2),
        &mapper(),
        true,
        None,
        200,
        Some((SceneId::Home, None)),
    );
    let snap = svc.snapshot();
    assert!(
        matches!(&snap.run_status,SessionRunStatus::Paused { reason, .. } if reason.contains("CloseUnauthorized")),
        "{:?}",
        snap.latest_flow_intent
    );
    assert_eq!(dev.taps.load(Ordering::Relaxed), 1);
}

#[test]
fn tasks_that_could_not_be_done_hold_up_only_a_career() {
    // The shoes have no kind chosen, and only the daily races have a calibrated page.
    let shoes = uma_core::DailyTaskConfig { club_shoes: true, ..Default::default() };
    let both = uma_core::DailyTaskConfig { team_trials: true, daily_races: true, ..Default::default() };
    for (daily, reason) in [(shoes, "daily suite unavailable"), (both, "daily suite partially complete")] {
        for career in [false, true] {
            let tmp = ScratchDir::new();
            let (svc, _) = session(AppConfig::default(), &tmp);
            svc.set_run_status(SessionRunStatus::Idle);
            svc.runtime.lock().unwrap().daily_layouts = Some(vec![crate::DailyTaskKind::DailyRaces]);
            if career {
                svc.start_daily_then_career(Some(daily.clone())).unwrap();
            } else {
                svc.start_daily_suite(Some(daily.clone())).unwrap();
            }
            svc.runtime.lock().unwrap().daily.as_mut().unwrap().decide(&crate::DailyObservation {
                scene: SceneId::DailyRace, stable: true, tickets_remaining: Some(0), ..Default::default()
            });
            svc.set_frame_observer(Some(Arc::new(|_, _, _, _| Default::default())));
            svc.runtime_bridge().step_observation_with_hint(
                &frame(1), &mapper(), true, None, 100, Some((SceneId::Home, None)),
            );
            let state = serde_json::to_value(svc.snapshot().run_status).unwrap();
            if career {
                assert_eq!((&state["reason_code"], &state["detail"]), (&"daily_incomplete".into(), &reason.into()));
            } else {
                assert_eq!(state["state"], "complete", "{state}");
            }
        }
    }
}
