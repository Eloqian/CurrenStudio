use super::*;

#[test]
fn live_frame_captured_before_auto_cannot_enter_observation_even_with_new_id() {
    let svc = EngineService::new(AppConfig::default());
    svc.capture_state.write().unwrap().connected = true;
    svc.set_input_lease(InputLease::Auto);
    let old_generation = svc.handoff_generation();
    let mut old = frame(42);
    svc.set_input_lease(InputLease::HudReadOnly);
    svc.set_input_lease(InputLease::Auto);
    old.captured_at_ms = crate::runtime_loop::unix_now_ms() + 60_000;
    svc.set_frame_observer(Some(Arc::new(|_, _, _, _| {
        panic!("stale frame entered observer")
    })));
    let hook = svc.settled_hook_with_hint();
    let hint = Some((SceneId::Training, None));
    hook(&old, &mapper(), SETTLED, hint, old_generation);
    svc.step_observed_frame(&old, &mapper(), true, 100);
    assert!(svc.snapshot().game.is_none());

    // A new frame remains valid after wall clock rollback. A duplicate with a later timestamp does not.
    let seen = Arc::new(AtomicUsize::new(0));
    let count = seen.clone();
    svc.set_frame_observer(Some(Arc::new(move |_, _, _, _| {
        count.fetch_add(1, Ordering::Relaxed);
        ObservedControls::default()
    })));
    let generation = svc.handoff_generation();
    hook(&frame(43), &mapper(), SETTLED, hint, generation);
    let mut new = frame(44);
    new.captured_at_ms = 1;
    hook(&new, &mapper(), SETTLED, hint, generation);
    new.captured_at_ms = old.captured_at_ms + 1;
    hook(&new, &mapper(), SETTLED, hint, generation);
    assert_eq!(seen.load(Ordering::Relaxed), 2);
}

#[test]
fn daily_and_standalone_starts_revoke_previous_captures() {
    let svc = EngineService::new(AppConfig::default());
    let game = svc.commit_vision(uaf_proposal("paused-career")).unwrap();
    svc.runtime
        .lock()
        .unwrap()
        .note_return_home(&game.identity, 1);
    let idle = svc.handoff_generation();
    svc.start_daily_suite(None).unwrap();
    assert!(svc.handoff_generation() > idle);
    svc.runtime_bridge().step_observation_with_hint(
        &frame(2),
        &mapper(),
        true,
        Some((&crate::FlowInput::default(), None)),
        200,
        Some((SceneId::Home, None)),
    );
    assert_eq!(summary_diag_count(&svc), 0);
    svc.stop_daily_suite();
    assert!(svc.runtime.lock().unwrap().parity.pending_return.is_none());
    let idle = svc.handoff_generation();
    svc.control_tool("story").unwrap();
    assert!(svc.handoff_generation() > idle);
}

#[test]
fn missing_touch_exports_reconcile_without_a_daily_spend() {
    let tmp = ScratchDir::new();
    let mut cfg = AppConfig::default();
    cfg.parity.daily.limited_shop_max_total_spend = Some(30);
    let svc = EngineService::new(cfg);
    let dev = Arc::new(CountingDevice {
        missing_touch_exports: true,
        ..Default::default()
    });
    let journal = tmp.0.join("ledger.jsonl");
    svc.set_config_path(tmp.0.join("config.json"));
    svc.attach_device(dev.clone(), &journal).unwrap();
    svc.commit_vision(uaf_proposal("shop")).unwrap();
    svc.set_input_lease(InputLease::Auto);
    svc.start_daily_suite(Some(uma_core::DailyTaskConfig {
        team_trials: false,
        daily_races: false,
        legend_race: false,
        club_shoes: false,
        claim_presents: false, claim_missions: false,
        limited_shop: true,
        shop_whitelist: vec!["clock".into()],
        ..Default::default()
    }))
    .unwrap();
    svc.set_frame_observer(Some(Arc::new(|_, _, _, _| ObservedControls {
        daily: Some(crate::OwnedDailyObservation {
            scene: SceneId::LimitedShop,
            stable: true,
            shop_offers: vec![crate::ShopOffer {
                item_name: "Clock".into(),
                price: 30,
                purchased: false,
                target: (4, 3),
            }],
            ..Default::default()
        }),
        daily_choices: Some(crate::daily_flow::tests::shop_quotes(30, (4, 3)).to_vec()),
        parity: ParityFrameControls { account_id: Some("daily".into()), ..Default::default() },
        ..Default::default()
    })));
    svc.runtime_bridge().step_observation_with_hint(
        &frame(1), &mapper(), true, None, 100, Some((SceneId::LimitedShop, None)),
    );
    assert_eq!(dev.taps.load(Ordering::Relaxed), 0);
    let exec = svc.executor.lock().unwrap();
    let ledger = exec.as_ref().unwrap().ledger();
    assert!(ledger.active().is_none());
    let [tx] = ledger.history() else {
        panic!("expected one resolved shop intent")
    };
    assert_eq!(tx.state, crate::TxState::Reconciled);
    assert!(
        tx.receipt_note
            .as_ref()
            .unwrap()
            .contains("missing touch exports")
    );
    drop(exec);
    let progress = &svc.snapshot().daily_progress[0];
    assert_eq!((progress.attempts, progress.consumed_count), (0, 0));
    drop(svc); // Release the exclusive journal lock before inspecting the persisted transitions.
    assert_eq!(fs::read_to_string(journal).unwrap().lines().count(), 2);
}

#[test]
fn provisional_turn_rewind_withholds_stale_turn_action_and_reconciliation() {
    let tmp = ScratchDir::new();
    let svc = EngineService::new(AppConfig::default());
    let dev = Arc::new(CountingDevice::default());
    svc.attach_device(dev.clone(), &tmp.0.join("c18.jsonl")).unwrap();
    svc.set_input_lease(InputLease::Auto);
    svc.set_run_status(SessionRunStatus::Running);
    let race = |x| crate::flow::TurnOption { train: 9, target: (x, 200), visual_score: None, consumes: None };
    let observe = |id: u64, turn: u16, x: i32| {
        let ctrl = ObservedControls {
            hud_turn: Some(uma_vision::VisionTurnObservation { turn: Some(turn), ..Default::default() }),
            turn_options: vec![race(x)],
            ..Default::default()
        };
        svc.set_frame_observer(Some(Arc::new(move |_, _, _, _| ctrl.clone())));
        svc.settled_hook_with_hint()(&frame(id), &mapper(), SETTLED, Some((SceneId::CultivationLobby, None)), svc.handoff_generation());
    };
    observe(1, 24, 100);
    // The goal race of turn 25 is announced while its button is still unread.
    let t25 = ObservedControls {
        goal_race: true,
        hud_turn: Some(uma_vision::VisionTurnObservation { turn: Some(25), ..Default::default() }),
        ..Default::default()
    };
    svc.set_frame_observer(Some(Arc::new(move |_, _, _, _| t25.clone())));
    svc.settled_hook_with_hint()(&frame(2), &mapper(), SETTLED, Some((SceneId::CultivationLobby, None)), svc.handoff_generation());
    assert_eq!(svc.snapshot().game.unwrap().turn, 25);
    assert_eq!(dev.taps.load(Ordering::Relaxed), 0);
    // Single lower turn (25 -> 2) is provisional: MUST NOT execute turn-25 race against turn-2 controls!
    observe(3, 2, 120);
    assert!(svc.runtime.lock().unwrap().vision_tracker.is_pending_rewind());
    assert_eq!(svc.snapshot().game.unwrap().turn, 25);
    assert_eq!(dev.taps.load(Ordering::Relaxed), 0);
    // Second consecutive turn-2 frame confirms the rewind; the race of turn 25 still does not fire.
    observe(4, 2, 120);
    assert!(!svc.runtime.lock().unwrap().vision_tracker.is_pending_rewind());
    assert_eq!(svc.snapshot().game.unwrap().turn, 2);
    assert_eq!(dev.taps.load(Ordering::Relaxed), 0);
}

#[test]
fn an_unresolved_career_page_restarts_a_connected_game_instead_of_pausing() {
    use crate::runtime_loop::recovery::RecoveryDevice;
    for allowed in [true, false] {
        let tmp = ScratchDir::new();
        let mut cfg = AppConfig::default();
        assert!(cfg.ops.auto_relaunch_game);
        cfg.ops.auto_relaunch_game = allowed;
        let svc = EngineService::new(cfg);
        let dev = Arc::new(RecoveryDevice::default());
        svc.attach_device(dev.clone(), &tmp.0.join("ledger.jsonl")).unwrap();
        svc.set_input_lease(InputLease::Auto);
        svc.set_run_status(SessionRunStatus::Running);
        svc.runtime.lock().unwrap().recovery.bind_app("org.example.game", 0);
        svc.set_frame_observer(Some(Arc::new(|_, _, _, _| ObservedControls::default())));
        for n in [0, 30, 61] {
            assert_eq!(svc.snapshot().run_status, SessionRunStatus::Running);
            assert_eq!(dev.launches.load(Ordering::Relaxed), 0);
            svc.runtime_bridge().step_observation_with_hint(
                &frame(1 + n), &mapper(), true, None, 1_000 + n * 1_000, Some((SceneId::SystemModal, None)),
            );
        }
        let snap = svc.snapshot();
        assert_eq!(dev.launches.load(Ordering::Relaxed), usize::from(allowed), "{:?}", snap.latest_flow_intent);
        if allowed {
            assert_eq!(snap.run_status, SessionRunStatus::Running);
        } else {
            assert_eq!(snap.run_status, SessionRunStatus::paused("critical_stall_requires_restart_or_pause"));
        }
        assert_eq!(dev.taps.load(Ordering::Relaxed), 0);
    }
}


#[test]
fn one_cause_restarts_the_game_once_in_a_turn() {
    use crate::runtime_loop::recovery::RecoveryDevice;
    let tmp = ScratchDir::new();
    let svc = EngineService::new(AppConfig::default());
    let dev = Arc::new(RecoveryDevice::default());
    svc.attach_device(dev.clone(), &tmp.0.join("ledger.jsonl")).unwrap();
    svc.set_input_lease(InputLease::Auto);
    svc.set_run_status(SessionRunStatus::Running);
    svc.runtime.lock().unwrap().recovery.bind_app("org.example.game", 0);
    svc.set_frame_observer(Some(Arc::new(|_, _, _, _| ObservedControls::default())));
    let look = |n: u64, scene| svc.runtime_bridge().step_observation_with_hint(
        &frame(n), &mapper(), true, None, n * 1_000, Some((scene, None)),
    );
    [1, 30, 62].into_iter().for_each(|n| look(n, SceneId::SystemModal));
    assert_eq!(dev.launches.load(Ordering::Relaxed), 1);
    assert_eq!(svc.snapshot().run_status, SessionRunStatus::Running);
    // The restart leads back to the same dialog.
    look(63, SceneId::Home);
    [64, 90, 125].into_iter().for_each(|n| look(n, SceneId::SystemModal));
    assert_eq!(svc.snapshot().run_status, SessionRunStatus::Running, "the game may still be starting");
    svc.runtime.lock().unwrap().recovery.end_cooldown();
    [126, 150].into_iter().for_each(|n| look(n, SceneId::SystemModal));
    assert_eq!(dev.launches.load(Ordering::Relaxed), 1);
    assert_eq!(svc.snapshot().run_status, SessionRunStatus::paused("critical_stall_requires_restart_or_pause"));
}
