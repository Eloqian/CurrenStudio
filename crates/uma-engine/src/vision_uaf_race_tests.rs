use super::*;
use crate::vision_uaf_state::{UafRaceResult, VisionUafHistory};
use uma_vision::ObservedRaceGrade::*;

#[test]
fn dated_plan_projects_the_selected_course_and_scores_the_actual_receipt() {
    let cat = catalog();
    let cfg = RaceScheduleConfig {
        target_races_by_turn: [(15, 1), (26, 1), (32, 2), (33, 1)].into(),
        ..Default::default()
    };
    let schedule = build_uaf_race_schedule(&cfg, Some(&cat), &[(26, None)]);
    assert_eq!(schedule.slot_type[15], 2);
    assert_eq!(schedule.slot_type[26], 1);
    assert_eq!(schedule.slot_type[32], 2);
    assert_eq!(schedule.slot_type[33], 0); // The catalog has no race 1 on this date.
    assert_eq!((schedule.grade[32], schedule.distance_type[32], schedule.surface[32]), (2, 2, 2));

    let mut history = VisionUafHistory::default();
    history.record_race(event(16, 1, G1, 1));
    history.record_race(event(27, 1, G1, 1)); // Mandatory takes precedence.
    let counts = |history: &VisionUafHistory| {
        let mut input = UafTurnInput { turn: 34, ..Default::default() };
        history.project_races(&mut input, &schedule, &cfg, Some(&cat));
        (input.requested_races_hit, input.requested_races_missed)
    };
    assert_eq!(counts(&history), (1, 0));
    history.non_race_turns |= 1 << 32;
    assert_eq!(counts(&history), (1, 1));
    history.record_race(event(33, 1, G1, 1));
    assert_eq!(counts(&history), (1, 1)); // Same venue date, different race.
    history.record_race(event(33, 2, G2, 2));
    assert_eq!(counts(&history), (2, 0)); // Participation counts even on a loss.
}

/// 25 December, turn 60: a race that was skipped stayed requested for today, and the search refused.
#[test]
fn a_turn_that_is_asked_about_has_no_race_of_ours() {
    let cat = catalog();
    let cfg = RaceScheduleConfig { target_races_by_turn: [(32, 2)].into(), skip_won_repeats: true, ..Default::default() };
    let mut tr = tracker();
    let mut slot = |turn| {
        tr.bundle.as_mut().unwrap().turn = turn;
        tr.build_uaf_output_with_static(&cfg, Some(&cat), None, Default::default()).unwrap().0.schedule.unwrap().slot_type[32]
    };
    assert_eq!([slot(32), slot(33), slot(34)], [2, 3, 2]);
}

#[test]
fn shipped_cn_courses_match_the_nineteen_dated_requests() {
    let files = crate::runtime_tests::game_data_files();
    let db = uma_brain::game_data::GameData::decode(&files).unwrap().catalog;
    let requests = [
        (22, 1022, 1000, 1600), (23, 1024, 1000, 2000), (30, 1005, 4500, 2000),
        (32, 1007, 5000, 1600), (33, 1010, 6000, 2400), (35, 1012, 20000, 2200),
        (43, 1015, 7500, 3000), (44, 1017, 10000, 2200), (45, 1018, 15000, 1600),
        (47, 1023, 25000, 2500), (53, 1003, 20000, 2000), (55, 1006, 20000, 3200),
        (56, 1008, 10000, 1600), (58, 1011, 15000, 1600), (59, 1012, 20000, 2200),
        (67, 1016, 20000, 2000), (68, 1017, 10000, 2200), (69, 1019, 25000, 2400),
        (71, 1023, 25000, 2500),
    ];
    let cfg = RaceScheduleConfig {
        target_races_by_turn: requests.map(|(day, id, _, _)| (day, id)).into(),
        ..Default::default()
    };
    assert_eq!(uma_brain::resolve_planned_race_turns(&cfg, ScenarioKind::Uaf, Some(&db)),
        requests.map(|(day, _, _, _)| day));
    let schedule = build_uaf_race_schedule(&cfg, Some(&db), &[(11, None)]);
    assert_eq!(schedule.slot_type.iter().filter(|&&slot| slot == 2).count(), 19);
    for (day, id, fans, meters) in requests {
        assert_eq!(uma_brain::race_planner::scheduled_target(&cfg, &db, day), Some(id));
        let course = db.race_by_id(id).unwrap();
        assert_eq!((course.required_fans, course.distance), (fans, meters));
        let i = usize::from(day);
        assert_eq!((schedule.slot_type[i], schedule.grade[i], schedule.surface[i]), (2, 1, 1));
        assert_eq!(schedule.distance_type[i], race_distance_code("", meters));
    }
    for (day, id, fans, meters) in [(51, 1001, 12000, 1600), (53, 1002, 15000, 1200), (30, 1004, 4500, 1600)] {
        let course = db.race_by_id(id).unwrap();
        assert!(course.turns.contains(&day));
        assert_eq!((course.required_fans, course.distance), (fans, meters));
    }
}

fn event(turn: u16, id: u32, grade: uma_vision::ObservedRaceGrade, rank: u8) -> UafRaceResult {
    UafRaceResult {
        turn,
        rank,
        entry: Some((id, Some(grade))),
    }
}

#[test]
fn race_replay_uses_per_date_catalog_entry_rank_and_actual_targets() {
    let config = RaceScheduleConfig {
        target_races_by_turn: [(32, 2)].into(),
        ..Default::default()
    };
    let cat = catalog();
    let schedule = build_uaf_race_schedule(&config, Some(&cat), &[(26, None)]);
    let mut h = VisionUafHistory::default();
    let project = |hist: &VisionUafHistory| {
        let mut inp = UafTurnInput {
            turn: 34,
            ..Default::default()
        };
        hist.project_races(&mut inp, &schedule, &config, Some(&cat));
        inp
    };
    h.record_race(event(16, 1, G1, 2));
    h.record_race(event(27, 1, G1, 1));
    h.record_race(event(33, 2, G2, 1));
    let input = project(&h);
    assert_eq!(
        (input.requested_races_hit, input.requested_races_missed),
        (1, 0)
    );
    assert_eq!(
        (input.g1_wins, input.g2g3_wins, input.race_losses),
        (1, 1, 1)
    );
    assert_eq!(
        (input.affinity_score, input.consecutive_race_turns),
        (4.5, 1)
    );
    h.record_race(event(33, 1, G1, 1));
    let input = project(&h);
    assert_eq!(
        (input.requested_races_hit, input.requested_races_missed),
        (0, 1)
    );
    assert_eq!(input.g1_wins, 2);
    for r in [
        event(33, 900033, G1, 1),
        event(33, 2, G1, 1),
        UafRaceResult {
            turn: 33,
            rank: 1,
            entry: None,
        },
    ] {
        h.record_race(r);
        assert_eq!((project(&h).g1_wins, project(&h).g2g3_wins), (1, 0), "no such race that day");
    }
    h.record_race(event(33, 2, G2, 3));
    h.record_race(event(16, 2, G2, 1));
    assert_eq!(project(&h).g2g3_wins, 0, "wrong date");
    h.record_race(event(16, 1, G1, 1));
    let input = project(&h);
    assert_eq!(
        (
            input.requested_races_hit,
            input.race_losses,
            input.g2g3_wins
        ),
        (1, 1, 0)
    );
}

#[test]
fn restored_history_excludes_finals_and_does_not_reuse_the_board() {
    let mut h = tracker().uaf.history;
    h.non_race_turns = 1 << 69;
    h.record_race(event(74, 900074, G1, 1));
    h.consulted_steps_this_turn = 1;
    let checkpoint = h.checkpoint(75);
    assert!(checkpoint.valid_checkpoint(75));
    assert!(!checkpoint.valid_checkpoint(74));
    let persisted = serde_json::to_vec(&checkpoint).unwrap();
    let loaded: VisionUafHistory = serde_json::from_slice(&persisted).unwrap();
    assert_eq!(loaded, checkpoint);
    assert_eq!(loaded.consulted_steps_this_turn, 1);
    assert_eq!(loaded.training_colors, [None; 5]);
    assert_eq!(loaded.consultations_remaining, None);
    let mut input = UafTurnInput {
        turn: 75,
        ..Default::default()
    };
    let sched = build_uaf_race_schedule(&Default::default(), None, &[]);
    loaded.project_races(&mut input, &sched, &Default::default(), None);
    assert_eq!(
        (
            input.affinity_score,
            input.g1_wins,
            input.consecutive_race_turns
        ),
        (0., 0, 1)
    );
}

#[test]
fn infirmary_requires_an_adjacent_hud_and_positive_recovery() {
    use crate::vision_career_uaf::{advance_uaf_turn, note_uaf_dispatched};
    for (after, turn, recovered) in [
        (None, 17, false),
        (Some(true), 17, false),
        (Some(false), 18, false),
        (Some(false), 17, true),
    ] {
        let mut tr = tracker();
        let b = tr.bundle.as_mut().unwrap();
        b.turn = 16;
        b.illness = Some(true);
        let tap = ActionIntent::Tap {
            x: 1,
            y: 2,
            reason: "visit infirmary".into(),
        };
        note_uaf_dispatched(&mut tr, 16, &tap, &[]);
        assert_eq!(tr.uaf.history.non_race_turns, 0);
        advance_uaf_turn(
            &mut tr,
            16,
            turn,
            &ObservedControls {
                illness: after,
                ..Default::default()
            },
        );
        assert_eq!(tr.uaf.history.non_race_turns & (1 << 15) != 0, recovered);
    }
}

#[test]
fn uaf_sweep_preserves_direct_evidence_against_a_rainbow() {
    let mut tr = tracker();
    let detail = ObservedTileDetail {
        slot: 0,
        partners: vec![uma_vision::ObservedPartner {
            occupied: true,
            card_type: Some(0),
            bond_pct: Some(85),
            is_rainbow: Some(false),
            ..Default::default()
        }],
        ..Default::default()
    };
    tr.record_swept_tile(0, detail, None, Default::default());
    let b = tr.bundle.as_ref().unwrap();
    assert_eq!(
        b.tiles[0].as_ref().unwrap().partners[0].is_rainbow,
        Some(false)
    );
}

fn annual_calendar() -> GameCatalog {
    let mut cat = catalog();
    cat.set_races_for_test(
        [(35, 1012), (44, 1017), (47, 1023), (35, 9000)]
            .into_iter()
            .map(|(day, id)| uma_brain::CatalogRaceCourse {
                id, grade: "G1".into(), surface: "turf".into(), distance: 2200,
                turns: vec![day, day + 24], ..Default::default()
            })
            .collect(),
    );
    cat
}

#[test]
fn repeat_filter_requires_accepted_first_place_exact_date_and_verified_catalog_id() {
    let cat = annual_calendar();
    for (date, id) in [(35, 1012), (44, 1017), (47, 1023)] {
        let mut cfg = RaceScheduleConfig {
            target_races_by_turn: [(date, id), (date + 24, id)].into(),
            ..Default::default()
        };
        let mut h = VisionUafHistory::default();
        h.record_race(event(date + 1, id, G1, 1));
        h.project_repeat_wins(&mut cfg, Some(&cat), date + 2);
        assert_eq!(cfg.dated_target(date + 24), Some(id)); // opt-in only
        cfg.skip_won_repeats = true;
        h.project_repeat_wins(&mut cfg, Some(&cat), date + 1);
        assert_eq!(cfg.dated_target(date + 24), Some(id)); // not in the past
        h.project_repeat_wins(&mut cfg, None, date + 2);
        assert_eq!(cfg.dated_target(date + 24), Some(id));
        let restored: VisionUafHistory = serde_json::from_value(serde_json::to_value(h.checkpoint(date + 2)).unwrap()).unwrap();
        restored.project_repeat_wins(&mut cfg, Some(&cat), date + 2);
        assert_eq!(cfg.dated_target(date), Some(id));
        assert_eq!(cfg.dated_target(date + 24), None);
        assert_eq!(build_uaf_race_schedule(&cfg, Some(&cat), &[]).slot_type[usize::from(date+24)], 3);
        assert_eq!(build_uaf_race_schedule(&cfg, Some(&cat), &[((date+24) as u8, None)]).slot_type[usize::from(date+24)], 1);
        let saved = serde_json::to_value(&cfg).unwrap();
        assert!(saved.get("completed_repeats").is_none());
        assert_eq!(saved["target_races_by_turn"][(date+24).to_string()], id);
        for receipt in [
            event(date + 1, id, G1, 2), event(date + 1, id, G2, 1),
            event(date + 1, 9000, G1, 1), event(date + 1, 900036, G1, 1),
            event(date, id, G1, 1), UafRaceResult { turn: date + 1, rank: 1, entry: None },
        ] {
            let mut hist = VisionUafHistory::default();
            hist.record_race(receipt);
            hist.project_repeat_wins(&mut cfg, Some(&cat), date + 2);
            assert_eq!(cfg.dated_target(date + 24), Some(id));
        }
    }
}

#[test]
fn a_won_repeat_leaves_the_plan_and_the_calendar_of_the_network() {
    let catalog = std::sync::Arc::new(annual_calendar());
    let mut cfg = uma_core::AppConfig::default();
    cfg.races.target_races_by_turn.insert(59, 1012);
    cfg.races.enable_optional_g1 = true;
    cfg.races.enable_fan_farming = true;
    cfg.races.target_fans = 120_000;
    cfg.races.skip_won_repeats = true;
    let mut g = game();
    g.turn = 60;
    let mut tr = tracker();
    let b = tr.bundle.as_mut().unwrap();
    b.turn = g.turn;
    b.run_id.clone_from(&g.identity.run_id);
    b.source_epoch = g.identity.source_epoch;
    b.instance_id.clone_from(&g.identity.instance_id);
    let mut frame = cfg.clone();
    let mut apt = crate::vision_aptitudes::AptitudeTracker::default();
    let bind = crate::runtime_solve::bind_uaf_dates;
    bind(&g, &tr, &apt, &mut frame.races, Some(&catalog));
    assert_eq!(frame.races.dated_target(59), Some(1012));
    tr.uaf.history.record_race(event(36, 1012, G1, 1));
    bind(&g, &tr, &apt, &mut frame.races, Some(&catalog));
    let spec = uma_brain::compile_objective(&cfg.training);
    assert!(uma_brain::resolve_planned_race_turns(&frame.races, ScenarioKind::Uaf, Some(&catalog)).is_empty());
    assert_eq!(uma_brain::race_planner::scheduled_target(&frame.races, &catalog, 59), None);
    assert!(!uma_brain::race_planner::optional_race_due(ScenarioKind::Uaf, 59, &frame.races, Some(&catalog), Some(1)));
    let (input, _, _) = tr.build_uaf_output_with_static(&frame.races, Some(&catalog), None, Default::default()).unwrap();
    assert_eq!(input.schedule.as_ref().unwrap().slot_type[59], 3);
    let buf = uma_brain::encode_uaf_nn_v2(&input, &spec, &uma_brain::legal_action_mask(&input));
    assert_eq!((buf[625+59], buf[1019]), (0., 0.));
    let mut history = tr.uaf.history.checkpoint(60);
    history.non_race_turns |= 1 << 59;
    let mut later = UafTurnInput { turn: 61, ..Default::default() };
    history.project_races(&mut later, input.schedule.as_ref().unwrap(), &frame.races, Some(&catalog));
    assert_eq!(later.requested_races_missed, 0);
    g.identity.source_epoch.0 += 1;
    bind(&g, &tr, &apt, &mut frame.races, Some(&catalog));
    assert_eq!(frame.races.dated_target(59), Some(1012));
    assert_eq!(cfg.races.dated_target(59), Some(1012));

    // Disqualified surface aptitude also drops turn 59 from UAF objective & schedule.
    frame.races.min_surface_aptitude_grade = Some('D');
    apt.record_visual(&g.identity, 1, None, uma_core::AptitudeProvenance::VisualStatusPanel, uma_core::ObservedFullAptitudes {
        surface: [Some(0), Some(0)], distance: [Some(6); 4], strategy: [Some(6); 4],
    });
    bind(&g, &tr, &apt, &mut frame.races, Some(&catalog));
    assert_eq!(frame.races.dated_target(59), None);
}

#[test]
fn a_story_date_carries_its_own_race_and_not_the_best_one_held() {
    let db = uma_brain::game_data::GameData::decode(&crate::runtime_tests::game_data_files()).unwrap().catalog;
    let story = &db.trainee_goals(101601).unwrap().races;
    let schedule = build_uaf_race_schedule(&Default::default(), Some(&db), story);
    let on = |day: usize| (schedule.slot_type[day], schedule.grade[day], schedule.distance_type[day]);
    assert_eq!(on(53), (1, 2, 4), "a long GⅡ on the date of a short GⅠ");
    assert_eq!([on(30), on(43), on(69)], [(1, 1, 3), (1, 1, 4), (1, 1, 3)]);
}
