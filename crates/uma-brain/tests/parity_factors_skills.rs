use uma_brain::*;
use uma_core::{FactorConditionGroup, FactorTargetConfig, StarPercent};

fn roll(id: u32, factors: &[u32]) -> FactorRoll {
    FactorRoll {
        lottery_id: id,
        factor_ids: factors.to_vec(),
    }
}
#[test]
fn without_a_goal_only_the_top_scored_stat_and_aptitude_are_the_target() {
    let target = |blue: [u32; 5], red: &[(&str, u32)], factors: &[u32]| {
        let targets = FactorTargetConfig {
            blue_weights: blue,
            red_weights: red.iter().map(|(tag, w)| ((*tag).to_owned(), *w)).collect(),
            ..Default::default()
        };
        score_roll(&roll(1, factors), &FactorPolicy { targets, ..Default::default() }).unwrap().target_three_star
    };
    let blue = [40, 90, 100, 20, 10];
    let red = [("long", 80), ("turf", 25)];
    for (factors, expected) in [
        (&[303, 3201][..], true), (&[302, 3403], true), (&[302, 3402], false),
        (&[503, 3201], false), (&[203, 3201], false), (&[101, 1103], false), (&[101, 3203], false),
    ] {
        assert_eq!(target(blue, &red, factors), expected, "{factors:?}");
    }
    // Equal scores are all the highest.
    assert!(target([0, 90, 90, 0, 0], &[], &[203, 3201]) && target([0; 5], &[], &[503, 3201]));
    // A colour without scores is no target beside one that has them.
    assert!(!target([0; 5], &red, &[303, 3201]) && !target(blue, &[], &[101, 3403]));
}

#[test]
fn matching_groups_require_the_same_roll_and_the_named_three_star_target() {
    let group = FactorConditionGroup {
        min_blue_stars: 2,
        blue_stats: vec![1],
        min_red_stars: 2,
        red_tags: vec!["mile".into()],
        required_white_tags: vec!["Final kick".into()],
        weight: 100,
        ..Default::default()
    };
    let cfg = FactorTargetConfig {
        groups: vec![group.clone()],
        stop_on_target_3star: true,
        ..Default::default()
    };
    let mut policy = FactorPolicy {
        targets: cfg,
        ..Default::default()
    };
    policy.factor_tags.insert(400, "Final kick".into());
    let rolls = [
        roll(1, &[103, 3203, 40001, 3000101]),
        roll(2, &[203, 3202, 40001, 3000101]),
    ];
    let ranked = compare_rolls(&rolls, &policy).unwrap();
    assert!(ranked[0].qualified && ranked[0].target_three_star);
    assert!(!ranked[1].qualified);
    assert_eq!(ranked[0].lottery_id, 2);
    assert!(score_roll(&roll(1, &[203, 3202, 40001]), &policy).unwrap().qualified);
    for factors in [
        &[203, 3202, 3000101][..],
        &[203, 3302, 40001, 3000101],
    ] {
        assert!(!score_roll(&roll(1, factors), &policy).unwrap().qualified);
    }
    policy.targets.groups = vec![
        FactorConditionGroup {
            min_red_stars: 3,
            red_tags: vec!["dirt".into()],
            ..Default::default()
        };
        5
    ];
    policy.targets.groups.push(group.clone());
    assert!(!score_roll(&rolls[1], &policy).unwrap().qualified);
    policy.targets.groups[4] = group;
    assert!(score_roll(&rolls[1], &policy).unwrap().qualified);
}

#[test]
fn blue_red_weights_apply_to_the_requested_groups() {
    let policy = FactorPolicy {
        targets: FactorTargetConfig {
            blue_weights: [0, 10, 0, 0, 0],
            red_weights: [("mile".into(), 20)].into(),
            ..Default::default()
        },
        ..Default::default()
    };
    let rolls = [roll(1, &[103, 3103]), roll(2, &[202, 3202])];
    let ranked = compare_rolls(&rolls, &policy).unwrap();
    assert_eq!((ranked[0].lottery_id, ranked[0].score), (2, 9.0));
    assert_eq!((ranked[1].lottery_id, ranked[1].score), (1, 0.0));
}

fn named_policy(targets: FactorTargetConfig) -> FactorPolicy {
    let factor_tags = [(40_000, "全国杯"), (40_001, "逆时针○"), (40_002, "孤狼"), (100_000, "Shadow Break")];
    FactorPolicy { targets, factor_tags: factor_tags.map(|(id, name)| (id, name.to_owned())).into() }
}

#[test]
fn every_factor_reports_its_points_and_named_whites_use_their_own_weight() {
    let policy = named_policy(FactorTargetConfig {
        blue_weights: [40, 90, 100, 20, 10],
        red_weights: [("long".into(), 80)].into(),
        green_weight: 7,
        // The circle may be left out of a setting.
        white_weights: [("逆时针".into(), 50), ("孤狼".into(), 0)].into(),
        white_weight: 4,
        star_percent: StarPercent { blue: [10, 50, 90], red: [20, 40, 80], green: [20, 60, 125], white: [20, 60, 125] },
        groups: vec![FactorConditionGroup { min_blue_stars: 2, weight: 1000, ..Default::default() }],
        ..Default::default()
    });
    let scored = score_roll(&roll(1, &[302, 3303, 10000001, 4000003, 4000102, 4000201]), &policy).unwrap();
    let points: Vec<_> = scored.factors.iter().map(|f| (f.name.as_str(), f.stars, f.points)).collect();
    assert_eq!(points, [
        ("power", 2, 50.0), ("medium", 3, 0.0), ("Shadow Break", 1, 1.4),
        ("全国杯", 3, 4.0), ("逆时针○", 2, 30.0), ("孤狼", 1, 0.0),
    ]);
    assert_eq!((scored.group_points, scored.score), (1000, 1085.4));
}

#[test]
fn independent_green_rates_can_change_the_winner_without_changing_whites() {
    let mut policy = named_policy(FactorTargetConfig {
        green_weight: 40,
        white_weights: [("逆时针".into(), 30)].into(),
        ..Default::default()
    });
    let rolls = [roll(1, &[101, 1101, 10_000_003, 4_000_101]), roll(2, &[101, 1101, 10_000_001, 4_000_103])];
    let first = compare_rolls(&rolls, &policy).unwrap();
    assert_eq!(first[0].lottery_id, 1);
    policy.targets.star_percent.green = [100; 3];
    let next = compare_rolls(&rolls, &policy).unwrap();
    assert_eq!(next[0].lottery_id, 2);
    assert_eq!(next[0].category_scores, [20., 10., 40., 30.]);
    assert_eq!(next[1].category_scores, [20., 10., 40., 15.]);
    policy.targets.star_percent.white = [0; 3];
    let tied = compare_rolls(&rolls, &policy).unwrap();
    assert_eq!((tied[0].lottery_id, tied[0].score, tied[1].score), (1, 70., 70.));
}

#[test]
fn default_scores_follow_the_stars_except_for_unnamed_whites() {
    let policy = named_policy(FactorTargetConfig { white_weights: [("逆时针".into(), 50)].into(), ..Default::default() });
    for (stars, expected) in [(1, [20.0, 10.0, 5.0, 10.0, 25.0]), (2, [30.0, 15.0, 8.0, 10.0, 40.0]), (3, [100.0, 50.0, 10.0, 10.0, 50.0])] {
        let ids = [500, 1200, 10_000_000, 4_000_000, 4_000_100].map(|group| group + stars);
        let scored = score_roll(&roll(1, &ids), &policy).unwrap();
        assert!(scored.factors.iter().map(|f| f.points).eq(expected), "{stars}");
        assert_eq!(scored.score, expected.iter().sum::<f64>());
    }
}

#[test]
fn rolls_worth_the_same_tie_whatever_fractions_make_up_the_total() {
    let policy = named_policy(FactorTargetConfig {
        white_weights: [("全国杯".into(), 1), ("逆时针".into(), 1), ("孤狼".into(), 1)].into(),
        star_percent: StarPercent { white: [10, 20, 30], ..Default::default() },
        ..Default::default()
    });
    // 0.3 against 0.1 and 0.2, where the left one wins a tie.
    let ranked = compare_rolls(&[roll(1, &[4_000_003]), roll(2, &[4_000_101, 4_000_202])], &policy).unwrap();
    assert_eq!(ranked.iter().map(|r| (r.lottery_id, r.score)).collect::<Vec<_>>(), [(1, 0.3), (2, 0.3)]);
}

#[test]
fn a_group_can_ask_for_white_factors_by_name_stars_and_number() {
    let whites = [4000003, 4000101, 4000202];
    let accepts = |names: &[&str], min_white_stars, min_white_count| {
        let policy = named_policy(FactorTargetConfig {
            groups: vec![FactorConditionGroup {
                required_white_tags: names.iter().map(|n| (*n).to_owned()).collect(),
                min_white_stars, min_white_count, ..Default::default()
            }],
            ..Default::default()
        });
        let ids = [&[101, 1101, 10000003][..], &whites].concat();
        score_roll(&roll(1, &ids), &policy).unwrap().qualified
    };
    assert!(accepts(&["全国杯", "逆时针"], 0, 0));
    assert!(!accepts(&["全国杯", "逆时针"], 2, 0));
    assert!(accepts(&["全国杯", "逆时针"], 2, 1));
    assert!(!accepts(&["全国杯", "追击"], 0, 0) && accepts(&["全国杯", "追击"], 0, 1));
    // Without names any white factor counts. The unique factor never does.
    assert!(accepts(&[], 2, 2) && !accepts(&[], 2, 3));
    assert!(accepts(&[], 3, 0) && accepts(&[], 0, 3) && !accepts(&[], 0, 4));
}
