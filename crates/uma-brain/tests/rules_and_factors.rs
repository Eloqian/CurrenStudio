use uma_brain::{FactorError, FactorPolicy, FactorRoll, compare_rolls, score_roll};

fn roll(lottery_id: u32, factor_ids: &[u32]) -> FactorRoll {
    FactorRoll {
        lottery_id,
        factor_ids: factor_ids.to_vec(),
    }
}

#[test]
fn factor_scores_preserve_category_weights_and_stable_roll_order() {
    let policy = FactorPolicy {
        targets: uma_core::FactorTargetConfig {
            groups: vec![uma_core::FactorConditionGroup {
                min_blue_stars: 2,
                blue_stats: vec![1],
                min_red_stars: 1,
                red_tags: vec!["front".into()],
                ..Default::default()
            }],
            ..Default::default()
        },
        ..Default::default()
    };
    let rows = [
        roll(8, &[203, 2101, 10000101, 4001]),
        roll(3, &[4001, 10000101, 2101, 203]),
        roll(7, &[103, 2203]),
    ];
    let ranked = compare_rolls(&rows, &policy).unwrap();
    assert_eq!(
        ranked.iter().map(|r| r.lottery_id).collect::<Vec<_>>(),
        [8, 3, 7]
    );
    assert_eq!(ranked[0].category_scores, [100.0, 10.0, 5.0, 10.0]);
    assert!(ranked[0].qualified);
    assert!(!ranked[2].qualified);
    assert!(matches!(
        score_roll(&roll(1, &[101, 102]), &policy),
        Err(FactorError::DuplicateGroup(1))
    ));
    assert_eq!(score_roll(&roll(1, &[3104]), &policy), Err(FactorError::InvalidId(3104)));
}
