use super::*;

#[test]
fn invalid_config_does_not_replace_the_active_settings() {
    let service = EngineService::new(AppConfig::default());
    let mut config = service.config_snapshot();
    for invalid in [0, 1000, u32::MAX] {
        config.policy.max_runs = invalid;
        assert!(service.update_config(config.clone()).unwrap_err().to_string().contains("policy.max_runs must be in 1..=999"));
        assert_eq!(service.config_snapshot().policy.max_runs, 1);
    }
}

#[test]
fn goals_the_search_refuses_are_lowered_on_load_and_refused_when_set() {
    let mut old = AppConfig::default();
    old.training.groups[0].targets = [2500, 2000, 600, 0, 3000];
    old.training.deficit_penalty_x10 = 300;
    let loaded = crate::runtime_observer::parse_config(&old.to_json_pretty().unwrap()).unwrap();
    assert_eq!(loaded.training.groups[0].targets, [2000, 2000, 600, 0, 2000]);
    assert_eq!(loaded.training.deficit_penalty_x10, 120);
    let service = EngineService::new(loaded.clone());
    let refused = |cfg: AppConfig| service.update_config(cfg).unwrap_err().to_string();
    assert!(refused(old).contains("training.groups[0].targets[0] must be in 0..=2000"));
    let mut high = loaded.clone();
    high.training.deficit_penalty_x10 = 121;
    assert!(refused(high).contains("training.deficit_penalty_x10 must be in 0..=120"));
    service.update_config(loaded).unwrap();
}

#[test]
fn daily_choices_without_a_page_are_dropped_on_load() {
    use uma_core::{DailyTaskConfig, RpRecoveryPolicy};
    let load = |daily| crate::runtime_observer::parse_config(
        &AppConfig { daily, ..Default::default() }.to_json_pretty().unwrap()).unwrap().daily;
    let old = DailyTaskConfig {
        team_trials: true, team_trials_rp_budget: 3, rp_recovery: RpRecoveryPolicy::DrinkOnly,
        limited_legend_race: true, legend_race_slot: 2, ..Default::default()
    };
    assert_eq!(load(old), DailyTaskConfig { team_trials: true, legend_race_slot: 2, ..Default::default() });
    for (claim_presents, claim_missions) in [(false, false), (true, false), (false, true), (true, true)] {
        let daily = load(DailyTaskConfig { claim_presents, claim_missions, ..Default::default() });
        let claim = claim_presents || claim_missions;
        assert_eq!((daily.claim_presents, daily.claim_missions), (claim, claim));
    }
}

#[test]
fn a_race_that_is_not_held_on_its_date_holds_nothing_up() {
    let mut cfg = AppConfig::default();
    cfg.races.target_races_by_turn.insert(45, 1018);
    let service = EngineService::new(cfg.clone());
    // Without the race data the network has no calendar at all.
    let missing = "race_schedule_invalid: 缺少赛事数据，无法按日期安排比赛";
    assert_eq!(service.validate_start_run().unwrap_err(), missing);
    // The game's own automatic career never looks at this schedule.
    cfg.parity.official_auto = true;
    service.update_config(cfg.clone()).unwrap();
    service.validate_start_run().unwrap();
    cfg.parity.official_auto = false;
    let mut catalog = uma_brain::GameCatalog::default();
    catalog.set_races_for_test(vec![uma_brain::CatalogRaceCourse {
        id: 1018, name: "英里冠军赛".into(), grade: "G1".into(), turns: vec![45, 69], ..Default::default()
    }]);
    service.attach_catalog(std::sync::Arc::new(catalog));
    service.try_set_run_status(SessionRunStatus::Running).unwrap();
    for (day, id) in [(44, 1018), (45, 9999), (72, 1018)] {
        cfg.races.target_races_by_turn = [(day, id), (69, 1018)].into();
        service.update_config(cfg.clone()).unwrap();
        assert_eq!(service.snapshot().run_status, SessionRunStatus::Running, "saving pauses nothing");
        service.validate_start_run().unwrap();
        // The date itself has no effect further on.
        let rt = service.runtime.lock().unwrap();
        let dates = uma_brain::resolve_planned_race_turns(&cfg.races, uma_core::ScenarioKind::Uaf, rt.catalog.as_deref());
        assert_eq!(dates, [69]);
    }
}

/// Every file saved so far carries these keys, and a refused file keeps the program from opening.
#[test]
fn settings_that_are_gone_are_read_and_dropped() {
    let mut old = serde_json::to_value(AppConfig::default()).unwrap();
    let current = old.clone();
    for (key, value) in [("require_ep_bonus_45", serde_json::json!(true)), ("tp_wait_full_100", true.into()),
        ("switch_normal_after_cap", true.into()), ("min_blue_stars", 9.into()), ("min_white_factors", 3.into()),
        ("legacy_self_slot", 2.into()), ("legacy_friend_slot", serde_json::Value::Null)] {
        old["prep"][key] = value;
    }
    old["parity"]["prep"] = serde_json::json!({ "legacy_fallback_self_slot": null, "double_tp_unknown_max_retries": 5 });
    old["prep"]["stop_before_start"] = true.into();
    let loaded = crate::runtime_observer::parse_config(&old.to_string()).unwrap();
    assert!(loaded.prep.stop_before_start, "the headless program still offers this stop");
    let dir = std::env::temp_dir().join(format!("curren-old-profile-{}", std::process::id()));
    let service = EngineService::new(AppConfig::default());
    service.set_config_path(dir.join("config.json"));
    std::fs::create_dir_all(dir.join("profiles")).unwrap();
    std::fs::write(dir.join("profiles/old.json"), old.to_string()).unwrap();
    let active = service.config_snapshot().ops.active_profile;
    service.import_profiles(&serde_json::json!({ "bundled": old, active: old }).to_string()).unwrap();
    assert!(!service.config_snapshot().prep.stop_before_start, "the running settings");
    assert!(!crate::load_config_file(&dir.join("config.json")).unwrap().prep.stop_before_start, "the saved settings");
    // No page of the program can switch the stop off, so a profile does not bring it back.
    for name in ["old", "bundled"] {
        let profile = serde_json::json!(service.load_profile(name).unwrap());
        assert_eq!((&profile["prep"], &profile["parity"]), (&current["prep"], &current["parity"]), "{name}");
    }
    old["prep"]["never_was"] = true.into();
    assert!(crate::runtime_observer::parse_config(&old.to_string()).is_err());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_career_without_the_chosen_network_is_refused_before_it_starts() {
    let dir = std::env::temp_dir().join(format!("curren-no-network-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut cfg = AppConfig::default();
    let service = EngineService::new(cfg.clone());
    std::fs::write(dir.join("uaf_shared_r82.onnx"), b"retired").unwrap();
    let solver = crate::load_uaf_solver(
        &dir, cfg.scenario_extras.uaf_model, None, crate::UafOnnxProvider::Cpu);
    service.attach_uaf_solver(Some(solver));
    let refused = "uaf_solver_model_unattached: uaf_shared_model_or_checksum_missing: uaf_shared_r9.onnx";
    assert_eq!(service.validate_start_run().unwrap_err(), refused);
    assert_eq!(service.try_set_run_status(SessionRunStatus::Running).unwrap_err(), refused);
    assert_eq!(service.snapshot().run_status, SessionRunStatus::Idle);
    // Connecting an emulator forgets the career, not the missing file.
    service.reset_capture_instance(&cfg);
    assert_eq!(service.validate_start_run().unwrap_err(), refused);
    // The game's own automatic career needs no network of ours.
    cfg.parity.official_auto = true;
    service.update_config(cfg.clone()).unwrap();
    service.validate_start_run().unwrap();
    // Switched off during a batch, the next career would be ours and would spend its TP for nothing.
    service.try_set_run_status(SessionRunStatus::Running).unwrap();
    cfg.parity.official_auto = false;
    service.update_config(cfg).unwrap();
    assert_eq!(service.snapshot().run_status, SessionRunStatus::paused(refused));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn no_profile_switches_what_belongs_to_the_program() {
    let dir = std::env::temp_dir().join(format!("curren-profile-pictures-{}", std::process::id()));
    let service = EngineService::new(AppConfig::default());
    service.set_config_path(dir.join("config.json"));
    let mut off = AppConfig::default();
    (off.ops.download_pictures, off.ops.close_to_tray) = (false, true);
    service.update_config(off.clone()).unwrap();
    // Written before the switch existed.
    let mut old = serde_json::to_value(AppConfig::default()).unwrap();
    old["ops"].as_object_mut().unwrap().remove("download_pictures").unwrap();
    std::fs::create_dir_all(dir.join("profiles")).unwrap();
    std::fs::write(dir.join("profiles/old.json"), old.to_string()).unwrap();
    let kept = |ops: &uma_core::OpsConfig| !ops.download_pictures && ops.close_to_tray;
    let loaded = service.load_profile("old").unwrap();
    assert!(kept(&loaded.ops));
    service.save_profile("old", AppConfig { ops: uma_core::OpsConfig { download_pictures: true, close_to_tray: false, ..loaded.ops.clone() }, ..loaded }).unwrap();
    assert!(kept(&service.config_snapshot().ops) && service.config_snapshot().ops.active_profile == "old");
    let file = std::fs::read_to_string(dir.join("profiles/old.json")).unwrap();
    assert!(!file.contains("close_to_tray"), "0.1.3 has to read it");
    service.import_profiles(&serde_json::json!({ "old": old }).to_string()).unwrap();
    assert!(kept(&service.config_snapshot().ops));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn every_change_of_the_settings_is_told_to_the_open_pages() {
    let service = EngineService::new(AppConfig::default());
    let changes = service.subscribe_state_changes();
    let before = service.snapshot().config_rev;
    let mut config = AppConfig::default();
    config.policy.max_runs = 3;
    service.update_config(config).unwrap();
    assert!(changes.has_changed().unwrap() && service.snapshot().config_rev > before);
    // A refused setting is none.
    let before = service.snapshot().config_rev;
    let mut refused = AppConfig::default();
    refused.ops.sleep_after_minutes = Some(0);
    service.update_config(refused).unwrap_err();
    assert_eq!(service.snapshot().config_rev, before);
}

#[test]
fn saving_over_a_corrupt_active_profile_replaces_it() {
    let dir = std::env::temp_dir().join(format!("curren-profile-repair-{}", std::process::id()));
    let service = EngineService::new(AppConfig::default());
    service.set_config_path(dir.join("config.json"));
    let mut config = AppConfig::default();
    config.ops.active_profile = "training".into();
    config.policy.max_runs = 3;
    std::fs::create_dir_all(dir.join("profiles")).unwrap();
    std::fs::write(dir.join("profiles/training.json"), b"{broken").unwrap();
    assert!(matches!(service.load_profile("training"), Err(crate::ControlError::InvalidConfig(_))));
    service.save_profile("training", config.clone()).unwrap();
    assert_eq!(serde_json::json!(service.load_profile("training").unwrap()), serde_json::json!(config));
    assert_eq!(serde_json::json!(service.config_snapshot()), serde_json::json!(config));
    std::fs::remove_dir_all(dir).unwrap();
}
