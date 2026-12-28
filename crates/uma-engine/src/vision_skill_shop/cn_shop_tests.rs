//! Generated CN controls and private, opt-in shop replays. No device connection.
use super::{opt_tests::*, *};
use crate::{ObservedControls, ScenarioContext, ScenarioRouter, Watchdog};
use uma_core::{AppConfig, PixelFormat, StageRect};
use uma_vision::{OcrTextBox, SkillShopLayout, observe_skill_shop};

#[path = "cn_replays.rs"]
mod replays;

pub(crate) fn label(text: &str, x: u32, y: u32, width: u32) -> OcrTextBox {
    OcrTextBox {
        text: text.into(), confidence: 0.98,
        rect_px: StageRect { x, y, width, height: 23 },
    }
}

pub(crate) fn raw_page(sp: u32, plus: bool, minus: bool, title: &str) -> (Frame, Vec<OcrTextBox>) {
    let (w, h) = (720, 1280);
    let mut buf = vec![240; w * h * 4];
    let mut paint = |x: usize, y: usize, width: usize, height: usize, rgba: [u8; 4]| {
        for row in y..y + height {
            for col in x..x + width {
                let i = 4 * (row * w + col);
                buf[i..i+4].copy_from_slice(&rgba);
            }
        }
    };
    let green = [100, 220, 30, 255];
    let gray = [160, 160, 160, 255];
    paint(50, 1160, 50, 30, [100, 60, 40, 255]);
    // As on real pages: a row in the cart has a white minus with a brown
    // stroke and a dark green plus.
    paint(628, 720, 45, 60, if plus { green } else if minus { [70, 116, 8, 255] } else { gray });
    paint(500, 730, 41, 45, if minus { [250; 4] } else { gray });
    if minus {
        paint(512, 748, 16, 4, [121, 64, 22, 255]);
        paint(218, 1042, 284, 80, green);
        paint(315, 1063, 75, 35, [255; 4]);
    } else {
        // Model the empty-cart button rather than absence of OCR text.
        paint(218, 1042, 284, 80, [80, 116, 8, 255]);
        paint(315, 1063, 75, 35, gray);
    }
    let f = Frame {
        frame_id: 1, width: w as u32, height: h as u32, format: PixelFormat::Rgba8,
        captured_at_ms: 0, bytes: buf.into(),
    };
    let boxes = vec![
        label("技能获取", 30, 12, 90), label("返回", 55, 1165, 45),
        label(&sp.to_string(), 540, 408, 70), label(title, 138, 684, 380),
        label("360", 558, 738, 50), label("确定", 326, 1070, 60),
        label("当前技能点数", 202, 408, 180),
    ];
    (f, boxes)
}

fn page(sp: u32, plus: bool, minus: bool, title: &str) -> (Frame, ViewportMapper, ObservedSkillShop) {
    let config: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../resources/vision_refs/control_layouts.json"
    )).unwrap();
    let layout: SkillShopLayout = serde_json::from_value(config["skill_purchase"]["skill_shop"].clone()).unwrap();
    let (f, boxes) = raw_page(sp, plus, minus, title);
    let m = ViewportMapper::from_size(f.width, f.height).unwrap();
    let shop = observe_skill_shop(&f, &m, &layout, &boxes).unwrap();
    (f, m, shop)
}

#[test]
fn cn_cart_requires_owned_minus_exact_debit_and_catalog_checkout() {
    let (cat, prefs, g) = (opt_catalog(), opt_prefs(), vision_game(1400));
    let mut ctrl = VisionSkillShopController::default();
    ctrl.sync_scene(g.scene, &g.identity, g.turn);
    let (f, m, first) = page(1400, true, false, "王牌较量");
    let (stage, _) = ctrl.decide(&f, &m, &g, 1, &first, Some(&cat), &prefs, false);
    assert!(matches!(&stage, ActionIntent::Tap { reason, .. } if reason.starts_with("stage skill")));
    ctrl.note_dispatched(1, &g, &stage);
    for (sp, minus) in [(1040, false), (1400, true), (1039, true), (1040, true)] {
        let (f, m, mut shop) = page(sp, false, minus, "王牌较量");
        assert_eq!(shop.cards[0].cart_state() == uma_vision::skill_scan::SkillCartState::Staged, minus);
        assert_eq!(shop.confirm_tap.is_some(), minus);
        shop.confirm_tap = Some((360, 1080));
        let (a, _) = ctrl.decide(&f, &m, &g, 2, &shop, Some(&cat), &prefs, false);
        if sp == 1040 && minus {
            assert!(matches!(a, ActionIntent::Tap { .. }));
            ctrl.note_dispatched(2, &g, &a);
        } else {
            assert!(matches!(a, ActionIntent::Wait { .. }));
        }
    }
    let mut confirm = |title, balance| {
        let items = [
            label("是否获得以下技能？", 200, 190, 320),
            label("技能点数", 100, 240, 125), label(balance, 330, 240, 230),
            label(title, 170, 390, 210), label("Lv1", 500, 390, 50),
            label("比赛终盘速度提升。", 170, 443, 280), label("提示等级", 220, 507, 100),
            label("技能获取", 414, 1160, 130),
        ];
        let controls = ObservedControls {
            skill_modal: observe_skill_modal(&m, &items, 1170), ..Default::default()
        };
        ctrl.confirm_batch(&g, &controls, Some(&cat), (475, 1170))
    };
    assert!(matches!(confirm("王牌较量", "1400→1040"), ActionIntent::ConsumableTap { .. }));
    for (name, sp) in [("正面较量", "1400→1040"), ("王牌较量", "1399→1039"), ("王牌较量", "1400→1041")] {
        assert!(!matches!(confirm(name, sp), ActionIntent::ConsumableTap { .. }));
    }
}

/// 24 December, 13:09:14: the darkened title was misread and refused, while the row
/// showed its minus and the points had gone down by the exact price.
#[test]
fn a_staged_row_without_a_readable_title_is_proven_by_its_minus_and_price() {
    let (cat, prefs, g) = (opt_catalog(), opt_prefs(), vision_game(1400));
    for (sp, minus, proven) in [(1040, true, true), (1040, false, false), (1050, true, false)] {
        let mut ctrl = VisionSkillShopController::default();
        ctrl.sync_scene(g.scene, &g.identity, g.turn);
        let (f, m, first) = page(1400, true, false, "王牌较量");
        let (stage, _) = ctrl.decide(&f, &m, &g, 1, &first, Some(&cat), &prefs, false);
        ctrl.note_dispatched(1, &g, &stage);
        let (f, m, shop) = page(sp, false, minus, "");
        assert!(shop.cards[0].name_ocr.is_empty() && shop.cards[0].plus_tap.is_none());
        assert_eq!(shop.cards[0].minus_tap.is_some(), minus);
        let (act, _) = ctrl.decide(&f, &m, &g, 2, &shop, Some(&cat), &prefs, false);
        let confirmed = matches!(&act, ActionIntent::Tap { reason, .. } if reason == "confirm vision skill purchase");
        assert_eq!(confirmed, proven, "{sp} {minus}: {act:?}");
    }
}

#[test]
fn abandon_prompt_releases_only_the_finished_post_career_visit() {
    use uma_vision::structural_screen::is_abandon_skills_completion_modal;
    let boxes = vec![label("即将放弃获得技能", 220, 540, 280),
        label("取消", 155, 807, 85), label("确定", 515, 807, 85)];
    let (g, cfg) = (vision_game(10), AppConfig::default());
    let (mut f, m, _) = page(10, false, false, "王牌较量");
    assert!(!is_abandon_skills_completion_modal(&f, &m, &boxes));
    let pixels = std::sync::Arc::make_mut(&mut f.bytes);
    for row in 780..850 {
        for x in 480..635 {
            let offset = 4 * (row * 720 + x);
            pixels[offset..offset+4].copy_from_slice(&[100, 220, 30, 255]);
        }
    }
    assert!(is_abandon_skills_completion_modal(&f, &m, &boxes));
    for veto in ["技能获取", "消耗", "取消", "确定", "技能点数", "购买", "合计", "100→0"] {
        let mut conflict = boxes.clone();
        conflict.push(label(veto, 270, 600, 180));
        assert!(!is_abandon_skills_completion_modal(&f, &m, &conflict));
    }
    let controls = ObservedControls {
        dismiss_notice: Some((190, 817)), continue_button: Some((550, 817)),
        career_completion: Some((550, 817)), ..Default::default()
    };
    let mut router = ScenarioRouter::new(Default::default(), Watchdog::new(5000, 20000, 60000, 0));
    let screen = crate::runtime_tests::screen(g.scene);
    let mut ctx = ScenarioContext::new(&g, &screen, &cfg, 100);
    ctx.flow_input = controls.as_flow_input();
    bind_skill_evolution(&mut ctx, &controls, None);
    for finished in [false, true] {
        let mut ctrl = VisionSkillShopController::default();
        router.mark_skills_finished_for(&g.identity, g.turn, finished, skill_policy_signature(&cfg));
        let act = ctrl.drive(&f, &m, &g, &mut router, &ctx, &controls, None, 100)
            .map_or_else(|| router.decide(&ctx).intent, |(act, _)| act);
        assert!(matches!(act, ActionIntent::Tap { x, .. } if x == if finished {550} else {190}));
    }
}

#[test]
fn long_title_unknown_rows_and_acquired_truncation_preserve_obligations() {
    let title = "追逐闪耀群星奔向胜利终点";
    assert_eq!(title.chars().count(), 12);
    let (f, m, mut shop) = page(1400, true, false, title);
    assert_eq!(shop.cards[0].name_ocr, title);
    shop.cards[0].confidence = 0.81;
    let mut long = opt_catalog().skill_by_id(201901).unwrap().clone();
    long.name = title.into();
    let mut prior = opt_catalog().skill_by_id(200652).unwrap().clone();
    prior.name = "短途齿轮快速转动".into();
    let cat = GameCatalog::from_parts(vec![], vec![long, prior]);
    shop.cards.push(card("短途齿轮…", None, SkillPlusState::Acquired));
    shop.cards.push(card("未识别的技能", None, SkillPlusState::Available));
    shop.cards.push(card("", Some(80), SkillPlusState::Available));
    let prefs = SkillPrefConfig {
        skip_unknown_skills: true, buy_rule: Default::default(), must_buy_skill_ids: vec![201901], ..opt_prefs()
    };
    let mut ctrl = VisionSkillShopController::default();
    ctrl.observe_visit_phase(&vision_game(1400), SceneId::SkillPurchase, true, false);
    let (a, _) = ctrl.decide(&f, &m, &vision_game(1400), 1, &shop, Some(&cat), &prefs, false);
    assert_eq!(ctrl.learned.as_deref(), Some(&[200652][..]));
    assert!(matches!(&a, ActionIntent::Tap { reason, .. } if reason.ends_with(title)), "{a:?}");
}

#[test]
fn unscheduled_purple_cure_outranks_an_expensive_skill_and_respects_bans() {
    let cat = opt_catalog();
    let mut cure = cat.skill_by_id(200652).unwrap().clone();
    cure.grade = -1;
    cure.rate = -1;
    let mut gold = cat.skill_by_id(201901).unwrap().clone();
    gold.grade = 1000;
    let cat = GameCatalog::from_parts(vec![], vec![gold, cure]);
    let (f, m, mut shop) = page(360, true, false, "王牌较量");
    shop.cards.push(card("短途齿轮", Some(200), SkillPlusState::Available));
    for banned in [false, true] {
        let mut ctrl = VisionSkillShopController::default();
        let mut prefs = SkillPrefConfig { buy_rule: uma_core::SkillBuyRule::BestValue, ..Default::default() };
        if banned { prefs.banned_skill_ids.push(200652); }
        let (a, _) = ctrl.decide(&f, &m, &vision_game(360), 1, &shop, Some(&cat), &prefs, false);
        let expected = if banned { "王牌较量" } else { "短途齿轮" };
        assert!(matches!(a, ActionIntent::Tap { reason, .. } if reason.ends_with(expected)));
    }
}
