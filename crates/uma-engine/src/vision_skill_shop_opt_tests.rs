use super::*;
use crate::StateCommitter;
use crate::runtime_tests::proposal;
use std::sync::Arc;
use uma_brain::CatalogSkill;
use uma_core::{SkillBuyRule, AnchorZone, PixelFormat, StageRect, StateSource, config_parity::StagedSkillBudget};
use uma_vision::{AnchoredRegion, ObservedScrollbar, SkillShopCard};

pub(crate) fn blank_frame(id: u64, seed: u8) -> (Frame, ViewportMapper) {
    let (w, h) = (90, 160);
    let bytes: Vec<u8> = (0..w * h * 4).map(|i| seed.wrapping_add((i % 7) as u8)).collect();
    (
        Frame { frame_id: id, width: w, height: h, format: PixelFormat::Rgba8, captured_at_ms: 0, bytes: Arc::from(bytes) },
        ViewportMapper::from_size(w, h).unwrap(),
    )
}

pub(crate) fn bar_shop(
    sp: u32,
    cards: Vec<SkillShopCard>,
    scrollbar: ObservedScrollbar,
    confirm_tap: Option<(i32, i32)>,
) -> ObservedSkillShop {
    ObservedSkillShop {
        skill_pt: Some(sp),
        cards,
        confirm_tap,
        status_tap: None,
        reset_tap: None,
        back_tap: Some((10, 145)),
        list_rect_px: Some(StageRect { x: 4, y: 58, width: 82, height: 68 }),
        scroll_strip: AnchoredRegion { corners: [0.18, 0.38, 0.88, 0.77], zone: AnchorZone::Scale },
        scrollbar,
    }
}

pub(crate) fn card(name: &str, cost: Option<u32>, state: SkillPlusState) -> SkillShopCard {
    SkillShopCard {
        name_ocr: name.into(),
        confidence: 0.99,
        cost,
        state,
        gold: None,
        hint_discount_pct: None,
        card_y_norm: 0.5,
        plus_tap: (state == SkillPlusState::Available).then_some((80, 90)),
        minus_tap: cost.map(|_| (60, 90)),
    }
}

pub(crate) fn opt_catalog() -> GameCatalog {
    let s = |id, name: &str, group_id, rarity, rate, cost, grade| CatalogSkill {
        id,
        name: name.into(),
        group_id,
        rarity,
        rate,
        grade,
        cost,
        display_order: id as i32,
        category: 0,
    };
    GameCatalog::from_parts(
        vec![],
        vec![
            s(200012, "顺时针○", 20001, 1, 1, 90, 129),
            s(200011, "顺时针◎", 20001, 1, 2, 110, 174),
            s(201902, "正面较量", 20190, 1, 1, 180, 217),
            s(201901, "王牌较量", 20190, 2, 2, 180, 508),
            s(200652, "短途齿轮", 20065, 1, 1, 160, 174),
        ])
}

pub(crate) fn opt_prefs() -> SkillPrefConfig {
    let mut prefs = SkillPrefConfig { buy_rule: SkillBuyRule::BestValue, avoid_double_circle: false, ..Default::default() };
    prefs.staged_budgets.push(StagedSkillBudget {
        min_turn: 72,
        max_turn: 78,
        max_spend_pt: None,
        reserve_pt: 0,
        allowed_skill_tiers: vec![vec![201901, 200011]],
        allow_fallback_skills: false,
    });
    prefs
}

pub(crate) fn vision_game(sp: u32) -> CommittedSnapshot {
    let mut p = proposal("vis-run");
    p.source = StateSource::Vision;
    p.scene = SceneId::SkillPurchase;
    p.turn = 78;
    p.max_turn = 78;
    p.skill_pt = sp;
    StateCommitter::new("test", StateSource::Vision).commit(p).unwrap()
}

#[test]
fn a_short_list_is_planned_at_once_and_a_rewind_uses_the_whole_screen() {
    let cat = opt_catalog();
    let prefs = opt_prefs();
    let g = vision_game(500);

    let mut short_ctrl = VisionSkillShopController::default();
    short_ctrl.sync_scene(SceneId::SkillPurchase, &g.identity, g.turn);
    let (f1, m1) = blank_frame(1, 10);
    let short_shop = bar_shop(
        500,
        vec![card("王牌较量", Some(360), SkillPlusState::Available)],
        ObservedScrollbar { has_bar: false, at_top: true, at_bottom: true, thumb_y_norm: None },
        None,
    );
    let (act, _) = short_ctrl.decide(&f1, &m1, &g, 1, &short_shop, Some(&cat), &prefs, false);
    assert!(matches!(act, ActionIntent::Tap { ref reason, .. } if reason == "stage skill: 王牌较量"));

    let mut rew = VisionSkillShopController::default();
    rew.sync_scene(SceneId::SkillPurchase, &g.identity, g.turn);
    rew.phase = ShopPhase::RewindingToTop { swipes: 1 };
    let mid_bar = ObservedScrollbar { has_bar: true, at_top: false, at_bottom: false, thumb_y_norm: Some(0.5) };
    let (rewind, _) = rew.decide(&f1, &m1, &g, 1, &bar_shop(500, vec![], mid_bar, None), Some(&cat), &prefs, false);
    assert!(matches!(rewind, ActionIntent::Swipe { y1: 66, y2: 153, ref reason, .. } if reason == "scroll skill shop to top"));
    rew.note_dispatched(1, &g, &rewind);
    let (f2, m2) = blank_frame(2, 10);
    let bot_bar = ObservedScrollbar { has_bar: true, at_top: true, at_bottom: true, thumb_y_norm: Some(0.0) };
    let (scan_done_short, _) = rew.decide(
        &f2, &m2, &g, 2,
        &bar_shop(500, vec![card("王牌较量", Some(360), SkillPlusState::Available)], bot_bar, None),
        Some(&cat), &prefs, false,
    );
    assert!(matches!(scan_done_short, ActionIntent::Tap { ref reason, .. } if reason == "stage skill: 王牌较量"));
}

#[test]
fn named_priority_selects_the_requested_breeding_skill() {
    let s = |id, name: &str, group_id, rarity, cost, grade| CatalogSkill {
        id,
        name: name.into(),
        group_id,
        rarity,
        rate: 1,
        grade,
        cost,
        display_order: id as i32,
        category: 0,
    };
    let cat = GameCatalog::from_parts(
        vec![],
        vec![
            s(200101, "短距离弯道○", 20010, 1, 100, 220),
            s(200201, "中距离弯道○", 20020, 2, 100, 200),
        ]);
    let g = vision_game(100);
    let (f1, m1) = blank_frame(1, 10);
    let shop = bar_shop(
        100,
        vec![
            card("短距离弯道○", Some(100), SkillPlusState::Available),
            card("中距离弯道○", Some(100), SkillPlusState::Available),
        ],
        ObservedScrollbar { has_bar: false, at_top: true, at_bottom: true, thumb_y_norm: None },
        None,
    );
    let prefs = SkillPrefConfig { skill_priorities: [(200101, 3)].into(), ..Default::default() };

    let mut breeder = VisionSkillShopController::default();
    breeder.sync_scene(SceneId::SkillPurchase, &g.identity, g.turn);
    let (a_breeder, _) = breeder.decide_with_track(
        &f1, &m1, &g, 1, &shop, Some(&cat), &prefs, false, ShopContext::breeding_fixture(),
    );
    assert!(matches!(a_breeder, ActionIntent::Tap { ref reason, .. } if reason == "stage skill: 短距离弯道○"));


}




#[test]
fn hitting_max_scan_swipes_returns_incomplete_stop_without_purchasing() {
    let cat = opt_catalog();
    let prefs = opt_prefs();
    let g = vision_game(500);
    let mut ctrl = VisionSkillShopController::default();
    ctrl.sync_scene(SceneId::SkillPurchase, &g.identity, g.turn);
    ctrl.start_overs = state::MAX_START_OVERS;
    for step in 0..=MAX_SCAN_SWIPES {
        let fid = u64::from(step) + 1;
        let (f, m) = super::regressions::moving_frame(fid, step.wrapping_mul(17));
        let name = if step == 0 {
            "王牌较量".to_owned()
        } else {
            format!("占位技能{step}")
        };
        let thumb = 0.05 + f32::from(step) * 0.006;
        let shop = bar_shop(
            500,
            vec![card(&name, Some(100), SkillPlusState::Available)],
            ObservedScrollbar { has_bar: true, at_top: step == 0, at_bottom: false, thumb_y_norm: Some(thumb) },
            None,
        );
        let (act, progress) = ctrl.decide(&f, &m, &g, fid, &shop, Some(&cat), &prefs, false);
        if step < MAX_SCAN_SWIPES {
            assert!(matches!(act, ActionIntent::Swipe { ref reason, .. } if reason == "scan skill shop page"), "step {step}: {act:?}");
            ctrl.note_dispatched(fid, &g, &act);
        } else {
            assert!(!progress);
            assert!(matches!(act, ActionIntent::Stop { ref reason } if reason.contains("incomplete")), "expected incomplete Stop at cap, got {act:?}");
        }
    }
    // Subsequent frame in Incomplete phase stays stopped without staging or exiting.
    let (f, m) = blank_frame(200, 99);
    let shop = bar_shop(
        500,
        vec![card("王牌较量", Some(100), SkillPlusState::Available)],
        ObservedScrollbar { has_bar: true, at_top: false, at_bottom: true, thumb_y_norm: Some(1.0) },
        None,
    );
    let (again, _) = ctrl.decide(&f, &m, &g, 200, &shop, Some(&cat), &prefs, false);
    assert!(matches!(again, ActionIntent::Stop { ref reason } if reason.contains("incomplete")));
}

#[test]
fn dismiss_notice_alone_does_not_close_as_acquired_modal() {
    let cat = opt_catalog();
    let cfg = uma_core::AppConfig::default();
    let g = vision_game(500);
    let mut ctrl = VisionSkillShopController::default();
    let mut router = crate::ScenarioRouter::new(crate::BatchPolicy::default(), crate::Watchdog::new(5_000, 20_000, 60_000, 0));
    let (f, m) = blank_frame(1, 10);
    let scr = crate::runtime_tests::screen(SceneId::SkillPurchase);
    let ctx = crate::ScenarioContext::new(&g, &scr, &cfg, 100);
    // Cancel button alone (e.g. 2-button confirm modal with dropped "确定") must wait, not close as acquired.
    let cancel_only = crate::ObservedControls { dismiss_notice: Some((20, 145)), ..Default::default() };
    let (act, _) = ctrl.drive(&f, &m, &g, &mut router, &ctx, &cancel_only, Some(&cat), 100).unwrap();
    assert!(matches!(act, ActionIntent::Wait { ref reason, .. } if reason.contains("unambiguous")), "got {act:?}");
}
