use super::*;
use crate::CatalogRaceCourse;
use uma_core::{CommitSeq, SnapshotIdentity, SourceEpoch};

fn offer(race_id: u32, grade: RaceGrade, expected_fans: u32) -> RaceOffer {
    RaceOffer {
        race_id,
        grade,
        expected_fans,
        name: String::new(),
        target: None,
    }
}

#[test]
fn dated_requests_match_catalog_and_do_not_expand_other_optional_policies() {
    let mut db = GameCatalog::default();
    db.set_races_for_test(vec![
        CatalogRaceCourse { id: 10, turns: vec![34, 58], required_fans: 500,
            grade: "G1".into(), ..Default::default() },
        CatalogRaceCourse { id: 11, turns: vec![33, 58], ..Default::default() },
    ]);
    let cfg = RaceScheduleConfig {
        target_races_by_turn: BTreeMap::from([(33, 10), (58, 10), (69, 99)]),
        target_fans: 1_000,
        min_surface_aptitude_grade: Some('D'),
        min_distance_aptitude_grade: Some('C'),
        ..Default::default()
    };
    let due = |day, fans| optional_race_due(ScenarioKind::Uaf, day, &cfg, Some(&db), fans);
    assert_eq!(resolve_planned_race_turns(&cfg, ScenarioKind::Uaf, Some(&db)), [58]);
    assert!(!due(33, None) && !due(34, Some(0)) && !due(69, None));
    assert!(due(58, None) && due(58, Some(499)), "races since the last list can have added fans");

    let mut ctx = RaceTurnContext {
        scenario: Some(ScenarioKind::Uaf), turn: 59,
        current_fans: 500, needs_first_win: Some(true),
        available_races: vec![offer(11, RaceGrade::Maiden, 1_000), offer(10, RaceGrade::G1, 500)],
        ..Default::default()
    };
    let select = |ctx: &RaceTurnContext| RacePlanner::plan_with_catalog(ctx, &cfg, Some(&db)).race_id;
    assert_eq!(select(&ctx), None);
    ctx.surface_distance_aptitudes.insert(10, (grade_value('D'), grade_value('C')));
    assert_eq!(select(&ctx), Some(10));
    assert_eq!(RacePlanner::plan(&ctx, &cfg).race_id, None);
    ctx.current_fans = 499;
    assert_eq!(select(&ctx), None);
    ctx.is_goal_race_turn = true;
    ctx.goal_race_id = Some(11);
    assert_eq!(select(&ctx), Some(11));
}

#[test]
fn dated_suitability_keeps_unread_letters_distinct_from_failed_floors() {
    let cfg = RaceScheduleConfig {
        min_surface_aptitude_grade: Some('D'), min_distance_aptitude_grade: Some('C'),
        ..Default::default()
    };
    let check = |surface, distance| dated_aptitude(&cfg, surface, distance, Some(1));
    assert_eq!(check(grade_value('D'), grade_value('C')), Some(true));
    assert_eq!(check(grade_value('E'), None), Some(false));
    assert_eq!(check(None, grade_value('D')), Some(false));
    assert_eq!(check(None, grade_value('C')), None);
    assert_eq!(check(grade_value('D'), None), None);
    // The list has a star from B on, so two of them prove these floors and no higher one.
    assert_eq!(dated_aptitude(&cfg, None, None, Some(2)), Some(true));
    assert_eq!(dated_aptitude(&cfg, grade_value('E'), None, Some(2)), Some(false));
    let strict = RaceScheduleConfig { min_distance_aptitude_grade: Some('A'), ..cfg.clone() };
    assert_eq!(dated_aptitude(&strict, None, None, Some(2)), None);
}

#[test]
fn first_win_is_scoped_and_overrides_optional_targets_until_won() {
    let mut id = SnapshotIdentity {
        instance_id: "instance".into(),
        run_id: "race".into(),
        source_epoch: SourceEpoch(1),
        commit_seq: CommitSeq(1),
    };
    let mut tracker = FirstWinTracker::default();
    tracker.record_result(&id, 12, None);
    assert_eq!(tracker.outstanding(&id), None);
    tracker.record_result(&id, 12, Some(3));
    id.commit_seq = CommitSeq(2);
    let mut ctx = RaceTurnContext {
        turn: 14,
        needs_first_win: tracker.outstanding(&id),
        available_races: vec![offer(1, RaceGrade::G1, 10_000)],
        ..Default::default()
    };
    let cfg = RaceScheduleConfig {
        enable_optional_g1: true,
        ..Default::default()
    };
    assert!(!RacePlanner::plan(&ctx, &cfg).enter_race);
    ctx.available_races.push(offer(2, RaceGrade::Maiden, 100));
    assert_eq!(RacePlanner::plan(&ctx, &cfg).race_id, Some(2));
    tracker.record_result(&id, 14, Some(1));
    tracker.record_result(&id, 15, Some(2));
    ctx.needs_first_win = tracker.outstanding(&id);
    assert_eq!(ctx.needs_first_win, Some(false));
    assert_eq!(RacePlanner::plan(&ctx, &cfg).race_id, Some(1));
    id.run_id = "other".into();
    assert_eq!(tracker.outstanding(&id), None);
}

#[test]
fn optional_visit_requires_a_legal_g1_date_or_observed_fan_deficit() {
    let mut catalog = GameCatalog::default();
    catalog.set_races_for_test(vec![CatalogRaceCourse {
        id: 1,
        grade: "GⅠ".into(),
        turns: vec![20, 40],
        required_fans: 100,
        ..Default::default()
    }]);
    let mut cfg = RaceScheduleConfig {enable_optional_g1:true,enable_fan_farming:true,..Default::default()};
    let visit = |cfg: &RaceScheduleConfig, date, fans| {
        optional_race_due(ScenarioKind::Uaf, date, cfg, Some(&catalog), fans)
    };
    assert!(visit(&cfg, 20, Some(100)));
    assert!(!visit(&cfg, 21, Some(100)));
    assert!(!visit(&cfg, 21, None), "no target typed yet");
    cfg.enable_optional_g1 = false;
    cfg.target_fans = 200;
    assert!(visit(&cfg, 21, None), "only the list prints the count");
    assert!(!visit(&cfg, 20, Some(200)));
    assert!(visit(&cfg, 21, Some(100)));
    assert!(!optional_race_due(
        ScenarioKind::Uaf,
        72,
        &cfg,
        Some(&catalog),
        Some(100)
    ));
}

#[test]
fn suitability_marks_never_prove_a_letter_floor() {
    let mut cfg = RaceScheduleConfig {
        smart_optional_race: true,
        ..Default::default()
    };
    assert!(meets_aptitude(&cfg, None, Some(2)));
    assert!(!meets_aptitude(&cfg, Some(4), Some(2)));
    for floor in ['E', 'B', 'A', 'S'] {
        cfg.min_aptitude_grade = Some(floor);
        for marks in [None, Some(0), Some(1), Some(2)] {
            assert!(!meets_aptitude(&cfg, None, marks));
        }
        assert!(meets_aptitude(&cfg, grade_value('S'), None));
    }
    cfg.min_aptitude_grade = Some('B');
    assert!(!meets_aptitude(&cfg, grade_value('C'), Some(2)));
}

#[test]
fn the_finals_style_applies_on_the_finals_turns_only() {
    use ScenarioKind::Uaf;
    let cfg = RaceScheduleConfig {
        preferred_style: RunningStyle::Front,
        finals_style: Some(RunningStyle::Late),
        ..Default::default()
    };
    for (scenario, turn, finals) in [
        (Uaf, 1, false), (Uaf, 78, true), (Uaf, 79, false),
        (Uaf, 72, false),
        (Uaf, 73, true),
    ] {
        let ctx = RaceTurnContext {
            scenario: Some(scenario),
            turn,
            ..Default::default()
        };
        assert_eq!(is_finals_turn(scenario, turn), finals);
        assert_eq!(
            RacePlanner::plan(&ctx, &cfg).resolved_style == RunningStyle::Late,
            finals
        );
    }
}
