#[path = "wave5_daily_regressions/arena.rs"]
mod arena;
#[path = "wave5_daily_regressions/club.rs"]
mod club;
#[path = "wave5_daily_regressions/races.rs"]
mod races;

use DailyTaskKind as K;
use DailyTaskStatus as Status;
use uma_core::{
    ActionIntent as A, DailyParityConfig, DailyRaceKind, DailyTaskConfig, SceneId as S,
};
use uma_engine::{
    daily_flow::{DailyChoice as C, DailyControls, DailyLayoutIssue, DailyMode},
    *,
};
#[path = "wave5_daily_regressions/policies.rs"]
mod policies;

fn off() -> DailyTaskConfig {
    DailyTaskConfig {
        team_trials: false,
        daily_races: false,
        legend_race: false,
        club_shoes: false,
        claim_presents: false, claim_missions: false,
        ..Default::default()
    }
}
fn obs(scene: S) -> DailyObservation<'static> {
    DailyObservation {
        stable: true,
        scene,
        ..Default::default()
    }
}
fn decide(r: &mut DailyRunner, ms: u64, d: DailyObservation<'_>, choices: &[C]) -> A {
    let cues: Vec<_> = choices
        .iter()
        .enumerate()
        .map(|(i, &c)| (c, (1, i as i32)))
        .collect();
    r.decide_at(
        ms,
        &d,
        &DailyControls {
            choices: Some(&cues),
            ..Default::default()
        },
        &Default::default(),
    )
}
fn dispatch(r: &mut DailyRunner, ms: u64, d: DailyObservation<'_>, choices: &[C]) -> A {
    let intent = decide(r, ms, d, choices);
    r.note_dispatched(&intent);
    intent
}
fn page(sale: u64, bottom: bool, unreadable: bool) -> C {
    C::Shop(ShopEvidence::Page {
        sale,
        page: 3,
        at_bottom: bottom,
        unreadable,
    })
}

#[test]
fn sale_preserves_race() {
    let mut r = DailyRunner::new(&DailyTaskConfig {
        daily_races: true,
        limited_shop: true,
        shop_whitelist: vec!["Clock".into()],
        ..off()
    });
    let race = DailyObservation {
        tickets_remaining: Some(1),
        ..obs(S::DailyRace)
    };
    let kind = DailyRaceKind::Money;
    let entry = TicketRace::Daily {
        kind,
        difficulty: 1,
        quantity: 1,
    };
    for (ms, c) in [
        C::Race(kind),
        C::RaceEvidence(RaceEvidence::Difficulty { kind, level: 1 }),
        C::RaceEvidence(RaceEvidence::TicketEntry(entry)),
    ]
    .into_iter()
    .enumerate()
    {
        assert!(matches!(
            dispatch(&mut r, ms as u64, race, &[c]),
            A::Tap { .. }
        ));
    }
    let notice = obs(S::SystemModal);
    let open = [C::SaleNotice(9)];
    decide(&mut r, 10000, notice, &open);
    assert_eq!(r.active_task(), Some(K::DailyRaces));
    dispatch(&mut r, 10000, notice, &open);
    assert_eq!(r.active_task(), Some(K::LimitedShop));
    dispatch(&mut r, 35000, obs(S::LimitedShop), &[page(9, true, false)]);
    assert_eq!(r.active_task(), Some(K::DailyRaces));
    assert!(matches!(
        decide(&mut r, 35010, notice, &open),
        A::Wait { .. }
    ));
    let after = DailyObservation {
        tickets_remaining: Some(0),
        ..race
    };
    dispatch(
        &mut r,
        36000,
        after,
        &[C::RaceEvidence(RaceEvidence::Reward(entry))],
    );
    let p = r.progress();
    assert_eq!(p[0].attempts, 3);
    assert!(p.iter().all(|t| t.status == Status::Completed));
}

#[test]
fn foreign_result_and_return() {
    let mut r = DailyRunner::new(&DailyTaskConfig {
        daily_races: true,
        ..off()
    });
    let race = DailyObservation {
        tickets_remaining: Some(1),
        ..obs(S::DailyRace)
    };
    dispatch(&mut r, 0, race, &[C::Race(DailyRaceKind::Money)]);
    for scene in [S::GachaResult, S::TeamTrials] {
        let d = DailyObservation {
            task_completed: true,
            ..obs(scene)
        };
        assert!(matches!(decide(&mut r, 1, d, &[]), A::Wait { .. }));
        assert_eq!(r.progress()[0].status, Status::Active);
    }
    let empty = DailyObservation {
        tickets_remaining: Some(0),
        ..race
    };
    dispatch(&mut r, 2, empty, &[]);
    assert!(matches!(decide(&mut r, 3, empty, &[]), A::Wait { .. }));
    assert!(
        matches!(decide(&mut r,4,obs(S::Home),&[]),A::Stop{reason} if reason=="daily suite complete")
    );
}

#[test]
fn bounded_navigation() {
    let cfg = DailyTaskConfig {
        daily_races: true,
        ..off()
    };
    let mut r = DailyRunner::new(&cfg);
    for ms in 0..20 {
        let scene = if ms % 2 == 0 { S::Home } else { S::DailyMenu };
        let d = DailyObservation {
            task_entry: Some((K::DailyRaces, (1, 2))),
            ..obs(scene)
        };
        assert!(matches!(dispatch(&mut r, ms, d, &[]), A::Tap { .. }));
    }
    assert!(matches!(
        dispatch(
            &mut r,
            21,
            DailyObservation {
                primary_action: Some((3, 1)),
                ..obs(S::Home)
            },
            &[]
        ),
        A::Stop { .. }
    ));
    assert_eq!(r.progress()[0].attempts, 20);
    for scene in [S::SystemModal, S::Unknown] {
        let mut r = DailyRunner::new(&cfg);
        let d = DailyObservation {
            dismiss_modal: Some((2, 2)),
            ..obs(scene)
        };
        dispatch(&mut r, 0, d, &[]);
        assert!(matches!(dispatch(&mut r, 10, d, &[]), A::Wait { .. }));
        assert!(
            matches!(dispatch(&mut r,30000,d,&[]),A::Stop{reason} if reason=="daily no progress")
        );
    }
}

#[test]
fn unavailable_routes() {
    let refs = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../resources/vision_refs");
    let observer = DefaultFrameObserver::load_layouts_from_dir(&refs).unwrap();
    for k in [
        K::TeamTrials,
        K::LegendRace,
        K::FreeGacha,
        K::LimitedShop,
    ] {
        assert!(observer.daily_layout_available(k));
    }
    let mut r = DailyRunner::new(&DailyTaskConfig {
        team_trials: true,
        ..off()
    });
    {
        let k = K::TeamTrials;
        let home = DailyObservation {
            layout_issue: Some(DailyLayoutIssue::Uncalibrated(k)),
            primary_action: Some((1, 2)),
            ..obs(S::Home)
        };
        assert!(matches!(r.decide(&home), A::Wait { .. }));
    }
    assert!(r.progress().iter().all(
        |p| matches!(&p.status,Status::Unavailable{reason} if reason=="uncalibrated_daily_layout")
    ));
    assert!(matches!(r.decide(&obs(S::Home)),A::Stop{reason} if reason=="daily suite unavailable"));
}

#[test]
fn lifecycle() {
    let mut cfg = DailyTaskConfig {
        daily_races: true,
        ..off()
    };
    let mut r = DailyRunner::new(&cfg);
    r.set_mode(DailyMode::ThenCareer);
    let race = DailyObservation {
        tickets_remaining: Some(1),
        ..obs(S::DailyRace)
    };
    let old = [C::Race(DailyRaceKind::Money)];
    let first = decide(&mut r, 1, race, &old);
    cfg.daily_race_kind = DailyRaceKind::Sp;
    r.refresh_config(&cfg, &DailyParityConfig::default());
    r.note_dispatched(&first);
    assert_eq!(r.progress()[0].attempts, 0);
    assert!(matches!(decide(&mut r, 2, race, &old), A::Wait { .. }));
    assert!(matches!(
        dispatch(&mut r, 3, race, &[C::Race(DailyRaceKind::Sp)]),
        A::Tap { .. }
    ));
    assert!(!r.rollover(10, false));
    assert!(!r.rollover(11, true));
    assert!(r.rollover(11, false));
    assert!(!r.rollover(11, false));
    assert!(!r.rollover(9, false));
    assert_eq!(r.progress()[0].attempts, 0);
    assert_eq!(r.mode(), DailyMode::ThenCareer);
    let mut slot = Some(r);
    assert!(
        DailyRunner::release(
            &mut slot,
            &SessionRunStatus::paused("pause")
        )
        .is_none()
    );
    let stopped = DailyRunner::release(&mut slot, &SessionRunStatus::Idle);
    assert!(slot.is_none());
    slot = stopped;
    assert!(DailyRunner::release(&mut slot, &SessionRunStatus::Complete).is_some());
    assert!(slot.is_none());
}

#[test]
fn pending_policy_waits_for_result() {
    let mut cfg = DailyTaskConfig {
        daily_races: true,
        ..off()
    };
    let mut r = DailyRunner::new(&cfg);
    let race = DailyObservation {
        tickets_remaining: Some(1),
        ..obs(S::DailyRace)
    };
    let kind = DailyRaceKind::Money;
    let entry = TicketRace::Daily {
        kind,
        difficulty: 1,
        quantity: 1,
    };
    for c in [
        C::Race(kind),
        C::RaceEvidence(RaceEvidence::Difficulty { kind, level: 1 }),
        C::RaceEvidence(RaceEvidence::TicketEntry(entry)),
    ] {
        dispatch(&mut r, 0, race, &[c]);
    }
    cfg.daily_races = false;
    cfg.claim_missions = true;
    r.refresh_config(&cfg, &Default::default());
    assert!(!r.reset_daily_progress());
    assert_eq!(r.active_task(), Some(K::DailyRaces));
    let after = DailyObservation {
        tickets_remaining: Some(0),
        ..race
    };
    dispatch(
        &mut r,
        1,
        after,
        &[C::RaceEvidence(RaceEvidence::Reward(entry))],
    );
    decide(&mut r, 2, obs(S::Home), &[]);
    assert_eq!(r.active_task(), Some(K::PresentsAndMissions));
    assert_eq!(r.policy_revision(), 1);
}
