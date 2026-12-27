//! Extended modal & prompt helpers (don't-show-again checkbox, concert skip, extra fallbacks).

use uma_core::{AnchorZone, Frame, StageRect, ViewportMapper};

use crate::color_probe::{HsvRange, hsv, samples};
use crate::region::Crop;
use crate::{AnchoredRegion, OcrTextBox, UniversalScreenHit, is_green_button, is_white_button};

const HSV_SAMPLES: f32 = 512.0;

fn rect_center(r: StageRect) -> (i32, i32) {
    (
        r.x.saturating_add(r.width / 2) as i32,
        r.y.saturating_add(r.height / 2) as i32,
    )
}

fn any_contains(boxes: &[OcrTextBox], min_conf: f32, needles: &[&str]) -> bool {
    boxes.iter().any(|b| {
        b.confident_text(min_conf)
            .is_some_and(|t| needles.iter().any(|n| t.contains(n)))
    })
}

/// Checks if a white unchecked checkbox sits directly left of a `"今后不再..."` label, returning its
/// center to tap first before confirming `"确定"`. Returns `None` when already checked or absent.
pub(crate) fn find_unchecked_dont_show_box(
    frame: &Frame,
    mapper: &ViewportMapper,
    boxes: &[OcrTextBox],
) -> Option<(i32, i32)> {
    const CHECK_GREEN: HsvRange = HsvRange {
        hue_deg: [65.0, 135.0],
        saturation: [0.40, 1.0],
        value: [0.55, 1.0],
    };
    const BOX_WHITE: HsvRange = HsvRange {
        hue_deg: [0.0, 360.0],
        saturation: [0.0, 0.18],
        value: [0.80, 1.0],
    };
    let modal_r = AnchoredRegion {
        corners: [0.10, 0.32, 0.90, 0.66],
        zone: AnchorZone::Scale,
    }
    .pixels(mapper)?;
    let lbl = boxes.iter().find(|b| {
        b.centered_in(modal_r)
            && b.confident_text(0.85)
                .is_some_and(|t| ["今后不再", "不再弹出", "不再显示", "以后不再提示"].iter().any(|k| t.contains(k)))
    })?;
    let sw = mapper.stage.width;
    let sh = mapper.stage.height;
    let cb_w = (sw * 42 / 1000).max(12);
    let cb_h = (sh * 24 / 1000).max(12);
    let gap = (sw * 8 / 1000).max(2);
    let x0 = lbl.rect_px.x.saturating_sub(cb_w + gap);
    let cy = lbl.rect_px.y.saturating_add(lbl.rect_px.height / 2);
    let y0 = cy.saturating_sub(cb_h / 2);
    if x0 < modal_r.x || y0 + cb_h > frame.height {
        return None;
    }
    let rect = StageRect {
        x: x0,
        y: y0,
        width: cb_w.min(lbl.rect_px.x.saturating_sub(x0)).max(1),
        height: cb_h,
    };
    let crop = Crop::new(frame, rect)?;
    let (mut green, mut white) = (0usize, 0usize);
    for rgb in samples(&crop) {
        let c = hsv(rgb);
        green += usize::from(CHECK_GREEN.contains(c));
        white += usize::from(BOX_WHITE.contains(c));
    }
    let green_cov = green as f32 / HSV_SAMPLES;
    let white_cov = white as f32 / HSV_SAMPLES;
    (white_cov >= 0.25 && green_cov < 0.08).then(|| rect_center(rect))
}

/// Detects Winning Live / concert skip modals and buttons (`"跳过演唱会"`, `"演出跳过"`, `"闪耀舞台"`).
pub(crate) fn detect_concert_skip_modal(
    frame: &Frame,
    mapper: &ViewportMapper,
    boxes: &[OcrTextBox],
) -> Option<UniversalScreenHit> {
    if any_contains(boxes, 0.80, &["放弃", "训练", "因子", "技能获取"]) {
        return None;
    }
    let has_concert_skip = any_contains(boxes, 0.85, &["跳过演唱会", "演出跳过", "跳过Live", "跳过LIVE"])
        || (any_contains(boxes, 0.85, &["演唱会", "闪耀舞台"])
            && any_contains(boxes, 0.85, &["跳过"]));
    let landscape = mapper.is_full_width_landscape();
    if !has_concert_skip && !landscape {
        return None;
    }
    if landscape && !any_contains(boxes, 0.80, &["跳过", "确定", "取消", "关闭", "返回", "OK"]) {
        return Some(UniversalScreenHit::SafeAdvance {
            tap: crate::concert::control(frame, mapper, boxes).unwrap_or_else(|| rect_center(mapper.stage)),
            tag: 25,
        });
    }
    let h = frame.height;
    let mut hits = boxes.iter().filter(|b| {
        (landscape || b.rect_px.y + b.rect_px.height / 2 >= h * 55 / 100)
            && (has_concert_skip || b.text.trim() == "跳过")
            && b.confident_text(0.88)
                .is_some_and(|t| matches!(t, "确定" | "跳过" | "跳过演唱会" | "OK"))
            && (is_green_button(frame, b.rect_px) || is_white_button(frame, b.rect_px))
    });
    let first = hits.next()?;
    hits.next()
        .is_none()
        .then(|| UniversalScreenHit::SafeAdvance {
            tap: rect_center(first.rect_px),
            tag: 25,
        })
}

/// Detects Crane Game (`抓娃娃` / `娃娃机`) mini-game screens via confident OCR cues.
pub(crate) fn detect_crane_game_ocr(
    frame: &Frame,
    mapper: &ViewportMapper,
    boxes: &[OcrTextBox],
) -> bool {
    if frame.width == 0
        || frame.height == 0
        || any_contains(
            boxes,
            0.80,
            &[
                "当前技能点数",
                "训练",
                "失败率",
                "赛事一览",
                "选择剧本",
                "选择好友协助卡",
                "重新获得因子",
                "确定因子",
                "技能进化",
            ],
        )
    {
        return false;
    }
    let _ = mapper;
    // 滑动屏幕移动镜头 is the client's own hint on this page and on no other.
    if any_contains(boxes, 0.85, &["抓娃娃", "娃娃机", "夹娃娃", "滑动屏幕移动镜头"]) {
        return true;
    }
    any_contains(boxes, 0.85, &["长按", "按住"])
        && any_contains(
            boxes,
            0.85,
            &["抓取", "移动", "玩偶", "布偶", "松开", "剩余", "机会"],
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use uma_core::PixelFormat;

    #[test]
    fn crane_game_ocr_detects_crane_markers_and_rejects_training() {
        let (w, h) = (720, 1280);
        let frame = Frame { frame_id: 1, width: w, height: h, format: PixelFormat::Rgba8, captured_at_ms: 0, bytes: Arc::from(vec![0u8; (w * h * 4) as usize]) };
        let mapper = ViewportMapper::from_size(w, h).unwrap();
        let crane_boxes = vec![OcrTextBox { text: "抓娃娃".into(), confidence: 0.96, rect_px: StageRect { x: 240, y: 40, width: 200, height: 40 } }];
        assert!(detect_crane_game_ocr(&frame, &mapper, &crane_boxes));
        let hold_boxes = vec![
            OcrTextBox { text: "长按按钮".into(), confidence: 0.94, rect_px: StageRect { x: 240, y: 900, width: 200, height: 40 } },
            OcrTextBox { text: "剩余3次".into(), confidence: 0.94, rect_px: StageRect { x: 240, y: 80, width: 160, height: 35 } },
        ];
        assert!(detect_crane_game_ocr(&frame, &mapper, &hold_boxes));
        let read = |text: &str| OcrTextBox { text: text.into(), confidence: 0.96, rect_px: StageRect { x: 232, y: 630, width: 196, height: 32 } };
        assert!(detect_crane_game_ocr(&frame, &mapper, &[read("滑动屏幕移动镜头")]));
        // The result page has its own button.
        for result in ["已获得娃娃", "未获得娃娃"] {
            assert!(!detect_crane_game_ocr(&frame, &mapper, &[read(result)]), "{result}");
        }
        let train_boxes = vec![
            OcrTextBox { text: "抓娃娃".into(), confidence: 0.96, rect_px: StageRect { x: 240, y: 40, width: 200, height: 40 } },
            OcrTextBox { text: "失败率".into(), confidence: 0.95, rect_px: StageRect { x: 100, y: 800, width: 100, height: 30 } },
        ];
        assert!(!detect_crane_game_ocr(&frame, &mapper, &train_boxes));
    }
}
