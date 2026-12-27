//! Geometry and OCR evidence local to one skill-shop row.

use super::{
    ACQUIRED_MIN_CONFIDENCE, COST_MIN_CONFIDENCE, Frame, OcrTextBox, SkillPlusState, SkillShopCard,
    SkillShopLayout, StageRect, TITLE_MIN_CONFIDENCE, box_center,
};
use crate::color_probe::{hsv, samples};
use crate::region::Crop;

// Offsets from the button center, in percent of the visible list height.
const BADGE_NEAR: u32 = 4;
const BADGE_FAR: u32 = 14;

/// Consider the longest bounded spans first so a thin green edge cannot
/// displace the center of a full button.
fn active_centers(
    frame: &Frame,
    strip: StageRect,
    min_coverage: f32,
    active: impl Fn(crate::HsvColor) -> bool,
) -> Vec<(u32, u32)> {
    let Some(crop) = Crop::new(frame, strip) else {
        return Vec::new();
    };
    let mut centers = Vec::new();
    let mut start = None;
    for y in 0..strip.height {
        let hits = (0..strip.width)
            .filter(|&x| active(hsv(crop.rgb(x, y))))
            .count();
        if hits as f32 / strip.width as f32 >= min_coverage {
            start.get_or_insert(y);
        } else if let Some(first) = start.take()
            && first > 0
        {
            centers.push((y - first, strip.y + first + (y - first) / 2));
        }
    }
    // A span still open at the lower edge may be clipped.
    centers.sort_unstable_by_key(|&(length, _)| std::cmp::Reverse(length));
    centers
}

fn in_right_column(list: StageRect, b: &OcrTextBox) -> bool {
    let x = box_center(b.rect_px).0;
    b.centered_in(list)
        && (list.x + list.width * 66 / 100..=list.x + list.width * 96 / 100).contains(&x)
}

// A percent sign may be a separate OCR box. Bind only adjacent fragments
// on the same baseline, regardless of the order returned by the recognizer.
fn split_percent(digits: &OcrTextBox, suffix: &OcrTextBox) -> bool {
    let (a, b) = (digits.rect_px, suffix.rect_px);
    let (ax, ay) = box_center(a);
    let (bx, by) = box_center(b);
    suffix.text.trim_start().starts_with(['%', '％'])
        && ax < bx
        && ay.abs_diff(by) <= a.height.min(b.height) / 2
        && b.x.saturating_sub(a.x.saturating_add(a.width)) <= a.height
}

pub(super) struct RowAnchor {
    pub cy: u32,
    pub state: SkillPlusState,
    pub cost: Option<u32>,
    pub minus_active: bool,
}

/// A staged row shows a white minus with a brown stroke. The plus stays
/// active when the row offers an upgrade instead of the "已获得" marker.
fn cart_minus(frame: &Frame, list: StageRect, cy: u32, plus_active: bool) -> bool {
    let Some(row) = Crop::new(frame, list) else { return false };
    let Some(y) = cy.checked_sub(list.y) else { return false };
    let sample = |x: u32, y: u32| hsv(row.rgb(list.width * x / 1000, y));
    let dy = (list.height / 70).max(1);
    if y < dy || y + dy >= list.height { return false; }
    let paper = |p: crate::HsvColor| p.v >= 0.90 && p.s <= 0.12;
    let ink = |p: crate::HsvColor| (15.0..=45.0).contains(&p.h_deg) && p.s >= 0.42 && p.v < 0.72;
    let button = |p: crate::HsvColor| (65.0..=125.0).contains(&p.h_deg) && p.s >= 0.50 && p.v < 0.55;
    [736, 744, 752].iter().all(|&x| paper(sample(x, y - dy)) && paper(sample(x, y + dy)))
        && (y - dy..=y + dy).any(|line| [736, 744, 752].iter().all(|&x| ink(sample(x, line))))
        && (plus_active || [925, 957].iter().all(|&x| button(sample(x, y - dy / 2))))
}

pub(super) fn collect_right_anchors(
    frame: &Frame,
    list: StageRect,
    strip: StageRect,
    layout: &SkillShopLayout,
    boxes: &[OcrTextBox],
) -> Vec<RowAnchor> {
    use SkillPlusState::{Acquired, Available, Disabled};
    let half = list.height * 52 / 1000;
    let plus_fill = |c| layout.plus_active_hsv.contains(c);
    let active_buttons = active_centers(frame, strip, layout.plus_min_coverage, plus_fill);
    let mut markers = Vec::new();
    let mut prices = Vec::new();
    for b in boxes.iter().filter(|b| in_right_column(list, b)) {
        let cy = box_center(b.rect_px).1;
        if matches!(
            b.confident_text(ACQUIRED_MIN_CONFIDENCE),
            Some("已获得" | "已獲得")
        ) {
            markers.push(cy);
        } else if let Some(text) = b.confident_text(COST_MIN_CONFIDENCE)
            && text.bytes().all(|ch| ch.is_ascii_digit())
            && let Ok(cost @ 20..=2000) = text.parse::<u32>()
            && !boxes.iter().any(|suffix| split_percent(b, suffix))
        {
            prices.push((cy, cost));
        }
    }

    // Acquired markers and green buttons own the row. For disabled buttons
    // the price is the lower numeric line, below any detached badge digits.
    prices.sort_unstable_by_key(|&(cy, _)| std::cmp::Reverse(cy));
    let mut rows: Vec<RowAnchor> = Vec::new();
    let centers = markers
        .into_iter()
        .map(|y| (y, Acquired))
        .chain(active_buttons.into_iter().map(|(_, y)| (y, Available)))
        .chain(prices.iter().map(|&(y, _)| (y, Disabled)));
    for (cy, state) in centers {
        // A bounded button span can be fully visible while its padded probe
        // reaches past the list. A price alone has no such edge evidence.
        let bounded = state == Available;
        if (!bounded && (cy < list.y + half || cy + half > list.y + list.height))
            || rows
                .iter()
                .any(|row| row.cy.abs_diff(cy) <= list.height * BADGE_FAR / 100)
        {
            continue;
        }
        if bounded {
            let y = cy.saturating_sub(half).max(list.y);
            let height = (cy + half).min(list.y + list.height) - y;
            let Some(crop) = Crop::new(frame, StageRect { y, height, ..strip }) else {
                continue;
            };
            let (mut total, mut hits) = (0, 0);
            for rgb in samples(&crop) {
                total += 1;
                hits += u32::from(plus_fill(hsv(rgb)));
            }
            if (hits as f32) < layout.plus_min_coverage * total as f32 {
                continue;
            }
        }
        // The badge band starts 4% above the center. Disagreeing quotes in
        // the price band leave the cost unresolved.
        let mut quotes = prices
            .iter()
            .filter(|(y, _)| y.abs_diff(cy) < list.height * BADGE_NEAR / 100)
            .map(|&(_, price)| price);
        let cost = quotes
            .next()
            .filter(|first| state != Acquired && quotes.all(|v| v == *first));
        if state != Disabled || cost.is_some() {
            let minus_active = cart_minus(frame, list, cy, state == Available);
            let state = if state == Acquired && minus_active { Disabled } else { state };
            rows.push(RowAnchor { cy, state, cost, minus_active });
        }
    }
    rows.sort_unstable_by_key(|row| row.cy);
    rows
}

/// Gold cards measure a saturation of 0.8, white ones below 0.1. Both keep their hue
/// when the game darkens the card of a skill in the cart.
pub(super) fn gold_paper(mut pixels: impl Iterator<Item = [f32; 3]>) -> Option<bool> {
    let kind = |rgb| {
        let c = hsv(rgb);
        match c.s {
            0.0..=0.15 => Some(false),
            0.50.. if (25.0..=60.0).contains(&c.h_deg) => Some(true),
            _ => None,
        }
    };
    let first = kind(pixels.next()?)?;
    pixels.all(|rgb| kind(rgb) == Some(first)).then_some(first)
}

/// The strip right of the plus button shows nothing but the card.
pub(super) fn card_is_gold(frame: &Frame, list: StageRect, cy: u32) -> Option<bool> {
    let row = Crop::new(frame, list)?;
    let (y, step) = (cy.checked_sub(list.y)?, list.height / 50);
    let ys = [y.checked_sub(step)?, y, y + step];
    if ys[2] >= list.height {
        return None;
    }
    gold_paper(ys.into_iter().flat_map(|y| [980, 986].map(|x| row.rgb(list.width * x / 1000, y))))
}

fn title_offset(list: StageRect) -> u32 {
    list.height * 16 / 100
}

impl SkillShopCard {
    /// The upper edge of this row's title band has scrolled above the viewport.
    pub fn title_clipped(&self, list: StageRect, frame_height: u32) -> bool {
        let cy = (self.card_y_norm * f64::from(frame_height)).round() as u32;
        (list.y..list.y + title_offset(list)).contains(&cy)
    }
}

pub(super) fn read_title(
    frame: &Frame,
    list: StageRect,
    cy: u32,
    boxes: &[OcrTextBox],
    ocr: Option<&crate::OcrEngine>,
    index: Option<&super::SkillTitleIndex>,
) -> Option<(String, f32)> {
    let y_min = cy.saturating_sub(title_offset(list)).max(list.y);
    let y_max = cy.saturating_sub(list.height * 6 / 100);
    let left_start_max = list.x + list.width * 26 / 100;
    let right = list.x + list.width * 76 / 100;
    let mut parts: Vec<_> = boxes
        .iter()
        .filter(|b| {
            let r = b.rect_px;
            // Evolution badges sit over the icon, left of the title column.
            r.x >= list.x + list.width * 12 / 100
                && r.x.saturating_add(r.width) <= right
                && r.y >= list.y
                && r.y.saturating_add(r.height) <= cy
                && (y_min..=y_max).contains(&box_center(r).1)
                && b.confident_text(TITLE_MIN_CONFIDENCE).is_some()
        })
        .collect();

    if parts.is_empty() {
        // A button or price still anchors the title when the detector misses
        // the line. Clipped rows must wait for a complete overlapping viewport.
        let y = cy.checked_sub(title_offset(list))?;
        if y < list.y {
            return None;
        }
        let band = StageRect {
            x: list.x + list.width * 15 / 100,
            y: y + list.height * 3 / 100,
            width: list.width * 59 / 100,
            height: list.height * 7 / 100,
        };
        return super::read_skill_title(frame, band, boxes, ocr, index);
    }
    // Group by baseline before ordering fragments within each wrapped line.
    parts.sort_by_key(|b| box_center(b.rect_px).1);
    let line_tol = (list.height * 25 / 1000).max(4);
    let mut name = String::new();
    let mut confidence = 1.0_f32;
    let mut remaining = parts.as_mut_slice();
    while let Some(first) = remaining.first() {
        let cy = box_center(first.rect_px).1;
        let len = remaining.partition_point(|b| box_center(b.rect_px).1.abs_diff(cy) <= line_tol);
        let (line, rest) = remaining.split_at_mut(len);
        line.sort_by_key(|b| b.rect_px.x);
        if name.is_empty() && line[0].rect_px.x > left_start_max {
            return None;
        }
        // A detached badge can share the baseline with a long title.
        let count = line.windows(2).position(|pair| {
            let r = pair[0].rect_px;
            pair[1].rect_px.x.saturating_sub(r.x + r.width) > list.width * 5 / 100
        }).map_or(line.len(), |i| i + 1);
        let mut part = super::title::line(&line[..count])?;
        // Every title starts in one column (x 134-143 of 720). A box further
        // right has lost a thin first glyph (一心向前 read as 心向前 at 152), so
        // its text needs a second reading of the whole line.
        if name.is_empty() && part.2.x > list.x + list.width * 176 / 1000 {
            let start = list.x + list.width * 154 / 1000;
            part.2.width += part.2.x - start;
            part.2.x = start;
            part.1 = 0.0;
        }
        // Verify each complete line before joining. A weak trailing line
        // must never replace the entire title with a shorter catalog name.
        let whole = name.is_empty() && rest.is_empty();
        let (part, score) = super::title::verify(frame, ocr, if whole { index } else { None }, part)?;
        name.push_str(&part);
        confidence = confidence.min(score);
        remaining = rest;
    }
    Some((name, confidence))
}

pub(super) fn card_hint_discount(
    list: StageRect,
    anchor_cy: u32,
    boxes: &[OcrTextBox],
) -> Option<u8> {
    let ys = anchor_cy
        .saturating_sub(list.height * BADGE_FAR / 100)
        .max(list.y)..=anchor_cy.saturating_sub(list.height * BADGE_NEAR / 100);
    let mut discount = None;
    for b in boxes {
        if !in_right_column(list, b) || !ys.contains(&box_center(b.rect_px).1) {
            continue;
        }
        let Some(text) = b.confident_text(COST_MIN_CONFIDENCE) else {
            continue;
        };
        for (idx, _) in text.match_indices(['%', '％']) {
            let digits = if idx == 0 {
                let mut adjacent = boxes
                    .iter()
                    .filter(|d| in_right_column(list, d) && ys.contains(&box_center(d.rect_px).1))
                    .filter(|d| split_percent(d, b))
                    .filter_map(|d| d.confident_text(COST_MIN_CONFIDENCE))
                    .filter(|t| t.bytes().all(|c| c.is_ascii_digit()));
                let number = adjacent.next()?;
                if adjacent.next().is_some() {
                    return None;
                }
                number
            } else {
                text[..idx]
                    .trim_end()
                    .rsplit(|c: char| !c.is_ascii_digit())
                    .next()?
            };
            let value = digits.parse::<u8>().ok()?;
            if value > 100 || discount.is_some_and(|d| d != value) {
                return None;
            }
            discount = Some(value);
        }
    }
    discount
}
