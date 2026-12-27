//! A visit that buys what the player asked for, and nothing else during the career.
use uma_brain::{
    BreederContext, BreederPriors, CatalogSkill, GameCatalog, MissingAptitudePolicy, ScannedSkillOffer,
    SkillShopVisit, VisionSkillPlan, plan_vision_breeding_skills,
};
use uma_core::{SkillBuyRule, SkillPrefConfig};

const TURF: u32 = 200012;
const TURF_2: u32 = 200011;
const WHITE: u32 = 201902;
const GOLD: u32 = 201901;
const GEAR: u32 = 200652;
const TAIL: u32 = 200352;
const UNIQUE: u32 = 900011;
const CURE: u32 = 200013;

fn catalog() -> GameCatalog {
    let s = |id: u32, name: &str, rarity, rate, cost| CatalogSkill {
        id, name: name.into(), group_id: (id / 10) as i32, rarity, rate, grade: 150, cost,
        display_order: id as i32, category: 0,
    };
    GameCatalog::from_parts(vec![], vec![
        s(TURF, "顺时针○", 1, 1, 90), s(TURF_2, "顺时针◎", 1, 2, 110),
        s(CURE, "顺时针×", 1, -1, 50), s(WHITE, "正面较量", 1, 1, 180), s(GOLD, "王牌较量", 2, 2, 180),
        s(GEAR, "短途齿轮", 1, 1, 160), s(TAIL, "尾流", 1, 1, 160), s(UNIQUE, "胜利者", 1, 1, 200),
    ])
}

fn row(name: &str, cost: u32, buyable_now: bool) -> ScannedSkillOffer {
    ScannedSkillOffer { name_ocr: name.into(), cost: Some(cost), hint_discount_pct: None, acquired: false, buyable_now }
}

fn list() -> Vec<ScannedSkillOffer> {
    vec![row("顺时针○", 81, true), row("正面较量", 180, true), row("王牌较量", 180, false),
        row("短途齿轮", 160, true), row("尾流", 160, true)]
}

fn wish(levels: &[(u32, i8)]) -> SkillPrefConfig {
    SkillPrefConfig { skill_priorities: levels.iter().copied().collect(), ..Default::default() }
}

fn plan(sp: u32, offers: &[ScannedSkillOffer], prefs: &SkillPrefConfig, post_career: bool) -> VisionSkillPlan {
    let priors = BreederPriors::load(&std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../resources/models/breeder_priors_v1.json")).unwrap();
    let ctx = BreederContext { missing_aptitude_policy: MissingAptitudePolicy::DegradeToBreederFactorOnly, ..Default::default() };
    let turn = Some(if post_career { 78 } else { 31 });
    plan_vision_breeding_skills(&catalog(), sp, offers, &priors, &ctx, prefs, SkillShopVisit { turn, post_career }).unwrap()
}

fn bought(sp: u32, prefs: &SkillPrefConfig, post_career: bool) -> Vec<u32> {
    plan(sp, &list(), prefs, post_career).selected_skill_ids
}

#[test]
fn during_the_career_only_wishes_are_bought_and_priority_comes_first() {
    let prefs = wish(&[(TAIL, 1), (GEAR, 3), (TURF, 2), (WHITE, -2)]);
    assert_eq!(bought(2_000, &prefs, false), [TURF, TAIL, GEAR]);
    assert_eq!(bought(400, &prefs, false), [TURF, GEAR], "priority 2 before priority 1");
    assert_eq!(bought(170, &prefs, false), [GEAR], "one of priority 3 before two cheaper ones");
    assert_eq!(bought(159, &prefs, false), [TURF], "too dear, so the next one");
    assert!(bought(2_000, &SkillPrefConfig::default(), false).is_empty(), "nothing named, nothing bought");
    let best = SkillPrefConfig { buy_rule: SkillBuyRule::BestValue, ..Default::default() };
    assert!(!bought(2_000, &best, false).is_empty());
}

#[test]
fn a_must_buy_skill_leads_the_list_and_holds_nothing_up() {
    let mut prefs = wish(&[(GEAR, 3)]);
    prefs.must_buy_skill_ids = vec![TAIL];
    assert_eq!(bought(200, &prefs, false), [TAIL]);
    for post in [false, true] {
        // Not offered, or too dear.
        prefs.must_buy_skill_ids = vec![999];
        assert_eq!(bought(200, &prefs, post), [GEAR]);
        prefs.must_buy_skill_ids = vec![WHITE];
        assert_eq!(bought(170, &prefs, post), [GEAR]);
        assert_eq!(bought(180, &prefs, post), [WHITE]);
        // A ban wins.
        prefs.banned_skill_ids = vec![WHITE];
        assert_eq!(bought(180, &prefs, post), [GEAR]);
        prefs.banned_skill_ids.clear();
    }
}

#[test]
fn after_the_career_wishes_come_first_and_the_rest_fills_up() {
    let prefs = wish(&[(TAIL, 1)]);
    assert_eq!(bought(170, &prefs, true), [TAIL]);
    let all = bought(2_000, &prefs, true);
    assert!(all.contains(&TAIL) && all.contains(&TURF) && all.contains(&WHITE) && all.contains(&GEAR), "{all:?}");
}

#[test]
fn a_wished_gold_or_second_ring_brings_the_skill_that_opens_it() {
    let gold = wish(&[(GOLD, 3)]);
    assert_eq!(bought(400, &gold, false), [WHITE], "white first, gold after the new quote");
    assert!(bought(300, &gold, false).is_empty(), "white alone is no wish");
    let white_paid = [ScannedSkillOffer { acquired: true, cost: None, ..row("正面较量", 0, false) }, row("王牌较量", 180, true)];
    assert_eq!(plan(200, &white_paid, &gold, false).selected_skill_ids, [GOLD]);

    // The list never shows the second ring before the first is bought: 81 of 90, so 99 of 110.
    let ring = wish(&[(TURF_2, 2)]);
    assert_eq!(bought(180, &ring, false), [TURF]);
    assert!(bought(179, &ring, false).is_empty());
    assert_eq!(plan(99, &[row("顺时针◎", 99, true)], &ring, false).selected_skill_ids, [TURF_2]);
}

#[test]
fn a_second_ring_on_offer_proves_that_the_first_is_learned() {
    let prefs = SkillPrefConfig { must_buy_skill_ids: vec![TURF], ..Default::default() };
    assert!(plan(50, &[row("顺时针◎", 99, true)], &prefs, true).selected_skill_ids.is_empty());
}

#[test]
fn a_wished_second_ring_comes_after_every_other_wish() {
    // Both rings named, as in the recorded settings.
    let rings = [(TURF, 3), (TURF_2, 3)];
    let list = [row("顺时针○", 81, true), row("短途齿轮", 160, true)];
    let mid = wish(&[rings[0], rings[1], (GEAR, 1)]);
    assert_eq!(plan(250, &list, &mid, false).selected_skill_ids, [TURF, GEAR], "a lower priority is still a new factor");
    let learned = [row("顺时针◎", 99, true), row("短途齿轮", 160, true)];
    assert_eq!(plan(160, &learned, &mid, false).selected_skill_ids, [GEAR]);
    assert_eq!(plan(159, &learned, &mid, false).selected_skill_ids, [TURF_2], "nothing else to buy");
    // After the career 99 points for a quarter of a factor's chance lose to any new factor.
    assert_eq!(plan(180, &learned, &wish(&rings), true).selected_skill_ids, [GEAR]);
    assert_eq!(plan(259, &learned, &wish(&rings), true).selected_skill_ids, [TURF_2, GEAR]);
    // A ring that is a must-buy, or named alone, keeps its rank.
    let alone = wish(&[(TURF_2, 3), (GEAR, 1)]);
    assert_eq!(plan(180, &learned, &alone, false).selected_skill_ids, [TURF_2]);
    let must = SkillPrefConfig { must_buy_skill_ids: vec![TURF_2], ..mid };
    assert_eq!(plan(180, &learned, &must, false).selected_skill_ids, [TURF_2]);
}

#[test]
fn a_wished_white_skill_counts_beside_its_wished_gold_one() {
    let gold = wish(&[(WHITE, 3), (GOLD, 3), (GEAR, 1)]);
    let list = [row("正面较量", 180, true), row("王牌较量", 180, false), row("短途齿轮", 160, true)];
    assert_eq!(plan(360, &list, &gold, false).selected_skill_ids, [WHITE]);
    // On sale at once, its price includes the white one.
    let list = [row("正面较量", 180, true), row("王牌较量", 360, true), row("短途齿轮", 160, true)];
    assert_eq!(plan(360, &list, &gold, false).selected_skill_ids, [GOLD]);
}

#[test]
fn a_named_inherited_unique_is_bought_and_an_unnamed_one_is_not() {
    let list = [row("胜利者", 140, true)];
    assert_eq!(plan(200, &list, &wish(&[(UNIQUE, 2)]), false).selected_skill_ids, [UNIQUE]);
    assert!(plan(200, &list, &SkillPrefConfig::default(), true).selected_skill_ids.is_empty(), "left out of the fill-up");
}

#[test]
fn curing_a_bad_skill_comes_after_the_wishes_and_before_the_fill_up() {
    let list = [row("顺时针×", 50, true), row("短途齿轮", 160, true), row("尾流", 160, true)];
    assert_eq!(plan(200, &list, &wish(&[]), true).selected_skill_ids, [CURE]);
    assert_eq!(plan(200, &list, &wish(&[(TAIL, 1)]), true).selected_skill_ids, [TAIL]);
}

#[test]
fn the_gold_version_of_a_wished_skill_is_wished_like_it() {
    let learned = ScannedSkillOffer { acquired: true, cost: None, ..row("正面较量", 0, false) };
    let list = [learned, row("王牌较量", 170, true), row("短途齿轮", 160, true), row("尾流", 160, true)];
    let prefs = wish(&[(WHITE, 2), (GEAR, 1)]);
    for post in [false, true] {
        assert_eq!(plan(170, &list, &prefs, post).selected_skill_ids, [GOLD], "priority 2 before 1");
        let banned = SkillPrefConfig { banned_skill_ids: vec![GOLD], ..prefs.clone() };
        assert_eq!(plan(170, &list, &banned, post).selected_skill_ids, [GEAR]);
        // An entry of its own decides for the gold skill.
        let mut refused = prefs.clone();
        refused.skill_priorities.insert(GOLD, -4);
        assert_eq!(plan(170, &list, &refused, post).selected_skill_ids, [GEAR]);
    }
    assert!(plan(170, &list, &wish(&[]), false).selected_skill_ids.is_empty(), "nobody named the white one");
    // With the white one still to buy, two new factors cost less than one twice as likely.
    let both = [row("正面较量", 180, true), row("王牌较量", 350, true), row("短途齿轮", 160, true)];
    assert_eq!(plan(350, &both, &wish(&[(WHITE, 2), (GEAR, 2)]), false).selected_skill_ids, [GEAR, WHITE]);
}

#[test]
fn must_buy_skills_of_one_family_are_met_by_the_highest_of_them() {
    let must = |ids: &[u32]| SkillPrefConfig { must_buy_skill_ids: ids.to_vec(), ..Default::default() };
    let rings = must(&[TURF, TURF_2]);
    assert_eq!(plan(180, &[row("顺时针○", 81, true)], &rings, true).selected_skill_ids, [TURF], "99 stay for the ring behind it");
    assert_eq!(plan(99, &[row("顺时针◎", 99, true)], &rings, true).selected_skill_ids, [TURF_2]);
    let both = must(&[WHITE, GOLD]);
    assert_eq!(plan(360, &[row("正面较量", 180, true), row("王牌较量", 360, true)], &both, true).selected_skill_ids, [GOLD]);
    assert_eq!(plan(360, &[row("正面较量", 180, true), row("王牌较量", 180, false)], &both, true).selected_skill_ids, [WHITE]);
    let learned = ScannedSkillOffer { acquired: true, cost: None, ..row("王牌较量", 0, false) };
    assert!(plan(100, &[learned], &both, true).selected_skill_ids.is_empty(), "the gold one replaced the white one");
}

#[test]
fn factor_scores_decide_what_fills_up_after_the_career() {
    use uma_core::FactorTargetConfig;
    let priors = BreederPriors::load(&std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../resources/models/breeder_priors_v1.json")).unwrap();
    let list = [row("正面较量", 180, true), row("短途齿轮", 160, true), row("尾流", 160, true)];
    let run = |targets: &FactorTargetConfig, prefs: &SkillPrefConfig, sp| {
        let mut ctx = BreederContext { missing_aptitude_policy: MissingAptitudePolicy::DegradeToBreederFactorOnly, ..Default::default() };
        ctx.score_factors(&catalog(), &priors, targets, prefs);
        let visit = SkillShopVisit { turn: Some(78), post_career: true };
        plan_vision_breeding_skills(&catalog(), sp, &list, &priors, &ctx, prefs, visit).unwrap()
    };
    let scores = |entries: &[(&str, u32)], other| FactorTargetConfig {
        white_weights: entries.iter().map(|&(name, score)| (name.into(), score)).collect(), white_weight: other, ..Default::default()
    };
    let none = wish(&[]);
    // Without settings the plan is the one an unscored context gives.
    assert_eq!(run(&Default::default(), &none, 320), plan(320, &list, &none, true));
    assert_eq!(run(&scores(&[], 50), &none, 320), plan(320, &list, &none, true), "only the ratio counts");
    assert_eq!(run(&scores(&[("正面较量", 30)], 10), &none, 320).selected_skill_ids, [WHITE], "worth more than two others");
    // 76 percent of its score on average over the stars, and the others keep all of theirs.
    assert_eq!(run(&scores(&[("正面较量", 25)], 10), &none, 320).selected_skill_ids, [TAIL, GEAR]);
    assert_eq!(run(&scores(&[("尾流", 1)], 0), &none, 900).selected_skill_ids, [TAIL], "a factor without a score is not wanted");
    // A named skill counts twice, unless its score says more.
    let mut ctx = BreederContext::default();
    ctx.score_factors(&catalog(), &priors, &scores(&[("尾流", 50), ("顺时针", 20)], 10), &wish(&[(GEAR, 1), (TAIL, 1), (WHITE, -1)]));
    let group = |id: u32| ctx.target_group_weights.get(&(id / 10)).map(|weight| (weight * 100.0).round());
    assert_eq!([GEAR, TAIL, TURF, WHITE].map(group), [Some(200.0), Some(380.0), Some(152.0), None]);
}

/// One rank for all of them, in this order.
fn in_order(ids: &[u32]) -> SkillPrefConfig {
    let levels: Vec<_> = ids.iter().map(|&id| (id, 2)).collect();
    SkillPrefConfig { skill_order: ids.to_vec(), ..wish(&levels) }
}

#[test]
fn skills_with_a_place_are_bought_from_the_first_on() {
    for post in [false, true] {
        assert_eq!(bought(180, &in_order(&[WHITE, TURF, GEAR]), post), [WHITE], "the dear one is first");
        assert_eq!(bought(180, &in_order(&[TURF, WHITE, GEAR]), post), [TURF]);
        assert_eq!(bought(245, &in_order(&[TAIL, WHITE, TURF]), post), [TURF, TAIL], "too dear, so the next one");
    }
    // Without places as many as possible.
    let any = SkillPrefConfig { skill_order: vec![], ..in_order(&[WHITE, TURF, GEAR]) };
    assert_eq!(bought(245, &any, false), [TURF, GEAR]);
    assert_eq!(bought(245, &in_order(&[WHITE, TURF, GEAR]), false), [WHITE]);
}

#[test]
fn a_place_counts_inside_its_rank_only() {
    let mut prefs = in_order(&[WHITE, TURF, GEAR]);
    prefs.skill_priorities.insert(TAIL, 3);
    assert_eq!(bought(180, &prefs, false), [TAIL], "a higher rank first, with or without a place");
    prefs.skill_priorities.insert(TAIL, 2);
    assert_eq!(bought(180, &prefs, false), [WHITE], "the one without a place last");
    prefs.skill_priorities.insert(WHITE, 1);
    assert_eq!(bought(180, &prefs, false), [TURF]);
    // A place alone asks for nothing.
    prefs.skill_priorities.clear();
    assert!(bought(2_000, &prefs, false).is_empty());
    prefs.end_only_skill_ids = vec![GEAR, WHITE];
    assert_eq!(bought(180, &prefs, true), [WHITE], "skills for the end have an order as well");
}

#[test]
fn a_ring_or_a_gold_skill_needs_a_place_of_its_own() {
    // The gold one of a white one with a place comes after the skills that have one.
    let list = [row("正面较量", 180, true), row("王牌较量", 360, true), row("短途齿轮", 160, true)];
    assert_eq!(plan(360, &list, &in_order(&[WHITE, GEAR]), false).selected_skill_ids, [GEAR, WHITE]);
    assert_eq!(plan(360, &list, &in_order(&[GOLD, GEAR]), false).selected_skill_ids, [GOLD]);
    let learned = [row("顺时针◎", 99, true), row("短途齿轮", 160, true)];
    for post in [false, true] {
        assert_eq!(plan(160, &learned, &in_order(&[TURF, TURF_2, GEAR]), post).selected_skill_ids, [TURF_2]);
        assert_eq!(plan(160, &learned, &in_order(&[TURF, GEAR, TURF_2]), post).selected_skill_ids, [GEAR]);
    }
}
