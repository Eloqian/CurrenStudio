use uma_core::{ActionIntent, AppConfig, ConsumableKind, DailyTaskConfig, SceneId, RpRecoveryPolicy};
use uma_engine::daily_flow::{DailyChoice as C, DailyControls};
use uma_engine::{
    ArenaEvidence as Arena, RaceEvidence, RpQuote, ShopCurrency,
    ShopEvidence,
};
use uma_engine::{
    DailyObservation, DailyRunner, DailyTaskKind as Task, DailyTaskStatus as Status, DiagnosticEvent, DiagnosticRecorder,
    EngineService, ShopOffer, StallLevel,
};

fn config(enabled: bool) -> DailyTaskConfig {
    DailyTaskConfig {
        team_trials: enabled,
        daily_races: enabled,
        legend_race: enabled,
        club_shoes: enabled,
        limited_shop: enabled,
        claim_presents: enabled, claim_missions: enabled,
        ..Default::default()
    }
}

fn frame(scene: SceneId) -> DailyObservation<'static> {
    DailyObservation { scene, stable: true, ..Default::default() }
}

fn assert_tap(intent: ActionIntent, point: (i32, i32)) {
    assert!(matches!(intent, ActionIntent::Tap { x, y, .. } if (x, y) == point), "{intent:?}");
}

fn spend_key(intent: ActionIntent, kind: ConsumableKind, point: (i32, i32)) -> String {
    let ActionIntent::ConsumableTap { consumable, x, y, action_key, .. } = intent else {
        panic!("expected a spend, got {intent:?}");
    };
    assert_eq!((consumable, (x, y)), (kind, point));
    action_key
}

fn assert_wait(intent: ActionIntent) {
    assert!(matches!(intent, ActionIntent::Wait { .. }), "{intent:?}");
}

fn offer(name: &str, row: i32, purchased: bool) -> ShopOffer {
    ShopOffer { item_name: name.into(), price: 30, purchased, target: (4, row) }
}

type Cue = (C, (i32, i32));

fn decide(runner: &mut DailyRunner, obs: &DailyObservation<'_>, cues: &[Cue]) -> ActionIntent {
    runner.decide_with_controls(obs, &DailyControls { choices: Some(cues), next_page: None })
}

fn send(runner: &mut DailyRunner, obs: &DailyObservation<'_>, cues: &[Cue]) -> ActionIntent {
    let action = decide(runner, obs, cues);
    runner.note_dispatched(&action);
    action
}

fn shop_controls(page: u64, button: (i32, i32)) -> [Cue; 2] {
    [
        (C::Shop(ShopEvidence::Page { sale: 7, page, at_bottom: page == 2, unreadable: false }), (1, 1)),
        (C::Shop(ShopEvidence::Quote { currency: ShopCurrency::Coins, balance: 40, stock: 1, quantity: 1 }), button),
    ]
}

fn shop_runner(whitelist: Vec<String>) -> DailyRunner {
    DailyRunner::with_parity(
        &DailyTaskConfig { limited_shop: true, shop_whitelist: whitelist, ..config(false) },
        &uma_core::DailyParityConfig { limited_shop_max_total_spend: Some(30), ..Default::default() },
    )
}

fn drink() -> RpQuote {
    RpQuote { item: 4, quantity: 1, balance: 1, restored: 1 }
}

#[test]
fn enabled_suite_visits_every_task_in_order_and_returns_home_on_zero_tickets() {
    let mut r =
        DailyRunner::new(&DailyTaskConfig { team_trials: true, daily_races: true, legend_race: true, ..config(false) });
    for (index, (kind, scene)) in [
        (Task::TeamTrials, SceneId::TeamTrials),
        (Task::DailyRaces, SceneId::DailyRace),
        (Task::LegendRace, SceneId::LegendRace),
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(r.active_task(), Some(kind));
        let menu = DailyObservation { task_entry: Some((kind, (2, 3))), ..frame(SceneId::DailyMenu) };
        assert_tap(send(&mut r, &menu, &[]), (2, 3));
        let obs = DailyObservation {
            home_button: Some((1, 2)),
            rp_remaining: Some(0),
            tickets_remaining: Some(0),
            ..frame(scene)
        };
        assert_tap(send(&mut r, &obs, &[]), (1, 2));
        assert_eq!(r.progress()[index].status, Status::SkippedNoTickets);
        assert_wait(r.decide(&obs));
        let home = r.decide(&frame(SceneId::Home));
        if index == 2 {
            assert!(matches!(home,ActionIntent::Stop {reason} if reason=="daily suite complete"));
        }
    }
    assert!(r.is_complete());
    assert!(DailyRunner::new(&config(false)).is_complete());
    let mut first_launch = DailyRunner::new(&DailyTaskConfig::default());
    assert!(first_launch.progress().is_empty());
    assert!(matches!(first_launch.decide(&frame(SceneId::Home)), ActionIntent::Stop { reason } if reason == "daily suite unavailable"));
}

#[test]
fn shop_filters_offers_and_preserves_pending_spend_across_modal() {
    let mut r = shop_runner(vec![" ".into(), " cLoCk ".into()]);
    let modal = DailyObservation { dismiss_modal: Some((5, 4)), ..frame(SceneId::SystemModal) };
    assert_tap(r.decide(&modal), (5, 4));
    assert_eq!(r.progress()[0].status, Status::Pending);
    let mut offers = [offer("Hat", 1, false), offer("Clock", 2, true), offer("Silver Clock", 3, false)];
    let cues = shop_controls(2, (4, 3));
    let obs = DailyObservation { shop_offers: &offers, ..frame(SceneId::LimitedShop) };
    assert_wait(decide(&mut r, &obs, &cues));
    assert!(r.is_complete());
    let mut r = shop_runner(vec![" silver cLoCk ".into()]);
    let preview = spend_key(decide(&mut r, &obs, &cues), ConsumableKind::BuyShopItem, (4, 3));
    assert_eq!(preview, "daily-shop-1:7:30-Silver Clock");
    assert_eq!(r.progress()[0].attempts, 0);
    let key = spend_key(send(&mut r, &obs, &cues), ConsumableKind::BuyShopItem, (4, 3));
    assert_eq!(preview, key);
    let before = r.progress();
    assert_eq!(before[0].status, Status::Active);
    assert_eq!(before[0].consumed_count, 0);
    assert_wait(r.decide(&modal));
    r.complete_active_task();
    assert_wait(r.decide(&obs));
    assert_eq!(before, r.progress());
    r.mark_consumable_reconciled();
    r.mark_consumable_reconciled();
    offers[2].purchased = true;
    let obs = DailyObservation { shop_offers: &offers, home_button: Some((2, 2)), ..frame(SceneId::LimitedShop) };
    assert_tap(decide(&mut r, &obs, &cues), (2, 2));
    let progress = &r.progress()[0];
    assert_eq!((&progress.status, progress.attempts, progress.consumed_count), (&Status::Completed, 1, 1));
}

#[test]
fn navigation_uses_observed_controls_and_skips_only_the_exhausted_task() {
    let mut r = DailyRunner::new(&DailyTaskConfig { club_shoes: true, free_gacha: true, ..config(false) });
    assert_eq!(r.progress()[0].status, Status::SkippedNoWork);
    let mut obs = DailyObservation { primary_action: Some((1, 3)), ..frame(SceneId::TitleStart) };
    assert_tap(r.decide(&obs), (1, 3));
    obs.scene = SceneId::Home;
    assert_wait(r.decide(&obs));
    obs.task_entry = Some((Task::ClubShoes, (4, 3)));
    assert_wait(r.decide(&obs));
    obs.task_entry = Some((Task::FreeGacha, (4, 2)));
    assert_tap(r.decide(&obs), (4, 2));
    assert_eq!(r.progress()[1].attempts, 0);
    obs.scene = SceneId::ClubHall;
    obs.home_button = Some((2, 2));
    assert_tap(r.decide(&obs), (2, 2));
    assert_eq!(r.progress()[1].status, Status::Pending);
}

#[test]
fn recovery_uses_only_allowed_offers_and_prefers_a_drink() {
    use RpRecoveryPolicy::*;
    let depleted = RpQuote { balance: 0, ..drink() };
    let offers = [
        (C::Arena(Arena::Select { quote: depleted, frame_id: 1 }), (1, 2)),
        (C::Arena(Arena::Select { quote: drink(), frame_id: 1 }), (3, 4)),
    ];
    for (policy, len, target) in [
        (Wait, 2, None),
        (DrinkOnly, 1, None),
        (DrinkOnly, 2, Some((3, 4))),
    ] {
        let cfg = DailyTaskConfig { team_trials: true, team_trials_rp_budget: 1, rp_recovery: policy, ..config(false) };
        let mut r = DailyRunner::new(&cfg);
        let obs = DailyObservation { rp_remaining: Some(0), ..frame(SceneId::StaminaRecovery) };
        let a = send(&mut r, &obs, &offers[..len]);
        if let Some(point) = target {
            assert_tap(a, point);
            let quote = drink();
            let confirm = [(C::Arena(Arena::Confirm { quote, frame_id: 2 }), (5, 6))];
            spend_key(send(&mut r, &obs, &confirm), ConsumableKind::UseStaminaItem, (5, 6));
            assert_wait(decide(&mut r, &obs, &confirm));
        } else {
            assert_wait(a);
        }
    }
}

#[test]
fn paid_confirmations_use_receipts_and_resuming_preserves_attempts() {
    let cfg = DailyTaskConfig { daily_races: true, ..config(false) };
    let mut r = DailyRunner::new(&cfg);
    let mut obs = DailyObservation {
        confirm_button: Some((1, 1)),
        primary_action: Some((2, 2)),
        paid_retry_required: true,
        ..frame(SceneId::DailyRace)
    };
    obs.downloading = true;
    assert_wait(r.decide(&obs));
    obs.downloading = false;
    obs.stable = false;
    assert_wait(r.decide(&obs));
    obs.stable = true;
    assert_wait(r.decide(&obs));
    assert!(matches!(r.progress()[0].status, Status::Unavailable { .. }));
    let mut r = DailyRunner::new(&cfg);
    let entry = |scene| DailyObservation { task_entry: Some((Task::DailyRaces, (1, 1))), ..frame(scene) };
    for i in 0..20 {
        let obs = entry(if i % 2 == 0 { SceneId::Home } else { SceneId::DailyMenu });
        assert_tap(send(&mut r, &obs, &[]), (1, 1));
    }
    let obs = entry(SceneId::Home);
    assert!(matches!(r.decide(&obs), ActionIntent::Stop { .. }));
    assert_eq!(r.progress()[0].status, Status::Paused { reason: "attempt cap reached".into() });
    r.resume();
    assert_tap(send(&mut r, &obs, &[]), (1, 1));
    assert_eq!(r.progress()[0].attempts, 21);
}
#[test]
fn recorder_exports_recent_public_events_and_drains_on_shutdown() {
    let recorder = DiagnosticRecorder::new();
    let event = |n| DiagnosticEvent {
        ts_ms: n,
        instance_id: None,
        run_id: None,
        commit_seq: Some(n),
        scene: SceneId::Home,
        action_summary: "return home".into(),
        stall_level: StallLevel::Healthy,
        note: "daily suite complete".into(),
    };
    for n in 0..1000 {
        recorder.record(event(n));
    }
    let recent = recorder.snapshot_events();
    let accepted = 1000 - recorder.dropped_count();
    assert_eq!(recent.len() as u64, accepted.min(256));
    assert!(recent.windows(2).all(|w| w[0].ts_ms < w[1].ts_ms));
    recorder.record(event(1000));
    recorder.shutdown();
    recorder.shutdown();
    let snapshot = EngineService::new(AppConfig::default()).snapshot();
    let bundle = recorder.export_bundle_json(&snapshot);
    assert_eq!(bundle["engine_snapshot"], serde_json::to_value(snapshot).unwrap());
    assert!(bundle["exported_at_ms"].as_u64().unwrap() > 0);
    assert_eq!(bundle["dropped_events"], recorder.dropped_count());
    let events = bundle["events"].as_array().unwrap();
    assert_eq!(events.len(), 256);
    assert_eq!(events.last(), Some(&serde_json::to_value(event(1000)).unwrap()));
    let text = bundle.to_string();
    for private_field in ["token", "pixels", "\"bytes\"", "viewer_id"] {
        assert!(!text.contains(private_field));
    }
}

#[test]
fn seven_tasks_finish_and_reset_to_pending() {
    let cfg = DailyTaskConfig {
        free_gacha: true,
        club_request_shoes: true,
        club_request_shoe_type: Some(2),
        ..config(true)
    };
    let mut r = DailyRunner::new(&cfg);
    for task in r.progress() {
        assert_eq!(r.active_task(), Some(task.kind));
        let obs = DailyObservation { task_completed: true, ..frame(task.kind.entry_scene()) };
        let action = r.decide(&obs);
        assert_wait(action);
        assert_ne!(r.progress().iter().find(|p| p.kind == task.kind).unwrap().status, Status::Completed);
        if r.active_task() == Some(task.kind) {
            r.complete_active_task();
        }
        let _ = r.decide(&frame(SceneId::Home));
    }
    let tasks = r.progress();
    assert!(tasks.iter().all(|task| match task.kind {
        Task::ClubShoes => matches!(&task.status, Status::Unavailable { reason } if reason == "unverified club membership"),
        _ => task.status == Status::Completed,
    }));
    assert!(r.is_complete());
    assert!(r.reset_daily_progress());
    assert_eq!(r.progress().len(), 7);
    assert!(r.progress().iter().all(|p| p.status == Status::Pending && p.attempts == 0));
}

#[test]
fn typed_selection_cues_choose_only_configured_rows() {
    use uma_core::DailyRaceKind;
    use uma_engine::ClubEvidence as Club;
    let donation = |shoe| C::Club(Club::Donation { shoe, recipient: 7, stock: Some(4), quantity: 1, enabled: true });
    let gift = |slot| C::Arena(Arena::Opponent { slot, gift: Some(slot == 3) });
    let legend = |limited| C::Legend { slot: 98, limited };
    let member = C::Club(Club::Member { active_request: Some(false), cooldown_ms: Some(0) });
    for (task, base, rejected, selected) in [
        (Task::TeamTrials, None, gift(1), gift(3)),
        (Task::DailyRaces, None, C::Race(DailyRaceKind::Money), C::Race(DailyRaceKind::Sp)),
        (
            Task::LegendRace,
            Some(C::RaceEvidence(RaceEvidence::Challengers { page: 1, limited: true, last: false })),
            legend(false),
            legend(true),
        ),
        (Task::ClubShoes, Some(member), donation(1), donation(4)),
        (Task::ClubShoes, Some(member), C::Club(Club::Request(5)), C::Club(Club::Request(4))),
    ] {
        let cfg = DailyTaskConfig {
            team_trials: task == Task::TeamTrials,
            daily_races: task == Task::DailyRaces,
            legend_race: task == Task::LegendRace,
            club_shoes: task == Task::ClubShoes,
            team_trials_opponent: 3,
            daily_race_kind: DailyRaceKind::Sp,
            legend_race_slot: 98,
            limited_legend_race: true,
            club_request_shoes: true,
            club_request_shoe_type: Some(4),
            club_donate_shoe_types: vec![4],
            ..config(false)
        };
        let obs = DailyObservation {
            rp_remaining: Some(1),
            tickets_remaining: Some(2),
            primary_action: Some((1, 1)),
            ..frame(task.entry_scene())
        };
        let mut choices: Vec<_> = base.into_iter().map(|c| (c, (4, 5))).collect();
        choices.push((rejected, (1, 3)));
        let rejected_action = decide(&mut DailyRunner::new(&cfg), &obs, &choices);
        assert_wait(rejected_action);
        choices.push((selected, (3, 4)));
        assert_tap(decide(&mut DailyRunner::new(&cfg), &obs, &choices), (3, 4));
    }
}

#[test]
fn rp_budget_charges_once_per_receipt_and_resets() {
    let cfg = DailyTaskConfig {
        team_trials: true,
        team_trials_rp_budget: 1,
        rp_recovery: RpRecoveryPolicy::DrinkOnly,
        ..config(false)
    };
    let mut r = DailyRunner::new(&cfg);
    let obs = DailyObservation { rp_remaining: Some(0), ..frame(SceneId::StaminaRecovery) };
    let select = [(C::Arena(Arena::Select { quote: drink(), frame_id: 1 }), (2, 4))];
    let confirm = |frame_id| [(C::Arena(Arena::Confirm { quote: drink(), frame_id }), (4, 5))];
    assert_tap(send(&mut r, &obs, &select), (2, 4));
    assert_wait(decide(&mut r, &obs, &confirm(1)));
    spend_key(send(&mut r, &obs, &confirm(2)), ConsumableKind::UseStaminaItem, (4, 5));
    assert_eq!(r.rp_spent(), 0);
    assert!(!r.reset_daily_progress());
    r.mark_consumable_reconciled();
    r.mark_consumable_reconciled();
    assert_eq!(r.rp_spent(), 1);
    assert_wait(decide(&mut r, &obs, &select));
    assert!(r.reset_daily_progress());
    assert_eq!(r.rp_spent(), 0);
    assert_tap(send(&mut r, &obs, &select), (2, 4));
    spend_key(send(&mut r, &obs, &confirm(2)), ConsumableKind::UseStaminaItem, (4, 5));
}

#[test]
fn shop_scrolls_then_buys() {
    use uma_engine::ScrollGesture;
    let mut r = shop_runner(vec!["clock".into()]);
    let controls = DailyControls {
        choices: Some(&shop_controls(1, (4, 5))),
        next_page: Some(ScrollGesture { from: (5, 9), to: (5, 2), duration_ms: 350 }),
    };
    let mut shop = frame(SceneId::LimitedShop);
    let scroll = r.decide_with_controls(&shop, &controls);
    assert!(matches!(scroll, ActionIntent::Swipe { y1: 9, y2: 2, .. }));
    r.note_dispatched(&scroll);
    let offers = [offer("Clock", 5, false)];
    shop.shop_offers = &offers;
    assert_wait(r.decide_with_controls(&shop, &controls));
    spend_key(decide(&mut r, &shop, &shop_controls(2, (4, 5))), ConsumableKind::BuyShopItem, (4, 5));
}
