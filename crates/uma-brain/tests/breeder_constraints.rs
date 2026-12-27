//! Live preferences, pedigree and race floors must all constrain one portfolio.

use std::{collections::HashMap, path::Path};

use uma_brain::{
    Aptitude, BreederContext, BreederOption, BreederPriors, CatalogSkill, GameCatalog,
    MissingAptitudePolicy, ObservedAptitudes, ScannedSkillOffer, SkillShopVisit,
    SkillPlanningError, VisionSkillPlan, plan_vision_breeding_skills,
};
use uma_core::{SkillBuyRule, SkillPrefConfig, config_parity::StagedSkillBudget};

fn priors() -> BreederPriors {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../resources/models");
    BreederPriors::load(&dir.join("breeder_priors_v1.json")).unwrap()
}

fn context(floor: f64) -> BreederContext {
    BreederContext {
        aptitudes: ObservedAptitudes::all(Aptitude::A, Aptitude::A, Aptitude::A),
        min_bashin_floor: floor,
        budget_pt: 100,
        ..Default::default()
    }
}

#[test]
fn live_breeder_upgrade_only_earns_the_increment_over_the_learned_factor() {
    let priors = priors();
    let mut ctx = context(0.0);
    ctx.target_group_weights.insert(20036, 1.5);
    let skills = [(200382, "直线恢复", 1), (200381, "喘口气", 2), (200362, "直线能手", 1)];
    let catalog = GameCatalog::from_parts(
        vec![],
        skills.map(|(id, name, rarity)| CatalogSkill {
            id, name: name.into(), group_id: (id / 10) as i32, rarity, rate: rarity,
            grade: 100 * rarity, cost: 100, display_order: id as i32, category: 0,
        }).into());
    let offers = skills.map(|(id, name, _)| ScannedSkillOffer {
        name_ocr: name.into(),
        cost: (id != 200382).then_some(100),
        hint_discount_pct: None,
        acquired: id == 200382,
        buyable_now: id != 200382,
    });
    let solve = |offers: &[ScannedSkillOffer]| {
        plan_vision_breeding_skills(&catalog, 100, offers, &priors, &ctx, &SkillPrefConfig { buy_rule: SkillBuyRule::BestValue, ..Default::default() },
            SkillShopVisit { turn: Some(78), ..Default::default() },
        ).unwrap()
    };
    let upgrade = solve(&offers[..2]);
    let fresh = solve(&offers[1..]);
    assert_eq!(upgrade.selected_skill_ids, [200381]);
    assert_eq!(fresh.selected_skill_ids, [200381]);
    // White and gold have 20% and 40% drop rates respectively.
    assert!((fresh.utility - 2 * upgrade.utility).abs() <= 1);
    assert_eq!(solve(&offers).selected_skill_ids, [200362]);
}

#[test]
fn pareto_pruning_keeps_exact_floor_candidate() {
    let option = |id, bashin| BreederOption {
        option_id: format!("s{id}"),
        family_id: "family".into(),
        final_skill_id: id,
        group_id: id / 10,
        rarity: 1,
        cost: 100,
        is_double_circle: false,
        is_inherited_unique: false,
        is_negative: false,
        race_bashin: Some(bashin),
    };
    let options = [option(200012, 0.9999996), option(200022, 1.0)];
    let ctx = BreederContext {
        target_group_weights: HashMap::from([(20001, 2.0)]),
        ..context(1.0)
    };
    let priors = priors();
    assert!(
        priors.option_factor_utility(&options[0], &ctx)
            > priors.option_factor_utility(&options[1], &ctx)
    );
    let plan = priors.plan(&options, &ctx).unwrap();
    assert_eq!(plan.final_skill_ids, [200022]);
}

fn plan(
    ctx: &BreederContext,
    prefs: &SkillPrefConfig,
    priors: &BreederPriors,
) -> Result<VisionSkillPlan, SkillPlanningError> {
    let skills = [(200012, "右回り"), (200022, "左回り"), (200132, "晴れの日")];
    let catalog = GameCatalog::from_parts(
        vec![],
        skills
            .map(|(id, name)| CatalogSkill {
                id,
                name: name.into(),
                group_id: (id / 10) as i32,
                rarity: 1,
                rate: 1,
                grade: 120,
                cost: 100,
                display_order: id as i32,
                category: 0,
            })
            .into());
    let offers = skills.map(|(_, name)| ScannedSkillOffer {
        name_ocr: name.into(),
        cost: Some(100),
        hint_discount_pct: None,
        acquired: false,
        buyable_now: true,
    });
    let visit = SkillShopVisit { turn: Some(78), post_career: !prefs.must_buy().is_empty() };
    plan_vision_breeding_skills(&catalog, 300, &offers, priors, ctx, prefs, visit)
}

#[test]
fn the_floor_comes_before_must_buy_skills_and_those_before_the_tiers() {
    let priors = priors();
    let prefs = SkillPrefConfig {
        must_buy_skill_ids: vec![200012],
        staged_budgets: vec![StagedSkillBudget {
            min_turn: 72,
            max_turn: 78,
            max_spend_pt: Some(200),
            allowed_skill_tiers: vec![vec![200022], vec![200132]],
            ..Default::default()
        }],
        ..Default::default()
    };
    let missing = BreederContext {
        aptitudes: ObservedAptitudes::default(),
        missing_aptitude_policy: MissingAptitudePolicy::DegradeToBreederFactorOnly,
        ..context(0.3)
    };
    assert!(matches!(
        plan(&missing, &prefs, &priors),
        Err(SkillPlanningError::MissingVisualAptitude(_))
    ));
    let preferred = plan(&context(0.3), &prefs, &priors).unwrap();
    assert!(preferred.degradation_reason.is_none());
    assert_eq!(preferred.selected_skill_ids, [200012, 200022]);
    let feasible = plan(&context(0.8), &prefs, &priors).unwrap();
    assert_eq!(feasible.selected_skill_ids, [200012, 200132]);
    assert_eq!(feasible.total_cost, 200);
    // With the must-buy skill 0.8931 is the most, without it 0.9462.
    assert_eq!(plan(&context(0.9), &prefs, &priors).unwrap().selected_skill_ids, [200022, 200132]);
    assert!(matches!(plan(&context(0.95), &prefs, &priors), Err(SkillPlanningError::InfeasibleFloor { .. })));

}

#[test]
fn live_breeder_uses_lineage_inside_a_tier() {
    let priors = priors();
    let prefs = SkillPrefConfig {
        must_buy_skill_ids: vec![200132],
        staged_budgets: vec![StagedSkillBudget {
            min_turn: 72,
            max_turn: 78,
            reserve_pt: 100,
            allowed_skill_tiers: vec![vec![200012, 200022]],
            ..Default::default()
        }],
        ..Default::default()
    };
    let mut ctx = context(0.8);
    ctx.parent_owned_copies.insert(20002, 2);
    let ranked = plan(&ctx, &prefs, &priors).unwrap();
    assert_eq!(ranked.selected_skill_ids, [200012, 200132]);
}

#[test]
fn negative_priority_releases_the_budget_for_another_skill() {
    let priors=priors();
    let mut prefs=SkillPrefConfig {buy_rule: SkillBuyRule::BestValue, staged_budgets:vec![StagedSkillBudget {
        min_turn:78,max_turn:78,max_spend_pt:Some(100), ..Default::default()}],..Default::default()};
    let ctx=context(0.);
    let initial=plan(&ctx,&prefs,&priors).unwrap();
    assert_eq!(initial.selected_skill_ids.len(),1);
    let preferred=initial.selected_skill_ids[0];
    prefs.skill_priorities.insert(preferred,-4);
    let adjusted=plan(&ctx,&prefs,&priors).unwrap();
    assert_eq!(adjusted.total_cost,100);
    assert!(!adjusted.selected_skill_ids.contains(&preferred));
}

#[test]
fn reserved_points_cap_curated_tiers_and_reject_overlapping_windows() {
    let priors=priors();
    let ctx=context(0.);
    let mut prefs=SkillPrefConfig {buy_rule: SkillBuyRule::BestValue, staged_budgets:vec![StagedSkillBudget{
        min_turn:72,max_turn:78,reserve_pt:200,max_spend_pt:Some(200),
        allowed_skill_tiers:vec![vec![200132],vec![200022]],..Default::default()}],..Default::default()};
    assert_eq!(plan(&ctx,&prefs,&priors).unwrap().selected_skill_ids,[200132]);
    prefs.staged_budgets[0].reserve_pt=0;
    assert_eq!(plan(&ctx,&prefs,&priors).unwrap().selected_skill_ids,[200022,200132]);
    prefs.staged_budgets[0].max_spend_pt=Some(99);
    assert!(plan(&ctx,&prefs,&priors).unwrap().selected_skill_ids.is_empty());
    prefs.staged_budgets.push(prefs.staged_budgets[0].clone());
    assert!(matches!(plan(&ctx,&prefs,&priors),Err(SkillPlanningError::Invalid("overlapping staged skill budgets"))));
    prefs.staged_budgets.pop();
    prefs.staged_budgets[0].min_turn=79;
    assert!(matches!(plan(&ctx,&prefs,&priors),Err(SkillPlanningError::Invalid("staged skill budget min_turn exceeds max_turn"))));
}
