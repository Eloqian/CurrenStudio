use super::*;
use uma_core::ScenarioKind;

fn query(title: &str, rows: i64) -> EventQuery {
    EventQuery {
        title_ocr: Some(title.into()),
        available_choices: (0..rows).rev().collect(),
        ..Default::default()
    }
}

fn observed(
    q: &EventQuery,
    rows: Option<usize>,
    result: Option<RaceResult>,
    cfg: &EventChoiceConfig,
) -> EventDecision {
    EventAdvisor::advise_observed(
        &GameCatalog::default(),
        q,
        &[],
        cfg,
        EventRewardMode::AlwaysSecond,
        ObservedEvent {
            row_count: rows,
            vitality_rules: true,
            race_result: result,
        },
    )
}

#[test]
fn rows_require_complete_ordinals() {
    let cfg = EventChoiceConfig::default();
    let cat = GameCatalog::default();
    for n in 1..=5 {
        let q = query("prompt", n);
        let valid = observed(&q, Some(n as usize), None, &cfg);
        assert_eq!(valid.select_index, Some(i64::from(n > 1)));
        assert!(observed(&q, None, None, &cfg).requires_observation());
    }
    for rows in [vec![0], vec![2], vec![0, 2], vec![1, 2], vec![0, 0]] {
        let q = EventQuery {
            available_choices: rows,
            ..query("prompt", 0)
        };
        for mode in [
            EventRewardMode::Smart,
            EventRewardMode::AlwaysFirst,
            EventRewardMode::AlwaysSecond,
        ] {
            let d = EventAdvisor::advise_with_mode(&cat, &q, &[], &cfg, mode);
            assert!(d.requires_observation() && !d.known && d.select_index.is_none());
        }
    }
    let d = EventAdvisor::advise_observed(
        &cat,
        &query("prompt", 1),
        &[],
        &cfg,
        EventRewardMode::Smart,
        ObservedEvent {
            row_count: Some(1),
            ..Default::default()
        },
    );
    assert_eq!((d.select_index, d.source), (Some(0), "single_choice"));
}

#[test]
fn an_event_with_another_number_of_answers_is_an_unknown_one() {
    for count in [1, 2] {
        let events = (1..=count)
            .map(|id| CatalogEvent {
                id,
                name: "prompt".into(),
                trigger_name: String::new(),
                choices: vec![vec![]; 3],
            })
            .collect();
        let cat = GameCatalog::from_parts(events, vec![]);
        let mut cfg = EventChoiceConfig::default();
        cfg.overrides.insert(1, 0);
        assert!(
            cat.checked_event_context("prompt", None, None, None, Some(1))
                .is_empty()
        );
        for n in [1, 2] {
            let read = ObservedEvent { row_count: Some(n as usize), ..Default::default() };
            let choose = |mode| EventAdvisor::advise_observed(&cat, &query("prompt", n), &[], &cfg, mode, read);
            assert_eq!(choose(EventRewardMode::AlwaysFirst).source, "fixed_first");
            // The same picture comes back after a restart, so waiting would end the career.
            assert!(!choose(EventRewardMode::Smart).requires_observation());
        }
    }
}

#[test]
fn treatment_checks_stage_year_and_override() {
    let mut cfg = EventChoiceConfig::default();
    let mut q = EventQuery {
        event_id: Some(7),
        ..query("安心泽刺刺美", 5)
    };
    for (turn, expected) in [
        (Some(1), 3),
        (Some(24), 3),
        (Some(25), 4),
        (Some(78), 4),
        (None, 4),
        (Some(0), 4),
        (Some(79), 4),
    ] {
        q.turn = turn;
        assert_eq!(
            observed(&q, Some(5), None, &cfg).select_index,
            Some(expected)
        );
    }
    cfg.overrides.insert(7, 1);
    q.turn = Some(25);
    let d = observed(&q, Some(5), None, &cfg);
    assert_eq!((d.select_index, d.source), (Some(1), "override"));
    q.available_choices = vec![0, 1];
    assert!(observed(&q, Some(5), None, &cfg).requires_observation());
    assert!(observed(&q, None, None, &cfg).requires_observation());
    assert_eq!(observed(&q, Some(2), None, &cfg).select_index, Some(0));
    let initial = CatalogEvent {
        id: 7,
        name: "安心泽刺刺美".into(),
        trigger_name: String::new(),
        choices: vec![vec![]; 5],
    };
    let cat = GameCatalog::from_parts(
        vec![initial],
        vec![]);
    let follow_up = EventAdvisor::advise_observed(
        &cat,
        &q,
        &[],
        &cfg,
        EventRewardMode::AlwaysSecond,
        ObservedEvent {
            row_count: Some(2),
            ..Default::default()
        },
    );
    assert_eq!(follow_up.select_index, Some(0));
    q.turn = None;
    assert_eq!(observed(&q, Some(2), None, &cfg).select_index, Some(1), "declined");
    q.available_choices = vec![0, 1, 2];
    assert_eq!(observed(&q, Some(3), None, &cfg).source, "override", "no page of hers has three answers");
    let other = observed(&query("prompt", 5), Some(5), None, &cfg);
    assert_eq!(other.source, "fixed_second");
}

#[test]
fn vitality_boundaries_use_percent_and_verified_result() {
    use ScenarioKind::Uaf;
    let cfg = EventChoiceConfig::default();
    for (title, result, scenario, rows, threshold, low, high) in [
        ("新年的抱负", None, Uaf, 3, 30, 1, 0),
        ("新年参拜", None, Uaf, 3, 80, 0, 1),
        ("新年祈福", None, Uaf, 3, 80, 0, 1),
        ("比赛胜利！", None, Uaf, 2, 15, 1, 0),
        ("比赛胜利！", Some(RaceResult::Win), Uaf, 2, 15, 1, 0),
        ("", Some(RaceResult::Placing), Uaf, 2, 20, 1, 0),
        ("赛事入围", None, Uaf, 2, 20, 1, 0),
        ("比赛落败", None, Uaf, 2, 20, 1, 0),
    ] {
        let mut q = EventQuery {
            scenario: Some(scenario),
            max_vital: Some(120),
            ..query(title, rows)
        };
        for (vital, expected) in [(threshold, low), (threshold + 1, high)] {
            q.vital = Some(vital);
            let d = observed(&q, Some(rows as usize), result, &cfg);
            assert_eq!(
                (d.select_index, d.source),
                (Some(expected), "vitality_rule")
            );
        }
        for invalid in [None, Some(101)] {
            q.vital = invalid;
            assert_eq!(observed(&q, Some(rows as usize), result, &cfg).source, "fixed_second");
        }
    }
    // Scoring converts percentage vital to absolute points when max_vital > 100 (100% of 120 = 0 headroom).
    let ev: CatalogEvent = serde_json::from_str(
        r#"{"id":7001,"name":"cap-test","trigger":"","choices":[[{"option":"energy","energy_delta":20}],
            [{"option":"stats","stats":[10,0,0,0,0],"stats_sum":10}]]}"#,
    )
    .unwrap();
    let cat = GameCatalog::from_parts(vec![ev], vec![]);
    let mut q = EventQuery {
        event_id: Some(7001),
        available_choices: vec![0, 1],
        vital: Some(100),
        max_vital: Some(120),
        ..Default::default()
    };
    let ecfg = EventChoiceConfig {
        prefer_energy: true,
        ..Default::default()
    };
    assert_eq!(EventAdvisor::advise(&cat, &q, &ecfg).select_index, Some(1));
    q.vital = Some(75); // 75% of 120 = 90 -> 30 headroom >= +20 energy
    assert_eq!(EventAdvisor::advise(&cat, &q, &ecfg).select_index, Some(0));
}

#[test]
fn vitality_rules_are_opt_in_and_preserve_overrides() {
    let cat = GameCatalog::default();
    let mut cfg = EventChoiceConfig::default();
    let q = EventQuery {
        event_id: Some(8),
        vital: Some(90),
        ..query("新年的抱负", 3)
    };
    let d = EventAdvisor::advise_observed(
        &cat,
        &q,
        &[],
        &cfg,
        EventRewardMode::Smart,
        ObservedEvent {
            row_count: Some(3),
            ..Default::default()
        },
    );
    assert!(!d.known);
    cfg.overrides.insert(8, 0);
    assert_eq!(observed(&q, Some(3), None, &cfg).select_index, Some(0));
}

#[test]
fn dynamic_subset_events_remap_labels_drop_blank_duplicates_and_fail_closed_unmapped() {
    let populated: CatalogEvent = serde_json::from_str(
        r#"{"id":400007005,"name":"With","trigger":"[剧本]UAF","choices":[[{"option":"想獲得佐岳鳴的認同","skill_names":["必死的決心"],"has_skill_hint":true,"hint_lv":1}],
            [{"option":"目標是天狼星象徵","skill_names":["追上去！"],"has_skill_hint":true,"hint_lv":1}],
            [{"option":"目標是神鷹","skill_names":["矚目的舞者"],"has_skill_hint":true,"hint_lv":1}],
            [{"option":"目標是曼哈頓咖啡","skill_names":["好賭之徒"],"has_skill_hint":true,"hint_lv":1}],
            [{"option":"目標是中山慶典","skill_names":["光芒一閃"],"has_skill_hint":true,"hint_lv":1}],
            [{"option":"目標是黃金船","skill_names":["內在體驗"],"has_skill_hint":true,"hint_lv":1}],
            [{"option":"目標是里見光鑽","skill_names":["隆尚奇才"],"has_skill_hint":true,"hint_lv":1}],
            [{"option":"目標是踢踏城市","skill_names":["神技步伐"],"has_skill_hint":true,"hint_lv":1}],
            [{"option":"目標是黃金巨匠","skill_names":["怒濤的後來居上"],"has_skill_hint":true,"hint_lv":1}]]}"#,
    ).unwrap();
    let blank: CatalogEvent = serde_json::from_str(
        r#"{"id":400007404,"name":"With","trigger":"[剧本]UAF","choices":[[{"option":"想獲得佐岳鳴的認同"}],
            [{"option":"目標是天狼星象徵"}],
            [{"option":"目標是神鷹"}],
            [{"option":"目標是曼哈頓咖啡"}],
            [{"option":"目標是中山慶典"}],
            [{"option":"目標是黃金船"}],
            [{"option":"目標是里見光鑽"}],
            [{"option":"目標是踢踏城市"}],
            [{"option":"目標是黃金巨匠"}]]}"#,
    ).unwrap();
    let longchamp = crate::CatalogSkill {
        id: 202734, name: "隆尚奇才".into(), group_id: 20273, rarity: 2,
        rate: 3, grade: 461, cost: 130, display_order: 1390, category: 0,
    };
    let cat = GameCatalog::from_parts(vec![populated, blank], vec![longchamp]);
    let labels = vec![
        (0, "我的目标是天狼星象征".into()),
        (1, "我想要得到佐岳鸣的认可".into()),
        (2, "我的目标是神鹰".into()),
        (3, "我的目标是里见光钻".into()),
        (4, "我的目标是跳舞城".into()),
    ];
    let q = EventQuery {
        title_ocr: Some("With".into()),
        available_choices: vec![0, 1, 2, 3, 4],
        scenario: Some(ScenarioKind::Uaf),
        banned_skill_ids: vec![202734],
        ..Default::default()
    };
    let mut cfg = EventChoiceConfig::default();
    let obs = ObservedEvent { row_count: Some(5), ..Default::default() };
    let d = EventAdvisor::advise_observed(&cat, &q, &labels, &cfg, EventRewardMode::Smart, obs);
    assert_eq!((d.known, d.matched_event_id, d.select_index), (true, Some(400007005), Some(0)));
    // Missing labels fail closed rather than indexing physical ordinals into catalog slots.
    let unmapped = EventAdvisor::advise_observed(&cat, &q, &[], &cfg, EventRewardMode::Smart, obs);
    assert!(!unmapped.known && unmapped.select_index.is_none());
    // Override indexes catalog choice 0 (佐岳鸣) -> remapped to physical row 1!
    cfg.overrides.insert(400007005, 0);
    let ov = EventAdvisor::advise_observed(&cat, &q, &labels, &cfg, EventRewardMode::Smart, obs);
    assert_eq!((ov.source, ov.select_index), ("override", Some(1)));
    // Catalog slot 3 can appear in a different physical row under its CN name.
    let mut cafe = labels.clone();
    cafe[1].1 = "我的目标是曼城茶座".into();
    cfg.overrides.insert(400007005, 3);
    let choose = |rows: &[(i64, String)]| {
        EventAdvisor::advise_observed(&cat, &q, rows, &cfg, EventRewardMode::Smart, obs)
    };
    assert_eq!(choose(&cafe).select_index, Some(1));
    cafe[3].1 = "目標是曼哈頓咖啡".into();
    assert!(!choose(&cafe).known);
}

#[test]
fn an_unseen_title_does_not_turn_short_fragments_into_an_override() {
    let entry = |id, name: &str, prefix: &str| CatalogEvent {
        id, name: name.to_owned(), trigger_name: String::new(),
        choices: ["三冠路线", "一哩路线"].iter().map(|answer| {
            vec![CatalogEventChoice { option: format!("{prefix}{answer}"), ..Default::default() }]
        }).collect(),
    };
    let mut cfg = EventChoiceConfig::default();
    cfg.overrides.insert(501005401, 1);
    let mut q = EventQuery {
        available_choices: vec![0, 1], choice_texts: vec!["三冠路线".into(), "一哩路线".into()],
        trainee_id: Some(100501), ..Default::default()
    };
    let advise = |cat: &GameCatalog, q: &EventQuery| EventAdvisor::advise_observed(cat, q, &[], &cfg,
        EventRewardMode::AlwaysFirst, ObservedEvent { row_count: Some(2), ..Default::default() });
    let short = entry(501005401, "甲", "");
    for prefix in ["走", ""] {
        let both = GameCatalog::from_parts(vec![short.clone(), entry(501005113, "乙", prefix)], vec![]);
        assert_eq!(advise(&both, &q).source, "fixed_first");
    }
    let unique = GameCatalog::from_parts(vec![short, entry(501005113, "乙", "其他")], vec![]);
    q.title_ocr = Some("乙".into());
    assert_eq!(advise(&unique, &q).source, "fixed_first");
    let only = GameCatalog::from_parts(vec![entry(501005401, "甲", "")], vec![]);
    q.title_ocr = None;
    assert_eq!(advise(&only, &q).source, "override");
    q.trainee_id = Some(110401);
    assert_eq!(advise(&only, &q).source, "fixed_first");
}
