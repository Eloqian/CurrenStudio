use super::*;
use crate::game_catalog::{CatalogEvent, CatalogEventChoice};

fn fixture(value: serde_json::Value) -> CatalogEventChoice { serde_json::from_value(value).unwrap() }

#[test]
fn abstains_when_available_choice_has_unparsed_effects() {
    let parsed: CatalogEventChoice = serde_json::from_value(serde_json::json!({"option":"safe","energy_delta":10}))
    .unwrap();
    let unparsed: CatalogEventChoice = serde_json::from_value(serde_json::json!({"option":"mystery","has_unparsed_effects":true}))
    .unwrap();
    assert!(!parsed.has_unparsed_effects);
    assert!(unparsed.has_unparsed_effects);
    let cat = GameCatalog::from_parts(
        vec![CatalogEvent {
            id: 77,
            name: "測試事件名稱".into(),
            trigger_name: String::new(),
            choices: vec![vec![parsed], vec![unparsed]],
        }],
        vec![]);
    let q = EventQuery {
        event_id: Some(77),
        title_ocr: None,
        available_choices: vec![0, 1],
        ..Default::default()
    };
    let d = EventAdvisor::advise(&cat, &q, &EventChoiceConfig::default());
    assert!(!d.known);
    assert_eq!(d.select_index, None);
}

#[test]
fn skips_scenario_tutorial_unambiguously_via_choice_labels() {
    let tut: CatalogEventChoice = serde_json::from_value(serde_json::json!({"option":"聴取説明"}))
    .unwrap();
    let cat = GameCatalog::from_parts(
        vec![CatalogEvent {
            id: 400007000,
            name: "新手教程".into(),
            trigger_name: "[剧本]UAF".into(),
            choices: vec![vec![tut.clone()], vec![tut]],
        }],
        vec![]);
    let q = EventQuery {
        event_id: None,
        title_ocr: Some("新手教程".into()),
        available_choices: vec![0, 1],
        scenario: Some(uma_core::ScenarioKind::Uaf),
        trainee_id: Some(105302),
        ..Default::default()
    };
    let labels = [(0, "听取说明".into()), (1, "不听取说明".into())];
    let d = EventAdvisor::advise_with_labels(&cat, &q, &labels, &EventChoiceConfig::default());
    assert!(d.known);
    assert_eq!(d.select_index, Some(1));
    assert_eq!(d.source, "tutorial_skip");
    let unknown = EventAdvisor::advise_with_labels(
        &cat,
        &EventQuery { title_ocr: Some("未知事件".into()), ..q },
        &labels,
        &EventChoiceConfig::default(),
    );
    assert!(!unknown.known);
}

#[test]
fn resolves_trainee_collision_single_choice_and_abstains_on_disagreement() {
    let cat = GameCatalog::from_parts(
        vec![
            CatalogEvent {
                id: 501001506,
                name: "舞蹈课".into(),
                trigger_name: "[角色]特別週".into(),
                choices: vec![vec![fixture(serde_json::json!({"option":"A","stats":[0,10,0,0,0],"stats_sum":10}))], vec![fixture(serde_json::json!({"option":"B","stats":[0,0,0,10,0],"stats_sum":10}))]],
            },
            CatalogEvent {
                id: 501053506,
                name: "舞蹈课".into(),
                trigger_name: "[角色]青竹回憶".into(),
                choices: vec![vec![fixture(serde_json::json!({"option":"A","stats":[0,0,0,0,10],"stats_sum":10}))], vec![fixture(serde_json::json!({"option":"B","energy_delta":20}))]],
            },
            CatalogEvent {
                id: 830001001,
                name: "分歧事件".into(),
                trigger_name: "".into(),
                choices: vec![vec![fixture(serde_json::json!({"option":"A","stats":[5,0,0,0,0],"stats_sum":5}))], vec![fixture(serde_json::json!({"option":"B","energy_delta":20}))]],
            },
            CatalogEvent {
                id: 830001002,
                name: "分歧事件".into(),
                trigger_name: "".into(),
                choices: vec![vec![fixture(serde_json::json!({"option":"A","energy_delta":20}))], vec![fixture(serde_json::json!({"option":"B","stats":[5,0,0,0,0],"stats_sum":5}))]],
            },
        ],
        vec![]);
    let d = EventAdvisor::advise(
        &cat,
        &EventQuery {
            title_ocr: Some("舞蹈课".into()),
            available_choices: vec![0, 1],
            scenario: Some(uma_core::ScenarioKind::Uaf),
            trainee_id: Some(105302),
            ..Default::default()
        },
        &EventChoiceConfig::default(),
    );
    assert!(d.known);
    assert_eq!((d.matched_event_id, d.select_index), (Some(501053506), Some(1)));

    let single = EventAdvisor::advise_observed(
        &cat,
        &EventQuery {
            title_ocr: Some("未知单选事件".into()),
            available_choices: vec![0],
            ..Default::default()
        },
        &[],
        &EventChoiceConfig::default(),
        EventRewardMode::Smart,
        ObservedEvent { row_count: Some(1), ..Default::default() },
    );
    assert!(single.known);
    assert_eq!((single.select_index, single.source), (Some(0), "single_choice"));

    let disagree = EventAdvisor::advise(
        &cat,
        &EventQuery {
            title_ocr: Some("分歧事件".into()),
            available_choices: vec![0, 1],
            ..Default::default()
        },
        &EventChoiceConfig::default(),
    );
    assert!(!disagree.known);
}

#[test]
fn scores_fixed_post_race_and_training_failure_outcomes() {
    let cat = GameCatalog::from_parts(
        vec![
            CatalogEvent {
                id: 501053708,
                name: "比赛胜利！".into(),
                trigger_name: "[角色]青竹回憶".into(),
                choices: vec![vec![fixture(serde_json::json!({"option":"opt"}))], vec![fixture(serde_json::json!({"option":"opt"}))]],
            },
            CatalogEvent {
                id: 501053901,
                name: "不要勉强！".into(),
                trigger_name: "".into(),
                choices: vec![
                    vec![fixture(serde_json::json!({"option":"opt","mood_delta":-1,"stats_sum":-5}))],
                    vec![fixture(serde_json::json!({"option":"opt","energy_delta":10,"mood_delta":-3,"stats_sum":-30}))],
                ],
            },
        ],
        vec![]);
    let q = EventQuery {
        title_ocr: Some("比赛胜利！".into()),
        available_choices: vec![0, 1],
        trainee_id: Some(105302),
        ..Default::default()
    };
    let win = EventAdvisor::advise(&cat, &q, &EventChoiceConfig::default());
    assert!(win.known);
    assert_eq!((win.matched_event_id, win.select_index), (Some(501053708), Some(0)));

    let fail = EventAdvisor::advise(
        &cat,
        &EventQuery { title_ocr: Some("不要勉强！".into()), ..q },
        &EventChoiceConfig::default(),
    );
    assert!(fail.known);
    assert_eq!(fail.select_index, Some(0));
}

#[test]
fn contextual_event_lookup_recovers_unique_single_char_ocr_typo_and_rejects_ambiguous() {
    let ev = |id, name: &str, c0: CatalogEventChoice, c1: CatalogEventChoice| CatalogEvent {
        id, name: name.into(), trigger_name: String::new(), choices: vec![vec![c0], vec![c1]],
    };
    let bad = fixture(serde_json::json!({"option":"loss","stats":[-6,-6,-6,-6,-6],"stats_sum":-30,"energy_delta":10,"mood_delta":-3}));
    let good = fixture(serde_json::json!({"option":"rest","energy_delta":10}));
    let neutral = fixture(serde_json::json!({"option":"neutral"}));
    let cat = GameCatalog::from_parts(
        vec![
            ev(501053714, "不许逞强！", bad.clone(), good.clone()),
            ev(400000044, "不许逞强！", bad.clone(), good.clone()),
            ev(501053910, "夏日特训甲", good.clone(), neutral.clone()),
            ev(501053911, "夏日特训乙", neutral.clone(), good.clone()),
            ev(501053506, "舞蹈课", neutral.clone(), good.clone()),
        ],
        vec![]);
    let advise = |t: &str| {
        EventAdvisor::advise(
            &cat,
            &EventQuery {
                event_id: None,
                title_ocr: Some(t.into()),
                available_choices: vec![0, 1],
                scenario: Some(uma_core::ScenarioKind::Uaf),
                trainee_id: Some(105302),
                ..Default::default()
            },
            &EventChoiceConfig::default(),
        )
    };
    let ok = advise("不许遥强！");
    assert!(ok.known && (ok.matched_event_id, ok.select_index) == (Some(501053714), Some(1)));
    let dropped = advise("不许强！");
    assert!(dropped.known && (dropped.matched_event_id, dropped.select_index) == (Some(501053714), Some(1)));
    assert!(!advise("夏日特训丙").known);
    assert!(!advise("舞蹈室").known);
}

#[test]
fn acupuncturist_prefers_safe_option_4_and_high_fail_picks_best_upside() {
    let acu: CatalogEvent = serde_json::from_value(serde_json::json!({
        "id": 501001720, "name": "安心～针灸师，登☆场", "trigger": "[角色]特別週",
        "choices": [
            [{"option":"秘穴","stats":[20,20,20,20,20],"stats_sum":100,"failure":{"stats":[-15,-15,-15,-15,-15],"stats_sum":-75,"energy_delta":-20,"mood_delta":-2,"buff_tier":"Bad","has_bad_buff":true}}],
            [{"option":"获胜","skill_names":["直線回復◯"],"has_skill_hint":true,"failure":{"energy_delta":-20,"mood_delta":-2}}],
            [{"option":"健康","energy_delta":40,"failure":{"mood_delta":-1,"buff_tier":"Bad","has_bad_buff":true}}],
            [{"option":"魅力","energy_delta":20,"mood_delta":1,"buff_tier":"Charm","has_good_buff":true,"failure":{"energy_delta":-10,"mood_delta":-1}}],
            [{"option":"算了","energy_delta":10}]
        ]
    }))
    .unwrap();
    let severe: CatalogEvent = serde_json::from_value(serde_json::json!({
        "id": 501053714, "name": "不许逞强！", "trigger": "[角色]青竹回憶",
        "choices": [
            [{"option":"不行","stats":[-6,-6,-6,-6,-6],"stats_sum":-30,"energy_delta":10,"mood_delta":-3,"failure":{"stats":[-6,-6,-6,-6,-6],"stats_sum":-30,"energy_delta":10,"mood_delta":-3,"buff_tier":"Bad","has_bad_buff":true}}],
            [{"option":"好","energy_delta":10,"buff_tier":"PracticeGood","has_good_buff":true,"failure":{"stats":[-6,-6,-6,-6,-6],"stats_sum":-30,"mood_delta":-3,"buff_tier":"Bad","has_bad_buff":true}}]
        ]
    }))
    .unwrap();
    let cat = GameCatalog::from_parts(vec![acu, severe], vec![]);

    let d_acu = EventAdvisor::advise(
        &cat,
        &EventQuery {
            title_ocr: Some("安心～针灸师，登☆场".into()),
            available_choices: vec![0, 1, 2, 3, 4],
            trainee_id: Some(100101),
            ..Default::default()
        },
        &EventChoiceConfig::default(),
    );
    assert_eq!(d_acu.select_index, Some(4));

    let d_sev = EventAdvisor::advise(
        &cat,
        &EventQuery {
            title_ocr: Some("不许逞强！".into()),
            available_choices: vec![0, 1],
            trainee_id: Some(105302),
            ..Default::default()
        },
        &EventChoiceConfig::default(),
    );
    assert_eq!(d_sev.select_index, Some(1));
}

#[test]
fn new_year_energy_capped_at_full_vital_with_observed_choice() {
    let cat = GameCatalog::from_parts(
        vec![CatalogEvent {
            id: 501053101,
            name: "新年的抱负".into(),
            trigger_name: "".into(),
            choices: vec![
                vec![fixture(serde_json::json!({"option":"guts","stats":[0,0,0,10,0],"stats_sum":10}))],
                vec![fixture(serde_json::json!({"option":"recovery","energy_delta":20}))],
                vec![fixture(serde_json::json!({"option":"points","skill_pt":20}))],
            ],
        }],
        vec![]);
    let q_low = EventQuery {
        title_ocr: Some("新年的抱负".into()),
        available_choices: vec![0, 1, 2],
        trainee_id: Some(105302),
        vital: Some(50),
        ..Default::default()
    };
    assert_eq!(EventAdvisor::advise(&cat, &q_low, &EventChoiceConfig::default()).select_index, Some(1));
    let q_full = EventQuery { vital: Some(98), ..q_low };
    assert_eq!(EventAdvisor::advise(&cat, &q_full, &EventChoiceConfig::default()).select_index, Some(2));


}
