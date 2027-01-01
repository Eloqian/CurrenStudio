//! A career goal that counts finishes, as the player is told about it.
use super::*;
use uma_core::{AptitudeProvenance, ObservedFullAptitudes, ScenarioKind};
use uma_vision::{ObservedRaceCard, ObservedRaceGrade, ObservedRaceList, VisionTurnObservation};

struct Session {
    follow: FollowSession,
    rt: RuntimeController,
    grades_read: bool,
    cfg: AppConfig,
}

impl Session {
    /// 待兼唐怀瑟 needs one GⅠ in the first five by turn 24.
    fn new() -> Self {
        let mut rt = RuntimeController::from_config(&AppConfig::default());
        rt.catalog = Some(Arc::new(crate::runtime_tests::data_with_effectless_card().catalog));
        rt.vision_tracker.uma_id = Some(106201);
        rt.vision_tracker.known_fans = Some(1700);
        Self { follow: FollowSession::default(), rt, grades_read: true, cfg: AppConfig::default() }
    }

    fn page(&mut self, turn: u16, scene: SceneId, mut controls: ObservedControls) -> FollowStatus {
        let mut p = crate::runtime_tests::proposal("goal");
        (p.scenario, p.max_turn, p.turn) = (ScenarioKind::Uaf, 78, turn);
        let game = crate::StateCommitter::new("test", uma_core::StateSource::Vision).commit(p).unwrap();
        controls.hud_turn = Some(VisionTurnObservation { turn: Some(turn), ..Default::default() });
        self.rt.vision_tracker.observe_frame(
            &game.identity.instance_id, game.identity.source_epoch, &game.identity.run_id, ScenarioKind::Uaf, scene, &controls,
        );
        if self.grades_read {
            self.rt.aptitudes.record_visual(&game.identity, turn, None, AptitudeProvenance::VisualStatusPanel, ObservedFullAptitudes {
                surface: [Some(6), Some(1)], distance: [Some(1), Some(4), Some(6), Some(6)], strategy: [Some(6); 4],
            });
        }
        self.follow.observe(&mut self.rt, &game, scene, &controls, &self.cfg, None).status
    }
}

#[test]
fn the_player_sees_the_goal_and_its_count_and_decides_about_the_race() {
    let mut session = Session::new();
    let goal = |done| Some(FollowGoal { grade: uma_core::RaceGrade::G1, rank: 5, count: 1, done, deadline: 24 });
    let status = session.page(13, SceneId::CultivationLobby, ObservedControls::default());
    assert_eq!((status.goal, status.advice), (goal(Some(0)), None), "no race of turn 13 helps, and her fans open the GⅠ of turn 23");
    // Nobody saw the turns in between.
    let status = session.page(23, SceneId::CultivationLobby, ObservedControls::default());
    assert_eq!(status.goal, goal(None));
    assert_eq!((status.advice, status.goal_due), (None, Some(GoalDue::Places)));

    let card = |name: &str, grade, distance, y| ObservedRaceCard {
        name_ocr: name.into(), grade: Some(grade), surface: Some("草地".into()), distance_m: Some(distance), distance_type: None,
        track_prefix: None, expected_fans: Some(1000), expected_points: None, aptitude_stars: 0, aptitude_marks: Some(1),
        surface_grade: None, distance_grade: None, is_selected: false, is_goal: false, is_reserved: false,
        is_unavailable: false, tap_center: (360, y),
    };
    let list = ObservedRaceList {
        current_fans: Some(1700), goal_fans_remaining: None, is_race_day: false, selected_preview_name: None,
        cards: vec![card("石楠花奖", ObservedRaceGrade::PreOp, 2000, 800), card("朝日杯未来锦标赛", ObservedRaceGrade::G1, 1600, 940)],
        unread_card: false, enter_button: None, back_button: None, list_rect_px: None, scroll_strip_px: None,
    };
    let status = session.page(23, SceneId::RaceEntry, ObservedControls { race_list: Some(list), ..Default::default() });
    assert_eq!((status.advice, status.next, status.missing), (None, None, vec![]), "no race is picked for her");

    let json = serde_json::to_value(goal(None)).unwrap();
    assert_eq!(json, serde_json::json!({"grade": "g1", "rank": 5, "count": 1, "done": null, "deadline": 24}));
    // The next goal is a fixed race.
    assert_eq!(session.page(25, SceneId::CultivationLobby, ObservedControls::default()).goal, None);
}

fn offers(fans: u32) -> ObservedControls {
    let card = ObservedRaceCard {
        name_ocr: "京都新闻杯".into(), grade: Some(ObservedRaceGrade::G2), surface: Some("草地".into()), distance_m: Some(2200), distance_type: None,
        track_prefix: None, expected_fans: Some(5400), expected_points: None, aptitude_stars: 2, aptitude_marks: Some(2),
        surface_grade: None, distance_grade: None, is_selected: false, is_goal: false, is_reserved: false,
        is_unavailable: false, tap_center: (360, 800),
    };
    ObservedControls {
        race_list: Some(ObservedRaceList {
            current_fans: Some(fans), goal_fans_remaining: None, is_race_day: false, selected_preview_name: None, cards: vec![card],
            unread_card: false, enter_button: None, back_button: None, list_rect_px: None, scroll_strip_px: None,
        }),
        ..Default::default()
    }
}

/// 26 December, turn 29: a race for the goal hid the best training of the career.
#[test]
fn a_goal_that_runs_out_of_days_leaves_the_turn_to_the_trainings() {
    let mut session = Session::new();
    let lobby = session.page(23, SceneId::CultivationLobby, ObservedControls::default());
    assert_eq!((lobby.phase, lobby.goal_due, lobby.advice), (FollowPhase::Collecting, Some(GoalDue::Places), None));
    assert!(lobby.missing.iter().any(|m| m.blocking), "the trainings are asked for");
    let trainings = session.page(23, SceneId::Training, ObservedControls::default());
    assert_eq!((trainings.goal_due, trainings.advice), (Some(GoalDue::Places), None));
    assert_eq!(session.page(24, SceneId::EventChoice, ObservedControls::default()).goal_due, None);
}

/// A lit infirmary used to take the whole turn, and the trainings went unjudged until she was cured.
#[test]
fn an_illness_is_a_reminder_that_leaves_the_turn_to_the_trainings() {
    let mut session = Session::new();
    let controls = || ObservedControls { infirmary_button: Some((90, 1100)), ..Default::default() };
    let healthy = session.page(23, SceneId::CultivationLobby, controls());
    session.rt.vision_tracker.bundle.as_mut().unwrap().illness = Some(true);
    let status = session.page(23, SceneId::CultivationLobby, controls());
    assert_eq!((status.infirmary, status.goal_due), (true, Some(GoalDue::Places)));
    assert_eq!(status, FollowStatus { infirmary: true, ..healthy }, "nothing else changes");
    let trainings = session.page(23, SceneId::Training, ObservedControls::default());
    assert_eq!((trainings.infirmary, trainings.advice), (true, None));
    assert!(!session.page(23, SceneId::EventChoice, ObservedControls::default()).infirmary);
    assert!(!session.page(24, SceneId::CultivationLobby, ObservedControls::default()).infirmary, "a new turn is read anew");
}

/// 玉藻十字 needs four finishes by turn 49. Nobody knows her fans before the list is opened.
#[test]
fn unread_fans_remind_of_nothing_and_the_list_picks_no_race() {
    let mut session = Session::new();
    (session.rt.vision_tracker.uma_id, session.rt.vision_tracker.known_fans) = (Some(102101), None);
    let lobby = session.page(30, SceneId::CultivationLobby, ObservedControls::default());
    assert_eq!((lobby.advice, lobby.goal_due), (None, None));
    let list = session.page(30, SceneId::RaceEntry, offers(60_000));
    assert_eq!((list.advice, list.next, list.missing), (None, None, vec![]));
}

/// 26 December, turn 30: one finish was missing by turn 32, and nothing was said of it.
#[test]
fn the_last_days_of_a_goal_are_named_without_her_fans() {
    let mut session = Session::new();
    session.rt.vision_tracker.known_fans = None;
    let due = |session: &mut Session, turn| session.page(turn, SceneId::CultivationLobby, ObservedControls::default()).goal_due;
    assert_eq!((due(&mut session, 13), due(&mut session, 23)), (None, Some(GoalDue::Places)));
}

#[test]
fn the_lobby_keeps_the_fans_the_list_showed() {
    let mut session = Session::new();
    session.rt.vision_tracker.known_fans = Some(700);
    let due = |session: &mut Session| session.page(23, SceneId::CultivationLobby, ObservedControls::default()).goal_due;
    assert_eq!(due(&mut session), Some(GoalDue::Places), "she may have more by now");
    session.page(23, SceneId::RaceEntry, offers(700));
    assert_eq!(due(&mut session), Some(GoalDue::Fans), "the GⅠ needs 1,000");
}

#[test]
fn her_unread_grades_are_asked_for_beside_the_reminder() {
    let mut session = Session::new();
    session.grades_read = false;
    let status = session.page(23, SceneId::CultivationLobby, ObservedControls::default());
    assert_eq!(status.goal_due, Some(GoalDue::Places));
    assert!(status.missing.contains(&FollowMissing::new("aptitudes", None, false)));
}

/// 重炮 lacks 9,300 fans seven turns before her goal. Only the lobby prints them.
#[test]
fn missing_fans_are_a_reminder_on_the_trainings_too() {
    let mut session = Session::new();
    session.rt.vision_tracker.uma_id = Some(102401);
    let status = session.page(30, SceneId::CultivationLobby, ObservedControls { goal_fan_urgency: Some((7, 9300)), ..Default::default() });
    assert_eq!((status.advice, status.goal_due), (None, Some(GoalDue::Fans)));
    assert_eq!(session.page(30, SceneId::Training, ObservedControls::default()).goal_due, Some(GoalDue::Fans));
    assert_eq!(session.page(30, SceneId::RaceEntry, offers(700)).advice, None);
}

#[test]
fn details_for_race_dates_only_require_surface_and_distance() {
    let mut session = Session::new();
    session.grades_read = false;
    let mut p = crate::runtime_tests::proposal("goal");
    p.turn = 23;
    let game = crate::StateCommitter::new("test", uma_core::StateSource::Vision).commit(p).unwrap();
    let grades = ObservedFullAptitudes {
        surface: [Some(6), Some(2)], distance: [Some(0), Some(4), Some(6), Some(6)],
        strategy: [Some(0), Some(5), Some(6), None],
    };
    let missing = FollowMissing::new("aptitudes", None, false);
    for (surface, distance, needed) in [
        ([None, Some(2)], grades.distance, true),
        (grades.surface, [None, Some(4), Some(6), Some(6)], true),
        (grades.surface, grades.distance, false),
    ] {
        session.rt.aptitudes.record_visual(&game.identity, 23, None, AptitudeProvenance::VisualStatusPanel,
            ObservedFullAptitudes { surface, distance, ..grades });
        let status = session.page(23, SceneId::CultivationLobby, ObservedControls::default());
        assert_eq!(status.missing.contains(&missing), needed);
        assert!(session.rt.aptitudes.project_style_aptitudes().is_none());
    }
    session.rt.aptitudes.note_scene(SceneId::Inheritance, Some(31));
    assert!(session.page(31, SceneId::CultivationLobby, ObservedControls::default()).missing.contains(&missing));
}
