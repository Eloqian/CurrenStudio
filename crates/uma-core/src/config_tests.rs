use super::*;

#[test]
fn config_roundtrips_json_and_pure_vision_defaults() {
    let cfg = AppConfig::default();
    assert_eq!(cfg.server.control_api_port, 18936);
    assert_eq!(cfg.prep.max_friend_picker_refreshes, 10);
    assert!(cfg.prep.fallback_borrow_card_ids.is_empty());
    assert!(!cfg.prep.prefer_friend_only);

    let json = cfg.to_json_pretty().unwrap();
    let decoded = AppConfig::from_json_str(&json).unwrap();
    assert_eq!(decoded.server.control_api_port, 18936);
    assert_eq!(decoded.device.instance_index, -1);
    assert_eq!(decoded.device.instance_player_name, None);
    assert_eq!(decoded.races.max_alarms_per_run, 0);
    assert!(decoded.events.prefer_energy);
    assert!(!decoded.daily.team_trials);

    assert_eq!(decoded.races.preferred_style, RunningStyle::Auto);
    assert_eq!(decoded.prep.tp_recovery, TpRecoveryPolicy::Wait);
}

#[test]
fn batch_size_accepts_the_full_range_and_rejects_outside_values() {
    let mut cfg = AppConfig::default();
    for runs in 1..=999 {
        cfg.policy.max_runs = runs;
        assert!(cfg.validate_values().is_ok(), "{runs}");
    }
    for runs in [0, 1000, u32::MAX] {
        cfg.policy.max_runs = runs;
        assert_eq!(cfg.validate_values().unwrap_err(), "policy.max_runs must be in 1..=999");
    }
}

#[test]
fn first_launch_training_and_daily_settings_match_the_public_contract() {
    let cfg = AppConfig::default();
    assert_eq!(cfg.training.groups.len(), 1);
    let targets = &cfg.training.groups[0];
    assert_eq!(targets.label, "五维 600 · 追总评");
    assert_eq!(targets.targets, [600; 5]);
    assert_eq!(cfg.training.overflow_discount_pct, 100);
    assert_eq!(cfg.training.skill_pt_scale_pct, Some(100));
    assert_eq!(targets.priorities, [1; 5]);
    assert!(!cfg.policy.allow_free_factor_reroll && cfg.factor_targets.max_tp_per_reroll.is_none());
    assert!(!cfg.parity.official_auto && !cfg.parity.alarm_date_policy.enabled);
    assert_eq!(cfg.policy.max_runs, 1);
    assert!(cfg.ops.download_pictures && !cfg.ops.close_to_tray);
    assert!(!cfg.races.enable_optional_g1 && !cfg.races.enable_fan_farming);
    let daily = &cfg.daily;
    assert!(!daily.team_trials && !daily.daily_races && !daily.legend_race && !daily.club_shoes);
    assert!(!daily.limited_shop && !daily.free_gacha && !daily.claim_missions && !daily.claim_presents);
    assert!(!daily.limited_legend_race && !daily.club_request_shoes);
}

#[test]
fn saved_daily_choices_without_a_page_load_as_what_the_tasks_do() {
    let mut daily = crate::DailyTaskConfig { limited_shop: true, batch: 1, ..Default::default() };
    daily.drop_unsupported();
    assert_eq!(daily, crate::DailyTaskConfig::default());
    daily.batch = 4;
    daily.drop_unsupported();
    assert_eq!(daily.batch, 4);
}

#[test]
fn own_training_goals_survive_saving() {
    let mut cfg = AppConfig::default();
    cfg.training.groups[0].targets = [1150, 1120, 1120, 650, 900];
    cfg.training.groups[0].priorities = [9, 9, 9, 5, 6];
    (cfg.training.overflow_discount_pct, cfg.training.skill_pt_scale_pct) = (25, Some(135));
    let loaded = AppConfig::from_json_str(&cfg.to_json_pretty().unwrap()).unwrap();
    assert_eq!(loaded.training, cfg.training);
}

#[test]
fn loading_previous_training_values_preserves_the_saved_group_and_null_scale() {
    let mut saved = serde_json::to_value(AppConfig::default()).unwrap();
    let training = &mut saved["training"];
    training["groups"] = serde_json::json!([{
        "label": "育成", "targets": [1100, 1100, 1100, 600, 600], "priorities": [1, 1, 1, 1, 1]
    }]);
    training["overflow_discount_pct"] = 25.into();
    training["skill_pt_scale_pct"] = serde_json::Value::Null;
    let loaded = AppConfig::from_json_str(&saved.to_string()).unwrap();
    assert_eq!(serde_json::to_value(loaded.training).unwrap(), saved["training"]);
}

#[test]
fn scenario_id_maps_strictly() {
    for id in 0..7 { assert_eq!(ScenarioKind::from_game_scenario_id(id), ScenarioKind::Unsupported); }
    assert_eq!(ScenarioKind::from_game_scenario_id(7), ScenarioKind::Uaf);
    assert_eq!(ScenarioKind::Uaf.max_turn(), 78);
    assert_eq!(ScenarioKind::from_game_scenario_id(99), ScenarioKind::Unsupported);
    assert_eq!(ScenarioKind::Unsupported.max_turn(), 0);
}

#[test]
fn parity_enum_serde_strings_match_frontend_contract() {
    use crate::config_parity::*;
    assert_eq!(serde_json::to_string(&crate::StateSource::Vision).unwrap(), r#""vision""#);
    assert_eq!(serde_json::to_string(&ScenarioKind::Uaf).unwrap(), r#""uaf""#);
    assert_eq!(serde_json::to_string(&AlarmPhase::All).unwrap(), r#""all""#);
    assert_eq!(serde_json::to_string(&AlarmPhase::Years1To3).unwrap(), r#""years1_to3""#);
    assert_eq!(serde_json::to_string(&AlarmPhase::FinalsOnly).unwrap(), r#""finals_only""#);
    assert_eq!(serde_json::to_string(&AlarmPhase::G1Only).unwrap(), r#""g1_only""#);
    assert_eq!(serde_json::to_string(&DeviceBackend::MuMuIpc).unwrap(), r#""mu_mu_ipc""#);
    assert_eq!(serde_json::to_string(&DeviceBackend::AdbFallback).unwrap(), r#""adb_fallback""#);
    assert_eq!(serde_json::to_string(&DailyRaceKind::Money).unwrap(), r#""money""#);
}

#[test]
fn optional_ui_persistence_keys_default_and_roundtrip() {
    let mut cfg = AppConfig::default();
    assert!(!cfg.races.smart_optional_race);
    assert!(!cfg.events.pause_on_unknown);
    assert_eq!(cfg.daily.club_request_shoe_type, None);

    cfg.races.smart_optional_race = true;
    cfg.events.pause_on_unknown = true;
    cfg.daily.club_request_shoe_type = Some(3);
    let decoded = AppConfig::from_json_str(&cfg.to_json_pretty().unwrap()).unwrap();
    assert!(decoded.races.smart_optional_race);
    assert!(decoded.events.pause_on_unknown);
    assert_eq!(decoded.daily.club_request_shoe_type, Some(3));
}

#[test]
fn settings_that_never_worked_are_read_as_what_they_did() {
    let mut raw = serde_json::to_value(AppConfig::default()).unwrap();
    assert_eq!(raw["prep"]["tp_recovery"], "wait");
    assert_eq!(raw["daily"]["rp_recovery"], "wait");
    raw["prep"]["tp_recovery"] = "allow_carrots".into();
    raw["daily"]["rp_recovery"] = "drink_only".into();
    let parsed = AppConfig::from_value(raw.clone()).unwrap();
    assert_eq!(parsed.prep.tp_recovery, TpRecoveryPolicy::DrinkOnly);
    assert_eq!(parsed.daily.rp_recovery, RpRecoveryPolicy::DrinkOnly);
    let saved = serde_json::to_value(parsed).unwrap();
    assert_eq!(saved["prep"]["tp_recovery"], "drink_only");
    raw["daily"]["rp_recovery"] = "allow_carrots".into();
    assert!(AppConfig::from_value(raw).unwrap_err().contains("daily.rp_recovery"));
}

#[test]
fn the_search_takes_the_threads_that_were_set() {
    use crate::{UafSearchProfile, UafSearchSettings};
    let mut cfg = AppConfig::default();
    let auto = cfg.scenario_extras.uaf_search();
    assert_eq!(auto.profile, UafSearchProfile::Fast);
    assert!((2..=8).contains(&auto.threads));
    cfg.scenario_extras.uaf_search_threads = Some(12);
    cfg.scenario_extras.uaf_model = UafSearchProfile::Full;
    cfg.validate_values().unwrap();
    assert_eq!(cfg.scenario_extras.uaf_search(), UafSearchSettings { profile: UafSearchProfile::Full, threads: 12 });
    for threads in [0, 17] {
        cfg.scenario_extras.uaf_search_threads = Some(threads);
        assert!(cfg.validate_values().is_err(), "{threads}");
    }
}

#[test]
fn old_uaf_choices_keep_their_search_budget_and_only_write_r83() {
    use crate::UafSearchProfile::{Fast, Full};
    let mut cfg = AppConfig::default();
    cfg.races.skip_won_repeats = true;
    cfg.skill_prefs.pre_race_min_sp = Some(420);
    assert_eq!(cfg.scenario_extras.uaf_model, Fast);
    let mut old = serde_json::json!(cfg);
    old["scenario_extras"].as_object_mut().unwrap().remove("uaf_model").unwrap();
    assert_eq!(serde_json::json!(serde_json::from_value::<AppConfig>(old.clone()).unwrap()), serde_json::json!(cfg));
    for (names, profile, canonical, argument) in [
        (&["classic", "shared_r82", "shared_r82_search_fast", "shared_r83", "shared_r83_search_fast"][..],
            Fast, "shared_r83_search_fast", "fast"),
        (&["shared_r82_search", "shared_r83_search"][..], Full, "shared_r83_search", "full"),
    ] {
        cfg.scenario_extras.uaf_model = profile;
        assert_eq!(profile.argument(), argument);
        for name in names {
            old["scenario_extras"]["uaf_model"] = serde_json::json!(name);
            let decoded = AppConfig::from_json_str(&old.to_string()).unwrap();
            assert_eq!(serde_json::json!(decoded), serde_json::json!(cfg));
            let saved = serde_json::json!(decoded);
            assert_eq!(saved["scenario_extras"]["uaf_model"], canonical);
            assert_eq!(serde_json::json!(serde_json::from_value::<AppConfig>(saved).unwrap()), serde_json::json!(cfg));
        }
    }
    for bad in [serde_json::json!("shared_r84"), serde_json::json!(""), serde_json::Value::Null] {
        old["scenario_extras"]["uaf_model"] = bad;
        assert!(serde_json::from_value::<AppConfig>(old.clone()).is_err());
    }
}
