use super::*;
use uma_core::{AnchorZone, PixelFormat, StageRect};
use uma_vision::{AnchoredRegion, UniversalScreenHit};

fn modal() -> (Frame, ViewportMapper) {
    let (w, h) = (180, 320);
    let mut bytes = [255u8; 4].repeat(w * h);
    for y in 190..220 {
        for x in 100..168 {
            let i = 4 * (y * w + x);
            bytes[i..i + 4].copy_from_slice(&[100, 220, 30, 255]);
        }
    }
    let frame = Frame {
        frame_id: 1,
        width: w as u32,
        height: h as u32,
        captured_at_ms: 0,
        format: PixelFormat::Rgba8,
        bytes: bytes.into(),
    };
    let mapper = ViewportMapper::from_size(frame.width, frame.height).unwrap();
    (frame, mapper)
}

fn label(text: &str, x: u32, y: u32) -> OcrTextBox {
    OcrTextBox { text: text.into(), confidence: 0.99, rect_px: StageRect { x, y, width: 38, height: 12 } }
}

#[test]
fn reroll_notice_cannot_supply_a_generic_race_advance_even_when_cancel_is_unreadable() {
    let (frame, mapper) = modal();
    let boxes = [
        label("重新获得因子", 65, 80),
        label("消耗30TP", 65, 110),
        label("今后不再提示", 65, 150),
        label("确定", 112, 200),
        label("取消", 24, 200),
    ];
    for shown in [&boxes[..], &boxes[..4]] {
        let mut controls = ObservedControls { continue_button: Some((120, 202)), ..Default::default() };
        RuleControlLayout::default().observe_race_result(&mut controls, &frame, &mapper, shown, 0.90);
        assert_eq!(controls.as_flow_input().continue_button, None);
        assert_eq!(
            matches!(controls.factor_modal, Some(UniversalScreenHit::FactorConfirmReroll { cost: uma_vision::RerollCost::Tp(30), .. })),
            shown.len() == boxes.len()
        );
    }
}

#[test]
fn alarm_free_quota_uses_its_region_and_a_purchase_prompt_stays_blocked() {
    let (frame, mapper) = modal();
    let layout = RuleControlLayout {
        alarm_remaining: Some(AnchoredRegion { zone: AnchorZone::Scale, corners: [0.3, 0.64, 0.7, 0.68] }),
        ..Default::default()
    };
    let observe = |boxes: &[OcrTextBox]| {
        let mut controls = ObservedControls::default();
        layout.observe_alarm(&mut controls, &frame, &mapper, boxes, 0.90);
        controls.alarm
    };
    assert!(!observe(&[label("免费机会剩余1次", 65, 8)]).free_daily_available);
    assert!(observe(&[label("免费机会剩余1次", 65, 118)]).free_daily_available);
    let mut boxes = [
        label("购买闹钟", 65, 80),
        label("售价30宝石", 65, 10),
        label("消耗宝石：30", 65, 110),
        label("购买", 112, 200),
    ];
    assert!(observe(&boxes).purchase_prompt);
    boxes[1].rect_px.y = 130;
    assert!(observe(&boxes).purchase_prompt);
    boxes[2].text = "奖励30宝石".into();
    assert!(observe(&boxes).purchase_prompt);
}

#[test]
fn tp_receipt_requires_success_text_outside_the_selection_or_confirm_modal() {
    use crate::runtime_parity::state::matching_receipt;
    use crate::runtime_tests::{proposal, screen};
    use crate::{ConsumableTx, StateCommitter, TxState};
    use uma_core::{ConsumableKind, StateSource};

    let (frame, mapper) = modal();
    let game = StateCommitter::new("unit", StateSource::Vision).commit(proposal("tp")).unwrap();
    let tx = ConsumableTx {
        tx_id: 1,
        kind: ConsumableKind::UseStaminaItem,
        action_key: "prep-tp-drink-1-tp30-38".into(),
        commit_seq: game.identity.commit_seq,
        state: TxState::Dispatched,
        receipt_note: None,
    };
    let receipt = |scene, boxes: &[OcrTextBox]| {
        let mut controls = ObservedControls::default();
        daily_bind::populate_daily(scene, true, None, None, &frame, &mapper, boxes, 0.90, &mut controls);
        let daily = controls.daily.as_ref().unwrap().as_borrowed();
        matching_receipt(&tx, Some(&daily), &controls.as_flow_input(), &controls, &game, &screen(scene))
    };
    for scene in [SceneId::SystemModal, SceneId::StaminaRecovery] {
        for success in ["训练值已回复", "TP恢复成功", "TP已恢复", "已恢复TP"] {
            assert_eq!(receipt(scene, &[label(success, 65, 110)]), None);
            assert_eq!(receipt(scene, &[label(success, 65, 110), label("回复30训练值", 65, 140)]),
                Some(format!("tp-{scene:?}-30")));
        }
        assert_eq!(receipt(scene, &[label("回复30训练值", 65, 110)]), None);
        assert_eq!(receipt(scene, &[label("回复90训练值", 65, 110)]), None);
        assert_eq!(receipt(scene, &[label("回复30训练值", 65, 110), label("回复90训练值", 65, 140)]), None);
        for action in ["使用", "取消"] {
            assert_eq!(receipt(scene, &[label("回复30训练值", 65, 110), label(action, 24, 200)]), None);
        }
    }
}

#[test]
fn unreadable_calibrated_receipt_count_never_becomes_ok() {
    let (frame, mapper) = modal();
    let region = |corners| AnchoredRegion { corners, zone: AnchorZone::Scale };
    let layout = daily_bind::DailySceneLayout {
        receipt_modal: Some(daily_bind::ReceiptModalSpec {
            indicator: ButtonSpec {
                region: region([0.50, 0.55, 0.95, 0.70]),
                background: uma_vision::HsvRange {
                    hue_deg: [65.0, 125.0],
                    saturation: [0.45, 1.0],
                    value: [0.65, 1.0],
                },
                min_coverage: 0.35,
                min_contrast: 0.2,
                expected_label: Some("购买成功".into()),
            },
            token_prefix: "shop".into(),
            value_region: Some(region([0.2, 0.3, 0.7, 0.4])),
        }),
        ..Default::default()
    };
    let receipt = |value| {
        let mut controls = ObservedControls::default();
        let boxes = [label("购买成功", 112, 200), label(value, 65, 110)];
        daily_bind::populate_daily(
            SceneId::LimitedShop,
            true,
            Some(&layout),
            None,
            &frame,
            &mapper,
            &boxes,
            0.90,
            &mut controls,
        );
        controls.daily.unwrap().receipt
    };
    assert_eq!(receipt("99").as_deref(), Some("shop-LimitedShop-99"));
    assert_eq!(receipt("模糊"), None);
}


#[test]
fn tp_result_routes_cn_summary_and_retains_incompatible_evidence() {
    let (frame, mapper) = modal();
    let scene = SceneId::SystemModal;
    let tx = crate::ConsumableTx {
        tx_id: 1, kind: uma_core::ConsumableKind::UseStaminaItem,
        action_key: "prep-tp-drink-1-tp30-38".into(),
        commit_seq: uma_core::CommitSeq(1), state: crate::TxState::Dispatched, receipt_note: None,
    };
    let bind = |boxes: &[OcrTextBox], pending: bool| {
        let mut controls = ObservedControls {
            continue_button: Some((125, 200)), dismiss_notice: Some((125, 200)), ..Default::default()
        };
        RuleControlLayout::observe_universal_fallback(scene, &mut controls, &frame, &mapper, boxes);
        daily_bind::populate_daily(scene, true, None, None, &frame, &mapper, boxes, 0.90, &mut controls);
        controls.retain_pending_tp(pending.then_some(&tx));
        assert_eq!(controls.continue_button, None);
        let daily = controls.daily.unwrap();
        assert_eq!(controls.dismiss_notice, daily.dismiss_modal);
        (controls.dismiss_notice, daily.receipt)
    };
    let mut cn = [
        label("回复训练值", 65, 80), label("使用1个能量饮料30", 65, 120),
        label("回复30训练值", 65, 144), label("20/100", 65, 162),
        label("50/100", 119, 162), label("关闭", 24, 200),
    ];
    assert!(matches!(uma_vision::structural_screen::classify_modal_ocr(&frame, &mapper, &cn),
        Some(UniversalScreenHit::SafeDismiss { tag: 23, tap: (43, 206) })));
    assert_eq!(bind(&cn, true), (Some((43, 206)), Some("tp-SystemModal-30".into())));
    cn[2].text = "回复90训练值".into();
    assert_eq!(bind(&cn, true).0, None);

    let ok = label("确定", 112, 200);
    let mut success = label("训练值已回复", 65, 80);
    success.confidence = 0.87;
    assert_eq!(bind(&[success.clone(), ok.clone()], false), (None, None));
    success.confidence = 0.90;
    assert_eq!(bind(&[success.clone(), ok.clone()], false), (Some((131, 206)), Some("tp-SystemModal-ok".into())));
    for text in ["回复90训练值", "回复?训练值", "回复９０训练值", "取消", "花费30宝石", "报价", "单价"] {
        let mut weak = label(text, 65, 144);
        weak.confidence = 0.87;
        assert_eq!(bind(&[success.clone(), weak, ok.clone()], false), (None, None), "{text}");
    }
    for text in ["消耗30宝石", "花费30萝卜", "支付30金币", "扣除30TP", "报价", "使用确认", "取消"] {
        assert_eq!(bind(&[label(text, 65, 80), label("回复30训练值", 65, 144), ok.clone()], false),
            (None, None), "{text}");
    }
}

#[test]
fn only_positive_career_identity_can_release_a_finished_shop() {
    use crate::runtime_tests::{proposal, screen};
    use crate::{ScenarioContext, ScenarioRouter, StateCommitter, Watchdog};
    use uma_core::{ActionIntent, AppConfig, StateSource};

    let (frame, mapper) = modal();
    let mut state = proposal("end");
    state.skill_pt = 0;
    let game = StateCommitter::new("test", StateSource::Vision).commit(state).unwrap();
    let mut router = ScenarioRouter::new(Default::default(), Watchdog::new(5000, 20000, 60000, 0));
    router.mark_skills_finished(&game.identity, game.turn);
    let scr = screen(SceneId::SkillPurchase);
    let cfg = AppConfig::default();
    for (title, detail, accept) in [
        ("技能获取确认", "合计?SP", false), ("?", "?", false),
        ("养成结束确认", "消耗?技能点", false), ("养成结束确认", "是否结束养成", true),
    ] {
        let mut controls = ObservedControls {
            continue_button: Some((131, 206)), dismiss_notice: Some((43, 206)), ..Default::default()
        };
        let boxes = [label(title, 65, 80), label(detail, 65, 144)];
        let hit = uma_vision::structural_screen::classify_career_screen_ocr(&frame, &mapper, &boxes);
        assert_eq!(hit == Some((SceneId::SkillPurchase, 0xF694)), accept);
        RuleControlLayout::observe_skill_purchase(None, &mut controls, &mut Default::default(),
            &frame, &mapper, &boxes, None);
        let mut ctx = ScenarioContext::new(&game, &scr, &cfg, 100);
        ctx.flow_input = controls.as_flow_input();
        crate::vision_skill_shop::bind_skill_evolution(&mut ctx, &controls, None);
        let mut shop = crate::vision_skill_shop::VisionSkillShopController::default();
        let action = shop.drive(&frame, &mapper, &game, &mut router, &ctx, &controls, None, 100);
        assert_eq!(action.is_none(), accept);
        if let Some((intent, _)) = action {
            assert!(matches!(intent, ActionIntent::Tap { x: 43, .. }));
        }
        let routed = router.decide(&ctx).intent;
        assert_eq!(matches!(routed, ActionIntent::Tap { x: 131, .. }), accept, "{title} {routed:?}");
    }
}

#[test]
fn protected_result_clears_prebound_actions_but_the_reward_button_survives() {
    let (frame, mapper) = modal();
    let layout = RuleControlLayout::default();
    let mut boxes = vec![label("宝石", 65, 110), label("下一步", 112, 200)];
    let observe = |boxes: &[OcrTextBox]| {
        let mut controls = ObservedControls {
            continue_button: Some((1, 2)), dismiss_notice: Some((3, 4)),
            alarm_button: Some((5, 6)), ..Default::default()
        };
        layout.observe_race_result(&mut controls, &frame, &mapper, boxes, 0.9);
        assert!(controls.dismiss_notice.is_none() && controls.alarm_button.is_none());
        controls.continue_button
    };
    assert_eq!(observe(&boxes), None);
    boxes.push(label("获得奖励", 65, 70));
    assert_eq!(observe(&boxes), Some((131, 206)));
    boxes.push(label("是否购买", 65, 140));
    assert_eq!(observe(&boxes), None);
}

#[test]
fn uncalibrated_purchase_can_only_cancel_a_unique_left_white_button_without_price() {
    let (frame, mapper) = modal();
    let mut boxes = vec![label("购买闹钟", 65, 80), label("取消", 24, 200), label("购买", 112, 200)];
    let read = |boxes: &[OcrTextBox]| {
        let mut controls = ObservedControls {
            alarm_button: Some((1, 2)), continue_button: Some((3, 4)), ..Default::default()
        };
        RuleControlLayout::observe_uncalibrated_scene(SceneId::AlarmPrompt, &mut controls, &frame, &mapper, boxes, 0.9);
        assert!(controls.alarm_button.is_none() && controls.continue_button.is_none());
        assert!(controls.alarm.purchase_prompt && controls.alarm.used_in_run.is_none());
        controls.alarm.cancel_button
    };
    assert_eq!(read(&boxes), Some((43, 206)));
    boxes.push(label("取消", 35, 220));
    assert_eq!(read(&boxes), None);
    boxes[1].rect_px.x = 112;
    assert_eq!(read(&boxes[..3]), None);
}

#[test]
fn confirm_modal_keeps_candidate_position_and_conflicts_inside_the_panel() {
    let (frame, mapper) = modal();
    let mut boxes = vec![label("选择因子", 65, 80), label("是否确认选择当前因子？", 65, 110),
        label("取消", 24, 200), label("确定", 112, 200), label("2/3", 65, 135), label("1/3", 65, 12)];
    let read = |boxes: &[OcrTextBox]| {
        let mut controls = ObservedControls::default();
        RuleControlLayout::observe_universal_fallback(SceneId::FactorConfirm, &mut controls, &frame, &mapper, boxes);
        assert!(controls.continue_button.is_none());
        controls.factor_screen.unwrap()
    };
    let cue = read(&boxes);
    assert_eq!((cue.carousel_index, cue.carousel_count), (Some(1), Some(3)));
    assert!(!cue.unreadable_row);
    boxes[5].rect_px.y = 150;
    assert!(read(&boxes).unreadable_row);
    assert!(read(&boxes[..4]).unreadable_row);
}

#[test]
fn takeover_hold_has_no_retry_control_even_with_a_prebound_button() {
    let (frame, mapper) = modal();
    let boxes = [label("账号已在其他设备登录", 65, 90)];
    for scene in [SceneId::ConnectionError, SceneId::SystemModal, SceneId::RaceResult] {
        let mut controls = ObservedControls { continue_button: Some((1, 2)), ..Default::default() };
        RuleControlLayout::observe_universal_fallback(scene, &mut controls, &frame, &mapper, &boxes);
        assert!(controls.as_flow_input().account_takeover_detected);
        assert!(controls.continue_button.is_none());
    }
}

#[test]
fn tp_summary_must_match_both_dispatched_item_and_quantity() {
    use crate::runtime_parity::state::matching_receipt;
    use crate::runtime_tests::{proposal, screen};

    let (frame, mapper) = modal();
    let scene = SceneId::SystemModal;
    let game = crate::StateCommitter::new("unit", uma_core::StateSource::Vision)
        .commit(proposal("tp")).unwrap();
    for (item, summary, recovery, matched) in [
        ("drink-1", "使用1个能量饮料30", "回复30训练值", true),
        ("drink-1", "使用2个能量饮料30", "回复30训练值", false),
        ("drink-1", "使用1个胡萝卜", "回复30训练值", false),
        ("carrot-10", "使用1个能量饮料30", "回复30训练值", false),
        ("carrot-10", "使用10个胡萝卜", "回复30训练值", true),
        ("carrot-10", "使用1个胡萝卜", "回复30训练值", false),
        ("carrot-10", "使用10个胡萝卜", "回复29训练值", false),
        ("carrot-10", "使用10个胡萝卜", "训练值已回复", false),
        ("carrot-10", "训练值已回复", "回复30训练值", false),
    ] {
        let tx = crate::ConsumableTx {
            tx_id: 1, kind: uma_core::ConsumableKind::UseStaminaItem,
            action_key: format!("prep-tp-{item}-tp30-12"), commit_seq: game.identity.commit_seq,
            state: crate::TxState::Dispatched, receipt_note: None,
        };
        let boxes = [label(summary, 65, 120), label(recovery, 65, 144), label("关闭", 24, 200)];
        let mut c = ObservedControls::default();
        RuleControlLayout::observe_universal_fallback(scene, &mut c, &frame, &mapper, &boxes);
        daily_bind::populate_daily(scene, true, None, None, &frame, &mapper, &boxes, 0.9, &mut c);
        c.retain_pending_tp(Some(&tx));
        let d = c.daily.as_ref().unwrap().as_borrowed();
        assert_eq!(c.dismiss_notice.is_some(), matched, "{item}: {summary}");
        assert_eq!(d.dismiss_modal, c.dismiss_notice);
        let receipt = matching_receipt(&tx, Some(&d), &c.as_flow_input(), &c, &game, &screen(scene));
        assert_eq!(receipt.is_some(), matched, "{item}: {summary}");
    }
}

#[test]
fn alarm_free_quota_excludes_stock_and_conflicting_debits() {
    let (frame, mapper) = modal();
    let layout = RuleControlLayout {
        alarm_remaining: Some(AnchoredRegion { zone: AnchorZone::Scale, corners: [0.3, 0.64, 0.7, 0.68] }),
        ..Default::default()
    };
    let read = |boxes: &[OcrTextBox]| {
        let mut c = ObservedControls::default();
        layout.observe_alarm(&mut c, &frame, &mapper, boxes, 0.9);
        c.alarm
    };
    let stock = label("还剩4次", 65, 204);
    let obs = read(&[label("免费机会", 18, 204), stock.clone()]);
    assert_eq!(obs.used_in_run, Some(1));
    assert!(!obs.free_daily_available);
    assert!(!read(&[label("免费机会", 18, 204), label("今日1次", 65, 204)]).free_daily_available);
    let offer = label("免费机会1次", 65, 112);
    assert!(read(&[offer.clone(), stock]).free_daily_available);
    assert!(!read(&[label("免费机会", 65, 112), label("还剩2次", 65, 152)]).free_daily_available);
    for conflict in ["0次", "今日0次", "今日０次", "已用完", "不足", "使用1个闹钟", "消耗闹钟"] {
        for y in [152, 204] {
            assert!(!read(&[offer.clone(), label(conflict, 65, y)]).free_daily_available, "{conflict}");
        }
    }
}

fn prebound_modal(frame: &Frame, mapper: &ViewportMapper, boxes: &[OcrTextBox]) -> ObservedControls {
    let mut c = ObservedControls { continue_button: Some((1, 2)), ..Default::default() };
    RuleControlLayout::observe_universal_fallback(SceneId::SystemModal, &mut c, frame, mapper, boxes);
    c
}

#[test]
fn calibrated_advance_respects_cancel_even_without_its_ocr_label() {
    let (mut frame, mapper) = modal();
    assert_eq!(prebound_modal(&frame, &mapper, &[]).continue_button, Some((1, 2)));
    for text in ["取消", "选择", "否"] {
        assert_eq!(prebound_modal(&frame, &mapper, &[label(text, 24, 200)]).continue_button, None);
    }
    // Dark outline of a white cancel pill on a light dialog.
    for y in [194, 217] {
        let start = (y * 180 + 16) * 4;
        Arc::make_mut(&mut frame.bytes)[start..start + 64 * 4].fill(55);
    }
    let boxes = [label("确定", 112, 200)];
    assert_eq!(prebound_modal(&frame, &mapper, &boxes).continue_button, None);
    let mut c = ObservedControls { continue_button: Some((131, 206)), ..Default::default() };
    RuleControlLayout::observe_universal_fallback(SceneId::SystemModal, &mut c, &frame, &mapper, &[]);
    assert_eq!(c.continue_button, None);
}

#[test]
fn validated_choices_require_no_independent_spend_or_destructive_cue() {
    let (frame, mapper) = modal();
    for (title, go) in [("合宿是否休息", "确定"), ("跳过确认", "确定"), ("粉丝数未达到目标赛事要求", "前往赛事"), ("目标粉丝数不足", "前往赛事")] {
        let mut boxes = vec![label(title, 65, 80), label("取消", 24, 200), label(go, 112, 200)];
        let read = |boxes: &[OcrTextBox]| prebound_modal(&frame, &mapper, boxes).continue_button;
        assert_eq!(read(&boxes), Some((131, 206)));
        for cue in ["放弃", "宝石", "扣除", "消耗训练值"] {
            boxes.push(label(cue, 65, 134));
            assert_eq!(read(&boxes), None, "{title}: {cue}");
            boxes.pop();
        }
    }
}

#[test]
fn career_menu_only_exposes_verified_white_close() {
    let (frame, mapper) = modal();
    let boxes = [label("菜单", 65, 80), label("放弃养成", 65, 112), label("编成信息", 65, 130),
        label("保存并退出", 112, 200), label("关闭", 24, 200)];
    let c = prebound_modal(&frame, &mapper, &boxes);
    assert_eq!(c.continue_button, None);
    assert_eq!(c.dismiss_notice, Some((43, 206)));
    assert_eq!(prebound_modal(&frame, &mapper, &boxes[1..]).dismiss_notice, None);
}

#[test]
fn the_page_of_the_kept_trainee_is_closed() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../resources/vision_refs");
    let observer = DefaultFrameObserver::load_layouts_from_dir(&dir).unwrap();
    let (frame, mapper) = modal();
    let boxes = [label("养成信息", 30, 6), label("因子", 30, 22), label("速度", 45, 46), label("关闭", 65, 280)];
    let mut c = ObservedControls::default();
    let scene = SceneId::SystemModal;
    observer.layouts[&scene].rules.observe_modal(scene, &mut c, &frame, &mapper, &boxes);
    assert_eq!(c.dismiss_notice, Some((84, 286)));
    assert_eq!(c.continue_button, None);
}

#[test]
fn race_standings_next_survives_denied_retry_but_still_yields_to_cancel_modal() {
    let (mut frame, mapper) = modal();
    let paint = |frame: &mut Frame, xs: std::ops::Range<usize>, rgba: [u8; 4]| {
        let px = Arc::make_mut(&mut frame.bytes);
        for y in 284..304 {
            for x in xs.clone() { px[(180 * y + x) * 4..(180 * y + x) * 4 + 4].copy_from_slice(&rgba); }
        }
    };
    paint(&mut frame, 18..86, [245, 245, 245, 255]);
    paint(&mut frame, 102..166, [95, 215, 35, 255]);
    let (retry, next) = (label("重新挑战", 30, 290), label("下一页", 120, 290));
    let mut c = ObservedControls { continue_button: Some((134, 294)), ..Default::default() };
    RuleControlLayout::default().observe_race_result(&mut c, &frame, &mapper, &[retry.clone(), next.clone()], 0.9);
    assert!(c.alarm_button.is_some() && c.continue_button == Some((134, 294)));
    let mut cfg = uma_core::AppConfig::default();
    cfg.races.max_alarms_per_run = 0;
    let game = crate::StateCommitter::new("unit", uma_core::StateSource::Vision)
        .commit(crate::runtime_tests::proposal("standings")).unwrap();
    let mut router = crate::ScenarioRouter::new(Default::default(), crate::Watchdog::new(50, 100, 200, 0));
    let scr = crate::runtime_tests::screen(SceneId::RaceResult);
    let mut ctx = crate::ScenarioContext::new(&game, &scr, &cfg, 0);
    ctx.alarm_button = c.alarm_button;
    ctx.flow_input.continue_button = c.continue_button;
    ctx.vision_alarms_used = Some(0);
    assert!(matches!(router.decide(&ctx).intent, uma_core::ActionIntent::Tap { x: 134, y: 294, .. }));
    let mut with_cancel = ObservedControls { continue_button: Some((134, 294)), ..Default::default() };
    RuleControlLayout::default().observe_race_result(&mut with_cancel, &frame, &mapper, &[retry.clone(), next.clone(), label("取消", 24, 200)], 0.9);
    assert_eq!(with_cancel.continue_button, None);
    // Disabled grey Retry keeps alarm_button hidden while preserving standings Next,
    // even when Tazuna's top-10% coaching banner mentions "选择" or "技能不足".
    paint(&mut frame, 18..86, [135, 135, 135, 255]);
    let mut disabled = ObservedControls { continue_button: Some((134, 294)), ..Default::default() };
    let tip1 = label("技能不足", 30, 6);
    let tip2 = label("选择场地适应性更高的比赛吧。", 30, 14);
    RuleControlLayout::default().observe_race_result(&mut disabled, &frame, &mapper, &[tip1, tip2, retry, next], 0.9);
    assert_eq!((disabled.alarm_button, disabled.continue_button), (None, Some((134, 294))));
}
