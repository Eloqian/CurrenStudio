use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use uma_brain::{CatalogSkill, GameCatalog};
use uma_core::{
    AnchorZone, AppConfig, ConsumableKind, PixelFormat, ScenarioKind, SceneId,
    StageRect, StateSource, ViewportMapper,
};
use uma_vision::{
    AnchoredRegion, ButtonSpec, HsvRange,
    ObservedSkillEvolution, OcrTextBox, ScreenSnapshot,
};

use super::daily_bind::{
    DailyChoiceKindSpec, DailyChoiceSpec, DailySceneLayout, DailyTaskEntrySpec, ReceiptModalSpec,
    ShopRowSpec, parse_count_u32,
};
use super::standalone_bind::{

    parse_fan_count, parse_member_fans_row,
};
use super::{DefaultFrameObserver, ObservedControls, SceneControlLayout};
use crate::daily_flow::DailyTaskKind;
use crate::runtime_parity::state::matching_receipt;
use crate::vision_prep_legacy::parse_prefixed_count;
use crate::{ConsumableTx, EngineService, StateCommitter, StateProposal, TxState};

const GREEN: HsvRange = HsvRange { hue_deg: [80.0, 140.0], saturation: [0.5, 1.0], value: [0.5, 1.0] };
const GOLD: HsvRange = HsvRange { hue_deg: [35.0, 65.0], saturation: [0.5, 1.0], value: [0.5, 1.0] };
const BLUE: HsvRange = HsvRange { hue_deg: [200.0, 260.0], saturation: [0.5, 1.0], value: [0.5, 1.0] };

fn reg(corners: [f64; 4]) -> AnchoredRegion {
    AnchoredRegion { corners, zone: AnchorZone::Scale }
}

fn paint(buf: &mut [u8], w: u32, h: u32, n: [f64; 4], rgba: [u8; 4]) {
    let (x0, y0) = ((n[0] * f64::from(w)) as u32, (n[1] * f64::from(h)) as u32);
    let (x1, y1) = ((n[2] * f64::from(w)) as u32, (n[3] * f64::from(h)) as u32);
    for y in y0..y1.min(h) {
        for x in x0..x1.min(w) {
            buf[(y * w + x) as usize * 4..][..4].copy_from_slice(&rgba);
        }
    }
}

fn paint_btn(buf: &mut [u8], w: u32, h: u32, n: [f64; 4], bg: [u8; 4]) {
    paint(buf, w, h, n, bg);
    // Add dark center stripe so min_contrast >= 0.25 passes.
    let mid_y = (n[1] + n[3]) * 0.5;
    paint(buf, w, h, [n[0] + 0.01, mid_y - 0.005, n[2] - 0.01, mid_y + 0.005], [10, 10, 10, 255]);
}

fn btn(n: [f64; 4], bg: HsvRange, label: Option<&str>) -> ButtonSpec {
    ButtonSpec {
        region: reg(n),
        background: bg,
        min_coverage: 0.35,
        min_contrast: 0.2,
        expected_label: label.map(str::to_owned),
    }
}

fn mk_frame(w: u32, h: u32, buf: Vec<u8>) -> (uma_core::Frame, ViewportMapper) {
    (
        uma_core::Frame { frame_id: 1, width: w, height: h, format: PixelFormat::Rgba8, captured_at_ms: 0, bytes: Arc::from(buf) },
        ViewportMapper::from_size(w, h).unwrap(),
    )
}

fn ocr(text: &str, n: [f64; 4], w: u32, h: u32) -> OcrTextBox {
    let (x0, y0) = ((n[0] * f64::from(w)) as u32, (n[1] * f64::from(h)) as u32);
    let (x1, y1) = ((n[2] * f64::from(w)) as u32, (n[3] * f64::from(h)) as u32);
    OcrTextBox { text: text.into(), confidence: 0.99, rect_px: StageRect { x: x0, y: y0, width: x1.saturating_sub(x0).max(1), height: y1.saturating_sub(y0).max(1) } }
}

#[test]
fn daily_bind_populates_fields_drops_unreadable_shop_price_and_blocks_ambiguous_gacha() {
    let (w, h) = (360, 640);
    let mut buf = vec![40u8; (w * h * 4) as usize];
    paint_btn(&mut buf, w, h, [0.10, 0.20, 0.30, 0.26], [30, 210, 40, 255]); // home
    paint_btn(&mut buf, w, h, [0.40, 0.20, 0.60, 0.26], [30, 210, 40, 255]); // entry A
    paint_btn(&mut buf, w, h, [0.70, 0.20, 0.90, 0.26], [30, 210, 40, 255]); // entry B
    paint_btn(&mut buf, w, h, [0.60, 0.50, 0.85, 0.56], [30, 210, 40, 255]); // buy row 1
    paint_btn(&mut buf, w, h, [0.60, 0.60, 0.85, 0.66], [30, 210, 40, 255]); // buy row 2
    paint_btn(&mut buf, w, h, [0.30, 0.80, 0.70, 0.86], [30, 210, 40, 255]); // receipt modal
    // Scrollbar at top (not at bottom): light track [205,205,205], darker thumb [120,120,140] in top third.
    paint(&mut buf, w, h, [0.94, 0.40, 0.97, 0.80], [205, 205, 205, 255]);
    paint(&mut buf, w, h, [0.94, 0.41, 0.97, 0.52], [120, 120, 140, 255]);
    let (frame, mapper) = mk_frame(w, h, buf);
    let boxes = vec![
        ocr("剩余 2/3", [0.05, 0.05, 0.30, 0.10], w, h),
        ocr("4/5", [0.35, 0.05, 0.50, 0.10], w, h),
        ocr("闹钟", [0.10, 0.50, 0.40, 0.56], w, h),
        ocr("15,000", [0.42, 0.50, 0.58, 0.56], w, h),
        ocr("已售罄 护符", [0.10, 0.60, 0.40, 0.66], w, h),
        ocr("模糊价格", [0.42, 0.60, 0.58, 0.66], w, h),
        ocr("购买成功", [0.32, 0.81, 0.68, 0.85], w, h),
        ocr("99", [0.72, 0.81, 0.85, 0.85], w, h),
    ];
    let layout = DailySceneLayout {
        tickets_region: Some(reg([0.04, 0.04, 0.32, 0.12])),
        rp_region: Some(reg([0.34, 0.04, 0.52, 0.12])),
        task_entries: vec![
            DailyTaskEntrySpec { task: DailyTaskKind::DailyRaces, button: btn([0.40, 0.20, 0.60, 0.26], GREEN, None) },
            DailyTaskEntrySpec { task: DailyTaskKind::LimitedShop, button: btn([0.70, 0.20, 0.90, 0.26], GREEN, None) },
        ],
        home_button: Some(btn([0.10, 0.20, 0.30, 0.26], GREEN, None)),
        shop_rows: vec![
            ShopRowSpec {
                name_region: reg([0.08, 0.49, 0.41, 0.57]),
                price_region: reg([0.41, 0.49, 0.59, 0.57]),
                buy_button: btn([0.60, 0.50, 0.85, 0.56], GREEN, None),
                sold_out_marker: None,
                sold_out_button: None,
            },
            ShopRowSpec {
                name_region: reg([0.08, 0.59, 0.41, 0.67]),
                price_region: reg([0.41, 0.59, 0.59, 0.67]),
                buy_button: btn([0.60, 0.60, 0.85, 0.66], GREEN, None),
                sold_out_marker: None,
                sold_out_button: None,
            },
        ],
        receipt_modal: Some(ReceiptModalSpec {
            indicator: btn([0.30, 0.80, 0.70, 0.86], GREEN, Some("购买成功")),
            token_prefix: "shop".into(),
            value_region: Some(reg([0.70, 0.80, 0.88, 0.86])),
        }),
        scroll_viewport: Some(reg([0.08, 0.40, 0.90, 0.80])),
        scrollbar: Some(reg([0.94, 0.40, 0.97, 0.80])),
        ..Default::default()
    };
    let mut controls = ObservedControls::default();
    super::daily_bind::populate_daily(
        SceneId::LimitedShop, true, Some(&layout), Some(DailyTaskKind::LimitedShop),
        &frame, &mapper, &boxes, 0.9, &mut controls,
    );
    let d = controls.daily.as_ref().unwrap();
    assert_eq!(d.tickets_remaining, Some(2));
    assert_eq!(d.rp_remaining, Some(4));
    assert_eq!(d.task_entry.map(|(k, _)| k), Some(DailyTaskKind::LimitedShop));
    assert!(d.home_button.is_some());
    assert_eq!(d.shop_offers.len(), 1, "unreadable price row must be dropped, not zero-filled");
    assert_eq!((d.shop_offers[0].item_name.as_str(), d.shop_offers[0].price, d.shop_offers[0].purchased), ("闹钟", 15_000, false));
    assert_eq!(d.receipt.as_deref(), Some("shop-LimitedShop-99"));
    assert!(controls.next_daily_page.is_some());
    assert_eq!(parse_count_u32("无数字"), None);
    assert_eq!(parse_count_u32("剩余3/5"), Some(3));
    assert_eq!(parse_count_u32("RP 3/5"), Some(3));
    assert_eq!(parse_count_u32("可报名次数0/3"), Some(0));

    // Selection page on GachaMain with neither free nor paid indicator visible fails closed:
    // primary_action stays None and daily_choices is Some(vec![]).
    let gacha_layout = DailySceneLayout {
        is_selection_page: true,
        free_draw_indicator: Some(btn([0.10, 0.10, 0.20, 0.14], BLUE, None)),
        paid_retry_indicator: Some(btn([0.80, 0.10, 0.90, 0.14], GOLD, None)),
        primary_action: Some(btn([0.10, 0.20, 0.30, 0.26], GREEN, None)),
        choices: vec![DailyChoiceSpec {
            choice: DailyChoiceKindSpec::FreeDraw,
            button: btn([0.10, 0.20, 0.30, 0.26], GREEN, None),
        }],
        ..Default::default()
    };
    let mut gacha_ctrl = ObservedControls::default();
    super::daily_bind::populate_daily(SceneId::GachaMain, true, Some(&gacha_layout), None, &frame, &mapper, &[], 0.9, &mut gacha_ctrl);
    assert_eq!(gacha_ctrl.daily.as_ref().unwrap().primary_action, None);
    assert_eq!(gacha_ctrl.daily_choices, Some(vec![]));
    // Simultaneous paid+free indicators AND OCR paid+free both suppress primary_action, FreeDraw, and standalone.free_draw.
    let mut bbuf = vec![40u8; (w * h * 4) as usize];
    paint_btn(&mut bbuf, w, h, [0.10, 0.10, 0.20, 0.14], [30, 90, 230, 255]);
    paint_btn(&mut bbuf, w, h, [0.80, 0.10, 0.90, 0.14], [240, 200, 30, 255]);
    paint_btn(&mut bbuf, w, h, [0.10, 0.20, 0.30, 0.26], [30, 210, 40, 255]);
    let (bf, bm) = mk_frame(w, h, bbuf);
    let mut both_c = ObservedControls::default();
    let both_amb = super::daily_bind::populate_daily(SceneId::GachaMain, true, Some(&gacha_layout), None, &bf, &bm, &[], 0.9, &mut both_c);
    assert!(both_amb);
    assert_eq!((both_c.daily.as_ref().unwrap().primary_action, &both_c.daily_choices ), (None, &Some(vec![])));
    let mut ocr_c = ObservedControls::default();
    let mix = vec![ocr("胡萝卜", [0.1, 0.4, 0.3, 0.45], w, h), ocr("免费", [0.5, 0.4, 0.7, 0.45], w, h)];
    let ocr_amb = super::daily_bind::populate_daily(SceneId::GachaMain, true, None, None, &bf, &bm, &mix, 0.9, &mut ocr_c);
    assert!(ocr_amb);
    assert_eq!(ocr_c.daily.as_ref().unwrap().primary_action, None);
}

#[test]
fn uncalibrated_rp_labels_do_not_publish_spend_controls() {
    let (w, h) = (360, 640);
    let mut buf = vec![40u8; (w * h * 4) as usize];
    paint(&mut buf, w, h, [0.64, 0.36, 0.88, 0.44], [248, 248, 248, 255]);
    paint(&mut buf, w, h, [0.64, 0.56, 0.88, 0.64], [100, 220, 30, 255]);
    let (frame, mapper) = mk_frame(w, h, buf);
    let boxes = vec![
        ocr("回复竞赛值", [0.30, 0.15, 0.70, 0.20], w, h),
        ocr("胡萝卜", [0.15, 0.38, 0.40, 0.42], w, h),
        ocr("使用", [0.70, 0.38, 0.82, 0.42], w, h),
        ocr("竞赛值饮料", [0.15, 0.58, 0.45, 0.62], w, h),
        ocr("使用", [0.70, 0.58, 0.82, 0.62], w, h),
    ];
    let mut controls = ObservedControls::default();
    super::daily_bind::populate_daily(SceneId::StaminaRecovery, true, None, None, &frame, &mapper, &boxes, 0.9, &mut controls);
    assert!(controls.daily_choices.as_ref().is_none_or(|choices| choices.iter().all(|(cue, _)|
        !matches!(cue, crate::daily_flow::DailyChoice::Arena(crate::ArenaEvidence::Select { .. } | crate::ArenaEvidence::Confirm { .. })))));
}

#[test]
fn club_member_parser_requires_observed_name_and_fans() {
    assert_eq!(parse_fan_count("1,234,567人"), Some(1_234_567));
    assert_eq!(parse_fan_count("12.5万"), Some(125_000));
    assert_eq!(parse_fan_count("12万粉丝"), Some(120_000));
    assert_eq!(parse_fan_count("abc"), None);
    assert_eq!(parse_member_fans_row("玩家1 500"), Some(("玩家1".into(), 500)));
    assert_eq!(parse_member_fans_row("Alice 1,234,567人"), Some(("Alice".into(), 1_234_567)));
    assert_eq!(parse_member_fans_row("无空格名12.5万"), Some(("无空格名".into(), 125_000)));
    assert_eq!(parse_member_fans_row("Bob 3 万"), Some(("Bob".into(), 30_000)));
    assert_eq!(parse_member_fans_row("12345"), None);
}

#[test]
fn skill_acquired_close_split_and_evolve_complete_receipts_hold() {
    let refs_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../resources/vision_refs");
    let loaded = DefaultFrameObserver::load_layouts_from_dir(&refs_dir).expect("load control_layouts");
    assert!(loaded.trainee_index.is_some(), "trainee_signatures.json should load when present");
    let sp = loaded.layouts.get(&SceneId::SkillPurchase).expect("skill_purchase layout");
    assert_eq!(sp.skill_acquired_close.as_ref().and_then(|b| b.expected_label.as_deref()), Some("关闭"));
    assert!(sp.dismiss_variants.iter().all(|b| b.expected_label.as_deref() != Some("关闭")));

    let mut comm = StateCommitter::new("vm2", StateSource::Vision);
    let g = comm.commit(StateProposal {
        run_id: "r1".into(), source: StateSource::Vision, source_epoch: comm.current_epoch(),
        scenario: ScenarioKind::Uaf, scene: SceneId::SkillPurchase, turn: 67, max_turn: 67, input_rev: 1,
        vital: 50, mood: 3, skill_pt: 500, five_status: [1000; 5], has_illness: false,
        conversion_phase: "SkillPurchase|obs=3ff".into(), conversion_ready: true,
        validity: Some(crate::VisionObservationValidity::ALL),
    }).unwrap();
    let vis = |scene| ScreenSnapshot { frame_id: 2, scene, confidence: 1.0, stable: true };
    let buy_tx = ConsumableTx { tx_id: 1, kind: ConsumableKind::PurchaseSkill, action_key: "vision-skill-buy-r1-67-r0-batch201902:180-sp500".into(), commit_seq: g.identity.commit_seq, state: TxState::Dispatched, receipt_note: None };
    let cancel_only = ObservedControls { dismiss_notice: Some((100, 200)), ..Default::default() };
    assert_eq!(matching_receipt(&buy_tx, None, &cancel_only.as_flow_input(), &cancel_only, &g, &vis(SceneId::SkillPurchase)), None);
    let acquired = ObservedControls { skill_acquired_close: Some((100, 200)), ..Default::default() };
    assert!(matching_receipt(&buy_tx, None, &acquired.as_flow_input(), &acquired, &g, &vis(SceneId::SkillPurchase)).is_none());

    // evolve-{id} requires explicit is_complete_modal + matching evolved_skill_ids on SkillEvolution.
    let evo_tx = ConsumableTx { tx_id: 2, kind: ConsumableKind::PurchaseSkill, action_key: "evolve-200021".into(), commit_seq: g.identity.commit_seq, state: TxState::Dispatched, receipt_note: None };
    let complete_ok = ObservedControls {
        skill_evolution: Some(ObservedSkillEvolution { is_complete_modal: true, modal_skill_labels: vec!["进化技能B".into()], confirm_tap: Some((200, 400)), ..Default::default() }),
        evolved_skill_ids: vec![200021],
        ..Default::default()
    };
    let complete_wrong = ObservedControls { evolved_skill_ids: vec![200011], ..complete_ok.clone() };
    let complete_empty = ObservedControls { evolved_skill_ids: vec![], ..complete_ok.clone() };
    assert_eq!(matching_receipt(&evo_tx, None, &complete_wrong.as_flow_input(), &complete_wrong, &g, &vis(SceneId::SkillEvolution)), None);
    assert_eq!(matching_receipt(&evo_tx, None, &complete_empty.as_flow_input(), &complete_empty, &g, &vis(SceneId::SkillEvolution)), None);
    assert_eq!(matching_receipt(&evo_tx, None, &complete_ok.as_flow_input(), &complete_ok, &g, &vis(SceneId::FactorResult)), None);
    assert_eq!(matching_receipt(&evo_tx, None, &complete_ok.as_flow_input(), &complete_ok, &g, &vis(SceneId::SkillEvolution)).as_deref(), Some("evolve-settled-200021"));

    // Verify calibrated SkillEvolution/StoryReader dispatch arm isn't dropped.
    let svc = EngineService::new(AppConfig::default());
    svc.attach_catalog(Arc::new(GameCatalog::from_parts(vec![], vec![
        CatalogSkill { id: 200021, name: "进化技能B".into(), group_id: 20002, rarity: 4, rate: 1, grade: 500, cost: 0, display_order: 1, category: 0 },
    ])));
    let mut layouts = HashMap::new();
    layouts.insert(SceneId::SkillEvolution, SceneControlLayout::default());
    let obs = DefaultFrameObserver { layouts, ..Default::default() }.attach(&svc);
    let (frame, mapper) = mk_frame(360, 640, vec![40u8; 360 * 640 * 4]);
    let out = obs(&frame, &mapper, true, SceneId::SkillEvolution);
    assert_eq!(out.daily.as_ref().map(|d| d.scene), Some(SceneId::SkillEvolution));
    let mut evo_c = ObservedControls::default();
    let mut ebuf = vec![40u8; 360 * 640 * 4];
    paint(&mut ebuf, 360, 640, [0.54, 0.68, 0.92, 0.75], [100, 220, 30, 255]);
    let (ef, em) = mk_frame(360, 640, ebuf);
    let ebox = vec![ocr("技能进化", [0.32, 0.25, 0.68, 0.30], 360, 640), ocr("进化", [0.66, 0.70, 0.80, 0.73], 360, 640)];
    super::RuleControlLayout::observe_uncalibrated_scene(SceneId::SkillEvolution, &mut evo_c, &ef, &em, &ebox, 0.9);
    assert!(evo_c.skill_evolution.as_ref().is_some_and(|e| e.is_confirm_modal && e.confirm_tap.is_some()));
    assert_eq!(evo_c.continue_button, None, "confirm modal must never leak confirm_tap into continue_button");
}

#[test]
fn a_prefixed_count_is_read_whole_or_not_at_all() {
    assert_eq!(parse_prefixed_count("白因子14 蓝9", &["白因子"]), Some(14));
    assert_eq!(parse_prefixed_count("白因子999", &["白因子"]), None);
    assert_eq!(parse_prefixed_count("蓝因子 未知 白14", &["蓝因子"]), None);
}
