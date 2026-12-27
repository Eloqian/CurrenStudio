use uma_brain::{
    UafTurnInput, compile_objective, compile_objective_with_races, encode_uaf_nn_v2,
    legal_action_mask, to_display, to_internal_u32,
};
use uma_core::{StatConditionGroup, TrainingRulesConfig};

fn reference_tuning() -> TrainingRulesConfig {
    TrainingRulesConfig {
        groups: vec![],
        skill_pt_scale_pct: None,
        deficit_penalty_x10: 60,
        overflow_discount_pct: 25,
        ..Default::default()
    }
}

fn group(targets: [u16; 5], priorities: [u8; 5]) -> StatConditionGroup {
    StatConditionGroup {
        label: String::new(),
        targets,
        priorities,
    }
}

#[test]
fn stat_units_retain_half_points_and_widen_large_targets() {
    assert_eq!(to_display(1199), 1199.0);
    assert_eq!(to_display(1201), 1200.5);
    assert_eq!(to_display(2000), 1600.0);
    assert_eq!(to_internal_u32(1600), 2000);
    assert_eq!(to_internal_u32(u16::MAX), 129870);
}

#[test]
fn larger_target_owns_its_priority_and_the_first_group_wins_ties() {
    let cfg = TrainingRulesConfig {
        groups: vec![
            group([1200, 400, 0, 0, 0], [10, 250, 250, 0, 0]),
            group([1100, 800, 0, 0, 0], [255, 30, 0, 0, 0]),
            group([1200, 800, 0, 0, 0], [250, 1, 0, 0, 0]),
        ],
        ..Default::default()
    };
    let spec = compile_objective(&cfg);
    assert_eq!(spec.requested_targets_disp, [1200, 800, 0, 0, 0]);
    assert_eq!(spec.terminal_priorities, [0.5, 1.5, 1., 1., 1.]);
    for priority in [0, 10, 255] {
        let equal = compile_objective(&TrainingRulesConfig {
            groups: vec![group([600; 5], [priority; 5])],
            ..Default::default()
        });
        assert_eq!(equal.terminal_priorities, [1.; 5]);
    }
}

#[test]
fn fixed_point_tuning_compiles_without_targets() {
    let mut cfg = reference_tuning();
    {
        let obj = compile_objective(&cfg);
        assert_eq!(obj.skill_pt_weight_scale, 1.35);
        assert_eq!(obj.requested_targets_disp, [0; 5]);
        assert_eq!(obj.terminal_priorities, [1.; 5]);
        assert_eq!(obj.stat_weights, [1.; 5]);
    }
    cfg.skill_pt_scale_pct = Some(125);
    cfg.deficit_penalty_x10 = 85;
    cfg.overflow_discount_pct = 20;
    let obj = compile_objective(&cfg);
    assert_eq!(
        (
            obj.skill_pt_weight_scale,
            obj.deficit_penalty_weight,
            obj.overflow_discount
        ),
        (1.25, 8.5, 0.20)
    );
}

#[test]
fn model_receives_display_targets_gaps_and_priorities() {
    let cfg = TrainingRulesConfig {
        groups: vec![group([1201, 1100, 600, 0, 0], [2, 3, 1, 0, 0])],
        ..Default::default()
    };
    let input = UafTurnInput {
        stats_disp: [Some(1600), Some(1099), Some(600), Some(1800), Some(5)],
        ..Default::default()
    };
    let features = encode_uaf_nn_v2(&input, &compile_objective(&cfg), &legal_action_mask(&input));
    assert_eq!(&features[590..595], &[1201.0 / 1600.0, 1100.0 / 1600.0, 600.0 / 1600.0, 0.0, 0.0]);
    assert_eq!(&features[595..600], &[1.0, 1.0, 1.0, 0.0, 0.0]);
    assert_eq!(&features[600..605], &[-0.399, 0.001, 0.0, 0.0, 0.0]);
    assert_eq!(&features[615..620], &[0.5, 0.75, 0.25, 0.5, 0.5]);
}

#[test]
fn model_receives_effective_penalty_discount_and_skill_weights() {
    let input = UafTurnInput::default();
    let encode = |cfg: &TrainingRulesConfig| {
        encode_uaf_nn_v2(&input, &compile_objective(cfg), &legal_action_mask(&input))
    };
    let mut cfg = reference_tuning();
    let implicit = encode(&cfg);
    assert_eq!(&implicit[621..624], &[0.6, 0.25, 0.675]);
    let implicit_objective = compile_objective(&cfg);
    cfg.skill_pt_scale_pct = Some(135);
    assert_eq!(compile_objective(&cfg), implicit_objective);
    assert_eq!(encode(&cfg), implicit);
    cfg.overflow_discount_pct = 100;
    cfg.deficit_penalty_x10 = 85;
    cfg.skill_pt_scale_pct = Some(125);
    assert_eq!(&encode(&cfg)[621..624], &[0.85, 1.0, 0.625]);
}

#[test]
fn canonical_hash_tracks_effective_tuning_and_order_and_ignores_labels() {
    let hash = |cfg: &TrainingRulesConfig| compile_objective(cfg).objective_hash;
    assert_eq!(hash(&reference_tuning()), "8aba35d773363ddf");
    let cfg = TrainingRulesConfig {
        groups: vec![group([600; 5], [1; 5]), group([1100; 5], [2; 5])],
        ..reference_tuning()
    };
    let initial = hash(&cfg);
    for changed in [
        TrainingRulesConfig {
            skill_pt_scale_pct: Some(100),
            ..cfg.clone()
        },
        TrainingRulesConfig {
            deficit_penalty_x10: 61,
            ..cfg.clone()
        },
        TrainingRulesConfig {
            overflow_discount_pct: 26,
            ..cfg.clone()
        },
    ] {
        assert_ne!(hash(&changed), initial);
    }
    let mut other = cfg.clone();
    other.groups.swap(0, 1);
    assert_ne!(hash(&other), initial);
    other = cfg.clone();
    other.groups[0].targets[0] += 1;
    assert_ne!(hash(&other), initial);
    other = cfg.clone();
    other.groups[0].priorities[1] += 1;
    assert_ne!(hash(&other), initial);
    other = cfg.clone();
    other.groups[0].label = "cosmetic".into();
    assert_eq!(hash(&other), initial);
}

#[test]
fn race_turns_hash_canonically() {
    let cfg = TrainingRulesConfig {
        groups: vec![group([600; 5], [1; 5])],
        ..Default::default()
    };
    let empty_races = compile_objective_with_races(&reference_tuning(), &[]);
    assert_eq!(empty_races.objective_hash, "8aba35d773363ddf");
    assert!(empty_races.planned_race_turns.is_empty());

    let a = compile_objective_with_races(&cfg, &[28, 22, 22, 99, 14]);
    let b = compile_objective_with_races(&cfg, &[14, 22, 28]);
    assert_eq!(a.planned_race_turns, vec![14, 22, 28]);
    assert_eq!(a.objective_hash, b.objective_hash);
    assert_ne!(a.objective_hash, compile_objective(&cfg).objective_hash);
}
