use super::*;

#[test]
fn only_arrival_at_the_expected_menu_advances_the_navigation_deadline() {
    let mut runner = DailyRunner::new(&DailyTaskConfig {
        daily_races: true,
        ..Default::default()
    });
    let mut obs = DailyObservation {
        stable: true, scene: SceneId::Home, primary_action: Some((524, 1248)), ..Default::default()
    };
    let mut at = |ms, obs: &DailyObservation<'_>| {
        let act = runner.decide_at(ms, obs, &Default::default(), &Default::default());
        runner.note_dispatched(&act);
        act
    };
    assert!(matches!(at(0, &obs), ActionIntent::Tap { .. }));
    obs.scene = SceneId::DailyMenu;
    obs.task_entry = Some((DailyTaskKind::DailyRaces, (204, 1078)));
    assert!(matches!(at(4_000, &obs), ActionIntent::Tap { .. }));
    obs.task_entry = Some((DailyTaskKind::DailyRaces, (214, 1003)));
    assert!(matches!(at(33_760, &obs), ActionIntent::Tap { .. }));
    assert!(matches!(at(33_900, &obs), ActionIntent::Wait { .. }));
    assert!(matches!(at(34_000, &obs), ActionIntent::Stop { reason } if reason == "daily no progress"));
}

#[test]
fn a_game_restart_renews_the_deadlines_once_per_page() {
    use SceneId::*;
    let mut runner = DailyRunner::new(&DailyTaskConfig { team_trials: true, ..Default::default() });
    let mut at = |ms, scene| {
        let obs = DailyObservation {
            stable: true, scene, primary_action: Some((360, 640)), dismiss_modal: Some((360, 835)), ..Default::default()
        };
        let act = runner.decide_at(ms, &obs, &Default::default(), &Default::default());
        runner.note_dispatched(&act);
        !matches!(act, ActionIntent::Stop { .. })
    };
    for (ms, scene) in [
        (0, SystemModal), (20_000, StartupLogo), (45_000, TitleStart), (70_000, SystemModal), (95_000, Home),
        (110_000, StartupLogo), (120_000, TitleStart),
    ] {
        assert!(at(ms, scene), "{scene:?}");
    }
    // The same task cannot live on restarts.
    assert!(!at(125_000, StartupLogo));
}

#[test]
fn changing_settings_or_resetting_does_not_activate_uncalibrated_tasks() {
    let mut cfg = DailyTaskConfig {
        daily_races: true, legend_race: true,
        ..Default::default()
    };
    let mut runner = DailyRunner::new(&cfg);
    runner.apply_layouts(&[DailyTaskKind::DailyRaces]);
    for i in 0..3 {
        match i {
            0 => {
                cfg.free_gacha = true;
                runner.refresh_config(&cfg, &Default::default());
            }
            1 => assert!(runner.reset_daily_progress()),
            _ => {
                assert!(!runner.rollover(3, false));
                assert!(runner.rollover(4, false));
            }
        }
        assert_eq!(runner.active_task(), Some(DailyTaskKind::DailyRaces));
        assert_eq!(runner.progress().len(), 3);
        for task in &runner.progress()[1..] {
            assert!(matches!(task.status, DailyTaskStatus::Unavailable { .. }));
        }
    }
}

#[test]
fn exhausted_ticket_does_not_hide_an_unavailable_task_or_start_career() {
    let mut runner = DailyRunner::new(&DailyTaskConfig {
        daily_races: true, legend_race: true,
        ..Default::default()
    });
    runner.set_mode(DailyMode::ThenCareer);
    runner.apply_layouts(&[DailyTaskKind::DailyRaces]);
    let mut obs = DailyObservation {
        stable: true, scene: SceneId::DailyRace, tickets_remaining: Some(0), ..Default::default()
    };
    runner.decide(&obs);
    obs.scene = SceneId::Home;
    assert!(matches!(runner.decide(&obs), ActionIntent::Stop { reason }
        if reason == "daily suite partially complete"));
    assert_eq!(runner.progress()[0].status, DailyTaskStatus::SkippedNoTickets);
    assert!(matches!(runner.progress()[1].status, DailyTaskStatus::Unavailable { .. }));
}

#[test]
fn collection_repeated_frames_and_failed_dispatch_never_skip_a_tab() {
    use crate::{ClaimOutcome::Empty, ClaimTab::*, CollectionEvidence::*};
    let mut runner = DailyRunner::new(&DailyTaskConfig {
        team_trials: false, daily_races: false, legend_race: false, club_shoes: false,
        claim_presents: false, claim_missions: true, ..Default::default()
    });
    let step = |runner: &mut DailyRunner, cues: &[CollectionEvidence]| {
        let choices: Vec<_> = cues.iter().map(|&c| (DailyChoice::Collection(c), (30, 50))).collect();
        runner.decide_with_controls(&DailyObservation {
            stable: true, scene: SceneId::PresentsMissions, ..Default::default()
        }, &DailyControls { choices: Some(&choices), ..Default::default() })
    };
    let first = [MissionStrip { limited: true }, Outcome(Daily, Empty), Open(Main)];
    assert!(matches!(step(&mut runner, &[]), ActionIntent::Wait { .. }));
    let failed = step(&mut runner, &first);
    assert!(matches!(failed, ActionIntent::Tap { .. }));
    let sent = step(&mut runner, &first);
    assert_eq!(failed, sent);
    runner.note_dispatched(&sent);
    for _ in 0..2 {
        assert!(matches!(step(&mut runner, &first), ActionIntent::Wait { .. }));
    }
    let claim = step(&mut runner, &[MissionStrip { limited: true }, Claim(Main)]);
    assert!(matches!(claim, ActionIntent::Tap { .. }));
    runner.note_dispatched(&claim);
    assert!(matches!(step(&mut runner, &[MissionStrip { limited: true }, Claim(Main)]), ActionIntent::Wait { .. }));
    step(&mut runner, &[MissionStrip { limited: true }, Outcome(Main, Empty), Outcome(Title, Empty), Outcome(Limited, Empty)]);
    assert_eq!(runner.progress()[0].status, DailyTaskStatus::Completed);
    assert_eq!(runner.progress()[0].attempts, 2);
}

pub(crate) fn shop_quotes(balance: u32, button: Point) -> [(DailyChoice, Point); 2] {
    [
        (
            DailyChoice::Shop(ShopEvidence::Page {
                sale: 7,
                page: 1,
                at_bottom: true,
                unreadable: false,
            }),
            (1, 1),
        ),
        (
            DailyChoice::Shop(ShopEvidence::Quote {
                currency: crate::ShopCurrency::Coins,
                balance,
                stock: 1,
                quantity: 1,
            }),
            button,
        ),
    ]
}

#[test]
fn owner_key_and_reviewed_outcome_are_required_before_restoring_spend() {
    let cfg = DailyTaskConfig {
        team_trials: false,
        daily_races: false,
        legend_race: false,
        club_shoes: false,
        limited_shop: true,
        shop_whitelist: vec!["clock".into()],
        ..Default::default()
    };
    let policy = DailyParityConfig {
        limited_shop_max_total_spend: Some(27),
        ..Default::default()
    };
    let offers = [ShopOffer {
        item_name: "Clock".into(),
        target: (3, 3),
        price: 27,
        purchased: false,
    }];
    for completed in [false, true] {
        let mut r = DailyRunner::with_parity(&cfg, &policy);
        let intent = r.decide_with_controls(
            &DailyObservation {
                scene: SceneId::LimitedShop,
                stable: true,
                shop_offers: &offers,
                ..Default::default()
            },
            &DailyControls {
                choices: Some(&shop_quotes(27, (3, 3))),
                ..Default::default()
            },
        );
        r.note_dispatched(&intent);
        assert!(!r.resolve_pending("daily-shop-1:8:27-Clock", true));
        let key = "daily-shop-1:7:27-Clock";
        assert!(r.resolve_pending(key, completed));
        assert!(!r.resolve_pending(key, true));
        assert!(r.pending_key().is_none());
        let usage = crate::runtime_parity::daily_persistence::DailyUsage::capture(&r);
        let mut restored = DailyRunner::with_parity(&cfg, &policy);
        restored.restore_usage(&usage);
        assert_eq!(
            restored.parity_state().shop_spent(),
            u32::from(completed) * 27
        );
        assert_eq!(restored.progress()[0].consumed_count, u32::from(completed));
    }
}

#[test]
fn race_plan_is_refreshed_and_zero_batch_is_clamped() {
    let mut cfg = DailyTaskConfig {
        difficulty: Some(3),
        batch: 0,
        ..Default::default()
    };
    let mut runner = DailyRunner::new(&cfg);
    assert_eq!(
        runner.race_plan,
        DailyRacePlan {
            difficulty: Some(3),
            batch: 1
        }
    );
    cfg.difficulty = None;
    cfg.batch = 3;
    runner.refresh_config(&cfg, &DailyParityConfig::default());
    assert_eq!(
        runner.race_plan,
        DailyRacePlan {
            difficulty: None,
            batch: 3
        }
    );
}

#[test]
fn sale_detour_must_have_a_distinct_entry_and_deferred_work_resumes_at_home() {
    let cfg = DailyTaskConfig {
        team_trials: false,
        daily_races: true,
        legend_race: false,
        club_shoes: false,
        limited_shop: true,
        claim_presents: false, claim_missions: false,
        ..Default::default()
    };
    let mut runner = DailyRunner::new(&cfg);
    let sale = DailyObservation {
        scene: SceneId::SystemModal,
        stable: true,
        dismiss_modal: Some((2, 3)),
        ..Default::default()
    };
    let action = runner.decide_with_controls(
        &sale,
        &DailyControls {
            choices: Some(&[(DailyChoice::SaleNotice(3), (2, 3))]),
            ..Default::default()
        },
    );
    assert!(matches!(action, ActionIntent::Tap {ref reason,..} if reason=="dismiss notice"));
    runner.note_dispatched(&action);
    assert_eq!(runner.active_task(), Some(DailyTaskKind::DailyRaces));

    let mut runner = DailyRunner::new(&DailyTaskConfig {
        limited_shop: false,
        ..cfg
    });
    let mut obs = DailyObservation {
        scene: SceneId::DailyRace,
        stable: true,
        ..Default::default()
    };
    let controls = DailyControls::default();
    let parity = ParityFrameControls::default();
    // The ticket counter may still be fading in.
    runner.decide_at(10, &obs, &controls, &parity);
    assert_eq!(runner.progress()[0].status, DailyTaskStatus::Active);
    runner.decide_at(10_010, &obs, &controls, &parity);
    let DailyTaskStatus::Deferred { due_ms, .. } = runner.progress()[0].status else {
        panic!("missing deferral")
    };
    obs.scene = SceneId::Home;
    obs.task_entry = Some((DailyTaskKind::DailyRaces, (6, 7)));
    for now in [10_011, due_ms - 1] {
        assert!(matches!(
            runner.decide_at(now, &obs, &controls, &parity),
            ActionIntent::Wait { .. }
        ));
    }
    assert!(matches!(
        runner.decide_at(due_ms, &obs, &controls, &parity),
        ActionIntent::Tap { x: 6, y: 7, .. }
    ));
    assert_eq!(runner.active_task(), Some(DailyTaskKind::DailyRaces));
    assert!(!runner.rollover(11, false));
    assert!(!runner.rollover(12, true));
    assert!(runner.rollover(12, false));
}
