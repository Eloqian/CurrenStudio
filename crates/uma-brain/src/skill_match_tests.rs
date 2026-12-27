use super::*;
use crate::{Aptitude, BreederContext, BreederPriors, ObservedAptitudes, SkillPlanningError, SkillShopVisit, plan_vision_breeding_skills};
fn plan_shop(catalog: &GameCatalog, sp: u32, offers: &[ScannedSkillOffer], prefs: &SkillPrefConfig, turn: Option<u16>) -> Result<VisionSkillPlan, SkillPlanningError> {
    static PRIORS: std::sync::OnceLock<BreederPriors> = std::sync::OnceLock::new();
    let priors = PRIORS.get_or_init(|| BreederPriors::load(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../resources/models/breeder_priors_v1.json")).unwrap());
    let ctx = BreederContext {aptitudes: ObservedAptitudes::all(Aptitude::A,Aptitude::A,Aptitude::A),..Default::default()};
    let post_career = !prefs.must_buy().is_empty();
    plan_vision_breeding_skills(catalog, sp, offers, priors, &ctx, prefs, SkillShopVisit { turn, post_career })
}
use uma_core::config_parity::StagedSkillBudget;

const LATE: SkillShopVisit = SkillShopVisit { turn: Some(78), post_career: false };

#[test]
fn cn_catalog_preserves_all_visual_grades_and_rejects_bare_stems() {
    let catalog = crate::game_data::fixture::packaged_catalog();
    let mut counts = [0_usize; 3];
    let mut stems = BTreeSet::new();
    for skill in catalog.skills.values() {
        for (i, grade) in ['○', '◎', '×'].into_iter().enumerate() {
            let Some(stem) = skill.name.strip_suffix(grade) else {
                continue;
            };
            counts[i] += 1;
            stems.insert(stem);
            let actual = catalog.find_skill_by_ocr(&skill.name, skill.cost > 0);
            assert_eq!(actual.map(|s| s.id), Some(skill.id), "{}", skill.name);
        }
    }
    assert!(counts.iter().all(|&n| n > 0), "{counts:?}");
    for stem in stems {
        assert!(catalog.find_skill_by_ocr(stem, true).is_none(), "{stem}");
    }
    for (name, id) in [("毫不迷茫", 202822), ("坚定一心", 202821)] {
        assert_eq!(catalog.find_skill_by_ocr(name, true).unwrap().id, id);
    }
}

fn make_skill(id: u32, name: &str, group_id: i32, cost: i32, grade: i32) -> CatalogSkill {
    CatalogSkill {
        id,
        name: name.into(),
        group_id,
        rarity: 1,
        rate: if name.ends_with('◎') { 2 } else { 1 },
        grade,
        cost,
        display_order: id as i32,
        category: 0,
    }
}

fn sample_catalog() -> GameCatalog {
    let skills = vec![
        make_skill(110531, "奥义·盛夏激情！！", 11053, 0, 340),
        make_skill(100051, "群星闪耀之演剧", 10005, 0, 340),
        make_skill(900051, "群星闪耀之演剧", 90005, 200, 180),
        make_skill(910041, "心头一击♪啾", 91004, 200, 180),
        make_skill(200051, "阪神赛场◎", 20005, 110, 174),
        make_skill(200052, "阪神赛场○", 20005, 90, 129),
        make_skill(201902, "正面较量", 20190, 180, 217),
    ];
    GameCatalog::from_parts(
        vec![],
        skills)
}

#[test]
fn required_ungrouped_skills_are_independent() {
    let mut cat = sample_catalog();
    let ids = [200052, 201902];
    let offers = ids.map(|id| {
        let skill = cat.skills.get_mut(&id).unwrap();
        skill.group_id = 0;
        ScannedSkillOffer {
            name_ocr: skill.name.clone(),
            cost: Some(u32::try_from(skill.cost).unwrap()),
            hint_discount_pct: None,
            acquired: false,
            buyable_now: true,
        }
    });
    let prefs = SkillPrefConfig {
        must_buy_skill_ids: ids.to_vec(),
        ..Default::default()
    };
    let plan = plan_shop(&cat, 270, &offers, &prefs, None).unwrap();
    assert_eq!(plan.selected_skill_ids, ids);
    assert_eq!(plan.total_cost, 270);

}

#[test]
fn required_upgrade_budgets_full_path_then_requotes_after_prerequisite() {
    let cat = sample_catalog();
    let prefs = SkillPrefConfig {
        must_buy_skill_ids: vec![200051],
        avoid_double_circle: false,
        ..Default::default()
    };
    let mut offers = [
        ScannedSkillOffer {
            name_ocr: "阪神赛场◎".into(),
            cost: Some(110),
            hint_discount_pct: None,
            acquired: false,
            buyable_now: false,
        },
        ScannedSkillOffer {
            name_ocr: "阪神赛场○".into(),
            cost: Some(90),
            hint_discount_pct: None,
            acquired: false,
            buyable_now: true,
        },
    ];
    let plan = |sp, offers: &[ScannedSkillOffer], prefs| {
        plan_shop(&cat, sp, offers, prefs, Some(78))
    };
    // The list does not show the second ring yet.
    assert_eq!(plan(199, &offers[1..], &prefs).unwrap().selected_skill_ids, [200052], "too dear, so the points go elsewhere");
    let blocked = SkillPrefConfig { banned_skill_ids: vec![200052], ..prefs.clone() };
    assert!(plan(200, &offers[1..], &blocked).unwrap().selected_skill_ids.is_empty());
    let first = plan(200, &offers[1..], &prefs).unwrap();
    assert_eq!(first.selected_names, ["阪神赛场○"]);
    assert_eq!(first.selected_skill_ids, [200052]);
    assert_eq!(first.total_cost, 90);

    offers[1].acquired = true;
    offers[1].buyable_now = false;
    offers[1].cost = None;
    offers[0].buyable_now = true;
    offers[0].cost = Some(99);
    let built = build_vision_snapshot(&cat, 110, &offers, &prefs);
    assert_eq!(built.snapshot.options[0].replaces_skill_ids, BTreeSet::from([200052]));
    let next = plan(110, &offers, &prefs).unwrap();
    assert_eq!(next.selected_skill_ids, [200051]);
    assert_eq!(next.total_cost, 99);
}

#[test]
fn locked_gold_needs_one_verified_white_predecessor() {
    let mut cat = sample_catalog();
    let mut gold = make_skill(201901, "王牌较量", 20190, 180, 508);
    gold.rarity = 2;
    cat.skills.insert(gold.id, gold);
    let offer = |name: &str, buyable_now| ScannedSkillOffer {
        name_ocr: name.into(), cost: Some(180), hint_discount_pct: None,
        acquired: false, buyable_now,
    };
    let mut offers = vec![offer("王牌较量", false), offer("正面较量", true)];
    let prefs = SkillPrefConfig { must_buy_skill_ids: vec![201901], ..Default::default() };
    let plan = |cat: &GameCatalog, offers: &[ScannedSkillOffer]| {
        plan_shop(cat, 360, offers, &prefs, None)
    };
    let first = plan(&cat, &offers).unwrap();
    assert_eq!(first.selected_skill_ids, [201902]);
    assert_eq!(first.total_cost, 180);
    cat.skills.insert(201903, make_skill(201903, "另一候选", 20190, 180, 200));
    offers.push(offer("另一候选", true));
    assert!(!plan(&cat, &offers).unwrap().selected_skill_ids.contains(&201901));
}

#[test]
fn ocr_lookup_handles_fuzzy_symbol_drop_native_vs_inherited_and_circle_distinction() {
    let mut cat = sample_catalog();
    cat.skills.insert(200053, make_skill(200053, "阪神赛场×", 20005, 50, -129));
    assert_eq!(cat.find_skill_by_ocr("阪神赛场×", true).unwrap().id, 200053);
    assert_eq!(cat.find_skill_by_ocr("心头一击瞅", true).unwrap().id, 910041);
    assert_eq!(cat.find_skill_by_ocr("群星闪耀之演剧", true).unwrap().id, 900051);
    assert_eq!(cat.find_skill_by_ocr("群星闪耀之演剧", false).unwrap().id, 100051);
    assert_eq!(cat.find_skill_by_ocr("阪神赛场○", true).unwrap().id, 200052);
    assert_eq!(cat.find_skill_by_ocr("阪神赛场〇", true).unwrap().id, 200052);
    assert_eq!(cat.find_skill_by_ocr("阪神赛场◎", true).unwrap().id, 200051);
    cat.skills.insert(200000, make_skill(200000, "阪神赛", 20000, 120, 90));
    for cropped in ["阪神赛场", "阪神赛场O", "阪神赛场0", "阪神赛场@", "阪神赛均◎"] {
        assert!(cat.find_skill_by_ocr(cropped, true).is_none());
    }
}

#[test]
fn breeder_dp_prefers_tiered_white_skills_and_filters_inherited_uniques_and_double_circle() {
    let cat = sample_catalog();
    let offers = vec![
        ScannedSkillOffer { name_ocr: "奥义·盛夏激情！！".into(), cost: None, hint_discount_pct: None, acquired: true, buyable_now: false },
        ScannedSkillOffer { name_ocr: "群星闪耀之演剧".into(), cost: Some(140), hint_discount_pct: Some(30), acquired: false, buyable_now: true },
        ScannedSkillOffer { name_ocr: "心头一击瞅".into(), cost: Some(140), hint_discount_pct: Some(30), acquired: false, buyable_now: true },
        ScannedSkillOffer { name_ocr: "正面较量".into(), cost: Some(144), hint_discount_pct: Some(20), acquired: false, buyable_now: true },
        ScannedSkillOffer { name_ocr: "阪神赛场○".into(), cost: Some(90), hint_discount_pct: None, acquired: false, buyable_now: true },
        ScannedSkillOffer { name_ocr: "阪神赛场◎".into(), cost: Some(110), hint_discount_pct: None, acquired: false, buyable_now: true },
    ];
    let mut prefs = SkillPrefConfig {
        buy_rule: SkillBuyRule::BestValue,
        avoid_double_circle: true,
        ..Default::default()
    };
    prefs.staged_budgets.push(StagedSkillBudget {
        min_turn: 72,
        max_turn: 78,
        max_spend_pt: None,
        reserve_pt: 0,
        allowed_skill_tiers: vec![vec![201902, 200052]],
        allow_fallback_skills: false,
    });
    let plan = plan_shop(
        &cat,
        2600,
        &offers,

        &prefs,
        Some(78),
    )
    .unwrap();
    assert_eq!(plan.selected_names, vec!["正面较量", "阪神赛场○"]);
    assert_eq!(plan.total_cost, 234);
    assert!(plan.unmatched_ocr.is_empty());
}

#[test]
fn prioritizes_purple_debuff_cure_and_detects_unlocked_followups() {
    let mut skills = vec![
        CatalogSkill { id: 200053, name: "阪神赛场×".into(), group_id: 20005, rarity: 1, rate: -1, grade: -129, cost: 50, display_order: 1, category: 0 },
        make_skill(200052, "阪神赛场○", 20005, 90, 129),
        make_skill(200051, "阪神赛场◎", 20005, 110, 174),
        make_skill(201902, "正面较量", 20190, 180, 217),
    ];
    skills.push(CatalogSkill { id: 201901, name: "王牌较量".into(), group_id: 20190, rarity: 2, rate: 1, grade: 508, cost: 180, display_order: 2, category: 0 });
    let cat = GameCatalog::from_parts(vec![], skills);
    let offers = vec![
        ScannedSkillOffer { name_ocr: "阪神赛场✕".into(), cost: Some(50), hint_discount_pct: None, acquired: false, buyable_now: true },
        ScannedSkillOffer { name_ocr: "正面较量".into(), cost: Some(180), hint_discount_pct: None, acquired: false, buyable_now: true },
    ];
    let mut prefs = SkillPrefConfig {
        buy_rule: SkillBuyRule::BestValue,
        avoid_double_circle: true,
        ..Default::default()
    };
    prefs.staged_budgets.push(StagedSkillBudget {
        min_turn: 72,
        max_turn: 78,
        max_spend_pt: None,
        reserve_pt: 0,
        allowed_skill_tiers: vec![vec![201902]],
        allow_fallback_skills: false,
    });
    let plan = plan_shop(
        &cat,
        190,
        &offers,

        &prefs,
        Some(78),
    )
    .unwrap();
    assert_eq!(plan.selected_skill_ids, vec![200053]);
    assert!(!cat.has_unlocked_skill_followup(&[200053], &prefs, LATE));
    prefs.staged_budgets[0].allowed_skill_tiers[0].push(200052);
    assert!(cat.has_unlocked_skill_followup(&[200053], &prefs, LATE));
    assert!(!cat.has_unlocked_skill_followup(&[200052], &prefs, LATE));
    assert_eq!(cat.min_unlocked_followup_cost(200052, 90, &prefs, LATE), None);
    prefs.staged_budgets[0].allowed_skill_tiers[0].push(201901);
    assert!(cat.has_unlocked_skill_followup(&[201902], &prefs, LATE));
    assert_eq!(cat.min_unlocked_followup_cost(201902, 180, &prefs, LATE), Some(81));
}

#[test]
fn defers_fallback_filler_until_unlocked_curated_followup_resolves() {
    let mut skills = vec![
        make_skill(201902, "正面较量", 20190, 180, 217),
        CatalogSkill { id: 201901, name: "王牌较量".into(), group_id: 20190, rarity: 2, rate: 1, grade: 508, cost: 180, display_order: 2, category: 0 },
        make_skill(200101, "直线巧匠", 20010, 150, 220),
        make_skill(200201, "弯道加速", 20020, 140, 190),
    ];
    skills.push(make_skill(900051, "群星闪耀之演剧", 90005, 100, 340));
    let cat = GameCatalog::from_parts(vec![], skills);
    let mut prefs = SkillPrefConfig {
        buy_rule: SkillBuyRule::BestValue,
        avoid_double_circle: true,
        banned_skill_ids: vec![200201],
        staged_budgets: vec![StagedSkillBudget {
            min_turn: 72,
            max_turn: 78,
            max_spend_pt: None,
            reserve_pt: 0,
            allowed_skill_tiers: vec![vec![201902, 201901]],
            allow_fallback_skills: true,
        }],
        ..Default::default()
    };
    let pass1_offers = vec![
        ScannedSkillOffer { name_ocr: "正面较量".into(), cost: Some(180), hint_discount_pct: None, acquired: false, buyable_now: true },
        ScannedSkillOffer { name_ocr: "直线巧匠".into(), cost: Some(150), hint_discount_pct: None, acquired: false, buyable_now: true },
    ];
    let pass1 = plan_shop(
        &cat,
        360,
        &pass1_offers,

        &prefs,
        Some(78),
    )
    .unwrap();
    assert_eq!(pass1.selected_skill_ids, vec![201902]);
    assert_eq!(pass1.total_cost, 180);

    let pass2_offers = vec![
        ScannedSkillOffer { name_ocr: "正面较量".into(), cost: None, hint_discount_pct: None, acquired: true, buyable_now: false },
        ScannedSkillOffer { name_ocr: "王牌较量".into(), cost: Some(180), hint_discount_pct: None, acquired: false, buyable_now: true },
        ScannedSkillOffer { name_ocr: "直线巧匠".into(), cost: Some(150), hint_discount_pct: None, acquired: false, buyable_now: true },
        ScannedSkillOffer { name_ocr: "弯道加速".into(), cost: Some(140), hint_discount_pct: None, acquired: false, buyable_now: true },
        ScannedSkillOffer { name_ocr: "群星闪耀之演剧".into(), cost: Some(100), hint_discount_pct: None, acquired: false, buyable_now: true },
    ];
    let pass2 = plan_shop(
        &cat,
        360,
        &pass2_offers,

        &prefs,
        Some(78),
    )
    .unwrap();
    assert_eq!(pass2.selected_names, vec!["王牌较量", "直线巧匠"]);
    assert_eq!(pass2.selected_skill_ids, vec![200101, 201901]);
    assert_eq!(pass2.total_cost, 330);

    prefs.staged_budgets[0].reserve_pt = 100;
    let capped = plan_shop(
        &cat,
        360,
        &pass2_offers,

        &prefs,
        Some(78),
    )
    .unwrap();
    assert_eq!(capped.selected_skill_ids, vec![201901]);
    assert_eq!(capped.total_cost, 180);
}

#[test]
fn traditional_skill_character_table_has_unique_sorted_keys() {
    assert!(TRAD_TO_SIMP.windows(2).all(|w| w[0].0 < w[1].0));
    assert_eq!(normalize_skill_name("領跑訣竅◎"), "领跑訣竅◎");
    assert_eq!(normalize_skill_name("全神貫注"), "全神貫注");
    assert_eq!(normalize_skill_name("中距離彎道◯"), "中距离弯道○");
}

#[test]
fn suzuka_ellipsis_requires_the_complete_catalog_title() {
    let mut cat = sample_catalog();
    let title = "决不让出领头的景色……！";
    cat.skills.insert(100021, make_skill(100021, title, 10002, 0, 340));
    cat.skills.insert(900021, make_skill(900021, title, 90002, 200, 180));
    for ocr in [title, "决不让出领头的景色...!", "决不让出领头的景色……!",
                "决不让出领头的景色．．．！", "决不让出领头的景色⋯⋯！", "决不让出领头的景色·！"] {
        assert_eq!(cat.exact_skill_peers(ocr).len(), 2);
        assert_eq!(cat.find_skill_by_ocr(ocr, false).unwrap().id, 100021);
        assert_eq!(cat.find_skill_by_ocr(ocr, true).unwrap().id, 900021);
    }
    for truncated in ["决不让出领头的…", "决不让出领头的...!", "决不让出领头的景色…", "决不让出领头的景色……"] {
        assert!(cat.exact_skill_peers(truncated).is_empty());
        assert!(cat.find_skill_by_ocr(truncated, false).is_none());
    }
}

#[test]
fn exact_peers_require_unique_cost_class_and_reject_truncation() {
    let mut cat = sample_catalog();
    cat.skills.insert(201903, make_skill(201903, "正面・較量", 20191, 180, 200));
    cat.skills.insert(201904, make_skill(201904, "正面较量", 20192, 0, 300));
    let names = ["正面·较量", "正面・較量"];
    let peers = cat.exact_skill_peers(names[0]);
    assert_eq!(peers.iter().map(|s| s.id).collect::<Vec<_>>(), [201902, 201903, 201904]);
    for name in names {
        assert!(cat.find_skill_by_ocr(name, true).is_none());
        assert_eq!(cat.find_skill_by_ocr(name, false).unwrap().id, 201904);
    }
    let offers = names.map(|name| ScannedSkillOffer {
        name_ocr: name.into(),
        cost: Some(180),
        hint_discount_pct: None,
        acquired: false,
        buyable_now: true,
    });
    let built = build_vision_snapshot(&cat, 400, &offers, &SkillPrefConfig::default());
    assert_eq!(built.unmatched_ocr, names);
    assert!(built.snapshot.options.is_empty());
    for truncated in ["心头一击…", "心头一击...", "正面较量．．．"] {
        assert!(cat.find_skill_by_ocr(truncated, true).is_none());
        assert!(cat.exact_skill_peers(truncated).is_empty());
    }
}

/// 马力全开 is white and 马力全开！ is gold. No other two skills for sale share a title.
#[test]
fn skills_that_differ_in_one_mark_are_told_apart_by_it_or_by_the_card() {
    let cat = crate::game_data::fixture::packaged_catalog();
    let mut twins = Vec::new();
    for skill in cat.skills.values().filter(|s| s.cost > 0) {
        let settled = cat.settled_title(&skill.name, Some(skill.rarity == 2)).unwrap();
        assert_eq!(cat.find_skill_by_ocr(settled, true).unwrap().id, skill.id);
        if cat.exact_skill_peers(&skill.name).iter().filter(|s| s.cost > 0).count() > 1 {
            twins.push(skill.id);
        }
    }
    assert_eq!(twins, [201061, 202152]);
    let settle = |read, gold| {
        let title = cat.settled_title(read, gold)?;
        // A learned one is a skill that was bought.
        assert_eq!(cat.acquired_title(title).map(|s| s.id), cat.find_skill_by_ocr(title, true).map(|s| s.id));
        cat.find_skill_by_ocr(title, true).map(|s| s.id)
    };
    for (read, gold, id) in [
        ("马力全开", Some(false), Some(202152)), ("马力全开", Some(true), Some(201061)),
        ("马力全开！", Some(true), Some(201061)), ("马力全开!", None, Some(201061)),
        ("马力全开", None, None), ("马力全开！", Some(false), None),
    ] {
        assert_eq!(settle(read, gold), id, "{read} {gold:?}");
    }
    assert_eq!(cat.settled_title("斗争心", None), Some("斗争心"));
}

#[test]
fn regional_alias_veto_survives_a_missing_event_target() {
    let mut cat = sample_catalog();
    cat.skills.insert(200511, make_skill(200511, "全神贯注", 20051, 170, 500));
    assert!(cat.find_skill_by_ocr("全神貫注", true).is_none());
    assert_eq!(cat.find_skill_by_ocr("全神贯注", true).unwrap().id, 200511);
}

#[test]
fn list_ocr_repairs_never_count_as_exact_modal_evidence() {
    let mut cat = sample_catalog();
    cat.skills.insert(201903, make_skill(201903, "率先发力", 20191, 100, 200));
    assert!(cat.find_skill_by_ocr("阪神赛场0", true).is_none());
    for (ocr, id) in [("心头一击瞅", 910041), ("先发力", 201903)] {
        assert_eq!(cat.find_skill_by_ocr(ocr, true).unwrap().id, id);
        assert!(cat.exact_skill_peers(ocr).is_empty());
    }
    assert_eq!(cat.exact_skill_peers("阪神賽場〇")[0].id, 200052);
    assert_eq!(cat.exact_skill_peers("阪神賽場◎")[0].id, 200051);
}

#[test]
fn below_the_minimum_nothing_is_bought_not_even_a_must_buy_skill() {
    let cat = sample_catalog();
    let prefs = SkillPrefConfig {
        min_pt_to_buy: 200,
        must_buy_skill_ids: vec![201902],
        ..Default::default()
    };
    let learned = ScannedSkillOffer {
        name_ocr: "正面较量".into(),
        cost: None,
        hint_discount_pct: None,
        acquired: true,
        buyable_now: false,
    };
    for turn in [None, Some(45)] {
        let plan = |offers: &[ScannedSkillOffer]| {
            plan_shop(&cat, 190, offers, &prefs, turn)
        };
        assert!(plan(&[]).unwrap().selected_skill_ids.is_empty());
        assert!(plan(std::slice::from_ref(&learned)).unwrap().selected_skill_ids.is_empty());
    }
}

#[test]
fn missing_quotes_survive_an_empty_plan_even_when_title_is_unmatched() {
    let offers = ["正面较量", "未知…"].map(|name| ScannedSkillOffer {
        name_ocr: name.into(),
        cost: None,
        hint_discount_pct: None,
        acquired: false,
        buyable_now: true,
    });
    let plan = plan_shop(
        &sample_catalog(), 200, &offers,
        &SkillPrefConfig { buy_rule: SkillBuyRule::BestValue, ..Default::default() }, None,
    ).unwrap();
    assert!(plan.selected_skill_ids.is_empty());
    assert_eq!(plan.unread_price_offers, ["正面较量", "未知…"]);
    assert_eq!(plan.unmatched_ocr, ["未知…"]);
}
