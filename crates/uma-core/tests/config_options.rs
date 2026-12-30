use serde_json::json;
use uma_core::{AppConfig, PostRunPolicy, TerminalAction};

#[test]
fn config_rejects_missing_or_unknown_keys_at_every_level() {
    let mut cfg = json!(AppConfig::default());
    cfg["factor_targets"]["star_percent"] = json!({"blue": [10, 40, 100], "red": [20, 30, 100], "green": [0, 70, 110], "white": [50, 80, 100]});
    // Added after settings had been saved without them, so files may lack them.
    const LATER: [&str; 10] = [
        "/factor_targets/star_percent/green",
        "/factor_targets/green_weight", "/factor_targets/white_weight",
        "/factor_targets/white_weights", "/factor_targets/star_percent", "/parity/official",
        "/scenario_extras/uaf_search_threads",
        "/scenario_extras/uaf_model", "/ops/notifications/pushplus_token",
        "/ops/download_pictures",
    ];
    fn check(source: &serde_json::Value, path: &str) {
        let node = source.pointer(path).unwrap();
        if let Some(map) = node.as_object() {
            if map.is_empty() { return; }
            let mut extra = source.clone();
            extra.pointer_mut(path).unwrap()["removed_setting"] = json!(false);
            assert!(serde_json::from_value::<AppConfig>(extra).is_err(), "{path}/removed_setting");
            for field in map.keys() {
                let mut partial = source.clone();
                partial.pointer_mut(path).unwrap().as_object_mut().unwrap().remove(field);
                let absent_allowed = LATER.contains(&format!("{path}/{field}").as_str());
                assert_eq!(serde_json::from_value::<AppConfig>(partial).is_ok(), absent_allowed, "{path}/{field}");
                check(source, &format!("{path}/{field}"));
            }
        } else if let Some(items) = node.as_array() {
            for i in 0..items.len() { check(source, &format!("{path}/{i}")); }
        }
    }
    // Empty maps intentionally accept new keys of the declared key type.
    // Each typed object in this fixture already contains all its fields.
    check(&cfg, "");
}

#[test]
fn explicit_options_roundtrip_and_error_budget_must_be_positive() {
    let mut data = json!(AppConfig::default());
    data["events"]["vitality_rules"] = json!(true);
    data["races"]["follow_reservations"] = json!(true);
    data["races"]["objective"] = json!({
        "qualifying_grades": ["pre_op", "g1"], "target_count": 0, "target_points": 15, "deadline_turn": 30
    });
    data["daily"]["difficulty"] = json!(3);
    data["daily"]["batch"] = json!(2);
    data["skill_prefs"]["pre_race_min_sp"] = json!(201);
    data["skill_prefs"]["pre_race_spacing_turns"] = json!(4);
    data["ops"]["network_retry_delay_secs"] = json!(4);
    data["ops"]["notifications"]["pushplus_token"] = json!("demo-token-123");
    data["ops"]["notifications"]["notify_lifecycle"] = json!(true);
    data["ops"]["post_run"]["action"] = json!("close_app");
    data["ops"]["post_run"]["max_consecutive_errors"] = json!(2);
    let cfg: AppConfig = serde_json::from_value(data).unwrap();
    let saved = AppConfig::from_json_str(&cfg.to_json_pretty().unwrap()).unwrap();
    assert!(saved.events.vitality_rules && saved.races.follow_reservations);
    // The race goal of older files is read past and not written again.
    assert!(json!(saved)["races"].get("objective").is_none());
    assert_eq!((saved.daily.difficulty, saved.daily.batch), (Some(3), 2));
    assert_eq!(saved.skill_prefs.pre_race_min_sp, Some(201));
    assert_eq!(saved.skill_prefs.pre_race_spacing_turns, 4);
    assert_eq!(saved.ops.notifications.pushplus_token.as_deref(), Some("demo-token-123"));
    assert!(saved.ops.notifications.notify_lifecycle);
    assert_eq!(saved.ops.network_retry_delay_secs, 4);
    assert_eq!(saved.ops.post_run.action, TerminalAction::CloseApp);
    assert_eq!(saved.ops.post_run.max_consecutive_errors.unwrap().get(), 2);
    let mut post = json!(PostRunPolicy::default());
    post["max_consecutive_errors"] = json!(0);
    assert!(serde_json::from_value::<PostRunPolicy>(post).is_err());
}

/// Every file saved before 26 December holds these keys, whatever was set.
#[test]
fn settings_that_had_no_page_are_read_past_and_not_written_again() {
    let current = json!(AppConfig::default());
    let mut older = current.clone();
    older["scenario_extras"]["uaf_prefer_consultation_save"] = json!(true);
    older["scenario_extras"]["uaf_heat_up_auto_trigger"] = json!(false);
    older["training"]["scheduled_actions"] = json!([{"turn": 2, "kind": "rest"}]);
    older["parity"]["skill_checkpoints"] = json!([]);
    older["parity"]["race_training_overrides"] = json!([{"race_id": 50, "min_bond_plus_rainbow": [4, null, null, null, null], "min_rainbow": [null, null, null, null, null]}]);
    assert_eq!(json!(AppConfig::from_json_str(&older.to_string()).unwrap()), current);
}

#[test]
fn older_factor_settings_load_and_lose_the_star_multipliers() {
    let mut data = json!(AppConfig::default());
    data["factor_targets"] = json!({
        "max_tp_per_reroll": null, "auto_star_mark_3star": false, "stop_on_target_3star": false,
        "blue_weights": [40, 90, 100, 20, 10], "red_weights": {"long": 80}, "star_points": [1, 3, 8],
        "groups": [{"min_blue_stars": 3, "blue_stats": [1, 2], "min_red_stars": 0, "red_tags": [],
            "required_white_tags": [], "weight": 0}]
    });
    let cfg = serde_json::from_value::<AppConfig>(data.clone()).unwrap();
    let saved = json!(cfg);
    assert!(saved["factor_targets"].get("star_points").is_none() && saved["factor_targets"].get("star_percent").is_none());
    data["factor_targets"].as_object_mut().unwrap().remove("star_points");
    assert_eq!(json!(serde_json::from_value::<AppConfig>(data).unwrap()), saved);
    let targets = cfg.factor_targets;
    assert_eq!((targets.green_weight, targets.white_weight), (10, 10));
    assert_eq!(targets.star_percent, uma_core::StarPercent { blue: [20, 30, 100], red: [20, 30, 100], green: [50, 80, 100], white: [50, 80, 100] });
    assert!(targets.white_weights.is_empty());
    assert_eq!((targets.groups[0].min_white_stars, targets.groups[0].min_white_count), (0, 0));
}

#[test]
fn dragging_white_factors_preserves_their_order_without_changing_the_scores() {
    let mut cfg = AppConfig::default();
    assert!(json!(cfg)["factor_targets"].get("white_order").is_none());
    cfg.factor_targets.white_weights = [("乙".into(), 30), ("甲".into(), 30)].into();
    cfg.factor_targets.white_order = vec!["甲".into(), "乙".into()];
    let saved = AppConfig::from_json_str(&cfg.to_json_pretty().unwrap()).unwrap();
    assert_eq!(saved.factor_targets, cfg.factor_targets);
}

#[test]
fn star_percentages_are_kept_and_never_fall_with_more_stars() {
    let mut data = json!(AppConfig::default());
    for (red, valid) in [
        (json!([0, 0, 1000]), true), (json!([50, 50, 50]), true), (json!([30, 20, 100]), false),
        (json!([20, 100, 30]), false), (json!([20, 30, 1001]), false),
    ] {
        let percent = json!({"blue": [20, 30, 100], "red": red, "white": [50, 80, 100]});
        data["factor_targets"]["star_percent"] = percent.clone();
        let cfg: AppConfig = serde_json::from_value(data.clone()).unwrap();
        assert_eq!(json!(cfg)["factor_targets"]["star_percent"], percent);
        assert_eq!(cfg.validate_values().is_ok(), valid, "{percent}");
    }
    for bad in [json!([20, 30]), json!([20, 30.5, 100]), json!([-1, 30, 100])] {
        data["factor_targets"]["star_percent"]["red"] = bad;
        assert!(serde_json::from_value::<AppConfig>(data.clone()).is_err());
    }
}

#[test]
fn old_custom_white_rates_are_copied_once_and_explicit_green_must_be_valid() {
    let mut data = json!(AppConfig::default());
    let rates = json!({"blue": [1, 2, 3], "red": [5, 6, 7], "white": [0, 37, 140]});
    data["factor_targets"]["star_percent"] = rates.clone();
    let mut cfg = AppConfig::from_value(data.clone()).unwrap();
    assert_eq!(cfg.factor_targets.star_percent.green, [0, 37, 140]);
    assert_eq!(json!(cfg)["factor_targets"]["star_percent"], rates);
    cfg.factor_targets.star_percent.white = [50, 80, 100];
    let reloaded = AppConfig::from_json_str(&cfg.to_json_pretty().unwrap()).unwrap();
    assert_eq!(reloaded.factor_targets.star_percent.green, [0, 37, 140]);
    assert_eq!(reloaded.factor_targets.star_percent.white, [50, 80, 100]);
    for invalid in [json!(null), json!([0, 2]), json!([0, -1, 1]), json!([1, 2.1, 3])] {
        data["factor_targets"]["star_percent"]["green"] = invalid;
        assert!(AppConfig::from_value(data.clone()).is_err());
    }
    for invalid in [json!([10, 9, 20]), json!([1, 2, 1001])] {
        data["factor_targets"]["star_percent"]["green"] = invalid;
        let error = AppConfig::from_value(data.clone()).unwrap().validate_values().unwrap_err();
        assert!(error.contains("star_percent.green"));
    }
}

#[test]
fn the_factor_to_fix_is_one_the_game_offers() {
    let mut data = json!(AppConfig::default());
    assert!(data["factor_targets"].get("order").is_none());
    for (order, valid) in [
        (json!([]), true), (json!(["power", "long", "late"]), true), (json!(["power", "power"]), false),
        (json!(["十万马力"]), false), (json!(["speed", "stamina", "power", "guts"]), false),
    ] {
        data["factor_targets"]["order"] = order.clone();
        let cfg: AppConfig = serde_json::from_value(data.clone()).unwrap();
        assert_eq!(cfg.validate_values().is_ok(), valid, "{order}");
    }
}

#[test]
fn skill_buying_defaults_load_from_older_files_and_stay_out_of_new_ones() {
    use uma_core::{SkillBuyRule, SkillBuyTiming};
    let mut data = json!(AppConfig::default());
    assert!(data["skill_prefs"].get("buy_timing").is_none() && data["skill_prefs"].get("buy_rule").is_none());
    assert!(data["skill_prefs"].get("leftover_rule").is_none());
    // A switch of older versions that never did anything.
    let mut older = data.clone();
    older["skill_prefs"]["buy_inherited_unique"] = json!(true);
    assert_eq!(json!(serde_json::from_value::<AppConfig>(older).unwrap()), data);
    let old: AppConfig = serde_json::from_value(data.clone()).unwrap();
    assert_eq!(old.skill_prefs.buy_timing, SkillBuyTiming::AfterInheritance);
    assert_eq!(old.skill_prefs.buy_rule, SkillBuyRule::ConfiguredOnly);
    data["skill_prefs"]["buy_timing"] = json!("chosen_turns");
    data["skill_prefs"]["buy_rule"] = json!("best_value");
    data["skill_prefs"]["leftover_rule"] = json!("best_value");
    let cfg: AppConfig = serde_json::from_value(data.clone()).unwrap();
    assert_eq!(json!(cfg), data);
    data["skill_prefs"]["buy_rule"] = json!("cheapest");
    assert!(serde_json::from_value::<AppConfig>(data).is_err());
}

#[test]
fn must_buy_skills_lead_the_priorities_and_bans_win() {
    let prefs = uma_core::SkillPrefConfig {
        must_buy_skill_ids: vec![1], banned_skill_ids: vec![5],
        skill_priorities: [(1, 1), (2, 3), (3, 1), (4, 0), (5, 3), (6, -2), (7, 9)].into(),
        ..Default::default()
    };
    assert_eq!([1, 2, 3, 4, 5, 6, 7].map(|id| prefs.wish_rank(id)), [Some(0), Some(1), Some(3), None, None, None, Some(1)]);
    assert!(prefs.can_buy_mid_career(31));
    assert!(!uma_core::SkillPrefConfig::default().can_buy_mid_career(31));
}

#[test]
fn skill_types_have_defaults_that_stay_out_of_the_file_and_need_every_color_once() {
    use uma_core::{RunningStyle, SkillColor, SkillDistance};
    let mut data = json!(AppConfig::default());
    for field in ["skill_types", "end_only_skill_ids", "skill_order"] {
        assert!(data["skill_prefs"].get(field).is_none(), "{field}");
    }
    let old: AppConfig = serde_json::from_value(data.clone()).unwrap();
    assert!(old.skill_prefs.end_only_skill_ids.is_empty());
    let row = |color: &str, ticks: [bool; 3]| json!({"color": color, "general": ticks[0], "style": ticks[1], "distance": ticks[2]});
    let mut types = json!({"order": [
        row("gold_blue", [true; 3]), row("blue", [true, true, false]), row("green", [false, true, false]),
        row("gold_yellow", [true; 3]), row("gold_red", [false; 3]), row("yellow", [true; 3]), row("red", [false; 3]),
    ], "styles": [], "distances": []});
    assert_eq!(json!(old.skill_prefs.skill_types), types);

    types["order"].as_array_mut().unwrap().reverse();
    types["styles"] = json!(["late", "runaway"]);
    types["distances"] = json!(["medium", "long"]);
    data["skill_prefs"]["skill_types"] = types.clone();
    data["skill_prefs"]["end_only_skill_ids"] = json!([200062]);
    data["skill_prefs"]["skill_order"] = json!([200062, 200012]);
    let cfg: AppConfig = serde_json::from_value(data.clone()).unwrap();
    cfg.validate_values().unwrap();
    assert_eq!(cfg.skill_prefs.skill_types.order[0].color, SkillColor::Red);
    assert_eq!(cfg.skill_prefs.skill_types.styles, [RunningStyle::Late, RunningStyle::Runaway]);
    assert_eq!(cfg.skill_prefs.skill_types.distances, [SkillDistance::Medium, SkillDistance::Long]);
    assert_eq!(json!(cfg), data);

    let refused = |types: serde_json::Value| {
        let mut data = data.clone();
        data["skill_prefs"]["skill_types"] = types;
        serde_json::from_value::<AppConfig>(data).map_err(|e| e.to_string()).and_then(|cfg| cfg.validate_values())
    };
    let mut short = types.clone();
    short["order"].as_array_mut().unwrap().pop();
    let mut twice = types.clone();
    twice["order"][1] = twice["order"][0].clone();
    for order in [short, twice] {
        assert!(refused(order).unwrap_err().contains("every color exactly once"));
    }
    let mut auto = types.clone();
    auto["styles"] = json!(["auto"]);
    assert!(refused(auto).unwrap_err().contains("styles"));
    types["distances"] = json!(["turf"]);
    assert!(refused(types).is_err());
}

#[test]
fn a_skill_for_the_end_is_named_but_no_wish_during_the_career() {
    let prefs = uma_core::SkillPrefConfig {
        end_only_skill_ids: vec![1, 2, 3], banned_skill_ids: vec![2], skill_priorities: [(3, 3)].into(), ..Default::default()
    };
    assert_eq!([1, 2, 3, 4].map(|id| (prefs.wish_rank(id), prefs.names(id))),
        [(None, true), (None, false), (None, true), (None, false)]);
    assert!(!prefs.can_buy_mid_career(31));
    // Only a named skill has a place.
    let placed = uma_core::SkillPrefConfig { skill_order: vec![4, 3, 2, 1], ..prefs };
    assert_eq!([1, 2, 3, 4].map(|id| placed.place(id)), [Some(3), None, Some(1), None]);
}
