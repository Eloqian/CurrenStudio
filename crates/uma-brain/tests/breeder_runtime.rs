use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use uma_brain::{Aptitude, BreederContext, BreederError, BreederOption, BreederPriors, CareerTier, DedupMode, ObservedAptitudes, MissingAptitudePolicy};

fn models_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../resources/models")
}

#[test]
fn observed_aptitudes_preserve_the_game_scale() {
    assert_eq!(Aptitude::from_game_db(0), None);
    assert_eq!(Aptitude::from_game_db(1), Some(Aptitude::G));
    assert_eq!(Aptitude::from_game_db(7), Some(Aptitude::A));
    assert_eq!(Aptitude::from_game_db(8), Some(Aptitude::S));
    assert_eq!(Aptitude::from_game_db(9), None);
}

#[test]
fn breeder_dp_parity_edge_cases_and_bruteforce_equivalence() {
    let priors = BreederPriors::load(&models_dir().join("breeder_priors_v1.json")).unwrap();
    let opts = vec![
        BreederOption { option_id: "w1".into(), family_id: "20001".into(), final_skill_id: 200012, group_id: 20001, rarity: 1, cost: 90, is_double_circle: false, is_inherited_unique: false, is_negative: false, race_bashin: None },
        BreederOption { option_id: "d1".into(), family_id: "20001".into(), final_skill_id: 200011, group_id: 20001, rarity: 1, cost: 200, is_double_circle: true, is_inherited_unique: false, is_negative: false, race_bashin: None },
        BreederOption { option_id: "g2".into(), family_id: "20035".into(), final_skill_id: 200351, group_id: 20035, rarity: 2, cost: 280, is_double_circle: false, is_inherited_unique: false, is_negative: false, race_bashin: None },
        BreederOption { option_id: "w2".into(), family_id: "20035".into(), final_skill_id: 200352, group_id: 20035, rarity: 1, cost: 140, is_double_circle: false, is_inherited_unique: false, is_negative: false, race_bashin: None },
        BreederOption { option_id: "w3".into(), family_id: "20013".into(), final_skill_id: 200132, group_id: 20013, rarity: 1, cost: 90, is_double_circle: false, is_inherited_unique: false, is_negative: false, race_bashin: None },
    ];
    let apts = ObservedAptitudes::all(Aptitude::A, Aptitude::A, Aptitude::A);
    let ctx_dim = BreederContext {
        budget_pt: 450, eval_rank_tier: "ug_plus".into(), base_affinity: 140.0, shared_g1_wins: 5,
        career_tier: CareerTier::Senior, surface: 1, min_bashin_floor: 1.5,
        dedup_mode: DedupMode::DiminishingCoverage,
        target_group_weights: HashMap::from([(20001, 3.0), (20035, 2.0)]),
        parent_owned_copies: HashMap::from([(20001, 1)]),
        grandparent_owned_copies: HashMap::from([(20001, 2)]),
        aptitudes: apts, ..Default::default()
    };
    let p_dim = priors.plan(&opts, &ctx_dim).unwrap();
    assert_eq!(p_dim.option_ids, vec!["w1", "g2"]);
    assert_eq!(p_dim.total_cost, 370);
    assert!((p_dim.total_breeder_utility - 2.4444).abs() < 1e-4);
    assert!((p_dim.total_race_bashin - 4.3384).abs() < 1e-4);

    let ctx_marg = BreederContext {
        eval_rank_tier: "ss_to_ss_plus".into(), career_tier: CareerTier::Classic, surface: 2,
        min_bashin_floor: 0.0, dedup_mode: DedupMode::MarginalInspirationProb, ..ctx_dim.clone()
    };
    let p_marg = priors.plan(&opts, &ctx_marg).unwrap();
    assert_eq!(p_marg.option_ids, vec!["w1", "g2"]);
    assert_eq!(p_marg.total_cost, 370);
    assert!((p_marg.total_breeder_utility - 23.0715).abs() < 1e-4);
    assert!((p_marg.total_race_bashin - 2.3951).abs() < 1e-4);

    // G1 affinity increases utility; parent dedup decreases it.
    let u_hi_g1 = priors.option_factor_utility(&opts[0], &ctx_dim);
    let u_lo_g1 = priors.option_factor_utility(&opts[0], &BreederContext { shared_g1_wins: 0, ..ctx_dim.clone() });
    let u_no_dup = priors.option_factor_utility(&opts[0], &BreederContext { parent_owned_copies: HashMap::new(), grandparent_owned_copies: HashMap::new(), ..ctx_dim.clone() });
    assert!(u_hi_g1 > u_lo_g1);
    assert!(u_no_dup > u_hi_g1);

    // Infeasible floor fails closed with exact max achievable.
    let err = priors.plan(&opts, &BreederContext { min_bashin_floor: 99.0, ..ctx_dim.clone() }).unwrap_err();
    assert!(matches!(err, BreederError::InfeasibleFloor { floor, max_achievable } if (floor - 99.0).abs() < 1e-9 && max_achievable > 0.0 && max_achievable < 99.0));

    // floor == 0: huge race_bashin never overrides higher factor utility, and negative noise is allowed.
    let lex_opts = vec![
        BreederOption { option_id: "hi_u_neg_b".into(), family_id: "a".into(), final_skill_id: 200012, group_id: 20001, rarity: 1, cost: 100, is_double_circle: false, is_inherited_unique: false, is_negative: false, race_bashin: Some(-0.02) },
        BreederOption { option_id: "lo_u_huge_b".into(), family_id: "b".into(), final_skill_id: 200022, group_id: 20002, rarity: 1, cost: 100, is_double_circle: false, is_inherited_unique: false, is_negative: false, race_bashin: Some(50.0) },
    ];
    let lex_ctx = BreederContext {
        budget_pt: 100, min_bashin_floor: 0.0,
        target_group_weights: HashMap::from([(20001, 1.05), (20002, 1.00)]),
        aptitudes: ObservedAptitudes::default(),
        missing_aptitude_policy: MissingAptitudePolicy::DegradeToBreederFactorOnly,
        ..Default::default()
    };
    let lex_plan = priors.plan(&lex_opts, &lex_ctx).unwrap();
    assert_eq!(lex_plan.option_ids, vec!["hi_u_neg_b"]);
    assert!(!lex_plan.warnings.is_empty());
    // DegradeToBreederFactorOnly rejected when floor > 0.
    assert!(matches!(
        priors.plan(&lex_opts, &BreederContext { min_bashin_floor: 1.0, ..lex_ctx }),
        Err(BreederError::MissingVisualAptitude(_))
    ));

    // Brute-force equivalence over 40 deterministic random multi-choice shops (5 families x 1..=2 opts).
    let mut seed = 0x5EED_CAFE_1234_5678u64;
    let mut next_u64 = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    for trial in 0..40 {
        let mut r_opts = Vec::new();
        let mut weights = HashMap::new();
        for f in 0..5usize {
            let gid = 20001 + f as u32;
            let w = (1 + (next_u64() % 4)) as f64;
            weights.insert(gid, w);
            r_opts.push(BreederOption {
                option_id: format!("f{f}_0"), family_id: format!("f{f}"),
                final_skill_id: gid * 10 + 2, group_id: gid, rarity: 1,
                cost: 60 + (next_u64() % 100) as u32, is_double_circle: false,
                is_inherited_unique: false, is_negative: false,
                race_bashin: Some(((next_u64() % 250) as f64 - 20.0) / 100.0),
            });
            if next_u64() % 2 == 0 {
                r_opts.push(BreederOption {
                    option_id: format!("f{f}_1"), family_id: format!("f{f}"),
                    final_skill_id: gid * 10 + 1, group_id: gid, rarity: 2,
                    cost: 120 + (next_u64() % 160) as u32, is_double_circle: false,
                    is_inherited_unique: false, is_negative: false,
                    race_bashin: Some(((next_u64() % 400) as f64) / 100.0),
                });
            }
        }
        let floor = if trial % 2 == 0 { 0.0 } else { (next_u64() % 25) as f64 / 10.0 };
        let r_ctx = BreederContext {
            budget_pt: 200 + (next_u64() % 300) as u32,
            min_bashin_floor: floor,
            target_group_weights: weights,
            aptitudes: apts,
            ..Default::default()
        };
        let mut fams: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for (i, o) in r_opts.iter().enumerate() {
            fams.entry(o.family_id.clone()).or_default().push(i);
        }
        let fam_list: Vec<Vec<usize>> = fams.into_values().collect();
        type BfKey = (i64, std::cmp::Reverse<u32>, i64, std::cmp::Reverse<usize>, std::cmp::Reverse<Vec<usize>>);
        let mut best_bf: Option<(BfKey, Vec<String>)> = None;
        #[allow(clippy::too_many_arguments)]
        fn dfs(
            fi: usize, fam_list: &[Vec<usize>], r_opts: &[BreederOption], priors: &BreederPriors,
            ctx: &BreederContext, floor: f64, cost: u32, u: f64, b: f64, picked: &mut Vec<usize>,
            best: &mut Option<(BfKey, Vec<String>)>,
        ) {
            if fi == fam_list.len() {
                if floor <= 1e-9 || b + 1e-9 >= floor {
                    let key = ((u * 1e6).round_ties_even() as i64, std::cmp::Reverse(cost), (b * 1e6).round_ties_even() as i64, std::cmp::Reverse(picked.len()), std::cmp::Reverse(picked.clone()));
                    if best.as_ref().is_none_or(|(bk, _)| key > *bk) {
                        let mut s = picked.clone();
                        s.sort_by(|&a, &b| r_opts[a].final_skill_id.cmp(&r_opts[b].final_skill_id).then_with(|| r_opts[a].option_id.cmp(&r_opts[b].option_id)));
                        *best = Some((key, s.into_iter().map(|i| r_opts[i].option_id.clone()).collect()));
                    }
                }
                return;
            }
            dfs(fi + 1, fam_list, r_opts, priors, ctx, floor, cost, u, b, picked, best);
            for &oi in &fam_list[fi] {
                if cost + r_opts[oi].cost <= ctx.budget_pt {
                    picked.push(oi);
                    dfs(fi + 1, fam_list, r_opts, priors, ctx, floor, cost + r_opts[oi].cost, u + priors.option_factor_utility(&r_opts[oi], ctx), b + priors.option_race_bashin(&r_opts[oi], ctx), picked, best);
                    picked.pop();
                }
            }
        }
        dfs(0, &fam_list, &r_opts, &priors, &r_ctx, floor, 0, 0.0, 0.0, &mut Vec::new(), &mut best_bf);
        match (priors.plan(&r_opts, &r_ctx), best_bf) {
            (Ok(dp_p), Some((_, bf_ids))) => assert_eq!(dp_p.option_ids, bf_ids, "trial {trial} floor {floor}"),
            (Err(BreederError::InfeasibleFloor { .. }), None) => {}
            (dp_r, bf_r) => panic!("trial {trial} mismatch: dp={dp_r:?} bf={bf_r:?}"),
        }
    }
}
