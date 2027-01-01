use super::*;
#[test]
fn an_event_is_named_with_its_answers_and_nothing_is_chosen() {
    let answer = |option: &str, energy_delta| vec![uma_brain::CatalogEventChoice { option: option.into(), energy_delta, ..Default::default() }];
    let event_of = |id, name: &str, trigger: &str, choices| uma_brain::CatalogEvent {
        id, name: name.into(), trigger_name: trigger.into(), choices,
    };
    let cfg = AppConfig::default();
    let game = crate::EngineService::new(cfg.clone()).commit_vision(crate::runtime_tests::proposal("event")).unwrap();
    let mut rt = RuntimeController::from_config(&cfg);
    rt.catalog = Some(std::sync::Arc::new(uma_brain::GameCatalog::from_parts(vec![
        event_of(400_000_001, "保重身体！", "[剧本]通用", vec![answer("让她充分休息", 10), answer("要她加油", -10)]),
    ], vec![])));
    let mut controls = ObservedControls {
        event_title_ocr: Some("保重身体！".into()),
        ..rows(&["让她充分休息", "要她加油"])
    };
    let read = |controls: &ObservedControls| read_event(&game, controls, &cfg, &rt).map(|(event, _)| event);
    let seen = read(&controls).unwrap();
    assert_eq!((seen.id, seen.name.as_str()), (Some(400_000_001), "保重身体！"));
    assert_eq!(seen.options.iter().map(|o| (o.label.as_str(), o.answer)).collect::<Vec<_>>(),
        [("让她充分休息", Some(0)), ("要她加油", Some(1))]);
    // A row that has not been found would shift the effects of the others.
    controls.event_row_count = None;
    assert_eq!(read(&controls), None);
    controls = ObservedControls { event_title_ocr: controls.event_title_ocr, ..rows(&["未知选项", "要她加油"]) };
    controls.event_title_ocr = Some("未知标题".into());
    let unknown = read(&controls).unwrap();
    assert_eq!((unknown.id, unknown.options.len(), unknown.options[0].answer), (None, 2, None));
    controls.event_title_ocr = None;
    assert_eq!(read(&controls), None);
    // The panel must not say that there is nothing to decide.
    let mut status = FollowStatus::default();
    observe(&game, SceneId::EventChoice, &controls, &cfg, &mut rt, &mut status, false, None);
    assert_eq!((status.phase, status.missing.len()), (FollowPhase::Collecting, 0));
}

/// 26 December, turn 20: six times the panel asked to hold still in the paddock.
#[test]
fn a_race_page_without_a_list_asks_for_nothing() {
    let (cfg, game, mut rt) = packaged_events();
    let mut status = FollowStatus::default();
    let controls = ObservedControls::default();
    observe(&game, SceneId::RaceEntry, &controls, &cfg, &mut rt, &mut status, true, None);
    assert_eq!((status.phase, status.missing.len(), status.next), (FollowPhase::Waiting, 0, None));
}

fn rows(texts: &[&str]) -> ObservedControls {
    ObservedControls {
        event_row_count: Some(texts.len()),
        choice_buttons: (0..texts.len()).map(|i| (i as i64, (10, 20 + 20 * i as i32))).collect(),
        choice_labels: texts.iter().enumerate().map(|(i, text)| (i as i64, text.to_string())).collect(),
        choice_texts: texts.iter().map(|text| text.to_string()).collect(),
        ..Default::default()
    }
}

fn read_event(
    game: &CommittedSnapshot, controls: &ObservedControls, cfg: &AppConfig, rt: &RuntimeController,
) -> Option<(FollowEvent, Vec<String>)> {
    let mut status = FollowStatus::default();
    event(game, controls, cfg, rt, &mut status);
    let missing = status.missing.into_iter().map(|m| m.code).collect();
    assert!(status.event.is_some() || missing == Vec::<String>::new());
    status.event.map(|event| (event, missing))
}

fn packaged_events() -> (AppConfig, CommittedSnapshot, RuntimeController) {
    let cfg = AppConfig::default();
    let mut p = crate::runtime_tests::proposal("event");
    p.scenario = uma_core::ScenarioKind::Uaf;
    let game = crate::EngineService::new(cfg.clone()).commit_vision(p).unwrap();
    let mut rt = RuntimeController::from_config(&cfg);
    rt.catalog = Some(std::sync::Arc::new(crate::runtime_tests::data_with_effectless_card().catalog));
    (cfg, game, rt)
}

/// Recorded on 25 December: the dots of 唔～震撼人心……！ kept the whole line under the confidence
/// that a label needs, and the page showed neither the event nor its other answer.
#[test]
fn an_answer_that_was_read_badly_hides_neither_itself_nor_the_others() {
    let (cfg, game, rt) = packaged_events();
    let mut controls = rows(&["好期待正式比赛", "唔～震撼人心…！"]);
    controls.event_title_ocr = Some("设计".into());
    controls.choice_labels.pop();
    let (event, _) = read_event(&game, &controls, &cfg, &rt).unwrap();
    assert!(event.id.is_some());
    assert_eq!(event.options.iter().map(|o| (o.label.as_str(), o.answer)).collect::<Vec<_>>(),
        [("好期待正式比赛", Some(0)), ("唔～震撼人心…！", Some(1))]);
    controls.choice_texts[1].clear();
    assert_eq!(read_event(&game, &controls, &cfg, &rt).unwrap().0.options[1].answer, Some(1));
}

/// 101 trainees have an event of this name, with 21 different results.
#[test]
fn an_event_every_trainee_has_is_that_of_the_trainee_on_the_page() {
    let (mut cfg, game, mut rt) = packaged_events();
    let mut controls = rows(&["我们练习笑容吧！", "这样就好"]);
    controls.event_title_ocr = Some("舞蹈课".into());
    controls.event_owner = Some(uma_brain::EventOwner::Trainee);
    // Unknown is said as such. The effects are not missing from the data.
    let (unknown, missing) = read_event(&game, &controls, &cfg, &rt).unwrap();
    assert_eq!((unknown.id, missing), (None, vec!["trainee_identity".to_owned()]));
    // The settings name whom the automatic career would train.
    cfg.prep.trainee_id = Some(100101);
    let cfg = crate::follow::without_plans(&cfg);
    assert_eq!(read_event(&game, &controls, &cfg, &rt).unwrap().0.id, None);
    rt.vision_tracker.uma_id = Some(101601);
    let (event, missing) = read_event(&game, &controls, &cfg, &rt).unwrap();
    assert_eq!((event.id, missing.len()), (Some(501_016_506), 0));
    // The picture beside the title comes before what is remembered.
    controls.event_trainee = Some(105302);
    assert_eq!(read_event(&game, &controls, &cfg, &rt).unwrap().0.id, Some(501_053_506));
}

#[test]
fn an_event_without_data_does_not_borrow_the_one_of_somebody_else() {
    let (cfg, game, rt) = packaged_events();
    let mut controls = rows(&["甲", "乙"]);
    // One character away from an event of the friend card.
    controls.event_title_ocr = Some("忙碌才是快乐！".into());
    let id = |controls: &ObservedControls| read_event(&game, controls, &cfg, &rt).unwrap().0.id;
    assert!(id(&controls).is_some());
    controls.event_owner = Some(uma_brain::EventOwner::Trainee);
    assert_eq!(id(&controls), None);
}

#[test]
fn the_race_plan_of_the_automatic_career_is_not_read_while_following() {
    let mut cfg = AppConfig::default();
    cfg.races.target_races_by_turn.insert(35, 1012);
    (cfg.races.enable_optional_g1, cfg.races.enable_fan_farming, cfg.races.follow_reservations) = (true, true, true);
    cfg.races.max_alarms_per_run = 3;
    let mut own = AppConfig::default();
    own.races.max_alarms_per_run = 3;
    let json = |cfg: &AppConfig| serde_json::to_value(cfg).unwrap();
    assert_eq!(json(&crate::follow::without_plans(&cfg)), json(&own));

    let mut p = crate::runtime_tests::proposal("follow");
    (p.scenario, p.max_turn, p.turn) = (uma_core::ScenarioKind::Uaf, 78, 36);
    let game = crate::EngineService::new(cfg.clone()).commit_vision(p).unwrap();
    let cfg = crate::follow::without_plans(&cfg);
    let owner = |goal_race| {
        let mut rt = RuntimeController::from_config(&cfg);
        let controls = ObservedControls {
            goal_race, hud_turn: Some(uma_vision::VisionTurnObservation { turn: Some(36), ..Default::default() }), ..Default::default()
        };
        rt.vision_tracker.observe_frame(
            "follow", game.identity.source_epoch, &game.identity.run_id, game.scenario, SceneId::CultivationLobby, &controls,
        );
        read_turn(&mut rt, &game, SceneId::CultivationLobby, &controls, &cfg).owner.map(|(_, why)| why)
    };
    assert_eq!((owner(false), owner(true)), (None, Some("goal_race")));
}

#[test]
fn a_lost_race_is_run_again_only_where_the_settings_allow_a_clock() {
    let mut cfg = AppConfig::default();
    (cfg.races.max_alarms_per_run, cfg.races.max_alarms_per_race) = (3, 2);
    cfg.races.alarm_phase = uma_core::AlarmPhase::G1Only;
    cfg.parity.alarm_date_policy.enabled = true;
    let mut p = crate::runtime_tests::proposal("retry");
    (p.scenario, p.max_turn, p.turn) = (uma_core::ScenarioKind::Uaf, 78, 55);
    let game = crate::EngineService::new(cfg.clone()).commit_vision(p).unwrap();
    let answer = |scene, grade, in_run, in_race| {
        let screen = settled(scene);
        let mut ctx = ScenarioContext::new(&game, &screen, &cfg, 0);
        ctx.alarm_button = Some((200, 1170));
        (ctx.alarm.grade, ctx.alarm.used_in_run, ctx.alarm.used_this_race) = (grade, in_run, Some(in_race));
        let mut status = FollowStatus::default();
        let asked = retry(&ctx, &mut status);
        (asked, status.advice.map(|a| (a.kind, a.reasons.first().map_or_else(String::new, |r| r.code.clone()))), status.next.map(|n| n.code))
    };
    let said = |kind, code: &str| (Ok(()), Some((kind, code.to_owned())), None);
    let (g1, g2) = (Some(uma_brain::RaceGrade::G1), Some(uma_brain::RaceGrade::G2));
    assert_eq!(answer(SceneId::AlarmPrompt, g1, Some(1), 0), said(Kind::Retry, "stored_clock"));
    // The standings do not show that a retry is free.
    assert_eq!(answer(SceneId::RaceResult, g1, Some(1), 0), (Ok(()), Some((Kind::Retry, String::new())), Some("open_retry".into())));
    assert_eq!(answer(SceneId::AlarmPrompt, g1, Some(1), 2), said(Kind::GiveUp, "alarm_race_cap_reached"));
    assert_eq!(answer(SceneId::RaceResult, g2, Some(1), 0), said(Kind::GiveUp, "alarm_not_a_g1"));
    // How many clocks are left stands on the page behind the button.
    assert_eq!(answer(SceneId::RaceResult, g1, None, 0), (Err("retry_count"), None, Some("open_retry".into())));
}

#[test]
fn the_outing_list_names_the_friend_or_the_trainee() {
    let cfg = AppConfig::default();
    let game = crate::EngineService::new(cfg.clone()).commit_vision(crate::runtime_tests::proposal("outing")).unwrap();
    let screen = settled(SceneId::Outing);
    let mut ctx = ScenarioContext::new(&game, &screen, &cfg, 0);
    ctx.outing = uma_vision::ObservedOutingModal {
        buttons: vec![(0, (360, 400)), (1, (360, 600))],
        group_entry_tap: Some((360, 400)), trainee_tap: Some((360, 600)), ..Default::default()
    };
    for (target, kind) in [((360, 400), Kind::OutingFriend), ((360, 600), Kind::OutingAlone)] {
        ctx.flow_input.continue_button = Some(target);
        let mut status = FollowStatus::default();
        outing(&ctx, &mut status, Some(FollowAdvice::new(Kind::Outing)));
        assert_eq!(status.advice.unwrap().kind, kind);
    }
    // 26 December, turn 25: opened to look at the progress, with full energy.
    let mut status = FollowStatus::default();
    outing(&ctx, &mut status, None);
    assert_eq!((status.advice, status.next.map(|s| s.code)), (None, Some("close_page".into())));
}

