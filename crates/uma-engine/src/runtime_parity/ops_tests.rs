use super::{daily_persistence::*, *};
use crate::daily_flow::tests::shop_quotes;
use crate::{AccountKey, DailyObservation, SessionRunStatus, ShopOffer};
use uma_core::{DailyTaskConfig, SceneId, ServerRegion};

fn suite() -> EngineService {
    let mut cfg = AppConfig {
        daily: DailyTaskConfig {
            team_trials: false,
            daily_races: false,
            legend_race: false,
            club_shoes: false,
            limited_shop: true,
            shop_whitelist: vec!["bundle".into()],
            club_donate_shoe_types: vec![1],
            ..Default::default()
        },
        ..Default::default()
    };
    cfg.parity.daily.limited_shop_max_total_spend = Some(17);
    let svc = EngineService::new(cfg);
    svc.start_daily_suite(None).unwrap();
    svc
}

fn purchase(runner: &mut DailyRunner) {
    let intent = runner.decide_with_parity(
        &DailyObservation {
            stable: true,
            scene: SceneId::LimitedShop,
            shop_offers: &[ShopOffer {
                item_name: "bundle".into(),
                price: 17,
                purchased: false,
                target: (1, 2),
            }],
            ..Default::default()
        },
        &crate::daily_flow::DailyControls {
            choices: Some(&shop_quotes(17, (1, 2))),
            ..Default::default()
        },
        &Default::default(),
    );
    assert!(matches!(
        intent,
        uma_core::ActionIntent::ConsumableTap { .. }
    ));
    runner.note_dispatched(&intent);
}

#[test]
fn one_mode() {
    let svc = suite();
    let generation = svc.handoff_generation();
    {
        let mut rt = svc.runtime.lock().unwrap();
        let runner = rt.daily.as_mut().unwrap();
        purchase(runner);
        runner.mark_consumable_reconciled();
    }
    svc.start_daily_suite(None).unwrap();
    assert_eq!(generation, svc.handoff_generation());
    assert_eq!(
        svc.runtime
            .lock()
            .unwrap()
            .daily
            .as_ref()
            .unwrap()
            .parity_state()
            .shop_spent(),
        17
    );
    assert!(
        svc.start_daily_suite(Some(DailyTaskConfig::default()))
            .is_err()
    );
    assert!(svc.control_tool("club_audit").is_err());
    svc.stop_daily_suite();
    assert!(!svc.snapshot().daily_active);
    assert!(!svc.snapshot().daily_progress.is_empty());
    svc.control_tool("club_audit").unwrap();
    assert!(svc.start_daily_suite(None).is_err());
    assert_eq!(
        svc.snapshot().active_tool.as_deref(),
        Some("club_audit")
    );
    svc.control_tool("stop").unwrap();
    svc.try_set_run_status(SessionRunStatus::Running).unwrap();
    assert!(svc.start_daily_suite(None).is_err());
    svc.try_set_run_status(SessionRunStatus::paused("manual"))
    .unwrap();
    assert!(svc.start_daily_suite(None).is_err());
}

#[test]
fn terminal_detach() {
    use SessionRunStatus::*;
    for status in [
        Idle,
        Complete,
        Paused {
            reason: "operator".into(),
            missing: Vec::new(),
        },
    ] {
        let svc = suite();
        assert!(svc.snapshot().daily_active);
        svc.try_set_run_status(status.clone()).unwrap();
        assert_eq!(svc.snapshot().daily_active, matches!(status, Paused { .. }));
        svc.runtime.lock().unwrap().detach_terminal_daily(&status);
        svc.try_set_run_status(Running).unwrap();
        assert_eq!(
            svc.runtime.lock().unwrap().daily.is_some(),
            matches!(status, Paused { .. })
        );
        let snapshot = svc.snapshot();
        assert_eq!(snapshot.daily_active, matches!(status, Paused { .. }));
        assert!(!snapshot.daily_progress.is_empty());
    }
}

#[test]
fn revoke_policy() {
    let svc = suite();
    let old = svc.config_snapshot();
    let mut rt = svc.runtime.lock().unwrap();
    let mut status = SessionRunStatus::Running;
    purchase(rt.daily.as_mut().unwrap());
    rt.pause_edited_daily(&old, &old, &mut status);
    assert_eq!(status, SessionRunStatus::Running);
    let mut next = old.clone();
    next.daily.daily_race_kind = uma_core::DailyRaceKind::Sp;
    next.daily.club_donate_shoe_types.clear();
    rt.pause_edited_daily(&old, &next, &mut status);
    assert!(
        matches!(&status, SessionRunStatus::Paused { reason, .. } if reason == DAILY_POLICY_CHANGED)
    );
    let runner = rt.daily.as_mut().unwrap();
    runner.mark_consumable_reconciled();
    runner.mark_consumable_reconciled();
    let usage = DailyUsage::capture(runner);
    assert_eq!(usage.shop_spent, 17);
    assert_eq!(usage.progress[0].consumed_count, 1);
    next = old.clone();
    next.parity.daily.limited_shop_max_total_spend = Some(1);
    status = SessionRunStatus::Running;
    rt.pause_edited_daily(&old, &next, &mut status);
    assert!(matches!(status, SessionRunStatus::Paused { .. }));
}

fn scratch(label: &str) -> PathBuf {
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!("ops-{label}-{}-{nonce}", std::process::id()))
}

#[test]
fn cn_rollover() {
    let base = scratch("days");
    let cfg = AppConfig { daily: DailyTaskConfig { team_trials: true, daily_races: true, ..Default::default() }, ..Default::default() };
    let a = AccountKey::new(ServerRegion::Cn, "a");
    let b = AccountKey::new(ServerRegion::Cn, "b");
    let five = 21 * 3_600_000;
    assert_eq!(server_day(ServerRegion::Cn, five - 1000), 0);
    assert_eq!(server_day(ServerRegion::Cn, five), 1);
    let mut store = DailyStore::open(&base, &a, five - 1000).unwrap();
    store.sync(&cfg, five - 1000, false).unwrap();
    store
        .commit(|s| {
            s.cooldowns_until_ms.insert("club".into(), five + 1);
            let mut daily = DailyRunner::new(&cfg.daily);
            daily.decide(&DailyObservation {
                stable: true,
                scene: SceneId::TeamTrials,
                rp_remaining: Some(1),
                ..Default::default()
            });
            daily.complete_active_task();
            s.usage = DailyUsage::capture(&daily);
            Ok(())
        })
        .unwrap();
    let mut restarted = DailyStore::open(&base, &a, five).unwrap();
    assert_eq!(
        restarted.state().usage.progress[0].status,
        crate::DailyTaskStatus::Completed
    );
    assert_eq!(restarted.state().cooldowns_until_ms["club"], five + 1);
    for owner in [b, AccountKey::new(ServerRegion::Tw, "a")] {
        assert_eq!(
            DailyStore::open(&base, &owner, five - 1000)
                .unwrap()
                .state()
                .usage.progress.len(),
            0
        );
    }
    assert!(restarted.sync(&cfg, five, true).is_err());
    assert_eq!(restarted.state().day, 0);
    assert!(restarted.sync(&cfg, five, false).unwrap());
    assert!(restarted.state().usage.progress.is_empty());
    assert!(restarted.state().cooldowns_until_ms.is_empty());
    for ms in [five, five + 1000, five + 60_000, five - 1000] {
        assert!(!restarted.sync(&cfg, ms, false).unwrap());
    }
    std::fs::remove_dir_all(base).unwrap();
}

#[test]
fn restored_progress_that_moves_the_suite_asks_for_a_new_observation() {
    let base = scratch("resume");
    let cfg = AppConfig { daily: DailyTaskConfig { team_trials: true, daily_races: true, ..Default::default() }, ..Default::default() };
    let mut store = DailyStore::open(&base, &AccountKey::new(ServerRegion::Cn, "a"), 1).unwrap();
    store.sync(&cfg, 1, false).unwrap();
    let mut done = DailyRunner::new(&cfg.daily);
    let first = done.active_task();
    done.decide(&DailyObservation { stable: true, scene: SceneId::TeamTrials, rp_remaining: Some(1), ..Default::default() });
    done.complete_active_task();
    store.commit(|s| { s.usage = DailyUsage::capture(&done); Ok(()) }).unwrap();
    let mut rt = crate::state::RuntimeController::from_config(&cfg);
    rt.daily_store = Some(store);
    rt.daily = Some(DailyRunner::new(&cfg.daily));
    assert!(rt.sync_continuation(&cfg, 2, false).unwrap());
    assert_ne!(rt.daily.as_ref().unwrap().active_task(), first);
    assert!(!rt.sync_continuation(&cfg, 3, false).unwrap());
    std::fs::remove_dir_all(base).unwrap();
}

#[test]
fn a_reset_while_nothing_runs_forgets_the_finished_tasks_but_not_the_spending() {
    use crate::DailyTaskStatus::{Completed, Pending};
    let base = scratch("reset");
    let cfg = AppConfig { daily: DailyTaskConfig { team_trials: true, ..Default::default() }, ..Default::default() };
    let owner = AccountKey::new(ServerRegion::Cn, "a");
    let now = unix_now_ms();
    let mut store = DailyStore::open(&base, &owner, now).unwrap();
    store.sync(&cfg, now, false).unwrap();
    store.commit(|s| { (s.usage.rp_spent, s.usage.shop_spent) = (2, 25); Ok(()) }).unwrap();
    let launch = || {
        let svc = EngineService::new(cfg.clone());
        svc.set_config_path(base.join("config.json"));
        svc
    };
    let start = |svc: &EngineService| {
        svc.start_daily_suite(None).unwrap();
        let mut rt = svc.runtime.lock().unwrap();
        if rt.daily_store.is_none() {
            rt.daily_store = Some(DailyStore::open(&base, &owner, now).unwrap());
        }
        rt.sync_continuation(&cfg, now, false).unwrap();
        let daily = rt.daily.as_ref().unwrap();
        assert_eq!((daily.rp_spent(), daily.parity_state().shop_spent()), (2, 25));
        daily.progress()[0].status.clone()
    };
    let finish = |svc: &EngineService| {
        let mut rt = svc.runtime.lock().unwrap();
        let daily = rt.daily.as_mut().unwrap();
        daily.decide(&DailyObservation { stable: true, scene: SceneId::TeamTrials, rp_remaining: Some(1), ..Default::default() });
        daily.complete_active_task();
        drop(rt);
        svc.stop_daily_suite();
    };
    let svc = launch();
    assert_eq!(start(&svc), Pending);
    finish(&svc);
    assert_eq!(start(&svc), Completed);
    svc.stop_daily_suite();
    svc.reset_daily_suite().unwrap();
    assert_eq!(svc.snapshot().daily_progress[0].status, Pending);
    assert_eq!(DailyStore::open(&base, &owner, now).unwrap().state().usage.progress, []);
    assert_eq!(start(&svc), Pending);
    finish(&svc);

    // Just opened: the saved progress has no known owner before an emulator is connected.
    let svc = launch();
    svc.reset_daily_suite().unwrap();
    svc.reset_capture_instance(&cfg);
    assert_eq!(start(&svc), Pending);
    finish(&svc);
    assert_eq!(start(&svc), Completed);
    std::fs::remove_dir_all(base).unwrap();
}
