//! Use the configured control exclusively when a calibrated region is available.
use super::rect_center_i32;
use crate::{AnchoredRegion, ButtonSpec, OcrTextBox, is_green_button, is_white_button, probe_button};
use uma_core::{AnchorZone, Frame, ViewportMapper};

pub(super) fn probe(
    frame: &Frame,
    mapper: &ViewportMapper,
    spec: Option<&ButtonSpec>,
    boxes: &[OcrTextBox],
) -> Option<(i32, i32)> {
    if let Some(spec) = spec {
        let hit = probe_button(frame, mapper, spec, boxes, 0.90)?;
        return Some((hit.tap_center.0 as i32, hit.tap_center.1 as i32));
    }
    let region =
        AnchoredRegion { corners: [0.68, 0.05, 0.99, 0.32], zone: AnchorZone::Top }.pixels(mapper)?;
    let hits: Vec<_> = boxes
        .iter()
        .filter(|b| {
            b.centered_in(region)
                && b.confident_text(0.85).is_some_and(|label| {
                    matches!(label, "详情" | "能力" | "能力详情" | "培育信息" | "养成信息")
                })
                && (is_white_button(frame, b.rect_px) || is_green_button(frame, b.rect_px))
        })
        .collect();
    match hits.as_slice() {
        [only] => Some(rect_center_i32(only.rect_px)),
        [a, b] => stacked_ability_detail(a, b),
        _ => None,
    }
}

/// The round lobby button that opens the same page.
pub(crate) fn lobby(frame: &Frame, mapper: &ViewportMapper, boxes: &[OcrTextBox]) -> Option<(i32, i32)> {
    let region =
        AnchoredRegion { corners: [0.80, 0.55, 0.99, 0.65], zone: AnchorZone::Center }.pixels(mapper)?;
    let mut hits = boxes.iter().filter(|b| {
        b.centered_in(region) && matches!(b.confident_text(0.85), Some("能力" | "详情"))
            && is_white_button(frame, b.rect_px)
    });
    let pair = (hits.next()?, hits.next()?);
    hits.next().is_none().then(|| stacked_ability_detail(pair.0, pair.1)).flatten()
}

/// Live 4K CN renders `"能力详情"` as two vertically stacked lines inside one white pill.
fn stacked_ability_detail(a: &OcrTextBox, b: &OcrTextBox) -> Option<(i32, i32)> {
    let (top, bot) = match (a.text.trim(), b.text.trim()) {
        ("能力", "详情") => (a.rect_px, b.rect_px),
        ("详情", "能力") => (b.rect_px, a.rect_px),
        _ => return None,
    };
    let cx = |r: uma_core::StageRect| r.x.saturating_add(r.width / 2);
    let max_w = top.width.max(bot.width);
    let max_h = top.height.max(bot.height);
    if bot.y < top.y + top.height / 2
        || bot.y > top.y.saturating_add(top.height).saturating_add(max_h)
        || cx(top).abs_diff(cx(bot)) > max_w / 2
    {
        return None;
    }
    let x0 = top.x.min(bot.x);
    let y0 = top.y.min(bot.y);
    let x1 = top.x.saturating_add(top.width).max(bot.x.saturating_add(bot.width));
    let y1 = top.y.saturating_add(top.height).max(bot.y.saturating_add(bot.height));
    Some((((x0 + x1) / 2) as i32, ((y0 + y1) / 2) as i32))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::HsvRange;
    use uma_core::{PixelFormat, StageRect};

    #[test]
    fn status_requires_one_exact_colored_hit_and_respects_calibration() {
        let mapper = ViewportMapper::from_size(360, 640).unwrap();
        let mut frame = Frame {
            width: 360,
            height: 640,
            format: PixelFormat::Rgba8,
            frame_id: 1,
            captured_at_ms: 0,
            bytes: vec![240; 360 * 640 * 4].into(),
        };
        let label = |text: &str, confidence, x| OcrTextBox {
            text: text.into(),
            confidence,
            rect_px: StageRect { x, y: 70, width: 32, height: 15 },
        };
        let read = |boxes: &[OcrTextBox]| probe(&frame, &mapper, None, boxes);
        for name in ["详情", "能力", "能力详情", "培育信息", "养成信息"] {
            assert_eq!(read(&[label(name, 0.85, 260)]), Some((276, 77)));
        }
        let hit = label("详情", 0.99, 260);
        assert_eq!(read(&[hit.clone(), label("能力", 0.96, 306)]), None);
        assert_eq!(read(&[label("详情", 0.84, 260)]), None);
        assert_eq!(read(&[label("能力详情页", 0.95, 260)]), None);
        assert_eq!(read(&[label("能力", 0.95, 120)]), None);
        frame.bytes = vec![30; 360 * 640 * 4].into();
        assert_eq!(probe(&frame, &mapper, None, std::slice::from_ref(&hit)), None);

        let mut pixels = [100, 220, 30, 255].repeat(360 * 640);
        for y in 70..85 {
            pixels[(y * 360 + 120) * 4..(y * 360 + 152) * 4].fill(255);
        }
        frame.bytes = pixels.into();
        let spec = ButtonSpec {
            region: AnchoredRegion { corners: [0.25, 0.08, 0.50, 0.16], zone: AnchorZone::Top },
            background: HsvRange { hue_deg: [65.0, 125.0], saturation: [0.45, 1.0], value: [0.65, 1.0] },
            min_coverage: 0.5,
            min_contrast: 0.2,
            expected_label: Some("信息".into()),
        };
        assert!(probe(&frame, &mapper, None, std::slice::from_ref(&hit)).is_some());
        assert_eq!(probe(&frame, &mapper, Some(&spec), &[hit]), None);
        assert!(probe(&frame, &mapper, Some(&spec), &[label("信息", 0.99, 120)]).is_some());

        // Stacked two-line "能力" + "详情" in the 0.24..0.29 band matches; side-by-side does not.
        frame.bytes = vec![240; 360 * 640 * 4].into();
        let stacked = [
            OcrTextBox { text: "能力".into(), confidence: 0.99, rect_px: StageRect { x: 310, y: 158, width: 24, height: 14 } },
            OcrTextBox { text: "详情".into(), confidence: 0.99, rect_px: StageRect { x: 310, y: 173, width: 24, height: 14 } },
        ];
        assert_eq!(probe(&frame, &mapper, None, &stacked), Some((322, 172)));
    }
}
