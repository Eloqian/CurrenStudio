use uma_core::{StatConditionGroup, TrainingRulesConfig};

#[test]
fn tuning_stays_within_its_bounds() {
    let mut cfg = TrainingRulesConfig {
        deficit_penalty_x10: 301,
        overflow_discount_pct: 101,
        skill_pt_scale_pct: Some(0),

        ..Default::default()
    };
    let bounded = cfg.sanitized();
    assert_eq!(
        (
            bounded.deficit_penalty_x10,
            bounded.overflow_discount_pct,
            bounded.skill_pt_scale_pct
        ),
        (120, 100, Some(20))
    );
    cfg.skill_pt_scale_pct = Some(301);
    assert_eq!(cfg.sanitized().skill_pt_scale_pct, Some(300));

    let extra_groups = TrainingRulesConfig {
        groups: (0..7)
            .map(|i| StatConditionGroup {
                label: format!("g{i}"),
                targets: [3500, 1200, 0, 0, 0],
                priorities: [1, 2, 0, 0, 0],
            })
            .collect(),
        ..Default::default()
    };
    let clamped = extra_groups.sanitized();
    assert_eq!(clamped.groups.len(), 5);
    assert!(clamped.groups.iter().all(|g| g.targets == [2000, 1200, 0, 0, 0]));
}
