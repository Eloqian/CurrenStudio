use super::*;
pub(crate) use super::trainee_grid::tests::{card_center, paint_row, paint_signature};
use crate::runtime_tests::{proposal, screen};
use crate::scenarios::{PrepDeckState, PrepFlow};
use crate::scenarios::prep_legacy_filter::LegacyFilterState;
use crate::{ScenarioContext, StateCommitter};
use uma_core::{AppConfig, PixelFormat, StateSource, ViewportMapper};
use uma_vision::ObservedDeckSlot;

fn bind(
    ctx: &mut ScenarioContext<'_>,
    frame: &Frame,
    controls: &ObservedControls,
    catalog: Option<&uma_brain::GameCatalog>,
) {
    let mapper = ViewportMapper::from_size(frame.width, frame.height).unwrap();
    bind_vision_prep(ctx, frame, &mapper, controls, catalog);
}

pub(crate) fn mk(w: u32, h: u32, rects: &[([f64; 4], [u8; 4])]) -> Frame {
    let mut buf = vec![240u8; (w * h * 4) as usize];
    for (n, rgba) in rects {
        let (x0, y0, x1, y1) = ((n[0] * f64::from(w)) as u32, (n[1] * f64::from(h)) as u32, (n[2] * f64::from(w)) as u32, (n[3] * f64::from(h)) as u32);
        for y in y0..y1 {
            for x in x0..x1 {
                buf[(y * w + x) as usize * 4..][..4].copy_from_slice(rgba);
            }
        }
    }
    Frame { frame_id: 1, width: w, height: h, format: PixelFormat::Rgba8, captured_at_ms: 0, bytes: buf.into() }
}

pub(crate) fn b(text: &str, n: [f64; 4], w: u32, h: u32) -> OcrTextBox {
    let (x0, y0, x1, y1) = ((n[0] * f64::from(w)) as u32, (n[1] * f64::from(h)) as u32, (n[2] * f64::from(w)) as u32, (n[3] * f64::from(h)) as u32);
    OcrTextBox { text: text.into(), confidence: 0.99, rect_px: StageRect { x: x0, y: y0, width: x1 - x0, height: y1 - y0 } }
}

#[test]
fn binds_prep_confirm_dynamic_double_tp_and_stamina_drinks_without_carrots() {
    let (w, h, mut cfg) = (720, 1280, AppConfig::default());
    cfg.prep.tp_recovery = uma_core::TpRecoveryPolicy::DrinkOnly;
    let mut p = proposal("p1");
    p.source = StateSource::Vision;
    let game = StateCommitter::new("t", StateSource::Vision).commit(p).unwrap();

    let frame = mk(w, h, &[([0.108, 0.736, 0.153, 0.762], [100, 220, 30, 255])]);
    let controls = ObservedControls {
        continue_button: Some((500, 1180)),
        prep_ocr_boxes: vec![
            b("活动加速（消耗2倍训练值）", [0.173, 0.740, 0.531, 0.758], w, h),
        ],
        ..Default::default()
    };
    let scr = screen(SceneId::PrepConfirm);
    let mut ctx = ScenarioContext::new(&game, &scr, &cfg, 0);
    bind(&mut ctx, &frame, &controls, None);
    assert_eq!(ctx.prep.confirm_button, Some((500, 1180)));
    assert!(ctx.prep.double_tp.as_ref().is_some_and(|t| t.enabled));

    let st_frame = mk(w, h, &[([0.60, 0.36, 0.88, 0.42], [100, 220, 30, 255]), ([0.60, 0.48, 0.88, 0.54], [248, 248, 248, 255])]);
    let st_controls = ObservedControls { prep_ocr_boxes: vec![b("回复训练值", [0.35, 0.25, 0.65, 0.28], w, h), b("胡萝卜", [0.15, 0.37, 0.35, 0.41], w, h), b("回复", [0.68, 0.37, 0.80, 0.41], w, h), b("活力饮料30", [0.15, 0.49, 0.40, 0.53], w, h), b("使用", [0.68, 0.49, 0.80, 0.53], w, h)], ..Default::default() };
    let st_scr = screen(SceneId::StaminaRecovery);
    let mut st_ctx = ScenarioContext::new(&game, &st_scr, &cfg, 0);
    bind(&mut st_ctx, &st_frame, &st_controls, None);
    assert_eq!(usize::from(st_ctx.prep.stamina_item.is_some()), 1);
    assert!(st_ctx.prep.stamina_item.unwrap().1 > (h * 45 / 100) as i32);
    let no_items = AppConfig::default();
    let mut waiting = ScenarioContext::new(&game, &st_scr, &no_items, 0);
    bind(&mut waiting, &st_frame, &st_controls, None);
    assert_eq!((waiting.prep.stamina_item, waiting.prep.drink, waiting.prep.tp_missing), (None, None, None));
    let cn2 = mk(w, h, &[([0.80, 0.125, 0.90, 0.16], [248, 248, 248, 255]), ([0.80, 0.235, 0.90, 0.27], [248, 248, 248, 255])]);
    let gem_only = vec![b("回复训练值", [0.39, 0.04, 0.61, 0.07], w, h), b("宝石", [0.21, 0.105, 0.28, 0.128], w, h), b("使用", [0.805, 0.13, 0.89, 0.154], w, h), b("训练值回复", [0.217, 0.164, 0.353, 0.181], w, h)];
    let mut gem_ctx = ScenarioContext::new(&game, &st_scr, &cfg, 0);
    bind(&mut gem_ctx, &cn2, &ObservedControls { prep_ocr_boxes: gem_only.clone(), ..Default::default() }, None);
    assert!(gem_ctx.prep.stamina_item.is_none());
    let mut both_boxes = gem_only;
    both_boxes.extend([b("能量饮料30", [0.208, 0.214, 0.397, 0.238], w, h), b("使用", [0.805, 0.24, 0.889, 0.262], w, h), b("训练值回复", [0.215, 0.272, 0.353, 0.289], w, h)]);
    let mut drink_ctx = ScenarioContext::new(&game, &st_scr, &cfg, 0);
    bind(&mut drink_ctx, &cn2, &ObservedControls { prep_ocr_boxes: both_boxes, ..Default::default() }, None);
    assert_eq!(usize::from(drink_ctx.prep.stamina_item.is_some()), 1);
    assert!(drink_ctx.prep.stamina_item.unwrap().1 > (h * 22 / 100) as i32);

    let step1_frame = mk(w, h, &[([0.55, 0.62, 0.90, 0.68], [100, 220, 30, 255]), ([0.08, 0.62, 0.45, 0.68], [248, 248, 248, 255]), ([0.65, 0.48, 0.78, 0.54], [248, 248, 248, 255])]);
    let step1_ctrl = ObservedControls { prep_ocr_boxes: vec![b("训练值不足", [0.35, 0.30, 0.65, 0.34], w, h), b("是否回复？", [0.35, 0.45, 0.65, 0.49], w, h), b("回复", [0.65, 0.63, 0.80, 0.67], w, h)], ..Default::default() };
    let mut c1 = ScenarioContext::new(&game, &st_scr, &cfg, 0);
    bind(&mut c1, &step1_frame, &step1_ctrl, None);
    assert_eq!((usize::from(c1.prep.stamina_item.is_some()), c1.prep.drink), (1, None));
    let step1_cn = ObservedControls { prep_ocr_boxes: vec![b("确认", [0.40, 0.28, 0.60, 0.31], w, h), b("养成所需", [0.20, 0.44, 0.40, 0.48], w, h), b("训练值", [0.42, 0.44, 0.56, 0.48], w, h), b("还差 11", [0.58, 0.44, 0.76, 0.48], w, h), b("是否进行回复？", [0.30, 0.50, 0.70, 0.54], w, h), b("否", [0.20, 0.63, 0.32, 0.67], w, h), b("回复", [0.65, 0.63, 0.80, 0.67], w, h)], ..Default::default() };
    let mut c1_cn = ScenarioContext::new(&game, &st_scr, &cfg, 0);
    bind(&mut c1_cn, &step1_frame, &step1_cn, None);
    assert_eq!((usize::from(c1_cn.prep.stamina_item.is_some()), c1_cn.prep.drink), (1, None));

    let step3_ctrl = ObservedControls { prep_ocr_boxes: vec![b("回复训练值", [0.35, 0.30, 0.65, 0.34], w, h), b("活力饮料30", [0.20, 0.45, 0.45, 0.49], w, h), b("取消", [0.20, 0.63, 0.34, 0.67], w, h), b("+", [0.69, 0.49, 0.74, 0.53], w, h)], ..Default::default() };
    let mut c3 = ScenarioContext::new(&game, &st_scr, &cfg, 0);
    bind(&mut c3, &step1_frame, &step3_ctrl, None);
    assert!(c3.prep.stamina_item.is_none() && c3.prep.drink.is_none());
    let step3_ok = ObservedControls { prep_ocr_boxes: vec![b("道具使用", [0.35, 0.30, 0.65, 0.34], w, h), b("活力饮料30", [0.20, 0.45, 0.45, 0.49], w, h), b("使用", [0.65, 0.63, 0.80, 0.67], w, h)], ..Default::default() };
    let mut c3_ok = ScenarioContext::new(&game, &st_scr, &cfg, 0);
    bind(&mut c3_ok, &step1_frame, &step3_ok, None);
    assert!(c3_ok.prep.stamina_item.is_none() && c3_ok.prep.drink.is_none());

    let sc_scr = screen(SceneId::PrepScenario);
    let mut sc_ctrl = ObservedControls { continue_button: Some((360, 1080)), prep_ocr_boxes: vec![b("荣耀女神杯", [0.2, 0.1, 0.4, 0.14], w, h)], ..Default::default() };
    let mut c_miss = ScenarioContext::new(&game, &sc_scr, &cfg, 0);
    bind(&mut c_miss, &step1_frame, &sc_ctrl, None);
    assert_eq!((c_miss.prep.scenario_button, c_miss.prep.scenario_arrow), (None, None));
    sc_ctrl.prep_ocr_boxes = vec![b("U.A.F", [0.2, 0.1, 0.4, 0.14], w, h)];
    let mut c_ok = ScenarioContext::new(&game, &sc_scr, &cfg, 0);
    bind(&mut c_ok, &step1_frame, &sc_ctrl, None);
    assert_eq!(c_ok.prep.scenario_button, Some((360, 1080)));

    let deck_frame = mk(w, h, &[
        ([0.68, 0.44, 0.90, 0.58], [250, 250, 250, 255]),
        ([0.75, 0.49, 0.83, 0.54], [100, 220, 30, 255]),
    ]);
    let deck_ctrl = ObservedControls { prep_ocr_boxes: vec![b("好友", [0.76, 0.60, 0.83, 0.62], w, h)], ..Default::default() };
    let dk_scr = screen(SceneId::PrepDeck);
    let mut dk_ctx = ScenarioContext::new(&game, &dk_scr, &cfg, 0);
    bind(&mut dk_ctx, &deck_frame, &deck_ctrl, None);
    assert!(dk_ctx.prep.friend_slot_button.is_some_and(|p| p.0 > (w * 70 / 100) as i32));
    assert!(matches!(PrepFlow::decide(SceneId::PrepDeck, &cfg.prep, &dk_ctx.prep, 0), uma_core::ActionIntent::Tap { x, reason, .. } if x > (w * 70 / 100) as i32 && reason == "open friend support picker"));

    let pick_ctrl = ObservedControls {
        prep_ocr_boxes: vec![
            b("选择好友协助卡", [0.35, 0.04, 0.65, 0.065], w, h),
            b("[百花之愿铭记于心]", [0.22, 0.22, 0.48, 0.24], w, h),
            b("等级50", [0.08, 0.265, 0.18, 0.28], w, h),
            b("关注", [0.78, 0.18, 0.85, 0.20], w, h),
        ],
        ..Default::default()
    };
    let mut pk_ctx = ScenarioContext::new(&game, &dk_scr, &cfg, 0);
    bind(&mut pk_ctx, &deck_frame, &pick_ctrl, None);
    assert_eq!(pk_ctx.prep.observed_friend_supports.len(), 1);
    assert!(pk_ctx.prep.confirm_button.is_some());

    assert_eq!(strip_norm("[Ultra☆Marine]"), "ultramarine");
    let mut cat = GameCatalog::from_parts(vec![], vec![]);
    cat.set_trainee_cards_for_test(vec![
        uma_brain::CatalogCard { id: 105302, name: "Ultra☆Marine".into(), nickname: String::new(), character_id: 53, character_name: Some("青竹回忆".into()), card_type: None, rarity: Some(3) },
    ]);
    let mut tr_cfg = cfg.clone();
    tr_cfg.prep.trainee_id = Some(105302);
    let tr_scr = screen(SceneId::PrepTrainee);
    let hit_ctrl = ObservedControls {
        continue_button: Some((360, 1080)),
        prep_ocr_boxes: vec![b("[Ultra☆Marine]", [0.06, 0.305, 0.27, 0.326], w, h), b("青竹回忆", [0.06, 0.323, 0.20, 0.347], w, h)],
        ..Default::default()
    };
    let mut tr_ok = ScenarioContext::new(&game, &tr_scr, &tr_cfg, 0);
    bind(&mut tr_ok, &deck_frame, &hit_ctrl, Some(&cat));
    assert_eq!(tr_ok.prep.observed_trainee_id, Some(105302));

    let miss_ctrl = ObservedControls {
        continue_button: Some((360, 1080)),
        prep_ocr_boxes: vec![b("[MELTY GIFT]", [0.06, 0.305, 0.27, 0.326], w, h), b("艾尼风神", [0.06, 0.323, 0.20, 0.347], w, h)],
        ..Default::default()
    };
    let mut tr_miss = ScenarioContext::new(&game, &tr_scr, &tr_cfg, 0);
    bind(&mut tr_miss, &deck_frame, &miss_ctrl, Some(&cat));
    assert_eq!(tr_miss.prep.observed_trainee_id, None);
}

#[test]
fn binds_borrow_support_card_30149_and_reopens_picker_on_slot_mismatch() {
    let mut cat = GameCatalog::from_parts(vec![], vec![]);
    cat.set_support_cards_for_test(vec![
        uma_brain::CatalogCard { id: 30149, name: "与你定制的宝贵回忆".into(), nickname: String::new(), character_id: 1, character_name: Some("阿斯顿真弓".into()), card_type: Some(5), rarity: Some(3) },
        uma_brain::CatalogCard { id: 30179, name: "百花之愿铭记于心".into(), nickname: String::new(), character_id: 2, character_name: Some("里见光钻".into()), card_type: Some(5), rarity: Some(3) },
    ]);
    let (w, h) = (720, 1280);
    let mut cfg = AppConfig::default();
    cfg.prep.borrow_card_id = Some(30149);
    let mut p = proposal("p-borrow");
    p.source = StateSource::Vision;
    let game = StateCommitter::new("t", StateSource::Vision).commit(p).unwrap();
    let frame = mk(w, h, &[]);
    let dk_scr = screen(SceneId::PrepDeck);
    let mut filter = LegacyFilterState::default();
    let mut deck_state = PrepDeckState::default();

    // 1. Main PrepDeck with slot #6 showing 30097 instead of 30149 must open picker rather than confirm.
    let slots = std::array::from_fn(|i| ObservedDeckSlot {
        slot: i,
        card_id: Some(if i == 5 { 30097 } else { 30105 }),
        limit_break: Some(4),
        live_vector: None,
    });
    let main_ctrl = ObservedControls {
        continue_button: Some((410, 1080)),
        deck_slots: Some(slots),
        prep_ocr_boxes: vec![b("好友", [0.76, 0.60, 0.83, 0.62], w, h)],
        ..Default::default()
    };
    let mut main_ctx = ScenarioContext::new(&game, &dk_scr, &cfg, 0);
    bind(&mut main_ctx, &frame, &main_ctrl, Some(&cat));
    assert_eq!(main_ctx.prep.observed_borrow_card_id, Some(30097));
    assert!(main_ctx.prep.friend_slot_button.is_some());
    assert!(matches!(
        PrepFlow::decide_with_state(SceneId::PrepDeck, &cfg.prep, &main_ctx.prep, 0, &mut filter, &mut deck_state),
        uma_core::ActionIntent::Tap { ref reason, .. } if reason == "open friend support picker"
    ));

    // 2. A friend list with only 30179 fits the page: nothing to scroll for, and 30179 is never picked.
    let miss_picker = ObservedControls {
        prep_ocr_boxes: vec![
            b("选择好友协助卡", [0.35, 0.04, 0.65, 0.065], w, h),
            b("[百花之愿铭记于心]", [0.22, 0.22, 0.48, 0.24], w, h),
            b("里见光钻", [0.22, 0.24, 0.34, 0.26], w, h),
            b("等级50", [0.08, 0.265, 0.18, 0.28], w, h),
            b("关注", [0.78, 0.18, 0.85, 0.20], w, h),
        ],
        ..Default::default()
    };
    let mut miss_ctx = ScenarioContext::new(&game, &dk_scr, &cfg, 0);
    bind(&mut miss_ctx, &frame, &miss_picker, Some(&cat));
    assert!(miss_ctx.prep.friend_picker_open && miss_ctx.prep.friend_picker_scroll.is_none());
    assert!(miss_ctx.prep.observed_friend_supports.iter().all(|s| s.card_id.is_none()));
    assert!(matches!(
        PrepFlow::decide_with_state(SceneId::PrepDeck, &cfg.prep, &miss_ctx.prep, 0, &mut filter, &mut deck_state),
        uma_core::ActionIntent::Wait { ref reason, .. } if reason == "await friend support list"
    ));

    // 3. A friend list with [与你定制的宝贵回忆] + 阿斯顿真弓 binds card_id=Some(30149) and selects it.
    let hit_picker = ObservedControls {
        prep_ocr_boxes: vec![
            b("选择好友协助卡", [0.35, 0.04, 0.65, 0.065], w, h),
            b("[百花之愿铭记于心]", [0.22, 0.22, 0.48, 0.24], w, h),
            b("里见光钻", [0.22, 0.24, 0.34, 0.26], w, h),
            b("与你定制的宝贵回忆]", [0.22, 0.49, 0.48, 0.51], w, h),
            b("阿斯顿真弓", [0.22, 0.514, 0.37, 0.534], w, h),
            b("等级50", [0.08, 0.538, 0.18, 0.553], w, h),
            b("关注", [0.78, 0.453, 0.85, 0.475], w, h),
        ],
        ..Default::default()
    };
    let mut hit_ctx = ScenarioContext::new(&game, &dk_scr, &cfg, 0);
    bind(&mut hit_ctx, &frame, &hit_picker, Some(&cat));
    let picked = hit_ctx.prep.observed_friend_supports.first().expect("row");
    assert_eq!(picked.card_id, Some(30149));
    assert!(picked.mlb);
    let cy = picked.target.1;
    assert!(matches!(
        PrepFlow::decide_with_state(SceneId::PrepDeck, &cfg.prep, &hit_ctx.prep, 0, &mut filter, &mut deck_state),
        uma_core::ActionIntent::Tap { y, ref reason, .. } if y == cy && reason == "select qualifying friend support"
    ));
}

#[test]
fn friend_picker_parses_mlb_duplicate_and_uses_visible_fallback() {
    use uma_brain::{CatalogCard, GameCatalog};
    use crate::scenarios::{LegacyFilterState, PrepDeckState, PrepFlow};
    let mut cat = GameCatalog::from_parts(vec![], vec![]);
    cat.set_support_cards_for_test(vec![
        CatalogCard { id: 30149, name: "与你定制的宝贵回忆".into(), nickname: String::new(), character_id: 1, character_name: Some("阿斯顿真弓".into()), card_type: Some(5), rarity: Some(3) },
        CatalogCard { id: 30179, name: "百花之愿铭记于心".into(), nickname: String::new(), character_id: 2, character_name: Some("里见光钻".into()), card_type: Some(5), rarity: Some(3) },
    ]);
    let (w, h) = (720, 1280);
    let frame = mk(w, h, &[([0.56, 0.84, 0.86, 0.90], [248, 248, 248, 255])]);
    let mut cfg = AppConfig::default();
    cfg.prep.borrow_card_id = Some(30149);
    cfg.prep.fallback_borrow_card_ids = vec![30179];
    cfg.prep.require_mlb_friend = true;
    cfg.prep.prefer_friend_only = true;
    cfg.prep.max_friend_picker_refreshes = 0;
    let mut p = proposal("r-fb");
    p.source = StateSource::Vision;
    let game = StateCommitter::new("vm2", StateSource::Vision).commit(p).unwrap();
    let dk_scr = screen(SceneId::PrepDeck);
    let mut filter = LegacyFilterState::default();
    let mut deck_state = PrepDeckState::default();

    // Page has primary card 30149 marked 已编成 (duplicate) + fallback 30179 with Lv.50.
    let ctrl = ObservedControls {
        prep_ocr_boxes: vec![
            b("选择好友协助卡", [0.35, 0.04, 0.65, 0.065], w, h),
            b("[与你定制的宝贵回忆]", [0.22, 0.22, 0.48, 0.24], w, h),
            b("阿斯顿真弓", [0.22, 0.24, 0.37, 0.26], w, h),
            b("Lv.50", [0.08, 0.265, 0.18, 0.28], w, h),
            b("编成中", [0.76, 0.22, 0.88, 0.245], w, h),
            b("[百花之愿铭记于心]", [0.22, 0.49, 0.48, 0.51], w, h),
            b("里见光钻", [0.22, 0.514, 0.34, 0.534], w, h),
            b("满破", [0.08, 0.538, 0.18, 0.553], w, h),
            b("关注", [0.78, 0.453, 0.85, 0.475], w, h),
            b("刷新列表", [0.60, 0.85, 0.82, 0.89], w, h),
        ],
        ..Default::default()
    };
    let mut ctx = ScenarioContext::new(&game, &dk_scr, &cfg, 0);
    bind(&mut ctx, &frame, &ctrl, Some(&cat));
    let fb_row = ctx.prep.observed_friend_supports.iter().find(|s| s.card_id == Some(30179)).expect("fallback parsed");
    assert!(fb_row.mlb && fb_row.is_friend && !fb_row.already_in_deck);
    assert!(ctx.prep.observed_friend_supports.iter().find(|s| s.card_id == Some(30149)).unwrap().already_in_deck);

    // A visible fallback takes priority over spending another refresh.
    for _ in 0..2 {
        assert!(matches!(PrepFlow::decide_with_state(SceneId::PrepDeck, &cfg.prep, &ctx.prep, 0, &mut filter, &mut deck_state), uma_core::ActionIntent::Wait { .. }));
    }
    let cy_fb = fb_row.target.1;
    assert!(matches!(PrepFlow::decide_with_state(SceneId::PrepDeck, &cfg.prep, &ctx.prep, 0, &mut filter, &mut deck_state), uma_core::ActionIntent::Tap { y, ref reason, .. } if y == cy_fb && reason == "select qualifying friend support"));
}

#[test]
fn the_double_price_is_set_when_its_box_is_read_and_ignored_when_the_event_is_over() {
    use uma_core::ActionIntent;
    let (w, h) = (720, 1280);
    let game = StateCommitter::new("t", StateSource::Vision).commit(proposal("p-dt")).unwrap();
    let scr = screen(SceneId::PrepConfirm);
    let row = b("活动加速（消耗2倍训练值）", [0.173, 0.740, 0.531, 0.758], w, h);
    let place = |colour| mk(w, h, &[([0.100, 0.730, 0.165, 0.770], colour)]);
    let (dark, empty, ticked) = (place([20, 20, 20, 255]), place([248, 248, 248, 255]), place([100, 220, 30, 255]));
    let act = |double, frame: &Frame, row: Option<OcrTextBox>| {
        let mut cfg = AppConfig::default();
        cfg.prep.double_tp_event = double;
        let controls = ObservedControls { continue_button: Some((500, 1180)), prep_ocr_boxes: row.into_iter().collect(), ..Default::default() };
        let mut ctx = ScenarioContext::new(&game, &scr, &cfg, 0);
        bind(&mut ctx, frame, &controls, None);
        match PrepFlow::decide(scr.scene, &cfg.prep, &ctx.prep, 0) {
            ActionIntent::Tap { reason, .. } => reason,
            ActionIntent::Wait { reason, .. } => reason,
            other => panic!("{other:?}"),
        }
    };
    for double in [false, true] {
        let weak = OcrTextBox { confidence: 0.30, ..row.clone() };
        // The row says that the event still runs. The start waits for a picture with its box.
        assert_eq!(act(double, &dark, Some(row.clone())), "await the double TP box");
        assert_eq!(act(double, &empty, Some(weak)), "await the double TP box");
        // No row, no event. The switch may stay on.
        for _ in 0..2 { assert_eq!(act(double, &empty, None), "confirm preparation"); }
        for (frame, on) in [(&empty, false), (&ticked, true)] {
            let expected = if on == double { "confirm preparation" } else { "set event TP multiplier" };
            assert_eq!(act(double, frame, Some(row.clone())), expected);
        }
    }
}
