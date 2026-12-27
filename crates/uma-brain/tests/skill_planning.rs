use std::path::Path;
use uma_brain::{
    BreederContext, BreederPriors, CatalogSkill, GameCatalog, MissingAptitudePolicy, ScannedSkillOffer,
    SkillPlanningError, SkillShopVisit, discounted_cost, plan_vision_breeding_skills,
};
use uma_core::{SkillPrefConfig};

#[test]
fn quoted_discount_rounds_down_without_overflow_and_rejects_invalid_percentages() {
    assert_eq!(discounted_cost(99, 15), Ok(84));
    assert_eq!(discounted_cost(u32::MAX, 0), Ok(u32::MAX));
    assert_eq!(discounted_cost(u32::MAX, 100), Ok(0));
    assert_eq!(discounted_cost(1, 101), Err(SkillPlanningError::Invalid("hint_pct")));
}

#[test]
fn shop_requires_a_matching_family_observation_before_budgeting_the_upgrade() {
    let row = |id, group_id, rarity, name: &str| CatalogSkill {
        id, group_id, rarity, name: name.into(), rate: 1, grade: 150, cost: 100, display_order: 0, category: 0,
    };
    let catalog = GameCatalog::from_parts(vec![], vec![
        row(80, 100, 1, "弯道恢复"), row(1, 100, 2, "喘口气"), row(90, 200, 1, "直线恢复"),
    ]);
    let quote = |name: &str, cost, buyable_now| ScannedSkillOffer {
        name_ocr: name.into(), cost, hint_discount_pct: None, acquired: false, buyable_now,
    };
    let mut offers = [
        quote("喘口气", Some(5), false),
        quote("直线恢复", Some(2), true),
        quote("弯道恢复", None, true),
    ];
    let priors = BreederPriors::load(&Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../resources/models/breeder_priors_v1.json")).unwrap();
    let context = BreederContext {
        missing_aptitude_policy: MissingAptitudePolicy::DegradeToBreederFactorOnly,
        ..Default::default()
    };
    let prefs = SkillPrefConfig {
        must_buy_skill_ids: vec![1], banned_skill_ids: vec![90], ..Default::default()
    };
    let plan = |budget, offers: &[ScannedSkillOffer]| {
        plan_vision_breeding_skills(&catalog, budget, offers, &priors, &context, &prefs, SkillShopVisit { post_career: true, ..Default::default() })
    };
    assert_eq!(plan(7, &offers).unwrap().unread_price_offers, ["弯道恢复"]);
    offers[2].cost = Some(2);
    assert!(plan(6, &offers).is_ok(), "too dear, and the visit goes on");
    let first = plan(7, &offers).unwrap();
    assert_eq!(first.selected_skill_ids, [80]);
    assert_eq!(first.total_cost, 2);
    offers[2].acquired = true;
    offers[2].buyable_now = false;
    offers[2].cost = None;
    offers[0].buyable_now = true;
    let upgrade = plan(5, &offers).unwrap();
    assert_eq!(upgrade.selected_skill_ids, [1]);
    assert_eq!(upgrade.total_cost, 5);
}
