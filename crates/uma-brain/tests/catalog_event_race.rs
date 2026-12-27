
use serde_json::json;
use uma_brain::{
    CatalogEvent, CatalogEventChoice, CatalogRaceCourse, EventAdvisor, EventOwner,
    EventQuery, GameCatalog, RaceGrade, RaceOffer, RacePlanner, RaceTurnContext,
    resolve_planned_race_turns, scenario_allows_optional_race_0based,
};
use uma_core::{EventChoiceConfig, RaceScheduleConfig, RunningStyle, ScenarioKind};

const REPORTER: u32 = 400000036;
const REPORTER_CN: &str = "乙名史记者的深度采访";

#[path = "fixtures/game_data.rs"]
mod data;
use data::packaged_catalog;

#[test]
fn shipped_catalog_indexes_cn_skills_and_event_choices() {
    let catalog = packaged_catalog();
    assert_eq!(catalog.skill_by_id(10071).unwrap().group_id, 1007);
    let event = catalog.event_by_id(REPORTER).unwrap();
    let title = REPORTER_CN;
    assert_eq!(event.name, title);
    assert!(matches!(catalog.find_event_candidates(title).as_slice(), [hit] if hit.id == REPORTER));
    let first = &event.choices[0][0];
    assert_eq!((first.energy_delta, first.mood_delta), (-25, -1));
    assert_eq!((first.skill_pt, first.stats_sum), (33, 5));
    let older = &catalog.event_by_id(400000044).unwrap().choices[0][0];
    assert_eq!((older.energy_delta, older.mood_delta), (10, -3));
}

#[test]
fn real_extended_catalog_joins_names_effects_and_race_metadata() {
    let cat = packaged_catalog();
    let name = "特别周";
    let trainee = cat.search_trainees("特别追梦者", 1)[0];
    assert_eq!((trainee.id, trainee.character_id), (100101, 1001));
    assert_eq!(trainee.character_name.as_deref(), Some(name));
    let card = cat.search_support_cards("献上全国第一", 1)[0];
    assert_eq!((card.id, card.card_type), (30001, Some(3)));
    assert!(!cat.search_support_cards(name, 10).is_empty());
    assert_eq!(cat.search_skills_filtered("装置x", None, None, 1)[0].id, 10081);
    let course = cat.search_courses("二月锦标赛", 1)[0];
    assert_eq!((course.id, course.distance), (1001, 1600));
    assert_eq!(
        (&*course.grade, &*course.surface, &*course.track),
        ("GⅠ", "泥地", "东京赛场")
    );
    assert_eq!(cat.search_courses("", usize::MAX).len(), 296);
    assert!(!cat.search_skills_filtered("", Some(2), Some(1), 500).is_empty());
    assert_eq!(serde_json::to_value(trainee).unwrap()["id"], 100101);

    let default_supports = cat.search_support_cards("", 20);
    assert!(!default_supports.is_empty());
    assert!(
        default_supports.iter().all(|c| c.rarity == Some(3)),
        "empty support search should prioritize SSRs ahead of R cards"
    );
    let speed_ssrs = cat.search_support_cards_filtered("", Some(0), Some(3), 50);
    assert!(
        !speed_ssrs.is_empty()
            && speed_ssrs
                .iter()
                .all(|c| c.card_type == Some(0) && c.rarity == Some(3))
    );
    assert_eq!(cat.trainee_by_id(100101).unwrap().id, 100101);
    assert_eq!(cat.support_card_by_id(30001).unwrap().rarity, Some(3));
    assert!(!cat.search_trainees("特别周 追梦者", 10).is_empty());
}

#[test]
fn skill_quotes_use_the_shipped_cn_skill_catalog() {
    let cat = packaged_catalog();
    use uma_brain::{BreederContext, BreederPriors, MissingAptitudePolicy, ScannedSkillOffer, SkillShopVisit, plan_vision_breeding_skills};
    let ids = [200011, 900011];
    let offers = ids.map(|id| ScannedSkillOffer {
        name_ocr: cat.skill_by_id(id).unwrap().name.clone(),
        cost: Some(5), hint_discount_pct: None, acquired: false, buyable_now: true,
    });
    let priors = BreederPriors::load(&std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../resources/models/breeder_priors_v1.json")).unwrap();
    let context = BreederContext {
        missing_aptitude_policy: MissingAptitudePolicy::DegradeToBreederFactorOnly, ..Default::default()
    };
    let visit = SkillShopVisit { post_career: true, ..Default::default() };
    let plan = |prefs: &uma_core::SkillPrefConfig| plan_vision_breeding_skills(cat, 5, &offers, &priors, &context, prefs, visit);
    for id in ids {
        let named = plan(&uma_core::SkillPrefConfig { must_buy_skill_ids: vec![id], ..Default::default() }).unwrap();
        assert_eq!((named.selected_skill_ids, named.total_cost), (vec![id], 5));
    }
    let refused = uma_core::SkillPrefConfig { must_buy_skill_ids: vec![200011], avoid_double_circle: true, ..Default::default() };
    assert!(!plan(&refused).unwrap().selected_skill_ids.contains(&200011));
}

#[test]
fn resolves_available_overrides_by_id_or_title_and_abstains_on_unknowns() {
    let catalog = packaged_catalog();
    let mut cfg = EventChoiceConfig::default();
    let mut query = EventQuery {
        event_id: Some(REPORTER),
        title_ocr: None,
        available_choices: vec![1, 0],
        ..Default::default()
    };
    assert_eq!(
        EventAdvisor::advise(catalog, &query, &cfg).select_index,
        Some(1)
    );
    cfg.overrides.insert(REPORTER, 0);
    let by_id = EventAdvisor::advise(catalog, &query, &cfg);
    assert_eq!(
        (by_id.source, by_id.known, by_id.select_index),
        ("override", true, Some(0))
    );
    query.event_id = Some(u32::MAX);
    query.title_ocr = Some(format!("【 {}！】", REPORTER_CN));
    assert_eq!(EventAdvisor::advise(catalog, &query, &cfg), by_id);
    query.available_choices = vec![1];
    let partial = EventAdvisor::advise(catalog, &query, &cfg);
    assert!(partial.requires_observation() && partial.select_index.is_none());
    query.title_ocr = None;
    for (id, available, reason) in [
        (u32::MAX, vec![1], "observation_required"),
        (REPORTER, vec![], "observation_required"),
        (REPORTER, vec![-3, 55], "unknown"),
    ] {
        query.event_id = Some(id);
        query.available_choices = available;
        let decision = EventAdvisor::advise(catalog, &query, &cfg);
        assert_eq!(
            (decision.known, decision.select_index, decision.source),
            (false, None, reason)
        );
    }
}

#[test]
fn partial_titles_require_unique_high_overlap() {
    let event = |id, name: &str| CatalogEvent {
        id,
        name: name.into(),
        trigger_name: String::new(),
        choices: vec![],
    };
    let catalog = GameCatalog::from_parts(
        vec![
            event(7, "春日踏青計畫"),
            event(8, "春日踏青計時"),
            event(9, "天氣預報"),
            event(10, "【天氣預報】"),
        ],
        vec![],
    );
    assert!(matches!(catalog.find_event_candidates("日 踏青計畫").as_slice(), [hit] if hit.id == 7));
    assert!(matches!(catalog.find_event_candidates("春日踏青計時！終").as_slice(), [hit] if hit.id == 8));
    for title in [
        "春日踏",
        "天氣預報",
        "天氣預報啊",
        "春日踏青計",
        "春日踏青計畫附帶許多其他文字",
        "【】",
    ] {
        assert_ne!(catalog.find_event_candidates(title).len(), 1, "{title}");
    }
}

#[test]
fn scores_observed_choices_with_energy_preference_and_stable_ties() {
    let costly = serde_json::from_value::<CatalogEventChoice>(json!({"option":"costly","energy_delta":-20,"skill_pt":80,"mood_delta":-1})).unwrap();
    assert_eq!(
        (costly.energy_delta, costly.mood_delta, costly.skill_pt),
        (-20, -1, 80)
    );
    let recovery = serde_json::from_value::<CatalogEventChoice>(json!({"option":"recover","energy_delta":10,"mood_delta":1})).unwrap();
    assert_eq!((recovery.energy_delta, recovery.mood_delta), (10, 1));
    let hint: CatalogEventChoice = serde_json::from_value(json!({"option":"hint","stats":[3,2,1,0,4],"stats_sum":10,"hint_lv":12,"bond_delta":8,"skill_names":["hint"],"has_skill_hint":true}))
    .unwrap();
    assert!(hint.has_skill_hint);
    assert_eq!((hint.energy_delta, hint.stats_sum), (0, 10));
    let event = CatalogEvent {
        id: 1,
        name: "event".into(),
        trigger_name: String::new(),
        choices: vec![
            vec![costly.clone()],
            vec![],
            vec![recovery.clone()],
            vec![recovery.clone()],
            vec![hint],
            vec![recovery, costly],
        ],
    };
    let catalog =
        GameCatalog::from_parts(vec![event], vec![]);
    let mut query = EventQuery {
        event_id: Some(1),
        title_ocr: None,
        available_choices: vec![4, 3, 2, 1, 0],
        ..Default::default()
    };
    let mut cfg = EventChoiceConfig::default();
    assert_eq!(
        EventAdvisor::advise(&catalog, &query, &cfg).select_index,
        Some(2)
    );
    cfg.prefer_energy = false;
    assert_eq!(
        EventAdvisor::advise(&catalog, &query, &cfg).select_index,
        Some(0)
    );
    query.available_choices = vec![1, 3, 4, 5];
    assert_eq!(
        EventAdvisor::advise(&catalog, &query, &cfg).select_index,
        Some(4)
    );
}

#[test]
fn race_entry_obeys_goal_target_g1_and_fan_priority() {
    let offer = |race_id, grade, expected_fans| RaceOffer {
        race_id,
        grade,
        expected_fans,
        name: format!("Race {race_id}"),
        target: None,
    };
    let mut ctx = RaceTurnContext {
        turn: 16,
        is_goal_race_turn: true,
        goal_race_id: Some(5),
        aptitudes: [0, 4, 7, 2],
        available_races: vec![
            offer(1, RaceGrade::Op, 800),
            offer(2, RaceGrade::G1, 500),
            offer(3, RaceGrade::G1, 600),
            offer(4, RaceGrade::G3, 200),
            offer(5, RaceGrade::G2, 300),
        ],
        ..Default::default()
    };
    let mut cfg = RaceScheduleConfig {
        target_races_by_turn: [(15, 4)].into(),
        enable_optional_g1: true,
        enable_fan_farming: true,
        target_fans: 500,
        ..Default::default()
    };
    let goal = RacePlanner::plan(&ctx, &cfg);
    assert!(goal.enter_race);
    assert_eq!(
        (goal.race_id, goal.resolved_style),
        (Some(5), RunningStyle::Late)
    );
    ctx.goal_race_id = None;
    assert_eq!(RacePlanner::plan(&ctx, &cfg).race_id, Some(1));
    ctx.is_goal_race_turn = false;
    let mut db = GameCatalog::default();
    db.set_races_for_test(vec![CatalogRaceCourse { id: 4, turns: vec![15], ..Default::default() }]);
    assert_eq!(RacePlanner::plan_with_catalog(&ctx, &cfg, Some(&db)).race_id, Some(4));
    cfg.target_races_by_turn.clear();
    assert_eq!(RacePlanner::plan(&ctx, &cfg).race_id, Some(3));
    cfg.enable_optional_g1 = false;
    assert_eq!(RacePlanner::plan(&ctx, &cfg).race_id, Some(1));
    ctx.current_fans = 500;
    cfg.preferred_style = RunningStyle::End;
    let skip = RacePlanner::plan(&ctx, &cfg);
    assert!(!skip.enter_race);
    assert_eq!(
        (skip.race_id, skip.resolved_style),
        (None, RunningStyle::End)
    );
}

#[test]
fn race_course_calendar_and_scenario_turn_filters_resolve_cleanly() {
    let catalog = packaged_catalog();
    let races = RaceScheduleConfig {
        target_races_by_turn: [(22, 1021), (30, 1004), (34, 1011), (58, 1011)].into(),
        ..Default::default()
    };
    let sakura = catalog.race_by_id(1004).expect("1004 Oka Sho");
    assert_eq!(sakura.turns, vec![30]);
    let yasuda = catalog.race_by_id(1011).expect("1011 Yasuda Kinen");
    assert_eq!(yasuda.turns, vec![34, 58]);
    let jbc = catalog.race_by_id(1021).expect("1021 Hanshin JF");
    assert_eq!(jbc.turns, vec![22]);

    assert_eq!(
        resolve_planned_race_turns(&races, ScenarioKind::Uaf, Some(catalog)),
        vec![22, 30, 34, 58]
    );

    assert!(scenario_allows_optional_race_0based(
        ScenarioKind::Uaf,
        36
    ));
    assert!(scenario_allows_optional_race_0based(
        ScenarioKind::Uaf,
        60
    ));
    assert!(!scenario_allows_optional_race_0based(
        ScenarioKind::Uaf,
        72
    ));

    let jdd_races = RaceScheduleConfig {
        target_races_by_turn: [(36, 1102)].into(),
        ..Default::default()
    };
    assert_eq!(
        resolve_planned_race_turns(&jdd_races, ScenarioKind::Uaf, Some(catalog)),
        vec![36]
    );
}

#[test]
fn an_event_is_found_by_its_title_and_its_owner() {
    let catalog = packaged_catalog();
    let of = |query: &str| catalog.search_events(query, 200).into_iter().map(|e| (e.id, e.owner, e.owner_name)).collect::<Vec<_>>();
    assert_eq!(of("超越 成田白仁"), [(501016511, EventOwner::Trainee, "成田白仁".into())]);
    let card = of("恰到好处地");
    assert!(matches!(&card[..], [(830154002, EventOwner::Support, name)] if name.starts_with("目白善信 ")), "{card:?}");
    assert!(of("").iter().take(3).all(|(_, owner, _)| *owner == EventOwner::Scenario));
    assert_eq!(catalog.search_events("新年祈福", 5).len(), 5);
    let rows = catalog.event_entry(catalog.event_by_id(501016102).unwrap()).choices;
    assert_eq!(rows.len(), 3, "one row per answer");
    assert!(catalog.search_events("没有这个事件", 200).is_empty());
    // The data names the hint twice, in Japanese and in Traditional Chinese.
    let refusal = catalog.event_entry(catalog.event_by_id(809008004).unwrap()).choices;
    assert_eq!(refusal[1].skill_names, ["独行侠○"]);
    // The page gets what an answer teaches, and the condition it brings.
    let acupuncture = serde_json::to_value(catalog.event_entry(catalog.event_by_id(501001720).unwrap())).unwrap();
    assert_eq!(acupuncture["choices"][1]["learned_skills"], serde_json::json!(["直线恢复", "弯道恢复○"]));
    assert_eq!(acupuncture["choices"][3]["conditions"], serde_json::json!([8]));
    assert_eq!(acupuncture["choices"][3]["conditions_by_chance"], false);
}
