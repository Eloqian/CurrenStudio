use super::{AnchoredRegion, GainCtx, SelectedTileLayout, unique_parsed};
use uma_core::StageRect;

fn parse_fail(s: &str) -> Option<u8> {
    let no_pct = s.trim().strip_suffix(['%', '％'])?;
    let trimmed = no_pct.trim();
    let digits = trimmed
        .strip_prefix("失败率")
        .or_else(|| trimmed.strip_prefix("失敗率"))
        .unwrap_or(trimmed)
        .trim();
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse::<u8>().ok().filter(|&p| p <= 100)
}

fn parse_level(s: &str) -> Option<u8> {
    let t = s.trim();
    let digits = if let Some(rest) = t.strip_prefix("等级").or_else(|| t.strip_prefix("等級")) {
        rest.trim()
    } else if let Some(rest) = t.strip_suffix('级').or_else(|| t.strip_suffix('級')) {
        rest.trim()
    } else {
        let rest = t
            .strip_prefix("Lv.")
            .or_else(|| t.strip_prefix("LV."))
            .or_else(|| t.strip_prefix("lv."))
            .or_else(|| t.strip_prefix("Lv"))
            .or_else(|| t.strip_prefix("LV"))
            .or_else(|| t.strip_prefix("lv"))?;
        rest.trim()
    };
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse::<u8>().ok().filter(|lv| (1..=5).contains(lv))
}

fn parse_slot_level(slot: usize, s: &str) -> Option<u8> {
    let prefixes: &[&str] = match slot {
        0 => &["速度"],
        1 => &["耐力", "持久力"],
        2 => &["力量"],
        3 => &["毅力", "根性", "意志力"],
        4 => &["智力"],
        _ => return None,
    };
    let rest = prefixes.iter().find_map(|p| s.trim().strip_prefix(p))?;
    parse_level(rest)
}

// The selected row owns the horizontal interval, even when the risk bubble
// or raised facility level sits outside the button vertically.
pub(super) fn slot_band_rect(row: StageRect, band: StageRect) -> Option<StageRect> {
    let x = row.x.max(band.x);
    let end = (row.x + row.width).min(band.x + band.width);
    (x < end).then(|| StageRect { x, width: end - x, ..band })
}

/// A narrow percent can be split from the label. Read the complete, aligned
/// bubble so the text recognizer sees both the label and the percent sign.
fn bubble_line(ctx: &GainCtx<'_>, band: StageRect) -> Option<StageRect> {
    let mut parts = ctx.boxes.iter().filter(|b| b.centered_in(band));
    let a = parts.next()?;
    let b = parts.next()?;
    if parts.next().is_some() {
        return None;
    }
    let (label, value) = if a.rect_px.x < b.rect_px.x { (a, b) } else { (b, a) };
    if !matches!(label.confident_text(ctx.min_confidence)?, "失败率" | "失敗率") {
        return None;
    }
    let (l, r) = (label.rect_px, value.rect_px);
    let top = l.y.min(r.y);
    let bottom = (l.y + l.height).max(r.y + r.height);
    if (l.y + l.height / 2).abs_diff(r.y + r.height / 2) > l.height.min(r.height) / 2
        || r.x.saturating_sub(l.x + l.width) > l.height
        || top < band.y || bottom > band.y + band.height
    {
        return None;
    }
    Some(StageRect { x: l.x, y: top, width: r.x + r.width - l.x, height: bottom - top })
}

pub(super) fn observe(
    ctx: &GainCtx<'_>,
    rows: &[crate::RowBand],
    slot: usize,
    layout: &SelectedTileLayout,
) -> (Option<u8>, Option<u8>) {
    let Some(row) = rows.get(slot).filter(|_| slot < 5).and_then(|r| r.region.pixels(ctx.mapper)) else {
        return (None, None);
    };
    let read = |region: Option<AnchoredRegion>, parse: fn(&str) -> Option<u8>, risk: bool| {
        let rect = slot_band_rect(row, region?.pixels(ctx.mapper)?)?;
        unique_parsed(ctx, rect, parse, || {
            let rect = if risk { bubble_line(ctx, rect).unwrap_or(rect) } else { rect };
            let hit = ctx.ocr?.recognize_roi(ctx.frame, rect).ok()??;
            parse(hit.confident_text(ctx.min_confidence)?)
        })
    };
    let slot_level = read(layout.facility_level, parse_level, false);
    let header_level = layout.facility_level_header.and_then(|r| {
        let rect = r.pixels(ctx.mapper)?;
        unique_parsed(ctx, rect, |s| parse_slot_level(slot, s), || {
            let hit = ctx.ocr?.recognize_roi(ctx.frame, rect).ok()??;
            parse_slot_level(slot, hit.confident_text(ctx.min_confidence)?)
        })
    });
    let level = match (slot_level, header_level) {
        (Some(a), Some(b)) if a != b => None,
        (a, b) => a.or(b),
    };
    (read(layout.fail_rate, parse_fail, true), level)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{HsvRange, OcrTextBox, TilePartnerRefs, observe_selected_tile};
    use uma_core::{AnchorZone, Frame, PixelFormat, ViewportMapper};

    fn frame() -> Frame {
        let (width, height) = (1200, 800);
        Frame {
            frame_id: 1,
            width,
            height,
            captured_at_ms: 0,
            format: PixelFormat::Rgba8,
            bytes: vec![0; (width * height * 4) as usize].into(),
        }
    }

    fn band(top: f64) -> AnchoredRegion {
        AnchoredRegion {
            zone: AnchorZone::Scale,
            corners: [0.0, top, 1.0, top + 0.04],
        }
    }

    fn label(mapper: &ViewportMapper, region: AnchoredRegion, x: f64, text: &str) -> OcrTextBox {
        let band = region.pixels(mapper).unwrap();
        OcrTextBox {
            text: text.into(),
            confidence: 0.98,
            rect_px: StageRect {
                x: band.x + (x * f64::from(band.width)).round() as u32 - 2,
                width: 4,
                ..band
            },
        }
    }

    #[test]
    fn pillarboxed_risk_and_level_belong_only_to_selected_slot() {
        let frame = frame();
        let mapper = ViewportMapper::from_size(frame.width, frame.height).unwrap();
        assert!(mapper.stage.x > 0);
        let (risk, level, stat, skill) = (band(0.1), band(0.2), band(0.3), band(0.4));
        let layout = SelectedTileLayout {
            fail_rate: Some(risk),
            facility_level: Some(level),
            stat_gains: [Some(stat), None, None, None, None],
            skill_pt_gain: Some(skill),
            gain_ink: Some(HsvRange {
                hue_deg: [10.0, 50.0],
                saturation: [0.55, 1.0],
                value: [0.8, 1.0],
            }),
            ..Default::default()
        };
        let rows = crate::training_scan::tests::rows(5);
        let scan = |slot, boxes: &[OcrTextBox]| {
            observe_selected_tile(
                slot,
                &frame,
                &mapper,
                &layout,
                boxes,
                0.9,
                TilePartnerRefs {
                    rows: &rows,
                    deck_vectors: &Default::default(),
                    npc_vectors: &Default::default(),
                    ocr: None,
                    five_status: [None; 5],
                },
            )
        };
        let mut boxes = vec![
            label(&mapper, risk, 0.15, "0%"),
            label(&mapper, level, 0.15, "Lv.1"),
        ];
        let obscured = scan(4, &boxes);
        assert_eq!((obscured.fail_rate, obscured.facility_level), (None, None));
        assert_eq!(
            (obscured.stat_gains[0], obscured.skill_pt_gain),
            (None, None)
        );
        boxes.push(label(&mapper, risk, 0.86, "27%"));
        let missing_level = scan(4, &boxes);
        assert_eq!(
            (missing_level.fail_rate, missing_level.facility_level),
            (Some(27), None)
        );
        assert_eq!(
            (missing_level.stat_gains[0], missing_level.skill_pt_gain),
            (None, None)
        );

        boxes.push(label(&mapper, level, 0.86, "Lv.4"));
        let selected = scan(4, &boxes);
        assert_eq!(
            (selected.fail_rate, selected.facility_level),
            (Some(27), Some(4))
        );
        assert_eq!(
            (selected.stat_gains[0], selected.skill_pt_gain),
            (Some(0), Some(0))
        );
        boxes.push(label(&mapper, risk, 0.84, "0%"));
        let conflict = scan(4, &boxes);
        assert_eq!(
            (conflict.stat_gains[0], conflict.skill_pt_gain),
            (None, None)
        );
        boxes.pop();

        for (text, confidence) in [("+12", 0.5), ("+?", 0.98)] {
            let mut unreadable = label(&mapper, stat, 0.5, text);
            unreadable.confidence = confidence;
            boxes.push(unreadable);
            let detail = scan(4, &boxes);
            assert_eq!(
                (detail.stat_gains[0], detail.skill_pt_gain),
                (None, Some(0))
            );
            boxes.pop();
        }
        boxes.push(label(&mapper, stat, 0.5, "+0"));
        boxes.push(label(&mapper, skill, 0.5, "+0"));
        let zero = scan(4, &boxes);
        assert_eq!((zero.stat_gains[0], zero.skill_pt_gain), (Some(0), Some(0)));
        assert_eq!(scan(5, &boxes).fail_rate, None);
        let adjacent = [label(&mapper, risk, 0.75, "0%")];
        assert_eq!(scan(3, &adjacent).fail_rate, Some(0));
        assert_eq!(scan(4, &adjacent).fail_rate, None);
    }

    #[test]
    fn six_columns_bind_wit_risk_to_four_and_exclude_match() {
        let frame = frame();
        let mapper = ViewportMapper::from_size(frame.width, frame.height).unwrap();
        let (risk, level) = (band(0.1), band(0.2));
        let layout = SelectedTileLayout {
            fail_rate: Some(risk),
            facility_level: Some(level),
            ..Default::default()
        };
        let boxes = [
            label(&mapper, risk, 0.74, "失败率0%"),
            label(&mapper, level, 0.74, "等级1"),
            label(&mapper, risk, 0.90, "90%"),
            label(&mapper, level, 0.90, "等级2"),
        ];
        let ctx = GainCtx {
            frame: &frame,
            mapper: &mapper,
            gain_ink: None,
            boxes: &boxes,
            ocr: None,
            min_confidence: 0.9,
        };
        let rows = crate::training_scan::tests::rows(6);
        assert_eq!(observe(&ctx, &rows, 3, &layout), (None, None));
        assert_eq!(observe(&ctx, &rows, 4, &layout), (Some(0), Some(1)));
        assert_eq!(observe(&ctx, &rows, 5, &layout), (None, None));
    }

    #[test]
    fn conflicting_risk_cannot_be_replaced_by_roi() {
        let frame = frame();
        let mapper = ViewportMapper::from_size(frame.width, frame.height).unwrap();
        let risk = band(0.1);
        let boxes = [
            label(&mapper, risk, 0.84, "0%"),
            label(&mapper, risk, 0.87, "23%"),
        ];
        let ctx = GainCtx {
            frame: &frame,
            mapper: &mapper,
            gain_ink: None,
            boxes: &boxes,
            ocr: None,
            min_confidence: 0.9,
        };
        let rect = risk.pixels(&mapper).unwrap();
        assert_eq!(
            unique_parsed(&ctx, rect, parse_fail, || panic!("conflicting values")),
            None
        );
        for min_confidence in [-0.1, 1.1, f32::NAN] {
            let invalid = GainCtx {
                min_confidence,
                ..ctx
            };
            assert_eq!(
                unique_parsed(&invalid, rect, parse_fail, || panic!("invalid threshold")),
                None
            );
        }
        let missing = GainCtx { boxes: &[], ..ctx };
        assert_eq!(
            unique_parsed(&missing, rect, parse_fail, || Some(23)),
            Some(23)
        );
    }

    #[test]
    fn header_level_requires_matching_slot_prefix_and_rejects_conflict() {
        let frame = frame();
        let mapper = ViewportMapper::from_size(frame.width, frame.height).unwrap();
        let (risk, level, header) = (band(0.1), band(0.2), band(0.05));
        let layout = SelectedTileLayout {
            fail_rate: Some(risk),
            facility_level: Some(level),
            facility_level_header: Some(header),
            ..Default::default()
        };
        let rows = crate::training_scan::tests::rows(5);
        let run = |slot, boxes: &[OcrTextBox]| {
            let ctx = GainCtx {
                frame: &frame,
                mapper: &mapper,
                gain_ink: None,
                boxes,
                ocr: None,
                min_confidence: 0.9,
            };
            observe(&ctx, &rows, slot, &layout)
        };
        let overseas = [
            label(&mapper, risk, 0.15, "0%"),
            label(&mapper, header, 0.25, "速度等级5"),
        ];
        assert_eq!(run(0, &overseas), (Some(0), Some(5)));
        assert_eq!(run(1, &overseas), (None, None));
        let conflict = [
            label(&mapper, risk, 0.15, "0%"),
            label(&mapper, level, 0.15, "等级4"),
            label(&mapper, header, 0.25, "速度等级5"),
        ];
        assert_eq!(run(0, &conflict), (Some(0), None));
    }
}
