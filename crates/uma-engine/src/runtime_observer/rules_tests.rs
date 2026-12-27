use super::*;
use uma_core::{AnchorZone, PixelFormat};
use uma_vision::{AnchoredRegion, HsvRange};

#[test]
fn tile_preserves_observed_rewards_and_missing_risk() {
    let frame = Frame {
        frame_id: 1,
        width: 90,
        height: 160,
        captured_at_ms: 0,
        format: PixelFormat::Rgba8,
        bytes: [255, 0, 0, 255].repeat(90 * 160).into(),
    };
    let mapper = ViewportMapper::from_size(90, 160).unwrap();
    let red = HsvRange {
        hue_deg: [350.0, 10.0],
        saturation: [0.8, 1.0],
        value: [0.8, 1.0],
    };
    let green = HsvRange {
        hue_deg: [100.0, 140.0],
        ..red
    };
    let bonded = ColorMarker {
        region: AnchoredRegion {
            corners: [0.2, 0.2, 0.8, 0.8],
            zone: AnchorZone::Scale,
        },
        present: red,
        absent: green,
    };
    let badges = RuleTileBadges {
        low_bonds: vec![bonded],
        hints: vec![ColorMarker {
            present: green,
            absent: red,
            ..bonded
        }],
    };
    let mut projection = TrainingProjection {
        stat_gains: [Some(0), Some(4), Some(0), Some(10), Some(1)],
        skill_pt_gain: Some(12),
        rainbow_count: Some(2),
        ..Default::default()
    };
    let expected = reward(&projection, &badges, Some(14), &frame, &mapper).unwrap();
    assert_eq!(expected.gains, [0, 4, 0, 10, 1]);
    assert_eq!(
        (
            expected.low_bonds,
            expected.hints,
            expected.rainbows,
            expected.skill_points
        ),
        (1, 0, 2, 12)
    );
    assert_eq!(expected.failure_rate, Some(14));
    assert!(
        reward(&projection, &badges, None, &frame, &mapper)
            .unwrap()
            .failure_rate
            .is_none()
    );
    projection.stat_gains[0] = None;
    assert!(reward(&projection, &badges, Some(14), &frame, &mapper).is_none());
}

#[test]
fn observe_alarm_detects_paid_carrot_purchase_modal_and_clears_alarm_button() {
    let (w, h) = (720u32, 1280u32);
    let mut buf = vec![240u8; (w * h * 4) as usize];
    for y in (h * 62 / 100)..(h * 68 / 100) {
        for x in (w * 54 / 100)..(w * 90 / 100) {
            let idx = (y as usize * w as usize + x as usize) * 4;
            buf[idx..idx + 4].copy_from_slice(&[100, 220, 30, 255]);
        }
    }
    let frame = Frame { frame_id: 1, width: w, height: h, format: uma_core::PixelFormat::Rgba8, captured_at_ms: 0, bytes: buf.into() };
    let mapper = ViewportMapper::from_size(w, h).unwrap();
    let boxes = vec![
        uma_vision::OcrTextBox { text: "购买闹钟".into(), confidence: 0.98, rect_px: uma_core::StageRect { x: 240, y: 340, width: 240, height: 40 } },
        uma_vision::OcrTextBox { text: "消耗30胡萝卜".into(), confidence: 0.97, rect_px: uma_core::StageRect { x: 220, y: 520, width: 280, height: 35 } },
        uma_vision::OcrTextBox { text: "购买".into(), confidence: 0.99, rect_px: uma_core::StageRect { x: 460, y: 810, width: 120, height: 42 } },
    ];
    let mut controls = ObservedControls { alarm_button: Some((500, 820)), ..Default::default() };
    RuleControlLayout::default().observe_alarm(&mut controls, &frame, &mapper, &boxes, 0.9);
    assert!(controls.alarm_button.is_none());
    assert!(controls.alarm.purchase_prompt);
}

#[test]
fn race_prompts_and_conflicting_or_unapproved_prices_never_authorize_entry() {
    let frame = Frame {
        frame_id: 1, width: 90, height: 160, captured_at_ms: 0,
        format: PixelFormat::Rgba8, bytes: [255u8; 4].repeat(90 * 160).into(),
    };
    let mapper = ViewportMapper::from_size(90, 160).unwrap();
    let observe = |labels: &[&str]| {
        let boxes: Vec<_> = labels.iter().map(|label| OcrTextBox {
            text: (*label).into(), confidence: 0.98,
            rect_px: uma_core::StageRect { x: 20, y: 90, width: 45, height: 12 },
        }).collect();
        let mut controls = ObservedControls::default();
        RuleControlLayout::default().observe_race_entry(&mut controls, &frame, &mapper, &boxes, 0.9, None);
        controls.paid_race
    };
    for prompt in ["连续参赛", "赛事一览", "前往赛事", "要参加比赛吗？", "预测", "参赛费01", "消耗30宝石", "免费机会已用完"] {
        assert_eq!(observe(&[prompt]), None, "{prompt}");
    }
    assert_eq!(observe(&["免费参赛", "消耗30宝石"]), None);
    assert_eq!(observe(&["免费参赛"]), Some(false));
    assert_eq!(observe(&["参赛费：0"]), Some(false));
}

#[test]
fn registration_ignores_background_costs_and_stops_on_premium_currency_inside_the_dialog() {
    let frame = Frame { frame_id: 1, width: 360, height: 640, captured_at_ms: 0,
        format: PixelFormat::Rgba8, bytes: [255; 4].repeat(360 * 640).into() };
    let mapper = ViewportMapper::from_size(360, 640).unwrap();
    let doc: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../resources/vision_refs/control_layouts.json")).unwrap();
    let mut layout = RuleControlLayout::default();
    layout.race.confirmations = serde_json::from_value(doc["race_entry"]["race"]["confirmations"].clone()).unwrap();
    layout.race.confirmations.truncate(1);
    let label = |text: &str, y, confidence| OcrTextBox { text: text.into(), confidence,
        rect_px: uma_core::StageRect { x: 100, y, width: 100, height: 12 } };
    for (label_text, y, confidence, expected) in [
        ("消耗马尼", 50, 0.99, None),
        ("余额：30萝卜", 600, 0.99, None),
        ("消耗30宝石", 330, 0.60, None),
        ("消耗30宝石", 330, 0.99, Some(true)),
        ("消耗30萝卜", 330, 0.99, Some(true)),
    ] {
        let boxes = [label("参赛确认", 180, 0.99), label(label_text, y, confidence)];
        let mut controls = ObservedControls::default();
        layout.observe_race_entry(&mut controls, &frame, &mapper, &boxes, 0.9, None);
        assert!(controls.race.confirmation.is_some());
        assert_eq!(controls.paid_race, expected, "{label_text} at {y}, confidence {confidence}");
    }
}

#[test]
fn recognized_paddock_advances_but_free_registration_without_id_still_waits() {
    use crate::runtime_tests::{proposal, screen};
    use crate::vision_race::VisionRaceController;
    use crate::{ScenarioContext, ScenarioRouter, StateCommitter, Watchdog};
    use uma_core::{ActionIntent, AppConfig, ScenarioKind, StateSource};

    let mut pixels = [64, 64, 64, 255].repeat(180 * 320);
    for (xs, ys, rgba) in [
        (130..141, 164..178, [255; 4]), // active Late style
        (110..174, 179..199, [100, 220, 30, 255]),
        (8..82, 262..289, [255; 4]),
        (98..172, 262..289, [100, 220, 30, 255]),
    ] {
        for y in ys {
            for x in xs.clone() {
                let i = 4 * (y * 180 + x);
                pixels[i..i + 4].copy_from_slice(&rgba);
            }
        }
    }
    let frame = Frame {
        frame_id: 77, width: 180, height: 320, captured_at_ms: 0,
        format: PixelFormat::Rgba8, bytes: pixels.into(),
    };
    let mapper = ViewportMapper::from_size(frame.width, frame.height).unwrap();
    let label = |text: &str, x, y| OcrTextBox {
        text: text.into(), confidence: 0.99,
        rect_px: uma_core::StageRect { x, y, width: 40, height: 12 },
    };
    let mut state = proposal("paddock");
    state.scenario = ScenarioKind::Uaf;
    let game = StateCommitter::new("test", StateSource::Vision).commit(state).unwrap();
    let mut router = ScenarioRouter::new(Default::default(), Watchdog::new(5000, 20000, 60000, 0));
    let mut ctrl = VisionRaceController::default();
    let scr = screen(SceneId::RaceEntry);
    let cfg = AppConfig::default();
    let mut decide = |boxes: &[OcrTextBox]| {
        let mut controls = ObservedControls { continue_button: Some((135, 275)), ..Default::default() };
        RuleControlLayout::default().observe_race_entry(&mut controls, &frame, &mapper, boxes, 0.9, None);
        let mut ctx = ScenarioContext::new(&game, &scr, &cfg, 0);
        ctx.flow_input = controls.as_flow_input();
        assert_eq!(ctx.selected_race_id, None);
        ctrl.drive(&frame, &mapper, &mut router, &ctx, &controls, None, 0)
            .map_or_else(|| router.decide(&ctx).intent, |(intent, _)| intent)
    };
    let style = label("更改战术", 118, 182);
    let view = label("查看结果", 25, 269);
    let go = label("前往赛事", 115, 269);
    let free = label("免费参赛", 30, 100);
    assert!(matches!(decide(&[style.clone(), view, go.clone()]), ActionIntent::Tap { x: 45, y: 275, .. }));
    assert!(matches!(decide(&[style.clone(), go.clone(), free.clone()]), ActionIntent::Tap { x: 135, y: 275, .. }));
    assert!(matches!(decide(&[style.clone(), go.clone(), label("消耗30宝石", 30, 100)]), ActionIntent::Wait { .. }));
    assert!(matches!(decide(&[style, free.clone()]), ActionIntent::Wait { .. }));
    assert!(matches!(decide(&[go, free]), ActionIntent::Wait { reason, .. } if reason == "await verified race identity"));
}

#[test]
fn factor_modals_never_leak_into_generic_continue() {
    use uma_vision::{RerollCost, UniversalScreenHit as U};
    let (w, h) = (180, 320);
    let mut bytes = [255u8; 4].repeat(w * h);
    for y in 190..220 {
        for x in 100..168 {
            let i = 4 * (y * w + x);
            bytes[i..i + 4].copy_from_slice(&[100, 220, 30, 255]);
        }
    }
    let frame = Frame {
        frame_id: 1, width: w as u32, height: h as u32, captured_at_ms: 0,
        format: PixelFormat::Rgba8, bytes: bytes.into(),
    };
    let mapper = ViewportMapper::from_size(frame.width, frame.height).unwrap();
    let label = |text: &str, x, y| OcrTextBox {
        text: text.into(), confidence: 0.99, rect_px: uma_core::StageRect { x, y, width: 38, height: 12 },
    };
    let modal = |title| {
        let mut controls = ObservedControls { continue_button: Some((120, 202)), ..Default::default() };
        let boxes = [label(title, 65, 80), label("取消", 24, 200), label("确定", 112, 200)];
        RuleControlLayout::observe_universal_fallback(SceneId::FactorConfirm, &mut controls, &frame, &mapper, &boxes);
        assert_eq!(controls.as_flow_input().continue_button, None);
        controls.factor_modal
    };
    assert!(matches!(modal("是否重新获得因子"), Some(U::FactorConfirmReroll { cost: RerollCost::Unread, .. })));
    assert!(matches!(modal("是否确认选择因子"), Some(U::FactorConfirmAccept { .. })));
    assert!(matches!(modal("免费重新获得因子"), Some(U::FactorConfirmReroll { cost: RerollCost::Tp(0), .. })));
    assert!(matches!(modal("消耗30TP重新获得因子"), Some(U::FactorConfirmReroll { cost: RerollCost::Tp(30), .. })));
}
