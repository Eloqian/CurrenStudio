use uma_brain::{BreederContext, BreederPriors, CatalogSkill, GameCatalog, MissingAptitudePolicy, plan_vision_breeding_skills};
use super::{harness::*, renderer, skill_shop::SkillShop, world::Gesture};
use uma_brain::{ScannedSkillOffer, SkillShopVisit};
use uma_core::{SceneId::*, *};
use uma_engine::{
    flow::SkillScreen,
    *,
};

pub fn purchase(s: &mut Sim, cfg: &AppConfig, skill: (u32, u32), next: SceneId) {
    let plan = [skill];
    let initial = s.n("pt");
    s.world.state().skill_shop = Some(SkillShop::new(skill, next));
    for phase in 0..3 {
        assert_eq!(s.scene(), SkillPurchase);
        let frame = s.world.capture_frame().unwrap();
        let rows = uma_vision::scan_rows(
            &frame,
            &s.world.mapper,
            &[renderer::row(0), renderer::row(1), renderer::row(2)],
            &[],
            0.9,
        );
        let (quotes, confirmed) = {
            let state = s.world.state();
            let shop = state.skill_shop.as_ref().unwrap();
            (
                shop.page(state.balances["page"]).to_vec(),
                shop.learned.clone(),
            )
        };
        let offers: Vec<_> = rows
            .iter()
            .map(|r| {
                let (id, cost) = quotes[r.row_index];
                (id, cost, (r.tap_center.0 as i32, r.tap_center.1 as i32))
            })
            .collect();
        let finish =
            uma_vision::probe_button(&frame, &s.world.mapper, &renderer::button(0), &[], 0.9)
                .unwrap()
                .tap_center;
        let a = route!(s, cfg, |c| {
            c.flow_input.skills = Some(SkillScreen {
                purchase_path: &plan,
                purchased: &confirmed,
                offers: &offers,
                finish: (finish.0 as i32, finish.1 as i32),
            });
            c.skill_list.scroll = Some(s.world.swipe(true));
            c.skill_list.traits = rows
                .iter()
                .map(|r| SkillTraits {
                    id: quotes[r.row_index].0,
                    double_circle: false,
                    max_discount: r.badges[0].1 == Some(true),
                })
                .collect();
        });
        match phase {
            0 => s.scroll(a, true, SkillPurchase),
            1 => {
                assert!(matches!(
                    a,
                    ActionIntent::ConsumableTap {
                        consumable: ConsumableKind::PurchaseSkill,
                        ..
                    }
                ));
                let target =
                    renderer::center(renderer::row(1).region.pixels(&s.world.mapper).unwrap());
                s.dispatch(
                    a,
                    Gesture::Tap(target),
                    SkillPurchase,
                    &[("pt", -(skill.1 as i32)), ("learned_skill", skill.0 as i32)],
                )
            }
            _ => s.tap(a, 0, next, &[]),
        }
    }
    assert_eq!(
        (s.n("learned_skill"), s.n("pt")),
        (skill.0 as i32, initial - skill.1 as i32)
    );
}

pub fn training(size: Size) -> Counts {
    let cfg = AppConfig { skill_prefs: SkillPrefConfig {
        avoid_double_circle: true,
        max_discount_only: true,
        must_buy_skill_ids: vec![41],
        banned_skill_ids: vec![43, 44],
        min_pt_to_buy: 100,
        ..Default::default()
    }, ..Default::default() };
    let mut s = Sim::new(
        size,
        ScenarioKind::Uaf,
        Training,
        &[
            ("lottery", 80),
            ("marked", 0),
            ("tp", 30),
            ("rolls", 1),
        ],
    );
    super::career::train_until(&mut s, &cfg, 78, SkillPurchase);
    let names = ["Skill Alpha", "Skill Beta◎", "Skill Gamma", "Skill Delta"];
    let skills = names.iter().zip(41..=44).map(|(&name, id)| CatalogSkill {
        id, name: name.into(), group_id: id as i32, rarity: 1, rate: 1, grade: 100,
        cost: 45, display_order: id as i32, category: 0,
    }).collect();
    let catalog = GameCatalog::from_parts(vec![], skills);
    let offers = names.iter().zip([40, 40, 10, 40]).map(|(&name, discount)| ScannedSkillOffer {
        name_ocr: name.into(), cost: Some(45), hint_discount_pct: Some(discount),
        acquired: false, buyable_now: true,
    }).collect::<Vec<_>>();
    let priors = BreederPriors::load(&std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../resources/models/breeder_priors_v1.json")).unwrap();
    let ctx = BreederContext {
        missing_aptitude_policy: MissingAptitudePolicy::DegradeToBreederFactorOnly, ..Default::default()
    };
    let plan = |pt| plan_vision_breeding_skills(&catalog, pt, &offers, &priors, &ctx, &cfg.skill_prefs,
        SkillShopVisit { turn: Some(78), post_career: true });
    assert!(plan(99).unwrap().selected_skill_ids.is_empty());
    let best = plan(u32::try_from(s.n("pt")).unwrap()).unwrap();
    assert_eq!(best.selected_skill_ids, [41]);
    assert_eq!(best.total_cost, 45);
    purchase(&mut s, &cfg, (best.selected_skill_ids[0], best.total_cost), FactorResult);
    let mut total = s.counts();
    let mut end = Sim::new(size, ScenarioKind::Uaf, RaceResult, &[]);
    let a = route!(end, &cfg, |c| {
        c.scene_subpage = Some(0xF001);
        c.flow_input.continue_button = Some(end.p(1));
    });
    super::career::settle_home(&mut end, &cfg, a, 1);
    total += end.counts();
    total
}
