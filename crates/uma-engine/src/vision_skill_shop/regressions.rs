use super::opt_tests::*;
use super::*;
use uma_vision::ObservedScrollbar;

/// A fixed texture, translated 24 pixels per page. Correlation recovers the
/// actual displacement even if no skill name overlaps the last viewport.
pub(super) fn moving_frame(id: u64, seed: u8) -> (Frame, ViewportMapper) {
    let (mut frame, mapper) = blank_frame(id, seed);
    let mut bytes = Vec::new();
    for y in 0..frame.height {
        for x in 0..frame.width {
            let row = y + 24 * id as u32;
            let v = (row.wrapping_mul(0x9e37_79b9).rotate_left(x % 31) >> 24) as u8;
            bytes.extend_from_slice(&[v, v, v, 255]);
        }
    }
    frame.bytes = bytes.into();
    (frame, mapper)
}

pub(super) fn page(mut shop: ObservedSkillShop, at_top: bool, at_bottom: bool) -> ObservedSkillShop {
    shop.scrollbar = ObservedScrollbar {
        has_bar: true,
        at_top,
        at_bottom,
        thumb_y_norm: None,
    };
    shop
}

pub(super) fn short_shop(sp: u32, cards: Vec<uma_vision::SkillShopCard>) -> ObservedSkillShop {
    bar_shop(
        sp,
        cards,
        ObservedScrollbar {
            at_top: true,
            at_bottom: true,
            ..Default::default()
        },
        None,
    )
}

fn decide(
    ctrl: &mut VisionSkillShopController,
    id: u64,
    shop: &ObservedSkillShop,
    prefs: &SkillPrefConfig,
) -> ActionIntent {
    let (f, m) = moving_frame(id, 0);
    ctrl.decide(
        &f,
        &m,
        &vision_game(500),
        id,
        shop,
        Some(&opt_catalog()),
        prefs,
        false,
    )
    .0
}

#[test]
fn initial_bottom_and_top_produce_the_same_complete_plan() {
    let top = page(
        short_shop(360, vec![card("王牌较量", Some(360), SkillPlusState::Available)]),
        true,
        false,
    );
    let bottom = page(
        short_shop(360, vec![card("短途齿轮", Some(160), SkillPlusState::Available)]),
        false,
        true,
    );
    let prefs = opt_prefs();
    for rewind in [false, true] {
        let mut ctrl = VisionSkillShopController::default();
        if rewind {
            let first = decide(&mut ctrl, 1, &bottom, &prefs);
            assert!(
                matches!(first, ActionIntent::Swipe { reason, .. } if reason == "scroll skill shop to top")
            );
            assert!(ctrl.scanned.is_empty());
        }
        assert!(matches!(
            decide(&mut ctrl, 2, &top, &prefs),
            ActionIntent::Swipe { .. }
        ));
        let up = decide(&mut ctrl, 3, &bottom, &prefs);
        assert!(
            matches!(up, ActionIntent::Swipe { reason, .. } if reason == "scroll skill shop to target")
        );
        assert_eq!(ctrl.target_quotes, [(201901, 360)].into());
        assert!(
            matches!(decide(&mut ctrl, 4, &top, &prefs), ActionIntent::Tap { reason, .. } if reason == "stage skill: 王牌较量")
        );
    }
}

#[test]
fn an_overlap_without_a_title_requires_a_consistent_prior_row() {
    use SkillPlusState::{Acquired, Available, Disabled};

    let mapper = ViewportMapper::from_size(720, 1280).unwrap();
    let frame = |frame_id, offset: u32| {
        let mut bytes = vec![0; 720 * 1280 * 4];
        for (y, line) in bytes.as_chunks_mut::<{ 720 * 4 }>().0.iter_mut().enumerate() {
            let row = (y as u32 + offset) / 3;
            line.fill(((row * row).wrapping_mul(0x9e37_79b9) >> 24) as u8);
        }
        Frame {
            frame_id,
            width: 720,
            height: 1280,
            captured_at_ms: 0,
            format: uma_core::PixelFormat::Rgba8,
            bytes: bytes.into(),
        }
    };
    let (before, after) = (frame(1, 0), frame(2, 224));
    let (game, cat, prefs) = (vision_game(500), opt_catalog(), opt_prefs());
    let mut prior = card("王牌较量", Some(360), Available);
    prior.card_y_norm = 768.0 / 1280.0;
    prior.hint_discount_pct = Some(20);
    let mut top = page(short_shop(500, vec![prior]), true, false);
    top.list_rect_px = Some(uma_core::StageRect {
        x: 32,
        y: 467,
        width: 656,
        height: 544,
    });
    let mut bottom = page(top.clone(), false, true);
    let step = |ctrl: &mut VisionSkillShopController, f: &Frame, shop: &ObservedSkillShop| {
        ctrl.decide(
            f,
            &mapper,
            &game,
            f.frame_id,
            shop,
            Some(&cat),
            &prefs,
            false,
        )
        .0
    };
    for (y, cost, hint, state, valid) in [
        (544, Some(360), Some(20), Available, true),
        (544, None, None, Available, true),
        (574, None, None, Available, false), // clipped, but never captured
        (768, None, None, Available, false), // unreadable interior
        (544, Some(320), None, Available, false),
        (544, None, Some(10), Available, true), // the printed price already includes it
        (544, None, None, Acquired, false),
        (544, Some(360), None, Disabled, false),
    ] {
        let mut ctrl = VisionSkillShopController::default();
        assert!(matches!(step(&mut ctrl, &before, &top),
            ActionIntent::Swipe { y1, y2, .. } if y1 - y2 == 240));
        let mut row = card("", cost, state);
        row.card_y_norm = f64::from(y) / 1280.0;
        row.hint_discount_pct = hint;
        row.confidence = 0.0;
        row.plus_tap = None;
        row.minus_tap = None;
        bottom.cards = vec![row];
        if valid {
            // A cut first row means the list is not quite at its top yet.
            let mut first = VisionSkillShopController::default();
            let first_page = page(bottom.clone(), true, true);
            assert!(matches!(
                step(&mut first, &before, &first_page),
                ActionIntent::Swipe { reason, .. } if reason == "scroll skill shop to top"
            ));
            assert!(first.scanned.is_empty());
        }
        let action = step(&mut ctrl, &after, &bottom);
        if valid {
            assert_eq!(ctrl.scan_offset_px, 224);
            assert!(
                matches!(action, ActionIntent::Swipe { reason, .. } if reason == "scroll skill shop to target")
            );
            assert_eq!(ctrl.scanned.len(), 1);
            assert_eq!(ctrl.target_quotes, [(201901, 360)].into());
        } else {
            // An unsettled row is looked at again, never bought.
            assert!(matches!(&action, ActionIntent::Wait { reason, .. } | ActionIntent::Swipe { reason, .. }
                if reason == "rescan skill shop from top" || reason == "read skill row again"), "{action:?}");
            assert!(ctrl.target_quotes.is_empty());
        }
    }
}

#[test]
fn unknown_stalled_rewind_limit_and_unmeasurable_scroll_never_spend() {
    let prefs = opt_prefs();
    let mut shop = short_shop(500, vec![card("王牌较量", Some(360), SkillPlusState::Available)]);
    shop.scrollbar = ObservedScrollbar::default();
    let mut ctrl = VisionSkillShopController::default();
    assert!(matches!(
        decide(&mut ctrl, 1, &shop, &prefs),
        ActionIntent::Wait { .. }
    ));
    let bottom = page(shop.clone(), false, true);
    let mut capped = VisionSkillShopController {
        phase: ShopPhase::RewindingToTop {
            swipes: MAX_REWIND_DRAGS,
        },
        ..VisionSkillShopController::last_attempt()
    };
    assert!(matches!(
        decide(&mut capped, 1, &bottom, &prefs),
        ActionIntent::Stop { .. }
    ));
    let top = page(shop, true, false);
    for flat in [false, true] {
        let mut ctrl = VisionSkillShopController::last_attempt();
        let (mut f, m) = moving_frame(1, 0);
        if flat {
            std::sync::Arc::make_mut(&mut f.bytes).fill(120);
        }
        let mut step = |id, page: &ObservedSkillShop| {
            ctrl.decide(
                &f,
                &m,
                &vision_game(500),
                id,
                page,
                Some(&opt_catalog()),
                &prefs,
                false,
            )
            .0
        };
        assert!(matches!(step(1, &top), ActionIntent::Swipe { .. }));
        assert!(matches!(step(2, &bottom), ActionIntent::Stop { .. }));
        assert!(ctrl.cached_vision_plan.is_none() && ctrl.target_quotes.is_empty());
    }
}

#[test]
fn missing_price_precedes_affordable_alternative_and_mandatory_failure() {
    let offer = |price| {
        short_shop(
            360,
            vec![
                card("王牌较量", price, SkillPlusState::Available),
                card("短途齿轮", Some(160), SkillPlusState::Available),
            ],
        )
    };
    for required in [false, true] {
        let mut prefs = opt_prefs();
        prefs.staged_budgets[0].allow_fallback_skills = true;
        if required {
            prefs.must_buy_skill_ids.push(201901);
        }
        let mut vanished = VisionSkillShopController::last_attempt();
        decide(&mut vanished, 1, &offer(None), &prefs);
        let mut alternative = offer(None);
        alternative.cards.remove(0);
        assert!(matches!(
            decide(&mut vanished, 2, &alternative, &prefs),
            ActionIntent::Stop { .. }
        ));
        for restored in [false, true] {
            let mut ctrl = VisionSkillShopController::last_attempt();
            let act = decide(&mut ctrl, 1, &offer(None), &prefs);
            assert!(matches!(act, ActionIntent::Wait { reason, .. } if reason.contains("rescan")));
            assert!(ctrl.target_quotes.is_empty() && ctrl.take_latest_plan_summary().is_none());
            let next = decide(&mut ctrl, 2, &offer(restored.then_some(360)), &prefs);
            if restored {
                assert!(
                    matches!(next, ActionIntent::Tap { reason, .. } if reason == "stage skill: 王牌较量")
                );
            } else {
                assert!(matches!(next, ActionIntent::Stop { .. }));
                assert!(matches!(
                    ctrl.phase,
                    ShopPhase::Exit(ShopExitOutcome::InsufficientEvidence)
                ));
            }
        }
    }
}

#[test]
fn a_shop_without_anything_to_buy_is_left_even_when_a_must_buy_skill_is_missing() {
    for cards in [
        vec![],
        vec![card("短途齿轮", Some(160), SkillPlusState::Disabled)],
        vec![card("短途齿轮", Some(160), SkillPlusState::Available)],
    ] {
        let shop = short_shop(100, cards);
        let mut ctrl = VisionSkillShopController::default();
        assert!(
            matches!(decide(&mut ctrl, 1, &shop, &Default::default()), ActionIntent::Tap { reason, .. } if reason == "finish vision skill shop")
        );
        assert!(matches!(
            ctrl.phase,
            ShopPhase::Exit(ShopExitOutcome::PermittedEmpty)
        ));
        for (min_pt_to_buy, banned_skill_ids) in [(0, vec![]), (0, vec![200652]), (150, vec![])] {
            let prefs = SkillPrefConfig {
                min_pt_to_buy,
                banned_skill_ids,
                must_buy_skill_ids: vec![200652],
                ..Default::default()
            };
            let mut ctrl = VisionSkillShopController::default();
            ctrl.observe_visit_phase(&vision_game(500), SceneId::SkillPurchase, true, false);
            // 25 Dec: this stop restarted the game at the end of a career.
            let action = decide(&mut ctrl, 1, &shop, &prefs);
            assert!(matches!(&action, ActionIntent::Tap { reason, .. } if reason == "finish vision skill shop"), "{action:?}");
        }
    }
}

#[test]
fn duplicate_titles_remain_distinct_physical_rows() {
    let mut ctrl = VisionSkillShopController::default();
    let shop = short_shop(
        500,
        vec![
            card("冲刺…", Some(60), SkillPlusState::Available),
            card("冲刺…", Some(90), SkillPlusState::Available),
            card("正面・较量", Some(180), SkillPlusState::Available),
            card("正面·较量", None, SkillPlusState::Acquired),
        ],
    );
    ctrl.upsert_visible(&shop, 160, None).unwrap();
    assert_eq!(ctrl.scanned.len(), 4);
    assert_eq!(ctrl.scanned[0].offer.cost, Some(60));
    assert_eq!(ctrl.scanned[1].offer.cost, Some(90));
}

#[test]
fn weak_title_blocks_staging_and_a_visit_without_the_must_buy_skill_goes_on() {
    let mut shop = short_shop(500, vec![card("王牌较量", Some(360), SkillPlusState::Available)]);
    shop.cards[0].confidence = 0.89;
    let mut ctrl = VisionSkillShopController::last_attempt();
    assert!(matches!(
        decide(&mut ctrl, 1, &shop, &opt_prefs()),
        ActionIntent::Stop { .. }
    ));
    assert!(ctrl.target_quotes.is_empty());

    let mut g = vision_game(500);
    g.turn = 40;
    shop.cards[0].confidence = 0.99;
    let (f, m) = moving_frame(1, 0);
    // The must-buy skill is not offered yet. A later visit can buy it.
    for buy_rule in [uma_core::SkillBuyRule::ConfiguredOnly, uma_core::SkillBuyRule::BestValue] {
        let prefs = SkillPrefConfig { mid_run_buy_turns: vec![40], must_buy_skill_ids: vec![200652], buy_rule, ..Default::default() };
        let mut ctrl = VisionSkillShopController::default();
        let (action, _) = ctrl.decide(&f, &m, &g, 1, &shop, Some(&opt_catalog()), &prefs, false);
        assert!(!matches!(action, ActionIntent::Stop { .. }), "{buy_rule:?}: {action:?}");
    }

    // Punctuation-bearing titles in 0.75..0.90 pass only on a unique exact catalog match.
    let sk = |id, cost| uma_brain::CatalogSkill {
        id, name: "决不让出领头的景色……！".into(), group_id: 10002,
        rarity: 3, rate: 2, grade: 200, cost, display_order: id as i32, category: 0,
    };
    let cat = GameCatalog::from_parts(vec![], vec![sk(100021, 0), sk(900021, 200)]);
    let mut owned = card("决不让出领头的景色·！", None, SkillPlusState::Acquired);
    owned.confidence = 0.79;
    let mut trunc = card("决不让出领头的景色…", None, SkillPlusState::Acquired);
    trunc.confidence = 0.80;
    assert!(super::visit::card_title_trusted(&owned, Some(&cat)));
    assert!(!super::visit::card_title_trusted(&owned, None));
    assert!(!super::visit::card_title_trusted(&trunc, Some(&cat)));
}

