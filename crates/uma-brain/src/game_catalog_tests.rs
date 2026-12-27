use super::*;

#[test]
fn flags_ambiguous_cropped_title() {
    let event = |id, name: &str| CatalogEvent {
        id,
        name: name.into(),
        trigger_name: String::new(),
        choices: vec![],
    };
    let cat = GameCatalog::from_parts(
        vec![event(1, "夏日特訓甲"), event(2, "夏日特訓營")],
        vec![]);
    assert_eq!(cat.find_event_candidates("夏日特訓").iter().map(|e| e.id).collect::<Vec<_>>(), [1, 2]);
    assert!(matches!(cat.find_event_candidates("夏日特訓甲").as_slice(), [hit] if hit.id == 1));
}

#[test]
fn contextual_lookup_disambiguates_trainee_scenario_generic_and_retains_unknown_trainee() {
    let ev = |id, name: &str| CatalogEvent {
        id,
        name: name.into(),
        trigger_name: String::new(),
        choices: vec![vec![], vec![]],
    };
    let cat = GameCatalog::from_parts(
        vec![
            ev(501001506, "舞蹈课"),
            ev(501053506, "舞蹈课"),
            ev(400004002, "新手教程"),
            ev(400007000, "新手教程"),
            ev(400000043, "保重身体"),
            ev(501053713, "保重身体"),
        ],
        vec![]);
    let dance = cat.checked_event_context(
        "舞蹈课",
        Some(uma_core::ScenarioKind::Uaf),
        Some(105302),
        None,
        Some(2),
    );
    assert_eq!(dance.iter().map(|e| e.id).collect::<Vec<_>>(), vec![501053506]);
    // When trainee_id is omitted, 50xxxxxxx trainee candidates are retained rather than dropped.
    let dance_any = cat.checked_event_context(
        "舞蹈课",
        Some(uma_core::ScenarioKind::Uaf),
        None,
        None,
        Some(2),
    );
    assert_eq!(
        dance_any.iter().map(|e| e.id).collect::<Vec<_>>(),
        vec![501001506, 501053506]
    );
    let tut = cat.checked_event_context(
        "新手教程",
        Some(uma_core::ScenarioKind::Uaf),
        Some(105302),
        None,
        Some(2),
    );
    assert_eq!(tut.iter().map(|e| e.id).collect::<Vec<_>>(), vec![400007000]);
    let rest = cat.checked_event_context(
        "保重身体",
        Some(uma_core::ScenarioKind::Uaf),
        Some(105302),
        None,
        Some(2),
    );
    assert_eq!(rest.iter().map(|e| e.id).collect::<Vec<_>>(), vec![501053713]);
}

#[test]
fn parses_failed_effect_values_and_good_bad_buffs() {
    let ev: CatalogEvent = serde_json::from_value(serde_json::json!({
        "id": 501001720, "name": "安心～针灸师，登☆场", "trigger": "[角色]特別週",
        "choices": [
            [{"option":"秘穴","stats":[20,20,20,20,20],"stats_sum":100,"failure":{"stats":[-15,-15,-15,-15,-15],"stats_sum":-75,"energy_delta":-20,"mood_delta":-2,"buff_tier":"Bad","has_bad_buff":true}}],
            [{"option":"健康","energy_delta":40,"failure":{"mood_delta":-1,"buff_tier":"Bad","has_bad_buff":true}}],
            [{"option":"魅力","energy_delta":20,"mood_delta":1,"buff_tier":"Charm","has_good_buff":true,"failure":{"energy_delta":-10,"mood_delta":-1}}],
            [{"option":"算了","energy_delta":10}]
        ]
    }))
    .unwrap();

    let c0 = &ev.choices[0][0];
    assert_eq!(c0.stats_sum, 100);
    let f0 = c0.failure.as_ref().expect("failure 0");
    assert_eq!((f0.stats_sum, f0.energy_delta, f0.mood_delta, f0.has_bad_buff), (-75, -20, -2, true));

    let f1 = ev.choices[1][0].failure.as_ref().expect("failure 1");
    assert_eq!((f1.mood_delta, f1.has_bad_buff), (-1, true));

    let c2 = &ev.choices[2][0];
    assert_eq!((c2.energy_delta, c2.mood_delta, c2.has_good_buff), (20, 1, true));
    let f2 = c2.failure.as_ref().expect("failure 2");
    assert_eq!((f2.energy_delta, f2.mood_delta), (-10, -1));

    let c3 = &ev.choices[3][0];
    assert!(c3.failure.is_none());
    assert_eq!(c3.energy_delta, 10);
}
