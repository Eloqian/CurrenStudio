//! Gain band OCR helpers (full-frame split rejection, tight ink ROI, over-1200 chevron isolation, and L'Arc star bonus).
use uma_core::{Frame, StageRect};

use super::{GainCtx, parse_gain, unique_parsed};
use crate::{HsvRange, OcrTextBox, color_probe::hsv};

pub(super) const BLUE_BONUS_PILL_INK: HsvRange = HsvRange {
    hue_deg: [216.0, 245.0],
    saturation: [0.48, 1.0],
    value: [0.72, 1.0],
};

/// Dark-brown inner outline rendered on over-1200 golden gain glyphs (`^^ +N`).
/// Absent from standard white-outlined orange gains and from blue L'Arc star sparkles (`★`).
pub(super) const OVER1200_GOLD_OUTLINE: HsvRange = HsvRange {
    hue_deg: [8.0, 50.0],
    saturation: [0.38, 1.0],
    value: [0.12, 0.62],
};

/// Bright golden-yellow fill inside/above over-1200 gain glyphs (`^^ +N`).
pub(super) const OVER1200_GOLD_FILL: HsvRange = HsvRange {
    hue_deg: [14.0, 64.0],
    saturation: [0.28, 1.0],
    value: [0.78, 1.0],
};

/// Isolate the `+digits` region of an over-1200 golden gain (`^^ +N`) by segmenting dark-brown
/// outline glyph components (paired with bright gold fill) and cropping strictly right of the
/// leading double-chevron `^^` (and left of any trailing blue `★` star).
pub(super) fn over1200_gold_rois(
    frame: &Frame,
    band_rect: StageRect,
    clip_blue_border: bool,
) -> Option<[StageRect; 2]> {
    let crop = crate::region::Crop::new(frame, band_rect)?;
    let r = crop.rect();
    if r.width < 12 || r.height < 12 {
        return None;
    }
    let mut cols = vec![(0u32, r.height, 0u32); r.width as usize];
    for y in 0..r.height {
        for x in 0..r.width {
            if OVER1200_GOLD_OUTLINE.contains(hsv(crop.rgb(x, y))) {
                let c = &mut cols[x as usize];
                *c = (c.0 + 1, c.1.min(y), c.2.max(y));
            }
        }
    }
    let max_gap = (r.width / 120).max(1) as usize;
    let mut raw: Vec<(u32, u32, u32, u32, u32)> = Vec::new();
    let mut cur: Option<(u32, u32, u32, u32, u32)> = None;
    for (x, &(cnt, min_y, max_y)) in cols.iter().enumerate() {
        if cnt == 0 {
            continue;
        }
        let xu = x as u32;
        match cur {
            Some((x0, lx, px, y0, y1)) if (xu - lx) as usize <= max_gap => {
                cur = Some((x0, xu, px + cnt, y0.min(min_y), y1.max(max_y)));
            }
            prev => {
                if let Some(c) = prev {
                    raw.push(c);
                }
                cur = Some((xu, xu, cnt, min_y, max_y));
            }
        }
    }
    if let Some(c) = cur {
        raw.push(c);
    }
    let min_px = (r.width.saturating_mul(r.height) / 400).max(6);
    // A last digit that touches the scenery fails the checks below. The number still ends behind it.
    let end = raw.iter().filter(|c| c.2 >= min_px).map(|c| c.1).max()?;
    let comps: Vec<_> = raw
        .into_iter()
        .filter(|&(x0, x1, px, min_y, max_y)| {
            if px < min_px
                || min_y == 0
                || (max_y - min_y + 1).saturating_mul(100) > r.height.saturating_mul(68)
                || (x1 - x0 + 1).saturating_mul(100) > r.width.saturating_mul(35)
            {
                return false;
            }
            let fy0 = min_y.saturating_sub(r.height / 3);
            let mut fill_px = 0u32;
            for y in fy0..=max_y {
                for x in x0..=x1 {
                    if OVER1200_GOLD_FILL.contains(hsv(crop.rgb(x, y))) {
                        fill_px += 1;
                    }
                }
            }
            fill_px.saturating_mul(2) >= px
        })
        .collect();
    if comps.len() < 2 {
        return None;
    }
    let make_roi = |slice: &[(u32, u32, u32, u32, u32)], prev_right: Option<u32>| {
        let sx0 = slice[0].0;
        let sx1 = end;
        let slice_min_y = slice.iter().map(|c| c.3).min().unwrap();
        let slice_max_y = slice.iter().map(|c| c.4).max().unwrap();
        let pad_left = match prev_right {
            Some(pr) => (sx0.saturating_sub(pr + 1) * 2 / 3).min((r.width / 25).max(3)),
            None => (r.width / 20).max(4),
        };
        let pad_right = (r.width / 16).max(6);
        let lx0 = sx0.saturating_sub(pad_left);
        let lx1 = (sx1 + 1 + pad_right).min(r.width);
        let (mut pill_top, mut pill_bot) = (0u32, r.height);
        if clip_blue_border {
            let blue_row = |y: u32| {
                (lx0..lx1)
                    .filter(|&x| BLUE_BONUS_PILL_INK.contains(hsv(crop.rgb(x, y))))
                    .count()
                    >= 4
            };
            for y in (0..slice_min_y).rev() {
                if blue_row(y) {
                    pill_top = y + 1;
                    break;
                }
            }
            for y in (slice_max_y + 1)..r.height {
                if blue_row(y) {
                    pill_bot = y;
                    break;
                }
            }
        }
        let full_h = r.height * 64 / 100;
        let pad_y = (r.height / 10).max(4);
        let ly0 = slice_max_y.saturating_sub(full_h).saturating_sub(pad_y).max(pill_top);
        let ly1 = (slice_max_y + 1 + pad_y).min(pill_bot);
        StageRect {
            x: band_rect.x + lx0,
            y: band_rect.y + ly0,
            width: lx1.saturating_sub(lx0).max(1),
            height: ly1.saturating_sub(ly0).max(1),
        }
    };
    Some([make_roi(&comps[1..], Some(comps[0].1)), make_roi(&comps, None)])
}

pub(super) fn parse_roi_gain(bx: &OcrTextBox, min_conf: f32, confirmed_ink: bool) -> Option<u16> {
    let s = bx.confident_text(min_conf)?.trim();
    if s.starts_with('+') {
        return parse_gain(s);
    }
    confirmed_ink.then(|| parse_gain(s).filter(|&v| v > 0)).flatten()
}

pub(super) fn ocr_tight_band(
    ctx: &GainCtx<'_>,
    band_rect: StageRect,
    bounds: Option<(u32, u32, u32, u32)>,
    confirmed_ink: bool,
    over1200_rois: Option<[StageRect; 2]>,
) -> Option<u16> {
    if let (Some(engine), Some(rois)) = (ctx.ocr, over1200_rois) {
        for roi in rois {
            if let Ok(Some(bx)) = engine.recognize_roi(ctx.frame, roi)
                && let Some(s) = bx.confident_text(ctx.min_confidence).map(str::trim)
                && s.starts_with('+')
                && let Some(v) = parse_gain(s).filter(|&v| v > 0)
            {
                return Some(v);
            }
        }
    }
    if let Some(val) = clean_full_frame_gain(ctx, band_rect, bounds) {
        return Some(val);
    }
    if let Some(engine) = ctx.ocr {
        if let Some((min_x, min_y, max_x, max_y)) = bounds {
            let ih = (max_y - min_y + 1).max(1);
            let pad_x = ((ih as f32) * 0.48).max((band_rect.height as f32) * 0.22).round() as u32;
            let pad_y = ((ih as f32) * 0.45).max((band_rect.height as f32) * 0.25).round() as u32;
            let gx0 = band_rect.x + min_x.saturating_sub(pad_x);
            let gy0 = band_rect.y + min_y.saturating_sub(pad_y);
            let gx1 = (band_rect.x + max_x + 1 + pad_x).min(band_rect.x + band_rect.width);
            let gy1 = (band_rect.y + max_y + 1 + pad_y).min(band_rect.y + band_rect.height);
            let tight = StageRect {
                x: gx0,
                y: gy0,
                width: gx1.saturating_sub(gx0).max(1),
                height: gy1.saturating_sub(gy0).max(1),
            };
            if let Ok(Some(bx)) = engine.recognize_roi(ctx.frame, tight)
                && let Some(v) = parse_roi_gain(&bx, ctx.min_confidence, confirmed_ink)
            {
                return Some(v);
            }
        }
        if let Ok(Some(bx)) = engine.recognize_roi(ctx.frame, band_rect)
            && let Some(v) = parse_roi_gain(&bx, ctx.min_confidence, confirmed_ink)
        {
            return Some(v);
        }
    }
    (confirmed_ink && !has_stray_ocr_box(band_rect, ctx.boxes, ctx.min_confidence))
        .then(|| unique_parsed(ctx, band_rect, parse_gain, || None).filter(|&v| v > 0))
        .flatten()
}

/// A number has a fixed place in its column. Clothes or a bubble of the same
/// colour widen every crop that is found by colour. An upper number stands
/// between the arrow and the sparkle. Over 1200 its own chevron moves it right.
/// A longer number loses its plus and is not accepted.
/// Red on an orange label differs mostly in green, so that channel is read when the colours are not clear.
pub(super) fn at_fixed_place(ctx: &GainCtx<'_>, band: StageRect, over1200: bool) -> Option<u16> {
    let (left, right) = if over1200 { (24, 94) } else { (16, 82) };
    at_place(ctx, StageRect { x: band.x + band.width * left / 100, width: band.width * (right - left) / 100, ..band })
}

pub(super) fn at_place(ctx: &GainCtx<'_>, place: StageRect) -> Option<u16> {
    let engine = ctx.ocr?;
    read_place(ctx, place, |frame, rect| engine.recognize_roi(frame, rect).ok().flatten())
}

/// Without a background a dark one or two cannot be taken for anything else.
pub(super) fn drawn(ctx: &GainCtx<'_>, picture: &Frame) -> Option<u16> {
    let all = StageRect { x: 0, y: 0, width: picture.width, height: picture.height };
    parse_roi_gain(&ctx.ocr?.recognize_roi(picture, all).ok()??, ctx.min_confidence, false).filter(|&v| v > 0)
}

fn read_place(
    ctx: &GainCtx<'_>,
    place: StageRect,
    read: impl Fn(&Frame, StageRect) -> Option<OcrTextBox>,
) -> Option<u16> {
    let gain = |frame: &Frame, rect| {
        parse_roi_gain(&read(frame, rect)?, ctx.min_confidence, false).filter(|&v| v > 0)
    };
    gain(ctx.frame, place).or_else(|| {
        let green = crate::region::Crop::new(ctx.frame, place)?.green();
        gain(&green, StageRect { x: 0, y: 0, ..place })
    })
}

/// Optional royal-blue star bonus bubble above a base gain (strictly requires leading `+`).
/// A confirmed pill without a readable number makes the gain unknown.
pub(super) fn blue_upper_bonus(
    ctx: &GainCtx<'_>,
    upper_rect: StageRect,
    allow_overcap: bool,
) -> Option<u16> {
    if let Some(val) = sum_gain_boxes(upper_rect, ctx.boxes, ctx.min_confidence) {
        return Some(val);
    }
    let crop = crate::region::Crop::new(ctx.frame, upper_rect)?;
    let r = crop.rect();
    // The two straight blue edges cross the middle of the column. The stars
    // on either end are often recognized as a second plus sign or a letter.
    let rim = |y| {
        (r.width / 4..r.width * 3 / 4)
            .filter(|&x| BLUE_BONUS_PILL_INK.contains(hsv(crop.rgb(x, y))))
            .count() as u32 * 4 >= r.width
    };
    match ((0..r.height / 4).any(rim), (r.height * 3 / 4..r.height).any(rim)) {
        (false, false) => return Some(0),
        (true, true) => {}
        _ => return None,
    }
    let engine = ctx.ocr?;
    let parse_plus = |bx: &OcrTextBox| {
        let s = bx.confident_text(ctx.min_confidence)?.trim();
        s.starts_with('+').then(|| parse_gain(s)).flatten().filter(|&v| (1..=150).contains(&v))
    };
    let over1200_rois = allow_overcap
        .then(|| over1200_gold_rois(ctx.frame, upper_rect, true))
        .flatten();
    if let Some(rois) = over1200_rois {
        for roi in rois {
            if let Ok(Some(bx)) = engine.recognize_roi(ctx.frame, roi)
                && let Some(v) = parse_plus(&bx)
            {
                return Some(v);
            }
        }
    }
    let inset = r.width / 7;
    let tight = StageRect {
        x: r.x + inset,
        width: r.width - 2 * inset,
        ..r
    };
    for roi in [tight, upper_rect] {
        if let Ok(Some(bx)) = engine.recognize_roi(ctx.frame, roi)
            && let Some(v) = parse_plus(&bx)
        {
            return Some(v);
        }
    }
    None
}

/// The lower gain and the heading below it have overlapping OCR boxes. Only a
/// known heading crossing the bottom edge belongs to the next line.
pub(super) fn heading(rect: StageRect, b: &OcrTextBox, min_confidence: f32) -> bool {
    let r = b.rect_px;
    let bottom = rect.y + rect.height;
    (rect.x..rect.x + rect.width).contains(&(r.x + r.width / 2))
        && r.y < bottom && r.y + r.height > bottom
        && matches!(b.confident_text(min_confidence),
            Some("速度" | "耐力" | "力量" | "毅力" | "智力" | "技能点数"))
}

pub(super) fn has_stray_ocr_box(rect: StageRect, boxes: &[OcrTextBox], min_confidence: f32) -> bool {
    boxes.iter().filter(|b| b.centered_in(rect) && !b.text.trim().is_empty() && !heading(rect, b, min_confidence)).any(|b| {
        b.confident_text(min_confidence)
            .filter(|s| s.trim_start().starts_with('+'))
            .and_then(parse_gain)
            .is_none()
    })
}

#[test]
fn missing_and_unreadable_star_bonuses_are_distinct() {
    use uma_core::{PixelFormat, ViewportMapper};
    let (width, height) = (110, 42);
    let rect = StageRect { x: 0, y: 0, width, height };
    let mapper = ViewportMapper::from_size(720, 1280).unwrap();
    for (rims, expected) in [(vec![], Some(0)), (vec![2], None), (vec![37], None), (vec![2, 37], None)] {
        let mut pixels = vec![255; (width * height * 4) as usize];
        for y in rims {
            for x in 10..100 {
                let pos = ((y * width + x) * 4) as usize;
                pixels[pos..pos + 3].copy_from_slice(&[48, 93, 240]);
            }
        }
        let frame = Frame {
            width, height, frame_id: 1, captured_at_ms: 0,
            format: PixelFormat::Rgba8, bytes: pixels.into(),
        };
        let ctx = GainCtx {
            frame: &frame, mapper: &mapper, gain_ink: None, boxes: &[], ocr: None, min_confidence: 0.90,
        };
        assert_eq!(blue_upper_bonus(&ctx, rect, false), expected);
    }
}

/// Recorded colours of an orange label and its red 8. In colour the text was right each
/// time, but at 0.740 to 0.875. The green channel gave 0.978 to 0.988.
#[test]
fn a_red_number_on_an_orange_label_is_read_from_the_green_channel() {
    let (width, height) = (110, 42);
    let (label, digit) = ([255, 191, 73], [201, 6, 4]);
    let mut pixels = vec![255; (width * height * 4) as usize];
    for (i, p) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        p[..3].copy_from_slice(if (i as u32 % width).is_multiple_of(5) { &digit } else { &label });
    }
    let frame = Frame {
        width, height, frame_id: 1, captured_at_ms: 0,
        format: uma_core::PixelFormat::Rgba8, bytes: pixels.into(),
    };
    let mapper = uma_core::ViewportMapper::from_size(720, 1280).unwrap();
    let ctx = GainCtx {
        frame: &frame, mapper: &mapper, gain_ink: None, boxes: &[], ocr: None, min_confidence: 0.90,
    };
    let place = StageRect { x: 18, y: 0, width: 72, height };
    let read = |text: &'static str, colour: f32, green: f32| read_place(&ctx, place, |seen, rect| {
        let crop = crate::region::Crop::new(seen, rect).unwrap();
        let grey = crop.rgb(2, 0) == [6.0; 3] && crop.rgb(3, 0) == [191.0; 3];
        assert!(grey || rect == place);
        assert_eq!((rect.width, rect.height), (place.width, place.height));
        Some(OcrTextBox { text: text.into(), confidence: if grey { green } else { colour }, rect_px: rect })
    });
    assert_eq!(read("+8", 0.842, 0.983), Some(8));
    assert_eq!(read("+8", 0.762, 0.88), None);
    assert_eq!(read("8", 0.842, 0.983), None);
}

/// Reject truncated full-frame boxes (e.g. "+1" + "o" for "+19") so tight ROI OCR runs.
fn clean_full_frame_gain(
    ctx: &GainCtx<'_>,
    band_rect: StageRect,
    bounds: Option<(u32, u32, u32, u32)>,
) -> Option<u16> {
    // The base and bonus have already been separated. A second box on this
    // line needs a local read, not a second addition of the same reward.
    let mut hits = ctx.boxes.iter().filter(|b| {
        b.centered_in(band_rect) && !b.text.trim().is_empty() && !heading(band_rect, b, ctx.min_confidence)
    });
    let label = hits.next()?;
    let text = label.confident_text(ctx.min_confidence)?;
    if hits.next().is_some() || !text.starts_with('+') {
        return None;
    }
    let val = parse_gain(text)?;
    if ctx.ocr.is_some()
        && let Some((min_x, min_y, max_x, max_y)) = bounds
    {
        let bx0 = label.rect_px.x;
        let bx1 = bx0.saturating_add(label.rect_px.width);
        let tol = ((max_y - min_y + 1) / 3).max(8);
        let ink_x0 = band_rect.x.saturating_add(min_x);
        let ink_x1 = band_rect.x.saturating_add(max_x + 1);
        if ink_x0.saturating_add(tol) < bx0 || ink_x1 > bx1.saturating_add(tol) {
            return None;
        }
    }
    Some(val)
}

pub(super) fn sum_gain_boxes(rect: StageRect, boxes: &[OcrTextBox], min_confidence: f32) -> Option<u16> {
    if !(0.0..=1.0).contains(&min_confidence) {
        return None;
    }
    let mut hits = boxes.iter().filter(|b| b.centered_in(rect)).filter_map(|b| {
        b.confident_text(min_confidence)
            .filter(|s| s.trim_start().starts_with('+'))
            .and_then(parse_gain)
    });
    let first = hits.next()?;
    let Some(second) = hits.next() else {
        return Some(first);
    };
    hits.next().is_none().then_some(first.saturating_add(second))
}

pub(super) fn ink_bounds(cols: &[(u32, u32, u32)], total: u32, height: u32) -> Option<(u32, u32, u32, u32)> {
    if total == 0 || cols.is_empty() {
        return None;
    }
    let max_gap = (height / 3).max(6) as usize;
    let mut runs: Vec<(u32, u32, u32, u32, u32)> = Vec::new();
    let mut cur: Option<(usize, u32, u32, u32, u32, u32)> = None;
    for (x, &(cnt, min_y, max_y)) in cols.iter().enumerate() {
        if cnt == 0 {
            continue;
        }
        let xu = x as u32;
        match cur {
            Some((lx, rc, x0, y0, _, y1)) if x - lx <= max_gap => {
                cur = Some((x, rc + cnt, x0, y0.min(min_y), xu, y1.max(max_y)));
            }
            prev => {
                if let Some((_, rc, x0, y0, x1, y1)) = prev {
                    runs.push((rc, x0, y0, x1, y1));
                }
                cur = Some((x, cnt, xu, min_y, xu, max_y));
            }
        }
    }
    if let Some((_, rc, x0, y0, x1, y1)) = cur {
        runs.push((rc, x0, y0, x1, y1));
    }
    let min_run = (total / 10).max(2);
    let kept: Vec<_> = runs.iter().copied().filter(|r| r.0 >= min_run).collect();
    let best = if kept.is_empty() {
        runs.into_iter().max_by_key(|r| r.0)?
    } else {
        kept.into_iter().reduce(|a, b| (a.0 + b.0, a.1.min(b.1), a.2.min(b.2), a.3.max(b.3), a.4.max(b.4)))?
    };
    Some((best.1, best.2, best.3, best.4))
}

/// T75 at 720x1280: the title's centre is the last pixel of the speed gain band.
#[test]
fn the_heading_below_a_capped_gain_is_not_a_split_digit() {
    let band = StageRect { x: 32, y: 796, width: 109, height: 45 };
    let mark = OcrTextBox {
        text: "+0".into(), confidence: 0.951, rect_px: StageRect { x: 55, y: 801, width: 57, height: 32 },
    };
    let title = OcrTextBox {
        text: "速度".into(), confidence: 0.998, rect_px: StageRect { x: 55, y: 827, width: 64, height: 27 },
    };
    let frame = Frame { frame_id: 1, width: 720, height: 1280, captured_at_ms: 0,
        format: uma_core::PixelFormat::Rgba8, bytes: vec![255; 720 * 1280 * 4].into() };
    let mapper = uma_core::ViewportMapper::from_size(720, 1280).unwrap();
    let read = |boxes: &[OcrTextBox]| clean_full_frame_gain(&GainCtx {
        frame: &frame, mapper: &mapper, gain_ink: None, boxes, ocr: None, min_confidence: 0.9,
    }, band, None);
    assert_eq!(read(&[mark.clone(), title.clone()]), Some(0));
    let four = OcrTextBox { text: "+4".into(), ..mark.clone() };
    assert_eq!(read(&[four.clone(), four, title.clone()]), None, "one line cannot pay twice");
    assert_eq!(read(std::slice::from_ref(&title)), None);
    assert_eq!(read(&[mark.clone(), OcrTextBox { text: "7".into(), ..title.clone() }]), None);
    assert_eq!(read(&[mark.clone(), OcrTextBox { confidence: 0.4, ..title.clone() }]), None);
    assert_eq!(read(&[mark.clone(), OcrTextBox { rect_px: mark.rect_px, ..title.clone() }]), None);
    assert_eq!(read(&[OcrTextBox { text: "+8".into(), ..mark }, title]), Some(8));
}
