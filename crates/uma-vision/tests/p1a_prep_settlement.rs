//! CN prep titles and read-only settlement panels on synthetic, CPU-only captures.
use uma_core::{Frame, PixelFormat, SceneId, StageRect, ViewportMapper};
use uma_vision::structural_screen::{
    classify_modal_ocr, classify_prep_header_ocr, has_protected_modal_text,
};
use uma_vision::universal_modal::REWARD_ADVANCE_TAG;
use uma_vision::{OcrTextBox, UniversalScreenHit as Hit};

fn panel(button: [u8; 4]) -> (Frame, ViewportMapper) {
    let mut pixels = [48, 48, 48, 255].repeat(180 * 320);
    for y in 270..300 {
        for x in 50..130 {
            let offset = 4 * (y * 180 + x);
            pixels[offset..offset + 4].copy_from_slice(&button);
        }
    }
    let frame = Frame {
        frame_id: 1,
        captured_at_ms: 1,
        width: 180,
        height: 320,
        format: PixelFormat::Rgba8,
        bytes: pixels.into(),
    };
    (frame, ViewportMapper::from_size(180, 320).unwrap())
}

fn label(text: &str, y: u32) -> OcrTextBox {
    OcrTextBox {
        text: text.into(),
        confidence: 0.99,
        rect_px: StageRect {
            x: 68,
            y: y - 5,
            width: 44,
            height: 10,
        },
    }
}

#[test]
fn all_prep_aliases_require_a_confident_top_band_title() {
    use SceneId::*;
    let (f, m) = panel([100, 220, 30, 255]);
    let classify = |boxes: &[OcrTextBox]| classify_prep_header_ocr(&f, &m, boxes);
    for (scene, title) in [
        (PrepScenario, "选择剧本"),
        (PrepScenario, "剧本选择"),
        (PrepTrainee, "选择养成优俊少女"),
        (PrepTrainee, "选择育成优俊少女"),
        (PrepTrainee, "养成优俊少女选择"),
        (PrepLegacy, "选择继承优俊少女"),
        (PrepLegacy, "继承优俊少女选择"),
        (PrepDeck, "协助卡编成"),
        (PrepDeck, "选择协助卡"),
        (PrepDeck, "选择好友协助卡"),
        (PrepDeck, "选择好友"),
        (PrepDeck, "协助卡选择"),
        (PrepDeck, "编制协助卡"),
        (PrepConfirm, "最终确认"),
        (PrepConfirm, "开始养成确认"),
    ] {
        assert_eq!(classify(&[label(title, 16)]), Some(scene), "{title}");
        assert_eq!(classify(&[label(title, 44)]), Some(scene), "{title} cn-banner");
        assert_eq!(classify(&[label(title, 64)]), None);
        assert_eq!(
            classify(&[OcrTextBox {
                confidence: 0.70,
                ..label(title, 16)
            }]),
            None
        );
    }
    assert_eq!(
        classify(&[label("选择剧本", 16), label("最终确认", 18)]),
        None
    );
    for (title, evidence) in [("选择继承", "契合度"), ("显示设置", "基础能力")] {
        assert_eq!(classify(&[label(title, 16)]), None);
        assert_eq!(
            classify(&[label(title, 16), label(evidence, 96)]),
            Some(PrepLegacy)
        );
    }
}

#[test]
fn read_only_settlements_advance_even_when_they_list_currency() {
    let (f, m) = panel([100, 220, 30, 255]);
    for title in [
        "获得报酬",
        "称号获取",
        "粉丝数获得",
        "解锁角色剧情",
        "剧情解锁",
        "养成等级",
        "育成完了",
        "评价",
    ] {
        let mut boxes = vec![label(title, 16), label("下一页", 285)];
        assert_eq!(
            classify_modal_ocr(&f, &m, &boxes),
            Some(Hit::SafeAdvance {
                tap: (90, 285),
                tag: 14
            }),
            "{title}"
        );
        boxes.extend([label("萝卜×10", 116), label("马尼×500", 140)]);
        assert!(!has_protected_modal_text(&boxes));
        assert_eq!(
            classify_modal_ocr(&f, &m, &boxes),
            Some(Hit::SafeAdvance {
                tap: (90, 285),
                tag: REWARD_ADVANCE_TAG
            }),
            "{title}"
        );
        for veto in ["消耗", "购 买", "支付", "取消", "是否", "放弃", "兑换"] {
            boxes.push(OcrTextBox {
                confidence: 0.60,
                ..label(veto, 246)
            });
            assert!(has_protected_modal_text(&boxes), "{title} {veto}");
            assert_eq!(classify_modal_ocr(&f, &m, &boxes), None, "{title} {veto}");
            boxes.pop();
        }
    }
}

#[test]
fn item_rows_or_conflicting_buttons_cannot_establish_a_receipt() {
    let (f, m) = panel([100, 220, 30, 255]);
    for cue in [
        label("评价分数", 16),
        label("获得报酬", 170),
        label("即将获得报酬", 16),
    ] {
        let boxes = [cue, label("马尼", 140), label("下一步", 285)];
        assert_eq!(classify_modal_ocr(&f, &m, &boxes), None);
    }
    let boxes = [
        label("获得报酬", 16),
        label("马尼", 140),
        label("下一步", 285),
        label("前往", 280),
    ];
    assert_eq!(classify_modal_ocr(&f, &m, &boxes), None);
}

#[test]
fn story_unlock_receipt_closes_only_without_a_debit_or_choice() {
    let (f, m) = panel([255; 4]);
    let mut boxes = vec![
        label("解锁角色剧情", 16),
        label("现可观看", 128),
        label("马尼", 150),
        label("关闭", 285),
    ];
    assert_eq!(
        classify_modal_ocr(&f, &m, &boxes),
        Some(Hit::SafeDismiss {
            tap: (90, 285),
            tag: 24
        })
    );
    for veto in ["消耗", "支付", "购买", "取消"] {
        boxes.push(label(veto, 245));
        assert_eq!(classify_modal_ocr(&f, &m, &boxes), None);
        boxes.pop();
    }
}

#[test]
fn concert_reveal_uses_only_a_lit_full_width_surface_and_defers_to_visible_controls() {
    use uma_vision::scene::startup_logo_tap;
    let f = Frame {
        frame_id: 1,
        captured_at_ms: 0,
        width: 320,
        height: 180,
        format: PixelFormat::Rgba8,
        bytes: [100, 220, 30, 255].repeat(320 * 180).into(),
    };
    let m = ViewportMapper::detect_from_rgba(320, 180, &f.bytes).unwrap();
    let concert = |boxes: &[OcrTextBox]| classify_modal_ocr(&f, &m, boxes);
    assert_eq!(
        concert(&[]),
        Some(Hit::SafeAdvance {
            tap: (160, 90),
            tag: 25
        })
    );
    assert_eq!(
        concert(&[label("跳过", 22)]),
        Some(Hit::SafeAdvance {
            tap: (90, 22),
            tag: 25
        })
    );
    for veto in ["消耗", "取消", "训练", "确定"] {
        assert_eq!(concert(&[label(veto, 90)]), None);
    }
    let deferred = ViewportMapper::from_size(320, 180).unwrap();
    assert_eq!(classify_modal_ocr(&f, &deferred, &[]), None);
    assert_eq!(startup_logo_tap(SceneId::StartupLogo, &m), None);
    let portrait = ViewportMapper::from_size(180, 320).unwrap();
    assert_eq!(
        startup_logo_tap(SceneId::StartupLogo, &portrait),
        Some((90, 160))
    );
    assert_eq!(startup_logo_tap(SceneId::Home, &portrait), None);
}
