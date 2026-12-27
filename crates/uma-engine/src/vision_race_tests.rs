use super::*;
use crate::runtime_tests::{proposal, screen};
use crate::scenarios::ScenarioRouter;
use crate::{BatchPolicy, Watchdog};
use uma_core::{AppConfig, PixelFormat, ScenarioKind, StageRect, StateSource};

fn mk_frame(id: u64) -> (Frame, ViewportMapper) {
    // A textured stationary strip provides measurable boundary evidence.
    let mut bytes = vec![128u8; 720 * 1280 * 4];
    for (y, row) in bytes.as_chunks_mut::<{ 720 * 4 }>().0.iter_mut().enumerate() {
        row.fill(((y * y * 173 + 31 * y) % 251) as u8);
    }
    (
        Frame { frame_id: id, width: 720, height: 1280, format: PixelFormat::Rgba8, captured_at_ms: 0, bytes: bytes.into() },
        ViewportMapper::from_size(720, 1280).unwrap(),
    )
}

fn mk_card(name: &str, grade: ObservedRaceGrade, dist: u32, surface: &str, selected: bool, goal: bool, y: i32) -> ObservedRaceCard {
    ObservedRaceCard {
        name_ocr: name.into(), grade: Some(grade), surface: Some(surface.into()),
        distance_m: Some(dist), distance_type: None, track_prefix: None,
        expected_fans: Some(3300), aptitude_stars: 2, aptitude_marks: Some(2),
        surface_grade: None, distance_grade: None, expected_points: None, is_selected: selected,
        is_goal: goal, is_reserved: false, is_unavailable: false, tap_center: (360, y),
    }
}

fn mk_list(cards: Vec<ObservedRaceCard>, is_race_day: bool) -> ObservedRaceList {
    ObservedRaceList {
        current_fans: Some(5000), goal_fans_remaining: Some(0), is_race_day,
        selected_preview_name: None, cards, enter_button: Some((360, 1080)),
        back_button: Some((80, 1210)),
        list_rect_px: Some(StageRect { x: 20, y: 690, width: 680, height: 330 }),
        unread_card: false,
        scroll_strip_px: Some(StageRect { x: 40, y: 710, width: 640, height: 300 }),
    }
}

#[test]
fn race_list_selects_row1_g1_or_backs_out_cleanly_or_enters_goal_fast() {
    let catalog = test_catalog();
    let mut p = proposal("r2");
    p.source = StateSource::Vision;
    p.scenario = ScenarioKind::Uaf;
    p.turn = 37;
    let game = crate::StateCommitter::new("t", StateSource::Vision).commit(p).unwrap();
    let mut cfg = AppConfig::default();
    cfg.races.enable_optional_g1 = true;
    cfg.races.enable_fan_farming = false;
    let mut router = ScenarioRouter::new(BatchPolicy::default(), Watchdog::new(5000, 20000, 60000, 0));
    let mut ctrl = VisionRaceController::default();

    let cards_g3_g1 = vec![
        mk_card("中部广播奖", ObservedRaceGrade::G3, 1200, "草地", true, false, 780),
        mk_card("全国泥地德比", ObservedRaceGrade::G1, 2000, "泥地", false, false, 930),
    ];
    let (f1, m1) = mk_frame(1);
    let scr = screen(SceneId::RaceEntry);
    let ctx = ScenarioContext::new(&game, &scr, &cfg, 0);
    let obs1 = ObservedControls { race_list: Some(mk_list(cards_g3_g1.clone(), false)), ..Default::default() };
    let (i1, _) = ctrl.drive(&f1, &m1, &mut router, &ctx, &obs1, Some(&catalog), 0).unwrap();
    assert!(matches!(i1, ActionIntent::Swipe { ref reason, .. } if reason == "scroll race list down"));
    ctrl.note_dispatched(1, 0, &i1);

    let (f2, m2) = mk_frame(2);
    let (i1b, _) = ctrl.drive(&f2, &m2, &mut router, &ctx, &obs1, Some(&catalog), 1000).unwrap();
    assert!(matches!(i1b, ActionIntent::Swipe { ref reason, .. } if reason == "scroll race list up"));
    ctrl.note_dispatched(2, 1000, &i1b);

    let (f2b, m2b) = mk_frame(3);
    let (i2, _) = ctrl.drive(&f2b, &m2b, &mut router, &ctx, &obs1, Some(&catalog), 2000).unwrap();
    assert!(matches!(i2, ActionIntent::Tap { y: 930, ref reason, .. } if reason == "select planned race"));
    ctrl.note_dispatched(3, 2000, &i2);

    let mut cards_sel = cards_g3_g1;
    cards_sel[0].is_selected = false;
    cards_sel[1].is_selected = true;
    let (f3, m3) = mk_frame(4);
    let obs3 = ObservedControls { race_list: Some(mk_list(cards_sel, false)), paid_race: Some(false), ..Default::default() };
    let (i3, _) = ctrl.drive(&f3, &m3, &mut router, &ctx, &obs3, Some(&catalog), 3000).unwrap();
    assert!(matches!(i3, ActionIntent::Tap { y: 1080, ref reason, .. } if reason == "enter planned race"));

    let mut cfg_none = AppConfig::default();
    cfg_none.races.enable_optional_g1 = false;
    cfg_none.races.enable_fan_farming = false;
    let mut ctrl2 = VisionRaceController::default();
    let ctx2 = ScenarioContext::new(&game, &scr, &cfg_none, 0);
    let obs_g3 = ObservedControls {
        race_list: Some(mk_list(vec![mk_card("中部广播奖", ObservedRaceGrade::G3, 1200, "草地", true, false, 780)], false)),
        ..Default::default()
    };
    let (b1, _) = ctrl2.drive(&f1, &m1, &mut router, &ctx2, &obs_g3, Some(&catalog), 0).unwrap();
    assert!(matches!(b1, ActionIntent::Swipe { ref reason, .. } if reason == "scroll race list down"));
    ctrl2.note_dispatched(1, 0, &b1);
    let (b1b, _) = ctrl2.drive(&f2, &m2, &mut router, &ctx2, &obs_g3, Some(&catalog), 1000).unwrap();
    assert!(matches!(b1b, ActionIntent::Swipe { ref reason, .. } if reason == "scroll race list up"));
    ctrl2.note_dispatched(2, 1000, &b1b);
    let (b2, _) = ctrl2.drive(&f2b, &m2b, &mut router, &ctx2, &obs_g3, Some(&catalog), 2000).unwrap();
    assert!(matches!(b2, ActionIntent::Tap { ref reason, .. } if reason == "exit race list: no eligible race"));
    assert!(!ctrl2.is_turn_skipped("r2", 37));
    ctrl2.note_dispatched(3, 2000, &b2);
    assert!(ctrl2.is_turn_skipped("r2", 37));

    let mut ctrl3 = VisionRaceController::default();
    let obs_goal = ObservedControls {
        paid_race: Some(false),
        race_list: Some(mk_list(vec![mk_card("荣耀女神杯", ObservedRaceGrade::Special, 1600, "草地", true, true, 780)], true)),
        ..Default::default()
    };
    let (g1, _) = ctrl3.drive(&f1, &m1, &mut router, &ctx, &obs_goal, Some(&catalog), 0).unwrap();
    assert!(matches!(g1, ActionIntent::Tap { ref reason, .. } if reason == "enter goal race"));
}

#[test]
fn router_suppresses_duplicate_nav_taps_within_cooldown_and_resumes_on_change() {
    let mut p = proposal("nav1");
    p.source = StateSource::Vision;
    p.scenario = ScenarioKind::Uaf;
    let game = crate::StateCommitter::new("t", StateSource::Vision).commit(p).unwrap();
    let cfg = AppConfig::default();
    let mut router = ScenarioRouter::new(BatchPolicy::default(), Watchdog::new(5000, 20000, 60000, 0));

    let scr_sc = screen(SceneId::PrepScenario);
    let mut ctx = ScenarioContext::new(&game, &scr_sc, &cfg, 1000);
    ctx.flow_input.continue_button = Some((1080, 3247));
    ctx.prep.scenario_button = Some((1080, 3247));
    let d1 = router.decide(&ctx);
    assert!(matches!(d1.intent, ActionIntent::Tap { x: 1080, y: 3247, .. }));
    router.note_nav_dispatched(SceneId::PrepScenario, None, 1000, &d1.intent);

    // Same scene + nearby coords (OCR jitter <=16px) within 900ms must wait cleanly.
    let mut ctx2 = ScenarioContext::new(&game, &scr_sc, &cfg, 1200);
    ctx2.flow_input.continue_button = Some((1082, 3249));
    ctx2.prep.scenario_button = Some((1082, 3249));
    let d2 = router.decide(&ctx2);
    assert!(matches!(d2.intent, ActionIntent::Wait { ref reason, .. } if reason == "await navigation transition"));

    // Scene transition to PrepTrainee fires immediately without waiting 900ms.
    let scr_tr = screen(SceneId::PrepTrainee);
    let mut ctx3 = ScenarioContext::new(&game, &scr_tr, &cfg, 1300);
    ctx3.flow_input.continue_button = Some((1080, 3247));
    ctx3.prep.confirm_button = Some((1080, 3247));
    let d3 = router.decide(&ctx3);
    assert!(matches!(d3.intent, ActionIntent::Tap { x: 1080, y: 3247, .. }));
}

#[test]
fn paddock_auto_advances_and_explicit_or_single_front_switches_cleanly() {
    let mut p = proposal("pad1");
    p.source = StateSource::Vision;
    p.scenario = ScenarioKind::Uaf;
    p.turn = 25;
    let game = crate::StateCommitter::new("t", StateSource::Vision).commit(p).unwrap();
    let mut router = ScenarioRouter::new(BatchPolicy::default(), Watchdog::new(5000, 20000, 60000, 0));
    let scr = screen(SceneId::RaceEntry);

    // A recognized paddock with no preferred change can navigate without a registration ID.
    let cfg_auto = AppConfig::default();
    let mut ctrl = VisionRaceController::default();
    let (f1, m1) = mk_frame(1);
    let pad_obs = ObservedControls {
        paddock: Some(ObservedPaddock::PaddockView {
            current_style: RunningStyle::Late,
            front_runners: Some(1),
            change_button: (573, 747),
        }),
        paddock_navigation: Some(PaddockNavigation::ViewResults((186, 1080))),
        ..Default::default()
    };
    let ctx = ScenarioContext::new(&game, &scr, &cfg_auto, 0);
    let (nav, _) = ctrl.drive(&f1, &m1, &mut router, &ctx, &pad_obs, None, 0).unwrap();
    assert!(matches!(nav, ActionIntent::Tap { x: 186, y: 1080, .. }));
    router.note_nav_dispatched(SceneId::RaceEntry, None, 0, &nav);
    assert!(matches!(ctrl.drive(&f1, &m1, &mut router, &ctx, &pad_obs, None, 0).unwrap().0,
        ActionIntent::Wait { .. }));

    // 2. preferred_style = Front + single_front_style = Pace switches Front -> Pace when only 1 front runner!
    let mut cfg_sf = AppConfig::default();
    cfg_sf.races.preferred_style = RunningStyle::Front;
    cfg_sf.races.single_front_style = Some(RunningStyle::Pace);
    let pad_front = ObservedControls {
        paddock: Some(ObservedPaddock::PaddockView {
            current_style: RunningStyle::Front,
            front_runners: Some(1),
            change_button: (573, 747),
        }),
        paddock_navigation: Some(PaddockNavigation::GoToRace((515, 1080))),
        ..Default::default()
    };
    let (i1, _) = ctrl.drive(&f1, &m1, &mut router, &ScenarioContext::new(&game, &scr, &cfg_sf, 100), &pad_front, None, 100).unwrap();
    assert!(matches!(i1, ActionIntent::Tap { ref reason, .. } if reason == "open paddock strategy modal"));
    ctrl.note_dispatched(1, 100, &i1);

    let (f2, m2) = mk_frame(2);
    let mut modal_obs = ObservedControls {
        paddock: Some(ObservedPaddock::StyleModal {
            selected_style: None,
            style_buttons: vec![
                (RunningStyle::End, (128, 775)),
                (RunningStyle::Late, (278, 775)),
                (RunningStyle::Pace, (428, 775)),
                (RunningStyle::Front, (578, 775)),
            ],
            confirm_button: (518, 917),
        }),
        ..Default::default()
    };
    let (i2, _) = ctrl.drive(&f2, &m2, &mut router, &ScenarioContext::new(&game, &scr, &cfg_sf, 200), &modal_obs, None, 200).unwrap();
    assert!(matches!(i2, ActionIntent::Tap { x: 428, ref reason, .. } if reason == "select race running style"));
    ctrl.note_dispatched(2, 200, &i2);

    let (f3, m3) = mk_frame(3);
    assert!(matches!(ctrl.drive(&f3, &m3, &mut router, &ScenarioContext::new(&game, &scr, &cfg_sf, 300), &modal_obs, None, 300).unwrap().0, ActionIntent::Wait { .. }));
    if let Some(ObservedPaddock::StyleModal { selected_style, .. }) = &mut modal_obs.paddock {
        *selected_style = Some(RunningStyle::Pace);
    }
    let (i3, _) = ctrl.drive(&f3, &m3, &mut router, &ScenarioContext::new(&game, &scr, &cfg_sf, 300), &modal_obs, None, 300).unwrap();
    assert!(matches!(i3, ActionIntent::Tap { x: 518, y: 917, ref reason } if reason == "confirm race running style"));
    ctrl.note_dispatched(3, 300, &i3);

    let (f4, m4) = mk_frame(4);
    let ctx = ScenarioContext::new(&game, &scr, &cfg_sf, 400);
    assert!(matches!(ctrl.drive(&f4, &m4, &mut router, &ctx, &pad_front, None, 400).unwrap().0,
        ActionIntent::Tap { ref reason, .. } if reason == "open paddock strategy modal"));
    let mut pad_pace = pad_front;
    if let Some(ObservedPaddock::PaddockView { current_style, front_runners, .. }) = &mut pad_pace.paddock {
        *current_style = RunningStyle::Pace;
        *front_runners = Some(0);
    }
    let (nav, _) = ctrl.drive(&f4, &m4, &mut router, &ctx, &pad_pace, None, 400).unwrap();
    assert!(matches!(nav, ActionIntent::Tap { x: 515, y: 1080, .. }));
}

#[test]
fn race_list_cools_down_after_enter_and_modal_confirm_taps() {
    let catalog = test_catalog();
    let mut p = proposal("rc1");
    p.source = StateSource::Vision;
    p.scenario = ScenarioKind::Uaf;
    p.turn = 45;
    let game = crate::StateCommitter::new("t", StateSource::Vision).commit(p).unwrap();
    let mut cfg = AppConfig::default();
    cfg.races.enable_optional_g1 = true;
    let mut router = ScenarioRouter::new(BatchPolicy::default(), Watchdog::new(5000, 20000, 60000, 0));
    let mut ctrl = VisionRaceController::default();
    let scr = screen(SceneId::RaceEntry);
    let obs = ObservedControls {
        paid_race: Some(false),
        race_list: Some(mk_list(vec![mk_card("京都女子锦标赛", ObservedRaceGrade::G1, 2200, "草地", true, false, 780)], false)),
        ..Default::default()
    };

    let (f1, m1) = mk_frame(1);
    let (s1, _) = ctrl.drive(&f1, &m1, &mut router, &ScenarioContext::new(&game, &scr, &cfg, 0), &obs, Some(&catalog), 0).unwrap();
    assert!(matches!(s1, ActionIntent::Swipe { ref reason, .. } if reason == "scroll race list down"));
    ctrl.note_dispatched(1, 0, &s1);
    let (f1b, m1b) = mk_frame(2);
    let (s2, _) = ctrl.drive(&f1b, &m1b, &mut router, &ScenarioContext::new(&game, &scr, &cfg, 300), &obs, Some(&catalog), 300).unwrap();
    assert!(matches!(s2, ActionIntent::Swipe { ref reason, .. } if reason == "scroll race list up"));
    ctrl.note_dispatched(2, 300, &s2);
    let (f2, m2) = mk_frame(3);
    let (tap1, _) = ctrl.drive(&f2, &m2, &mut router, &ScenarioContext::new(&game, &scr, &cfg, 600), &obs, Some(&catalog), 600).unwrap();
    assert!(matches!(tap1, ActionIntent::Tap { ref reason, .. } if reason == "enter planned race"));
    ctrl.note_dispatched(3, 600, &tap1);

    let (f3, m3) = mk_frame(4);
    let (w1, _) = ctrl.drive(&f3, &m3, &mut router, &ScenarioContext::new(&game, &scr, &cfg, 1000), &obs, Some(&catalog), 1000).unwrap();
    assert!(matches!(w1, ActionIntent::Wait { ref reason, .. } if reason == "await race entry transition"));

    let (f4, m4) = mk_frame(5);
    let (tap2, _) = ctrl.drive(&f4, &m4, &mut router, &ScenarioContext::new(&game, &scr, &cfg, 1800), &obs, Some(&catalog), 1800).unwrap();
    assert!(matches!(tap2, ActionIntent::Tap { ref reason, .. } if reason == "enter planned race"));
    ctrl.note_dispatched(5, 1800, &ActionIntent::Tap { x: 1557, y: 2753, reason: "enter race".into() });

    let (f5, m5) = mk_frame(6);
    let (w2, _) = ctrl.drive(&f5, &m5, &mut router, &ScenarioContext::new(&game, &scr, &cfg, 2600), &obs, Some(&catalog), 2600).unwrap();
    assert!(matches!(w2, ActionIntent::Wait { ref reason, .. } if reason == "await race entry transition"));
}

#[test]
fn paddock_resolves_auto_running_style_from_style_aptitudes() {
    let mut p = proposal("p-auto");
    p.source = StateSource::Vision;
    p.turn = 34;
    let game = crate::StateCommitter::new("vm2", StateSource::Vision).commit(p).unwrap();
    let cfg = AppConfig::default(); // preferred_style = Auto
    let mut router = ScenarioRouter::new(BatchPolicy::default(), Watchdog::new(5000, 20000, 60000, 0));
    let mut ctrl = VisionRaceController::default();
    let scr = screen(SceneId::RaceEntry);
    let (f1, m1) = mk_frame(1);
    let paddock_obs = ObservedControls {
        paddock: Some(uma_vision::ObservedPaddock::PaddockView {
            current_style: uma_core::RunningStyle::Pace,
            front_runners: Some(2),
            change_button: (580, 740),
        }),
        ..Default::default()
    };
    let mut ctx = ScenarioContext::new(&game, &scr, &cfg, 1000);
    ctx.style_aptitudes = Some([4, 5, 7, 2]); // Late = S (7) > Pace (5)
    let (tap_open, _) = ctrl.drive(&f1, &m1, &mut router, &ctx, &paddock_obs, None, 1000).unwrap();
    assert!(matches!(tap_open, ActionIntent::Tap { x: 580, y: 740, .. }));
    ctrl.note_dispatched(1, 1000, &tap_open);

    let (f2, m2) = mk_frame(2);
    let modal_obs = ObservedControls {
        paddock: Some(uma_vision::ObservedPaddock::StyleModal {
            selected_style: None,
            style_buttons: vec![
                (uma_core::RunningStyle::Front, (580, 750)),
                (uma_core::RunningStyle::Pace, (430, 750)),
                (uma_core::RunningStyle::Late, (280, 750)),
                (uma_core::RunningStyle::End, (130, 750)),
            ],
            confirm_button: (520, 910),
        }),
        ..Default::default()
    };
    let mut ctx2 = ScenarioContext::new(&game, &scr, &cfg, 1200);
    ctx2.style_aptitudes = Some([4, 5, 7, 2]);
    let (tap_late, _) = ctrl.drive(&f2, &m2, &mut router, &ctx2, &modal_obs, None, 1200).unwrap();
    assert!(matches!(tap_late, ActionIntent::Tap { x: 280, y: 750, .. }));
}

#[test]
fn visual_goal_and_planned_entries_require_free_entry() {
    let mut p = proposal("price");
    p.scenario = ScenarioKind::Uaf;
    p.turn = 37;
    let game = crate::StateCommitter::new("test", StateSource::Vision).commit(p).unwrap();
    let mut cfg = AppConfig::default();
    cfg.races.enable_optional_g1 = true;
    let (frame, mapper) = mk_frame(1);
    let scr = screen(SceneId::RaceEntry);
    let ctx = ScenarioContext::new(&game, &scr, &cfg, 0);
    let mut router = ScenarioRouter::new(BatchPolicy::default(), Watchdog::new(5000, 20000, 60000, 0));
    let mut catalog = GameCatalog::default();
    catalog.set_races_for_test(vec![uma_brain::CatalogRaceCourse {
        id: 321, name: "春季杯".into(), surface: "草地".into(), distance: 1600,
        grade: "G1".into(), turns: vec![36], ..Default::default()
    }, uma_brain::CatalogRaceCourse {
        id: 322, name: "秋季杯".into(), surface: "草地".into(), distance: 2000,
        grade: "G1".into(), turns: vec![60], ..Default::default()
    }]);
    for goal in [true, false] {
        let mut ctrl = VisionRaceController::default();
        ctrl.sync_turn(&ctx);
        ctrl.list.coverage = ScanCoverage::Complete;
        let card = mk_card("春季杯", ObservedRaceGrade::G1, 1600, "草地", true, goal, 780);
        let mut obs = ObservedControls { race_list: Some(mk_list(vec![card], goal)), ..Default::default() };
        let mut entry = |obs: &ObservedControls| ctrl.drive(
            &frame, &mapper, &mut router, &ctx, obs, Some(&catalog), 0,
        ).unwrap().0;
        assert!(matches!(entry(&obs), ActionIntent::Wait { .. }));
        obs.paid_race = Some(true);
        assert!(matches!(entry(&obs), ActionIntent::Stop { reason } if reason == "paid_prompt"));
        obs.paid_race = Some(false);
        assert!(matches!(entry(&obs), ActionIntent::Tap { y: 1080, .. }));
        obs.race_list.as_mut().unwrap().selected_preview_name = Some("秋季杯".into());
        assert!(matches!(entry(&obs), ActionIntent::Wait { .. }));
        obs.race_list.as_mut().unwrap().selected_preview_name = None;
        obs.race_list.as_mut().unwrap().cards[0].name_ocr.clear();
        // The only race of a goal day needs no readable artwork.
        assert_eq!(matches!(entry(&obs), ActionIntent::Tap { y: 1080, .. }), goal);
    }
}

#[test]
fn visual_races_keep_unmatched_ids_and_unread_fan_rewards_unknown() {
    let mut catalog = GameCatalog::default();
    catalog.set_races_for_test(vec![uma_brain::CatalogRaceCourse {
        id: 42, name: "春季杯".into(), surface: "草地".into(), distance: 1600,
        grade: "G1".into(), turns: vec![36], ..Default::default()
    }]);
    let mut card = mk_card("秋季杯", ObservedRaceGrade::G1, 1600, "草地", true, false, 780);
    card.expected_fans = None;
    let mut rows = [ScannedRaceEntry::read(&card, 37, Some(&catalog))];
    assert_eq!(rows[0].catalog_id, None);
    let mut cfg = RaceScheduleConfig {
        enable_optional_g1: false, enable_fan_farming: false,
        ..Default::default()
    };
    assert!(choose_row(&rows, &cfg, &OfferContext { current_fans: Some(100), ..Default::default() }).unwrap().is_none());
    cfg.enable_optional_g1 = true;
    assert_eq!(choose_row(&rows, &cfg, &OfferContext::default()).unwrap_err(), OfferError::UnresolvedIdentity);
    card.name_ocr = "春季杯".into();
    rows[0] = ScannedRaceEntry::read(&card, 37, Some(&catalog));
    assert_eq!(choose_row(&rows, &cfg, &OfferContext { current_fans: Some(100), ..Default::default() }).unwrap_err(), OfferError::UnreadableReward);
    cfg.enable_optional_g1 = false;
    cfg.enable_fan_farming = true;
    cfg.target_fans = 1000;
    assert_eq!(choose_row(&rows, &cfg, &OfferContext::default()).unwrap_err(), OfferError::MissingFans);
    assert_eq!(choose_row(&rows, &cfg, &OfferContext { current_fans: Some(100), ..Default::default() }).unwrap_err(), OfferError::UnreadableReward);
    rows[0].expected_fans = Some(0);
    assert!(choose_row(&rows, &cfg, &OfferContext { current_fans: Some(100), ..Default::default() }).unwrap().is_some());
}

fn test_catalog() -> GameCatalog {
    let mut catalog = GameCatalog::default();
    catalog.set_races_for_test([
        (321, "全国泥地德比", "泥地", 2000),
        (322, "荣耀女神杯", "草地", 1600),
        (323, "京都女子锦标赛", "草地", 2200),
    ].into_iter().map(|(id, name, surface, distance)| uma_brain::CatalogRaceCourse {
        id, name: name.into(), surface: surface.into(), distance, ..Default::default()
    }).collect());
    catalog
}

#[test]
fn mandatory_goal_race_not_in_catalog_enters_when_free_and_blocks_if_paid() {
    use crate::runtime_tests::{proposal, screen};
    use crate::{StateCommitter, Watchdog};
    use uma_core::{AppConfig, StateSource};
    let mut p = proposal("debut");
    p.source = StateSource::Vision;
    p.turn = 12;
    let game = StateCommitter::new("t", StateSource::Vision).commit(p).unwrap();
    let cfg = AppConfig::default();
    let scr = screen(SceneId::RaceEntry);
    let ctx = ScenarioContext::new(&game, &scr, &cfg, 0);
    let mut router = ScenarioRouter::new(Default::default(), Watchdog::new(5000, 20000, 60000, 0));
    let mut ctrl = VisionRaceController::default();
    let (f, m) = mk_frame(1);
    let list = mk_list(vec![mk_card("初级新人战", ObservedRaceGrade::Maiden, 2000, "草地", true, true, 780)], true);
    let catalog = test_catalog();
    let paid = ObservedControls { paid_race: Some(true), race_list: Some(list.clone()), ..Default::default() };
    let (w, _) = ctrl.drive(&f, &m, &mut router, &ctx, &paid, Some(&catalog), 0).unwrap();
    assert!(matches!(w, ActionIntent::Wait { ref reason, .. } if reason == "await verified race identity"));
    let free = ObservedControls { paid_race: Some(false), race_list: Some(list), ..Default::default() };
    let (go, _) = ctrl.drive(&f, &m, &mut router, &ctx, &free, Some(&catalog), 0).unwrap();
    assert!(matches!(go, ActionIntent::Tap { ref reason, .. } if reason == "enter goal race"));
}

#[path = "vision_race/regressions.rs"]
mod regressions;

#[test]
fn races_with_one_course_line_are_told_apart_by_their_own_characters() {
    let course = |id, name: &str| uma_brain::CatalogRaceCourse {
        id, name: name.into(), turns: vec![33], grade: "GⅠ".into(), surface: "草地".into(), distance: 2400,
        track: "东京赛场".into(), ..Default::default()
    };
    let mut db = GameCatalog::default();
    db.set_races_for_test(vec![course(1009, "奥克斯"), course(1010, "东京优骏（全国德比）")]);
    let read = |title: &str| {
        let mut card = mk_card(title, ObservedRaceGrade::G1, 2400, "草地", true, false, 195);
        card.track_prefix = Some("东京".into());
        match_card_to_catalog(&card, 34, &db)
    };
    assert_eq!(read("奥克期"), Some(1009));
    assert_eq!(read("全国德比东京优駿"), Some(1010));
    for unclear in ["期", "奥国德比"] {
        assert_eq!(read(unclear), None, "{unclear}");
    }
}

#[test]
fn a_goal_race_is_entered_past_its_locked_ordinary_twin() {
    let mut p = proposal("twin");
    p.scenario = ScenarioKind::Uaf;
    p.turn = 56;
    let game = crate::StateCommitter::new("test", StateSource::Vision).commit(p).unwrap();
    let cfg = AppConfig::default();
    let (frame, mapper) = mk_frame(1);
    let scr = screen(SceneId::RaceEntry);
    let ctx = ScenarioContext::new(&game, &scr, &cfg, 0);
    let mut router = ScenarioRouter::new(BatchPolicy::default(), Watchdog::new(5000, 20000, 60000, 0));
    let mut catalog = GameCatalog::default();
    catalog.set_races_for_test(vec![uma_brain::CatalogRaceCourse {
        id: 1006, name: "天王奖（春）".into(), surface: "草地".into(), distance: 3200,
        grade: "GⅠ".into(), turns: vec![55], ..Default::default()
    }]);
    let twin = |goal, y| mk_card("天王奖春", ObservedRaceGrade::G1, 3200, "草地", goal, goal, y);
    let obs = ObservedControls {
        race_list: Some(mk_list(vec![twin(true, 780), twin(false, 934)], true)), paid_race: Some(false), ..Default::default()
    };
    let mut ctrl = VisionRaceController::default();
    ctrl.sync_turn(&ctx);
    let (intent, _) = ctrl.drive(&frame, &mapper, &mut router, &ctx, &obs, Some(&catalog), 0).unwrap();
    assert!(matches!(intent, ActionIntent::Tap { y: 1080, .. }), "{intent:?}");
}
