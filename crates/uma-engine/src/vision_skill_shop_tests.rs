use super::*;
#[path = "vision_skill_shop/safety_tests.rs"]
mod safety;
use crate::runtime_tests::{proposal, screen};
use crate::{BatchPolicy, ObservedControls, ScenarioContext, ScenarioRouter, StateCommitter, Watchdog};
use uma_brain::CatalogSkill;
use uma_core::{SkillBuyRule, AnchorZone, AppConfig, StageRect, StateSource, config_parity::StagedSkillBudget};
use uma_vision::{AnchoredRegion, SkillShopCard};

use super::regressions::{moving_frame as dummy_frame, page};

fn shop_obs(sp: u32, cards: Vec<SkillShopCard>, confirm_tap: Option<(i32, i32)>) -> ObservedSkillShop {
    ObservedSkillShop {
        status_tap: None,
        skill_pt: Some(sp), cards, confirm_tap, reset_tap: None, back_tap: Some((10, 145)),
        list_rect_px: Some(StageRect { x: 4, y: 58, width: 82, height: 68 }),
        scroll_strip: AnchoredRegion { corners: [0.18, 0.38, 0.88, 0.77], zone: AnchorZone::Scale },
        scrollbar: uma_vision::ObservedScrollbar { at_top: true, at_bottom: true, ..Default::default() },
    }
}

fn card(name: &str, cost: Option<u32>, state: SkillPlusState) -> SkillShopCard {
    SkillShopCard {
        name_ocr: name.into(), confidence: 0.99, cost, state, gold: None, hint_discount_pct: None, card_y_norm: 0.5,
        plus_tap: (state == SkillPlusState::Available).then_some((80, 90)), minus_tap: None,
    }
}

fn staged_cart(opening_sp: u32, name: &str, cost: u32) -> ObservedSkillShop {
    let mut row = card(name, Some(cost), SkillPlusState::Disabled);
    row.minus_tap = Some((60, 90));
    assert_eq!(row.cart_state(), uma_vision::skill_scan::SkillCartState::Staged);
    shop_obs(opening_sp - cost, vec![row], Some((45, 134)))
}

fn test_catalog() -> GameCatalog {
    let s = |id, name: &str, group_id, cost, grade| CatalogSkill {
        id, name: name.into(), group_id, rarity: 1, rate: 1, grade, cost, display_order: id as i32, category: 0,
    };
    GameCatalog::from_parts(vec![], vec![
        s(900051, "群星闪耀之演剧", 90005, 200, 180),
        s(200052, "阪神赛场○", 20005, 90, 129),
        s(200051, "阪神赛场◎", 20005, 110, 174),
    ])
}

fn breeder_prefs() -> SkillPrefConfig {
    let mut prefs = SkillPrefConfig { buy_rule: SkillBuyRule::BestValue, avoid_double_circle: true, ..Default::default() };
    prefs.staged_budgets.push(StagedSkillBudget {
        min_turn: 72, max_turn: 78, max_spend_pt: None, reserve_pt: 0, allowed_skill_tiers: vec![vec![200052]], allow_fallback_skills: false,
    });
    prefs
}

fn game(turn: u16) -> CommittedSnapshot {
    let mut p = proposal("run");
    p.source = StateSource::Vision;
    p.scene = SceneId::SkillPurchase;
    p.turn = turn; p.max_turn = 78; p.skill_pt = 1000;
    StateCommitter::new("test", StateSource::Vision).commit(p).unwrap()
}

#[test]
fn scans_to_bottom_plans_breeder_stages_plus_confirms_and_exits() {
    let (mut ctrl, cat, prefs, g) = (VisionSkillShopController::default(), test_catalog(), breeder_prefs(), game(78));
    ctrl.sync_scene(SceneId::SkillPurchase, &g.identity, g.turn);
    let (f1, m1) = dummy_frame(1, 10);
    let p1 = page(shop_obs(1000, vec![card("群星闪耀之演剧", Some(140), SkillPlusState::Available)], None), true, false);
    let (a1, _) = ctrl.decide(&f1, &m1, &g, 1, &p1, Some(&cat), &prefs, false);
    assert!(matches!(a1, ActionIntent::Swipe { ref reason, .. } if reason == "scan skill shop page"));
    ctrl.note_dispatched(1, &g, &a1);
    assert!(matches!(ctrl.decide(&f1, &m1, &g, 1, &p1, Some(&cat), &prefs, false).0, ActionIntent::Wait { .. }));

    let (f2, m2) = dummy_frame(2, 60);
    let p2 = page(shop_obs(1000, vec![card("阪神赛场○", Some(90), SkillPlusState::Available)], None), false, false);
    let (a2, _) = ctrl.decide(&f2, &m2, &g, 2, &p2, Some(&cat), &prefs, false);
    assert!(matches!(a2, ActionIntent::Swipe { ref reason, .. } if reason == "scan skill shop page"));
    ctrl.note_dispatched(2, &g, &a2);

    let (f3, m3) = dummy_frame(3, 60);
    let p2 = page(p2, false, true);
    let (a3, _) = ctrl.decide(&f3, &m3, &g, 3, &p2, Some(&cat), &prefs, false);
    assert!(matches!(a3, ActionIntent::Tap { ref reason, .. } if reason == "stage skill: 阪神赛场○"));
    ctrl.note_dispatched(3, &g, &a3);

    let (f4, m4) = dummy_frame(4, 60);
    let p_staged = staged_cart(1000, "阪神赛场○", 90);
    let (a4, _) = ctrl.decide(&f4, &m4, &g, 4, &p_staged, Some(&cat), &prefs, false);
    assert!(matches!(a4, ActionIntent::Tap { ref reason, .. } if reason == "confirm vision skill purchase"));
    ctrl.note_dispatched(4, &g, &a4);
    safety::dispatch_modal(&mut ctrl, &g, &cat, 4, "阪神赛场○", 90);

    ctrl.sync_scene(SceneId::Unknown, &g.identity, g.turn);
    ctrl.sync_scene(SceneId::SkillPurchase, &g.identity, g.turn);
    let (f5, m5) = dummy_frame(5, 60);
    let p_done = shop_obs(910, vec![card("阪神赛场◎", Some(110), SkillPlusState::Available)], None);
    let (a5, _) = ctrl.decide(&f5, &m5, &g, 5, &p_done, Some(&cat), &prefs, false);
    assert!(matches!(a5, ActionIntent::Tap { ref reason, .. } if reason == "finish vision skill shop"));
}

#[test]
fn exits_immediately_when_no_tier_skill_is_buyable() {
    let (mut ctrl, cat, prefs, g) = (VisionSkillShopController::default(), test_catalog(), breeder_prefs(), game(78));
    ctrl.sync_scene(SceneId::SkillPurchase, &g.identity, g.turn);
    let (f1, m1) = dummy_frame(1, 10);
    let p = shop_obs(1000, vec![card("群星闪耀之演剧", Some(140), SkillPlusState::Available)], None);
    let (a1, _) = ctrl.decide(&f1, &m1, &g, 1, &page(p.clone(), true, false), Some(&cat), &prefs, false);
    ctrl.note_dispatched(1, &g, &a1);
    let (f2, m2) = dummy_frame(2, 10);
    let (a2, _) = ctrl.decide(&f2, &m2, &g, 2, &page(p, false, true), Some(&cat), &prefs, false);
    assert!(matches!(a2, ActionIntent::Tap { ref reason, .. } if reason == "finish vision skill shop"));
}

#[test]
fn cancels_unowned_skill_confirm_modal_and_replans_after_returning() {
    let mut ctrl = VisionSkillShopController::default();
    let cat = test_catalog();
    let mut cfg = AppConfig::default();
    cfg.skill_prefs.buy_rule = SkillBuyRule::BestValue;
    let mut router = ScenarioRouter::new(BatchPolicy::default(), Watchdog::new(5_000, 20_000, 60_000, 0));
    let g = game(0);
    ctrl.observe_visit_phase(&g, SceneId::CultivationLobby, false, false);

    let (f1, m1) = dummy_frame(1, 10);
    let mut scr1 = screen(SceneId::SkillPurchase);
    scr1.frame_id = 1;
    let ctx1 = ScenarioContext::new(&g, &scr1, &cfg, 100);
    let mut modal_ctrl = ObservedControls {
        dismiss_notice: Some((20, 145)),
        continue_button: Some((70, 145)),
        ..Default::default()
    };
    let (a1, _) = ctrl.drive(&f1, &m1, &g, &mut router, &ctx1, &modal_ctrl, Some(&cat), 100).unwrap();
    assert!(matches!(a1, ActionIntent::Tap { x: 20, y: 145, ref reason } if reason == "cancel unowned skill confirm modal"));
    ctrl.note_dispatched(1, &g, &a1);

    // Same frame waits for settlement; a clear cart permits a fresh scan.
    let (wait_a, _) = ctrl.drive(&f1, &m1, &g, &mut router, &ctx1, &modal_ctrl, Some(&cat), 150).unwrap();
    assert!(matches!(wait_a, ActionIntent::Wait { .. }));

    let (f2, m2) = dummy_frame(2, 60);
    let mut scr2 = screen(SceneId::SkillPurchase);
    scr2.frame_id = 2;
    let ctx2 = ScenarioContext::new(&g, &scr2, &cfg, 200);
    modal_ctrl.dismiss_notice = None;
    modal_ctrl.continue_button = None;
    modal_ctrl.skill_shop = Some(shop_obs(910, vec![card("阪神赛场◎", Some(110), SkillPlusState::Available)], None));
    let (a2, _) = ctrl.drive(&f2, &m2, &g, &mut router, &ctx2, &modal_ctrl, Some(&cat), 200).unwrap();
    assert!(matches!(a2, ActionIntent::Tap { ref reason, .. } if reason == "stage skill: 阪神赛场◎"));
}

#[test]
fn resumes_on_acquired_modal_closes_and_replans() {
    let mut ctrl = VisionSkillShopController::default();
    let cat = test_catalog();
    let mut cfg = AppConfig::default();
    cfg.skill_prefs.buy_rule = SkillBuyRule::BestValue;
    let mut router = ScenarioRouter::new(BatchPolicy::default(), Watchdog::new(5_000, 20_000, 60_000, 0));
    let g = game(0);
    ctrl.observe_visit_phase(&g, SceneId::CultivationLobby, false, false);

    let (f1, m1) = dummy_frame(1, 10);
    let mut scr1 = screen(SceneId::SkillPurchase);
    scr1.frame_id = 1;
    let ctx1 = ScenarioContext::new(&g, &scr1, &cfg, 100);
    let mut acquired_ctrl = ObservedControls {
        skill_acquired_close: Some((45, 104)),
        ..Default::default()
    };
    let (a1, _) = ctrl.drive(&f1, &m1, &g, &mut router, &ctx1, &acquired_ctrl, Some(&cat), 100).unwrap();
    assert!(matches!(a1, ActionIntent::Tap { ref reason, .. } if reason == "close acquired skills modal"));
    ctrl.note_dispatched(1, &g, &a1);

    let (f2, m2) = dummy_frame(2, 60);
    let mut scr2 = screen(SceneId::SkillPurchase);
    scr2.frame_id = 2;
    let ctx2 = ScenarioContext::new(&g, &scr2, &cfg, 200);
    acquired_ctrl.skill_acquired_close = None;
    acquired_ctrl.skill_shop = Some(shop_obs(910, vec![card("阪神赛场◎", Some(110), SkillPlusState::Available)], None));
    let (a2, _) = ctrl.drive(&f2, &m2, &g, &mut router, &ctx2, &acquired_ctrl, Some(&cat), 200).unwrap();
    assert!(matches!(a2, ActionIntent::Tap { ref reason, .. } if reason == "stage skill: 阪神赛场◎"));
}

#[test]
fn stages_by_skill_id_despite_ocr_jitter_and_rescans_unlocked_gold_followup() {
    let s = |id, name: &str, group_id, rarity, cost, grade| CatalogSkill {
        id, name: name.into(), group_id, rarity, rate: 1, grade, cost, display_order: id as i32, category: 0,
    };
    let cat = GameCatalog::from_parts(vec![], vec![
        s(201902, "正面较量", 20190, 1, 180, 217),
        s(201901, "王牌较量", 20190, 2, 180, 508),
    ]);
    let mut prefs = SkillPrefConfig { buy_rule: SkillBuyRule::BestValue, avoid_double_circle: true, ..Default::default() };
    prefs.staged_budgets.push(StagedSkillBudget {
        min_turn: 72, max_turn: 78, max_spend_pt: None, reserve_pt: 0, allowed_skill_tiers: vec![vec![201902, 201901]], allow_fallback_skills: false,
    });
    let (mut ctrl, g) = (VisionSkillShopController::default(), game(78));
    ctrl.sync_scene(SceneId::SkillPurchase, &g.identity, g.turn);

    let (f1, m1) = dummy_frame(1, 10);
    let p1 = page(shop_obs(500, vec![card("正画较量", Some(180), SkillPlusState::Available)], None), true, false);
    let (a1, _) = ctrl.decide(&f1, &m1, &g, 1, &p1, Some(&cat), &prefs, false);
    ctrl.note_dispatched(1, &g, &a1);

    // Next frame swaps to 1-char OCR jitter while still available, matching by skill_id 201902.
    let (f2, m2) = dummy_frame(2, 10);
    let p2 = page(shop_obs(500, vec![card("正回较量", Some(180), SkillPlusState::Available)], None), false, true);
    let (a2, _) = ctrl.decide(&f2, &m2, &g, 2, &p2, Some(&cat), &prefs, false);
    assert!(matches!(a2, ActionIntent::Tap { ref reason, .. } if reason == "stage skill: 正回较量"));
    ctrl.note_dispatched(2, &g, &a2);

    let (f3, m3) = dummy_frame(3, 10);
    let p3 = page(staged_cart(500, "正面较量", 180), false, true);
    let (a3, _) = ctrl.decide(&f3, &m3, &g, 3, &p3, Some(&cat), &prefs, false);
    assert!(matches!(a3, ActionIntent::Tap { ref reason, .. } if reason == "confirm vision skill purchase"));
    ctrl.note_dispatched(3, &g, &a3);
    safety::dispatch_modal(&mut ctrl, &g, &cat, 3, "正面较量", 180);

    // Purchase finishes and gold followup (201901) is unlocked -> rescan instead of exiting!
    let (f4, m4) = dummy_frame(4, 20);
    let p4 = shop_obs(320, vec![card("王牌较量", Some(180), SkillPlusState::Available)], None);
    let (a4, _) = ctrl.decide(&f4, &m4, &g, 4, &p4, Some(&cat), &prefs, false);
    assert!(matches!(a4, ActionIntent::Wait { ref reason, .. } if reason.contains("rescan")));
    ctrl.note_dispatched(4, &g, &a4);

    let (f5, m5) = dummy_frame(5, 20);
    let (a5, _) = ctrl.decide(&f5, &m5, &g, 5, &p4, Some(&cat), &prefs, false);
    assert!(matches!(a5, ActionIntent::Tap { ref reason, .. } if reason == "stage skill: 王牌较量"));
}

#[test]
fn records_middle_page_when_scroll_moved_and_rejects_changed_quote() {
    let mut ctrl = VisionSkillShopController::default();
    let cat = test_catalog();
    let prefs = breeder_prefs();
    let g = game(78);
    ctrl.sync_scene(SceneId::SkillPurchase, &g.identity, g.turn);

    let (f1, m1) = dummy_frame(1, 10);
    let p1 = page(shop_obs(500, vec![card("群星闪耀之演剧", Some(140), SkillPlusState::Available)], None), true, false);
    let (a1, _) = ctrl.decide(&f1, &m1, &g, 1, &p1, Some(&cat), &prefs, false);
    assert!(matches!(a1, ActionIntent::Swipe { ref reason, .. } if reason == "scan skill shop page"));
    ctrl.note_dispatched(1, &g, &a1);

    // Frame 2 shifted down (different image seed) revealing middle page card 阪神赛场○!
    let (f2, m2) = dummy_frame(2, 95);
    let p2 = page(shop_obs(500, vec![card("阪神赛场○", Some(90), SkillPlusState::Available)], None), false, false);
    let (a2, _) = ctrl.decide(&f2, &m2, &g, 2, &p2, Some(&cat), &prefs, false);
    assert!(matches!(a2, ActionIntent::Swipe { ref reason, .. } if reason == "scan skill shop page"));
    ctrl.note_dispatched(2, &g, &a2);

    // Frame 3 hits bottom showing a different card; Frame 2's card must STILL be in `scanned`.
    let (f3, m3) = dummy_frame(3, 95);
    let p3 = page(shop_obs(500, vec![card("阪神赛场◎", Some(110), SkillPlusState::Available)], None), false, true);
    let (a3, _) = ctrl.decide(&f3, &m3, &g, 3, &p3, Some(&cat), &prefs, false);
    // Swipes up to target 阪神赛场○ on Page 2.
    assert!(matches!(a3, ActionIntent::Swipe { ref reason, .. } if reason == "scroll skill shop to target"));
    ctrl.note_dispatched(3, &g, &a3);

    // Price changed from 90 -> 150 before staging: the whole list is read again.
    let (f4, m4) = dummy_frame(4, 150);
    let p2_reprice = shop_obs(500, vec![card("阪神赛场○", Some(150), SkillPlusState::Available)], None);
    let (a4, _) = ctrl.decide(&f4, &m4, &g, 4, &p2_reprice, Some(&cat), &prefs, false);
    assert!(matches!(a4, ActionIntent::Wait { ref reason, .. } if reason == "rescan skill shop from top"));
    assert!(ctrl.staged.is_empty() && ctrl.target_quotes.is_empty());
}

#[path = "vision_skill_shop/journal_tests.rs"]
mod journal;

#[test]
fn pending_tap_waits_without_retry_and_preserves_foreign_cart() {
    let mut ctrl = VisionSkillShopController::default();
    let cat = test_catalog();
    let mut prefs = breeder_prefs();
    prefs.staged_budgets[0].allow_fallback_skills = true;
    let g = game(78);
    ctrl.sync_scene(SceneId::SkillPurchase, &g.identity, g.turn);

    let (f0, m0) = dummy_frame(0, 10);
    let avail = shop_obs(500, vec![card("阪神赛场○", Some(90), SkillPlusState::Available)], None);
    let (a0, _) = ctrl.decide(&f0, &m0, &g, 0, &page(avail.clone(), true, false), Some(&cat), &prefs, false);
    assert!(matches!(a0, ActionIntent::Swipe { ref reason, .. } if reason == "scan skill shop page"));
    ctrl.note_dispatched(0, &g, &a0);

    let (f1, m1) = dummy_frame(1, 10);
    let (a1, _) = ctrl.decide(&f1, &m1, &g, 1, &page(avail.clone(), false, true), Some(&cat), &prefs, false);
    assert!(matches!(a1, ActionIntent::Tap { ref reason, .. } if reason == "stage skill: 阪神赛场○"));
    ctrl.note_dispatched(1, &g, &a1);

    let (f2, m2) = dummy_frame(2, 10);
    let (a2, _) = ctrl.decide(&f2, &m2, &g, 2, &avail, Some(&cat), &prefs, false);
    assert!(matches!(a2, ActionIntent::Wait { .. }));

    let (f3, m3) = dummy_frame(3, 10);
    let (a3, _) = ctrl.decide(&f3, &m3, &g, 3, &avail, Some(&cat), &prefs, false);
    assert!(matches!(a3, ActionIntent::Wait { ref reason, .. } if reason == "await skill stage confirmation"));

    let (f4, m4) = dummy_frame(4, 10);
    let staged = staged_cart(500, "阪神赛场○", 90);
    let (a4, _) = ctrl.decide(&f4, &m4, &g, 4, &staged, Some(&cat), &prefs, false);
    assert!(matches!(a4, ActionIntent::Tap { ref reason, .. } if reason == "confirm vision skill purchase"));

    // A manually pre-staged cart must remain untouched after cancelling its modal.
    let mut reset_ctrl = VisionSkillShopController::default();
    let cfg = AppConfig::default();
    let mut router = ScenarioRouter::new(BatchPolicy::default(), Watchdog::new(5_000, 20_000, 60_000, 0));
    let mut scr = screen(SceneId::SkillPurchase);
    scr.frame_id = 1;
    let ctx1 = ScenarioContext::new(&g, &scr, &cfg, 100);
    let modal = ObservedControls { dismiss_notice: Some((20, 145)), continue_button: Some((70, 145)), ..Default::default() };
    let (c_act, _) = reset_ctrl.drive(&f1, &m1, &g, &mut router, &ctx1, &modal, Some(&cat), 100).unwrap();
    assert!(matches!(c_act, ActionIntent::Tap { ref reason, .. } if reason == "cancel unowned skill confirm modal"));
    reset_ctrl.note_dispatched(1, &g, &c_act);

    scr.frame_id = 2;
    let ctx2 = ScenarioContext::new(&g, &scr, &cfg, 200);
    let mut pre_staged = staged_cart(500, "阪神赛场○", 90);
    pre_staged.reset_tap = Some((70, 134));
    let c2 = ObservedControls { skill_shop: Some(pre_staged), ..Default::default() };
    let (r_act, _) = reset_ctrl.drive(&f2, &m2, &g, &mut router, &ctx2, &c2, Some(&cat), 200).unwrap();
    assert!(matches!(r_act, ActionIntent::Tap { x: 70, y: 134, ref reason } if reason == "reset unowned skill cart"));

    scr.frame_id = 3;
    let ctx3 = ScenarioContext::new(&g, &scr, &cfg, 300);
    let cleared = ObservedControls { skill_shop: Some(avail), ..Default::default() };
    let (e_act, _) = reset_ctrl.drive(&f3, &m3, &g, &mut router, &ctx3, &cleared, Some(&cat), 300).unwrap();
    assert!(matches!(e_act, ActionIntent::Tap { ref reason, .. } if reason.starts_with("stage skill:")));

    // A finished shop never authorizes a foreign, unreadable checkout.
    router.mark_skills_finished(&g.identity, g.turn);
    let mut scr4 = screen(SceneId::SkillPurchase);
    scr4.frame_id = 4;
    let ctx4 = ScenarioContext::new(&g, &scr4, &cfg, 400);
    let (foreign, _) = reset_ctrl.drive(&f4, &m4, &g, &mut router, &ctx4, &modal, Some(&cat), 400).unwrap();
    assert!(matches!(foreign, ActionIntent::Tap { x: 20, y: 145, .. }));
}

#[test]
fn scans_past_24_swipes_to_reach_bottom_gold_and_skips_rescan_when_sp_below_followup_min() {
    let s = |id, name: &str, group_id, rarity, cost, grade| CatalogSkill {
        id, name: name.into(), group_id, rarity, rate: 1, grade, cost, display_order: id as i32, category: 0,
    };
    let cat = GameCatalog::from_parts(vec![], vec![
        s(201902, "正面较量", 20190, 1, 180, 217),
        s(201901, "王牌较量", 20190, 2, 180, 508),
        s(202551, "神速", 20255, 2, 160, 633),
        s(201001, "未知杂技", 20100, 1, 140, 100),
        s(201011, "群星闪耀之演剧", 20101, 1, 140, 100),
    ]);
    let mut prefs = breeder_prefs();
    prefs.staged_budgets[0].allowed_skill_tiers = vec![vec![201902, 201901, 202551]];
    let (mut ctrl, g) = (VisionSkillShopController::default(), game(78));
    ctrl.sync_scene(SceneId::SkillPurchase, &g.identity, g.turn);
    for i in 1..=30u64 {
        let (f, m) = dummy_frame(i, (i * 53) as u8);
        let (title, cost) = if i == 30 { ("神速", 160) } else if i % 2 == 0 { ("群星闪耀之演剧", 140) } else { ("未知杂技", 140) };
        let (act, _) = ctrl.decide(&f, &m, &g, i, &page(shop_obs(200, vec![card(title, Some(cost), SkillPlusState::Available)], None), i == 1, false), Some(&cat), &prefs, false);
        assert!(matches!(act, ActionIntent::Swipe { ref reason, .. } if reason == "scan skill shop page"));
        ctrl.note_dispatched(i, &g, &act);
    }
    let (f31, m31) = dummy_frame(31, (30u8).wrapping_mul(53));
    let (stage, _) = ctrl.decide(&f31, &m31, &g, 31, &page(shop_obs(200, vec![card("神速", Some(160), SkillPlusState::Available)], None), false, true), Some(&cat), &prefs, false);
    assert!(matches!(stage, ActionIntent::Tap { ref reason, .. } if reason == "stage skill: 神速"));

    let mut c2 = VisionSkillShopController::default();
    c2.sync_scene(SceneId::SkillPurchase, &g.identity, g.turn);
    let ((f1, m1), (f2, m2), (f3, m3), (f4, m4)) = (dummy_frame(1, 10), dummy_frame(2, 10), dummy_frame(3, 10), dummy_frame(4, 20));
    let p_a = shop_obs(218, vec![card("正面较量", Some(180), SkillPlusState::Available)], None);
    let a1 = c2.decide(&f1, &m1, &g, 1, &page(p_a.clone(), true, false), Some(&cat), &prefs, false).0;
    c2.note_dispatched(1, &g, &a1);
    let a2 = c2.decide(&f2, &m2, &g, 2, &page(p_a, false, true), Some(&cat), &prefs, false).0;
    c2.note_dispatched(2, &g, &a2);
    let a3 = c2.decide(&f3, &m3, &g, 3, &staged_cart(218, "正面较量", 180), Some(&cat), &prefs, false).0;
    c2.note_dispatched(3, &g, &a3);
    safety::dispatch_modal(&mut c2, &g, &cat, 3, "正面较量", 180);
    let done = c2.decide(&f4, &m4, &g, 4, &shop_obs(38, vec![card("群星闪耀之演剧", Some(140), SkillPlusState::Available)], None), Some(&cat), &prefs, false).0;
    assert!(matches!(done, ActionIntent::Tap { ref reason, .. } if reason == "finish vision skill shop"));
}
