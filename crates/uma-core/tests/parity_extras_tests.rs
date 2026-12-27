use uma_core::*;

#[test]
fn parity_extras_defaults_and_serde_roundtrip() {
    let empty = ParityExtrasConfig::default();
    assert!(!empty.official_auto);
    assert_eq!(empty.alarm_date_policy.date_mode, AlarmDateMode::Unlimited);
    assert!(!empty.alarm_date_policy.enabled);
    assert!(!empty.alarm_date_policy.should_show_date_slots());
    assert_eq!(empty.daily.legend_runner_sort, LegendRunnerSort::KeepCurrent);
    assert_eq!(empty.daily.free_gacha_max_scans, 15);

    let cfg = AppConfig::default();
    let json = cfg.to_json_pretty().unwrap();
    let decoded = AppConfig::from_json_str(&json).unwrap();
    assert_eq!(decoded.parity, empty);

    // A file from before these settings loads with the race plan on.
    let mut old = serde_json::to_value(&cfg).unwrap();
    old["parity"].as_object_mut().unwrap().remove("official").unwrap();
    old["parity"]["official_auto"] = true.into();
    let loaded = AppConfig::from_value(old).unwrap().parity;
    assert!(loaded.official_auto && loaded.official.load_race_plan);
    assert_eq!(loaded.official.policy, OfficialPolicy::Balanced);
    assert_eq!(loaded.official.race_plan, None);
    for (plan, valid) in [(0, false), (1, true), (8, true), (9, false)] {
        let mut value = serde_json::to_value(&cfg).unwrap();
        value["parity"]["official"]["race_plan"] = plan.into();
        let read = AppConfig::from_value(value).unwrap();
        assert_eq!((read.parity.official.race_plan, read.validate_values().is_ok()), (Some(plan), valid));
    }
    assert_eq!(serde_json::to_string(&OfficialPolicy::Sprint).unwrap(), r#""sprint""#);

    assert_eq!(serde_json::to_string(&AlarmDateMode::Allowlist).unwrap(), r#""allowlist""#);
    assert_eq!(serde_json::to_string(&LegendRunnerSort::EvaluationDesc).unwrap(), r#""evaluation_desc""#);
    assert_eq!(serde_json::to_string(&ParfaitPolicy::BoostOrGift).unwrap(), r#""boost_or_gift""#);
    assert_eq!(serde_json::to_string(&EventRewardMode::SmartAvoidSkills).unwrap(), r#""smart_avoid_skills""#);
}

#[test]
fn parity_extras_sanitizes_bounds_and_alarm_slots() {
    let mut cfg = ParityExtrasConfig::default();
    cfg.alarm_date_policy.date_mode = AlarmDateMode::Allowlist;
    cfg.alarm_date_policy.allowlist_turns = vec![
        Some(13), Some(14), None, Some(72), Some(73),
        Some(20), Some(21), Some(22), Some(23), Some(24), Some(25), Some(26),
    ];
    cfg.daily.free_gacha_max_scans = 0;

    let clean = cfg.sanitized();
    assert_eq!(clean.alarm_date_policy.allowlist_turns.len(), 10);
    assert_eq!(clean.alarm_date_policy.allowlist_turns[0], None); // 13 < 14
    assert_eq!(clean.alarm_date_policy.allowlist_turns[1], Some(14));
    assert_eq!(clean.alarm_date_policy.allowlist_turns[3], Some(72));
    assert_eq!(clean.alarm_date_policy.allowlist_turns[4], None); // 73 > 72
    assert_eq!(clean.daily.free_gacha_max_scans, 1);
    assert!(clean.alarm_date_policy.should_show_date_slots());
}
