use uma_core::SkillPrefConfig;

#[test]
fn an_empty_stage_schedule_roundtrips() {
    let configured = SkillPrefConfig {avoid_double_circle:true, must_buy_skill_ids:vec![10], min_pt_to_buy:50, ..Default::default()};
    let prefs: SkillPrefConfig = serde_json::from_value(serde_json::to_value(&configured).unwrap()).unwrap();
    assert!(prefs.avoid_double_circle);
    assert_eq!(prefs.must_buy_skill_ids, [10]);
    assert_eq!(prefs.min_pt_to_buy, 50);
    assert!(prefs.staged_budgets.is_empty());
}
