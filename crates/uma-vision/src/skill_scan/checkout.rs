//! CN checkout lists skill cards above a fixed question. Prices remain on the shop page.
use super::{AnchoredRegion, Frame, OcrTextBox, ScrollbarState, ViewportMapper};
use crate::{ocr::line_label, region::Crop};
use uma_core::{AnchorZone, StageRect};

/// A disabled confirmation pill is positive evidence the cart is empty.
/// Failure to locate an active text button alone cannot establish payment.
pub fn empty_skill_cart(frame: &Frame, mapper: &ViewportMapper, button: &crate::ButtonSpec) -> bool {
    let Some(crop) = button.region.crop(frame, mapper) else {
        return false;
    };
    let dark = crate::color_probe::samples(&crop)
        .map(crate::color_probe::hsv)
        .filter(|c| (65.0..=120.0).contains(&c.h_deg) && c.s >= 0.5 && (0.25..0.65).contains(&c.v))
        .count();
    dark * 2 > 512
}

#[derive(Clone, Debug)]
pub struct SkillReview {
    /// One entry per visible card. A card whose title cannot be read is empty.
    pub titles: Vec<String>,
    /// Colour of each card, as on the shop page.
    pub gold: Vec<Option<bool>>,
    pub top: bool,
    pub bottom: bool,
    pub thumb: Option<f32>,
    pub balance: Option<(u32, u32)>,
    pub swipe: (i32, i32, i32),
}

pub fn observe_skill_review(
    frame: &Frame,
    mapper: &ViewportMapper,
    boxes: &[OcrTextBox],
    ocr: Option<&crate::OcrEngine>,
    index: Option<&super::SkillTitleIndex>,
) -> Option<SkillReview> {
    let region = |corners| AnchoredRegion {
        corners,
        zone: AnchorZone::Scale,
    };
    // The caller has matched both buttons. The heading and the question name
    // the same page, so one of them is enough when the other is misread.
    let read = |corners| line_label(region(corners).pixels(mapper)?, boxes, 0.90);
    if read([0.24, 0.024, 0.76, 0.075]).as_deref() != Some("技能获取确认")
        && read([0.18, 0.824, 0.82, 0.879]).is_none_or(|t| !t.starts_with("是否获得以上技能"))
    {
        return None;
    }
    let rail = region([0.955, 0.088, 0.974, 0.806]);
    let bar = crate::probe_skill_scrollbar(frame, mapper, Some(rail));
    let (top, bottom) = match bar.effective_state() {
        ScrollbarState::Bar { at_top, at_bottom } => (at_top, at_bottom),
        ScrollbarState::NoBar => (true, true),
        ScrollbarState::Unknown => return None,
    };
    let list = region([0.04, 0.082, 0.95, 0.802]).pixels(mapper)?;
    let crop = Crop::new(frame, list)?;
    let mut start = None;
    let mut prev_end = None;
    let mut last_full = None;
    let mut titles = Vec::new();
    let mut gold = Vec::new();
    // The tinted right edge spans each card. Centered title ROIs exclude
    // descriptions and icons, including wrapped descriptions of inherited skills.
    for y in 0..=list.height {
        let inside = y < list.height
            && [93, 95, 97].iter().all(|x| {
                let [r, g, b] = crop.rgb(list.width * x / 100, y);
                // The paper between cards is neutral. Include all tinted card
                // families, even when a grade or inheritance changes the hue.
                r.min(g).min(b) < 225.0
            });
        if inside {
            start.get_or_insert(y);
            continue;
        }
        let Some(y0) = start.take() else { continue };
        let h = y - y0;
        if h < list.height / 80 {
            continue;
        }
        if let Some(end) = prev_end
            && !(list.height / 100..=list.height * 3 / 100).contains(&(y0 - end))
        {
            return None;
        }
        prev_end = Some(y);
        // Region endpoints are inclusive, but the scroll mask ends at the
        // lower boundary. Its rounded endpoint can be one pixel of paper.
        if y0 == 0 && !top || y + 1 >= list.height && !bottom {
            continue;
        }
        if titles.is_empty() && y0 > if top { list.height / 25 } else { list.height / 5 } {
            return None;
        }
        if !(list.height * 16 / 100..=list.height * 19 / 100).contains(&h) {
            return None;
        }
        let title = StageRect {
            x: list.x + list.width * 18 / 100,
            y: list.y + y0,
            width: list.width * 76 / 100,
            height: h / 4,
        };
        last_full = Some(y);
        gold.push(super::row_evidence::gold_paper(
            [y0 + h / 3, y0 + h / 2, y0 + h * 2 / 3].into_iter()
                .flat_map(|y| [95, 97].map(|x| crop.rgb(list.width * x / 100, y))),
        ));
        titles.push(
            super::read_skill_title(frame, title, boxes, ocr, index)
                .filter(|&(_, score)| score >= 0.90)
                .map_or_else(String::new, |(name, _)| name),
        );
    }
    // A scrolling list has no blank whole slot, including beyond the last
    // recognized card. A short unscrollable list can have empty paper below.
    let end = last_full?;
    if bar.has_bar && list.height - end > if bottom { list.height / 25 } else { list.height / 4 } {
        return None;
    }
    let trailing = StageRect {
        y: list.y + end,
        height: list.height - end,
        ..list
    };
    if !bar.has_bar
        && boxes
            .iter()
            .any(|b| b.centered_in(trailing) && !is_balance_text(&b.text))
    {
        return None;
    }
    let balance = review_balance(boxes)?;
    let x = (list.x + list.width / 2) as i32;
    let y = |pct| (list.y + list.height * pct / 100) as i32;
    Some(SkillReview {
        titles,
        gold,
        top,
        bottom,
        thumb: bar.thumb_y_norm,
        balance,
        swipe: (x, y(72u32), y(32u32)),
    })
}

fn is_balance_text(text: &str) -> bool {
    text.starts_with("技能点数") || text.contains('→') || text.contains("->")
}

pub fn parse_skill_balance(line: &str) -> Option<(u32, u32)> {
    let text = line.trim_start_matches("技能点数").trim_start_matches(['：', ':']);
    let (a, b) = text.split_once('→').or_else(|| text.split_once("->"))?;
    let before = a.parse().ok()?;
    let after = b.parse().ok()?;
    (before > after).then_some((before, after))
}

/// An optional summary, when present, must be legible and unambiguous.
fn review_balance(boxes: &[OcrTextBox]) -> Option<Option<(u32, u32)>> {
    let Some(anchor) = boxes.iter().find(|b| is_balance_text(&b.text)) else {
        return Some(None);
    };
    let cy = |b: &OcrTextBox| b.rect_px.y + b.rect_px.height / 2;
    let same_line = |b: &OcrTextBox| cy(anchor).abs_diff(cy(b)) <= anchor.rect_px.height / 2;
    if boxes.iter().any(|b| is_balance_text(&b.text) && !same_line(b)) {
        return None;
    }
    let mut row: Vec<_> = boxes.iter().filter(|b| same_line(b)).collect();
    row.sort_by_key(|b| b.rect_px.x);
    let mut text = String::new();
    for b in row {
        text.extend(b.confident_text(0.90)?.split_whitespace());
    }
    Some(Some(parse_skill_balance(&text)?))
}
