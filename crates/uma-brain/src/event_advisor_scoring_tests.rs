use super::*;
use crate::game_catalog::{CatalogEvent, CatalogEventChoice, CatalogSkill};
use uma_core::ScenarioKind;

fn sk(id: u32, name: &str, group_id: i32, rarity: i32) -> CatalogSkill {
    CatalogSkill {
        id,
        name: name.into(),
        group_id,
        rarity,
        rate: 1,
        grade: 120,
        cost: 120,
        display_order: id as i32,
        category: 0,
    }
}

fn choice_json(val: serde_json::Value) -> CatalogEventChoice {
    serde_json::from_value(val).unwrap()
}

#[test]
fn event_aliases_are_exact_and_do_not_change_shop_identity() {
    let mut cat = GameCatalog::default();
    for (id, title) in [
        (200331, "弧线大师"), (200381, "喘口气"), (200531, "先发制人"),
        (200362, "直线能手"), (200382, "直线恢复"), (200431, "专心一意"),
        (200511, "全神贯注"), (201522, "领跑诀窍○"), (201521, "领跑诀窍◎"),
        (201672, "人气股"), (202012, "影打"), (202861, "火箭起步"),
    ] {
        cat.skills.insert(id, sk(id, title, (id / 10) as i32, 1));
    }
    for (title, id) in [
        ("好轉歇息", 200381), ("直線回復", 200382), ("弧線的教授", 200331),
        ("先發必勝", 200531), ("コンセントレーション", 200431), ("全身全霊", 200511),
        ("直線靈巧", 200362), ("直線巧者", 200362), ("直線回復○", 200382),
        ("全神貫注", 200431), ("全神贯注", 200511), ("領頭的訣竅○", 201522),
        ("逃げのコツ◯", 201522), ("精選推薦", 201672), ("暖場好戲", 202012),
        ("ロケットスタート", 202861),
    ] {
        assert_eq!(cat.resolve_event_skill_hint(title).unwrap().id, id, "{title}");
    }
    for partial in ["直線靈巧…", "直線回復◎", "領頭的訣竅", "领跑诀窍", "直线能首"] {
        assert!(cat.resolve_event_skill_hint(partial).is_none());
    }
    assert!(cat.exact_skill_peers("直線靈巧").is_empty());
    assert!(cat.find_skill_by_ocr("直線靈巧", true).is_none());
    assert_eq!(cat.exact_skill_peers("領跑诀窍◎")[0].id, 201521);
    assert!(cat.exact_skill_peers("全神貫注").is_empty());
    for buyable in [true, false] {
        assert!(cat.find_skill_by_ocr("全神貫注", buyable).is_none());
        assert_eq!(cat.find_skill_by_ocr("直線回復", buyable).unwrap().id, 200382);
        assert_eq!(cat.find_skill_by_ocr("全神贯主", buyable).unwrap().id, 200511);
        assert_eq!(cat.find_skill_by_ocr("直线能首", buyable).unwrap().id, 200362);
    }
    assert_eq!(cat.exact_skill_peers("全神贯注").len(), 1);
    assert_eq!(cat.exact_skill_peers("全神贯注")[0].id, 200511);
    cat.skills.insert(1, sk(1, "直线能手", 1, 1));
    assert!(cat.resolve_event_skill_hint("直線靈巧").is_none());
}

#[test]
fn only_an_allowed_gold_upgrade_adds_predecessor_credit() {
    let cat = GameCatalog::from_parts(
        vec![],
        vec![sk(200382, "直线恢复", 20038, 1), sk(200381, "喘口气", 20038, 2),
             sk(200361, "迅疾如风", 20036, 2)]);
    let points = |name: &str, curated: &[u32], banned: &[u32]| {
        let choice = choice_json(serde_json::json!({
            "option":"hint", "skill_names":[name], "has_skill_hint":true, "hint_lv":2
        }));
        let query = EventQuery {
            curated_skill_ids: curated.to_vec(), banned_skill_ids: banned.to_vec(),
            ..Default::default()
        };
        score(&choice, &cat, false, &query, false).1
    };
    let ordinary = points("直線回復", &[], &[]);
    let indirect = points("直線回復", &[200381], &[]);
    assert!(ordinary < indirect && indirect < points("喘口气", &[200381], &[]));
    assert_eq!(points("直線回復", &[200361], &[]), ordinary);
    assert_eq!(points("直線回復", &[200381], &[200381]), ordinary);
    assert_eq!(points("直線回復", &[200381], &[200382]), 0);
}

#[test]
fn skill_hints_and_race_references_stay_distinct() {
    for title in ["直線巧者", "おひとり様○", "快速"] {
        let choice = choice_json(serde_json::json!({"option":"hint","skill_names":[title],"hint_lv":1,"has_skill_hint":true}));
        assert_eq!(choice.skill_names, [title]);
        assert!(choice.has_skill_hint);
    }
    let race = choice_json(serde_json::json!({"option":"安田記念"}));
    assert!(!race.has_skill_hint);
}

#[test]
fn stat_priority_cap_headroom_and_trad_skill_hint_curated_ranking() {
    let cat = GameCatalog::from_parts(
        vec![CatalogEvent {
            id: 901,
            name: "特训分歧".into(),
            trigger_name: String::new(),
            choices: vec![
                vec![choice_json(serde_json::json!({"option":"capped_spd","stats":[25,0,0,0,0],"stats_sum":25}))],
                vec![choice_json(serde_json::json!({"option":"needed_sta_hint","stats":[0,18,0,0,0],"stats_sum":18,"hint_lv":3,"skill_names":["彎道回復○","コーナー回復◯"],"has_skill_hint":true}))],
                vec![choice_json(serde_json::json!({"option":"banned_hint","stats":[0,15,0,0,0],"stats_sum":15,"hint_lv":3,"skill_names":["顺时针○","右回り◯"],"has_skill_hint":true}))],
            ],
        }],
        vec![
            sk(200352, "弯道恢复○", 20035, 1),
            sk(200012, "顺时针○", 20001, 1),
        ]);
    let d = EventAdvisor::advise(
        &cat,
        &EventQuery {
            event_id: Some(901),
            available_choices: vec![0, 1, 2],
            five_status: Some([1195, 500, 600, 400, 500]),
            five_status_limit: Some([1200, 1200, 1200, 1200, 1200]),
            stat_priorities: Some([3, 5, 2, 1, 2]),
            curated_skill_ids: vec![200352],
            banned_skill_ids: vec![200012],
            ..Default::default()
        },
        &EventChoiceConfig::default(),
    );
    // Spd gain is capped at +5 while Sta +18 with priority 5 + Trad->Simp matched curated hint wins!
    assert_eq!(d.select_index, Some(1));
}

#[test]
fn turn_aware_buffs_energy_decay_and_breeder_sp_alignment() {
    let cat = GameCatalog::from_parts(
        vec![
            CatalogEvent {
                id: 902,
                name: "早期还是切者".into(),
                trigger_name: String::new(),
                choices: vec![
                    vec![choice_json(serde_json::json!({"option":"速度+30","stats":[30,0,0,0,0],"stats_sum":30}))],
                    vec![choice_json(serde_json::json!({"option":"「能人（概率获得）」","buff_tier":"Cutler","has_good_buff":true}))],
                    vec![choice_json(serde_json::json!({"option":"「惹人怜爱○」、羁绊+5","buff_tier":"Charm","has_good_buff":true,"bond_delta":5}))],
                ],
            },
            CatalogEvent {
                id: 903,
                name: "后期体力vs属性SP".into(),
                trigger_name: String::new(),
                choices: vec![
                    vec![choice_json(serde_json::json!({"option":"体力+15","energy_delta":15}))],
                    vec![choice_json(serde_json::json!({"option":"速度+15、技能Pt+20","stats":[15,0,0,0,0],"stats_sum":15,"skill_pt":20}))],
                ],
            },
        ],
        vec![]);
    // Cutler beats everything; Charm beats stats early (Turn 8) when Cutler isn't offered.
    let q_early = EventQuery {
        event_id: Some(902),
        available_choices: vec![0, 1, 2],
        scenario: Some(ScenarioKind::Uaf),
        turn: Some(8),
        ..Default::default()
    };
    assert_eq!(EventAdvisor::advise(&cat, &q_early, &EventChoiceConfig::default()).select_index, Some(1));
    let q_charm_early = EventQuery { available_choices: vec![0, 2], ..q_early };
    assert_eq!(EventAdvisor::advise(&cat, &q_charm_early, &EventChoiceConfig::default()).select_index, Some(2));
    // Late game (Turn 65): Charm + bond decay so +30 stats beats Charm!
    let q_charm_late = EventQuery { turn: Some(65), ..q_charm_early };
    assert_eq!(EventAdvisor::advise(&cat, &q_charm_late, &EventChoiceConfig::default()).select_index, Some(0));

    // In the third year +15 energy beats 15 stat points with 20 skill points.
    let q_third = EventQuery {
        event_id: Some(903),
        available_choices: vec![0, 1],
        scenario: Some(ScenarioKind::Uaf),
        turn: Some(55),
        vital: Some(50),
        max_vital: Some(100),
        is_breeder: true,
        ..Default::default()
    };
    assert_eq!(EventAdvisor::advise(&cat, &q_third, &EventChoiceConfig::default()).select_index, Some(0));
    // It is worth less in the first year, and again on the last turns.
    for turn in [8, 76] {
        let query = EventQuery { turn: Some(turn), ..q_third.clone() };
        assert_eq!(EventAdvisor::advise(&cat, &query, &EventChoiceConfig::default()).select_index, Some(1), "turn {turn}");
    }
}

#[test]
fn illness_cure_and_chain_end_affect_observed_event_rewards() {
    let cut_chain = choice_json(serde_json::json!({"option":"cut","energy_delta":10,"bond_delta":5,"ends_chain":true}));
    assert!(cut_chain.ends_chain && !cut_chain.has_unparsed_effects && !cut_chain.has_bad_buff);

    let cure_fat = choice_json(serde_json::json!({"option":"cure","energy_delta":15,"stats":[5,5,5,5,5],"stats_sum":30,"ends_chain":true,"cures_illness":true}));
    assert!(!cure_fat.has_unparsed_effects);
    assert!(cure_fat.cures_illness && cure_fat.ends_chain && !cure_fat.has_bad_buff);
    assert_eq!((cure_fat.stats, cure_fat.stats_sum), ([5, 5, 5, 5, 5], 30));

    let cat = GameCatalog::from_parts(
        vec![CatalogEvent {
            id: 904,
            name: "治病vs推进".into(),
            trigger_name: String::new(),
            choices: vec![
                vec![choice_json(serde_json::json!({"option":"stats","stats":[15,0,0,0,0],"stats_sum":15}))],
                vec![choice_json(serde_json::json!({"option":"cure_ill","cures_illness":true}))],
                vec![cut_chain],
            ],
        }],
        vec![]);
    // Healthy: avoids chain end (-90) and cure bonus (0), chooses +15 speed.
    let d_healthy = EventAdvisor::advise(
        &cat,
        &EventQuery { event_id: Some(904), available_choices: vec![0, 1, 2], has_illness: Some(false), ..Default::default() },
        &EventChoiceConfig::default(),
    );
    assert_eq!(d_healthy.select_index, Some(0));

    // Ill: values illness cure (+120) above +15 speed!
    let d_sick = EventAdvisor::advise(
        &cat,
        &EventQuery { event_id: Some(904), available_choices: vec![0, 1, 2], has_illness: Some(true), ..Default::default() },
        &EventChoiceConfig::default(),
    );
    assert_eq!(d_sick.select_index, Some(1));
}

/// The outings with 都留岐凉花 are worth more than the stats of the answer that ends her story,
/// even when neither energy nor mood can rise.
#[test]
fn the_answer_that_opens_the_outings_wins_at_full_energy() {
    let cat = GameCatalog::from_parts(
        vec![CatalogEvent {
            id: 809_044_004, name: "射中的是……".into(), trigger_name: String::new(),
            choices: vec![
                vec![choice_json(serde_json::json!({"option":"a","energy_delta":32,"max_energy_delta":4,"mood_delta":1,"bond_delta":5,"opens_outings":true}))],
                vec![choice_json(serde_json::json!({"option":"b","stats_sum":74,"has_skill_hint":true,"stats":[0,37,37,0,0],"hint_lv":5,"bond_delta":-5,"ends_chain":true}))],
            ],
        }],
        vec![],
    );
    let query = EventQuery {
        event_id: Some(809_044_004), available_choices: vec![0, 1], turn: Some(9), vital: Some(100), mood: Some(5), stat_priorities: Some([5; 5]), ..Default::default()
    };
    assert_eq!(EventAdvisor::advise(&cat, &query, &EventChoiceConfig::default()).select_index, Some(0));
}
