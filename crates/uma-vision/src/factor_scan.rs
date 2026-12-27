//! Pure-vision scanner for Career Factor Result (`"因子获取"`) rows, star counts, and reroll quotes.

use serde::{Deserialize, Serialize};
use uma_core::{AnchorZone, Frame, StageRect, ViewportMapper};

use crate::color_probe::{HsvRange, hsv, samples};
use crate::{AnchoredRegion, ButtonSpec, OcrTextBox, probe_button};

const ROW_LABEL_MIN_CONFIDENCE: f32 = 0.72;
mod details;
pub use details::{CHOICE_CONFIRM_TAG, observe_choice_confirm};
pub(crate) use details::choice_confirm_buttons;
/// A verified 确定因子 question with no positional or row evidence.
pub const PROSE_CONFIRM_TAG: u16 = 27;
mod offer;
mod rows;
use rows::observe_rows;
mod viewport;
pub use viewport::{FactorListLayout, FactorScroll, FactorViewport};
const HSV_SAMPLE_COUNT: f32 = 512.0;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FactorResultLayout {
    pub row_x_range: [f64; 2],
    pub row_y_start: f64,
    pub row_y_pitch: f64,
    pub row_height: f64,
    pub max_rows: u8,
    pub star_x_ranges: [[f64; 2]; 3],
    pub star_y_inset: [f64; 2],
    pub star_gold_hsv: HsvRange,
    pub star_min_coverage: f32,
    pub confirm_button: ButtonSpec,
    pub reroll_region: AnchoredRegion,
    #[serde(default)]
    pub carousel_row_y_start: Option<f64>,
    #[serde(default)]
    pub carousel_row_y_pitch: Option<f64>,
    #[serde(default)]
    pub carousel_dots_region: Option<AnchoredRegion>,
    #[serde(default)]
    pub carousel_prev_button: Option<AnchoredRegion>,
    #[serde(default)]
    pub carousel_next_button: Option<AnchoredRegion>,
    #[serde(default)]
    pub carousel_confirm_button: Option<ButtonSpec>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ObservedFactorRow {
    pub name: String,
    pub stars: u8,
}

#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ObservedFactorScreen {
    pub blue_stat: Option<u8>,
    pub blue_stars: u8,
    pub red_tag: Option<String>,
    pub red_stars: u8,
    pub green_stars: u8,
    #[serde(default)]
    pub green_label: Option<String>,
    pub white_factors: Vec<ObservedFactorRow>,
    pub has_ura_factor: bool,
    #[serde(default)]
    pub unreadable_row: bool,
    #[serde(default)]
    pub viewport: FactorViewport,
    /// The page is titled 重新获得因子, so its rows come from a reroll.
    #[serde(default)]
    pub rerolled: bool,
    pub confirm_tap: Option<(i32, i32)>,
    pub continue_tap: Option<(i32, i32)>,
    pub reroll_tap: Option<(i32, i32)>,
    pub reroll_remaining: Option<u32>,
    #[serde(default)]
    pub reroll_free: bool,
    pub reroll_tp: Option<u32>,
    pub reroll_coins: Option<u32>,
    pub reroll_carrots: Option<u32>,
    pub carousel_index: Option<u8>,
    pub carousel_count: Option<u8>,
    pub carousel_prev_tap: Option<(i32, i32)>,
    pub carousel_next_tap: Option<(i32, i32)>,
    pub carousel_title: Option<String>,
}

fn rect_center_i32(r: StageRect) -> (i32, i32) {
    (
        r.x.saturating_add(r.width / 2) as i32,
        r.y.saturating_add(r.height / 2) as i32,
    )
}

/// Where the gold of a row begins, in slots from the first star. None without any gold.
fn first_star(
    frame: &Frame,
    mapper: &ViewportMapper,
    layout: &FactorResultLayout,
    y0: f64,
) -> Option<f64> {
    let [first, _, last] = layout.star_x_ranges;
    let slot = first[1] - first[0];
    let strip = AnchoredRegion {
        corners: [first[0] - slot, y0 + layout.star_y_inset[0], last[1], y0 + layout.star_y_inset[1]],
        zone: AnchorZone::Scale,
    };
    let crop = strip.crop(frame, mapper)?;
    let rect = crop.rect();
    let start = (0..rect.width).find(|&x| {
        (0..rect.height).filter(|&y| layout.star_gold_hsv.contains(hsv(crop.rgb(x, y)))).nth(1).is_some()
    })?;
    Some(f64::from(start) / f64::from(rect.width) * (last[1] - first[0] + slot) / slot - 1.0)
}

/// None when the stars are not in their slots. A page sliding in from the side puts
/// neighbouring stars there, which would count one too many or too few.
fn count_gold_stars(
    frame: &Frame,
    mapper: &ViewportMapper,
    layout: &FactorResultLayout,
    y0: f64,
) -> Option<u8> {
    if !(0.0..=1.0).contains(&layout.star_min_coverage) {
        return None;
    }
    match first_star(frame, mapper, layout, y0) {
        None => return Some(0),
        Some(slots) if !(-0.15..=0.3).contains(&slots) => return None,
        Some(_) => {}
    }
    let mut count = 0u8;
    for [sx0, sx1] in layout.star_x_ranges {
        let region = AnchoredRegion {
            corners: [sx0, y0 + layout.star_y_inset[0], sx1, y0 + layout.star_y_inset[1]],
            zone: AnchorZone::Scale,
        };
        let Some(crop) = region.crop(frame, mapper) else {
            continue;
        };
        let hits = samples(&crop)
            .filter(|&rgb| layout.star_gold_hsv.contains(hsv(rgb)))
            .count();
        if (hits as f32 / HSV_SAMPLE_COUNT) >= layout.star_min_coverage {
            count = count.saturating_add(1);
        }
    }
    Some(count)
}

pub(crate) fn parse_blue_stat(name: &str) -> Option<u8> {
    if name.contains("速度") {
        Some(0)
    } else if name.contains("耐力") || name.contains("持久力") {
        Some(1)
    } else if name.contains("力量") {
        Some(2)
    } else if name.contains("毅力") || name.contains("根性") {
        Some(3)
    } else if name.contains("智力") || name.contains("贤") {
        Some(4)
    } else {
        None
    }
}

pub(crate) fn parse_red_tag(name: &str) -> Option<&'static str> {
    if name.contains("草地") {
        Some("turf")
    } else if name.contains("泥地") {
        Some("dirt")
    } else if name.contains("短距离") {
        Some("sprint")
    } else if name.contains("英里") {
        Some("mile")
    } else if name.contains("中距离") {
        Some("medium")
    } else if name.contains("长距离") {
        Some("long")
    } else if name.contains("领跑") || name == "逃" {
        Some("front")
    } else if name.contains("跟前") || name.contains("先行") {
        Some("pace")
    } else if name.contains("居中") || name.contains("差行") {
        Some("late")
    } else if name.contains("后追") || name == "追" {
        Some("end")
    } else {
        None
    }
}

fn is_bullet_noise(txt: &str) -> bool {
    let mut chars = txt.chars();
    matches!((chars.next(), chars.next()), (Some(c), None) if c.is_ascii())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FactorRowKind {
    Blue,
    Red,
    Green,
    White,
}

/// The name on a row without its bead and without the badge of the factor the pass fixed.
fn clean_row_label(raw: &str) -> &str {
    let name = raw.trim_start_matches(['○', '◯', '●', '◎', 'O', 'o', '0', '·', ' ']).trim();
    name.strip_suffix("指定").unwrap_or(name).trim_end()
}

fn classify_row_kind(
    frame: &Frame,
    mapper: &ViewportMapper,
    layout: &FactorResultLayout,
    y0: f64,
) -> FactorRowKind {
    let pill = AnchoredRegion {
        corners: [0.100, y0 + 0.006, 0.150, y0 + layout.row_height - 0.006],
        zone: AnchorZone::Scale,
    };
    let Some(crop) = pill.crop(frame, mapper) else {
        return FactorRowKind::White;
    };
    let (mut blue, mut red, mut green) = (0usize, 0usize, 0usize);
    for rgb in samples(&crop) {
        let c = hsv(rgb);
        if c.s < 0.28 || c.v < 0.45 {
            continue;
        }
        if (180.0..=245.0).contains(&c.h_deg) {
            blue += 1;
        } else if c.h_deg >= 310.0 || c.h_deg <= 18.0 {
            red += 1;
        } else if (70.0..=155.0).contains(&c.h_deg) {
            green += 1;
        }
    }
    let min_hits = (HSV_SAMPLE_COUNT * 0.25) as usize;
    match [(FactorRowKind::Blue, blue), (FactorRowKind::Red, red), (FactorRowKind::Green, green)]
        .into_iter()
        .max_by_key(|(_, n)| *n)
    {
        Some((kind, n)) if n >= min_hits => kind,
        _ => FactorRowKind::White,
    }
}

fn detect_carousel_dots(
    frame: &Frame,
    mapper: &ViewportMapper,
    region: AnchoredRegion,
) -> Option<(Option<u8>, u8)> {
    const COLS: usize = 200;
    let crop = region.crop(frame, mapper)?;
    let mut runs: Vec<(u16, u16)> = Vec::new();
    let (mut cur_total, mut cur_green, mut gap) = (0u16, 0u16, 0u8);
    for col in 0..COLS {
        let (mut is_green, mut is_brown) = (false, false);
        for row in 1..=3 {
            let c = hsv(crop.sample(col, row, COLS, 5));
            if (65.0..=135.0).contains(&c.h_deg) && c.s >= 0.40 && c.v >= 0.55 {
                is_green = true;
            } else if (5.0..=55.0).contains(&c.h_deg)
                && c.s >= 0.40
                && (0.20..=0.72).contains(&c.v)
            {
                is_brown = true;
            }
        }
        if is_green || is_brown {
            gap = 0;
            cur_total += 1;
            if is_green {
                cur_green += 1;
            }
        } else if cur_total > 0 {
            gap += 1;
            if gap > 1 {
                if cur_total >= 2 {
                    runs.push((cur_total, cur_green));
                }
                cur_total = 0;
                cur_green = 0;
                gap = 0;
            }
        }
    }
    if cur_total >= 2 {
        runs.push((cur_total, cur_green));
    }
    if runs.len() < 2 {
        return None;
    }
    let active: Vec<usize> = runs
        .iter()
        .enumerate()
        .filter_map(|(i, &(tot, grn))| (grn * 2 >= tot).then_some(i))
        .collect();
    let index = (active.len() == 1).then(|| active[0] as u8);
    Some((index, runs.len() as u8))
}

fn probe_arrow_button(
    frame: &Frame,
    mapper: &ViewportMapper,
    region: AnchoredRegion,
) -> Option<(i32, i32)> {
    let crop = region.crop(frame, mapper)?;
    let hits = samples(&crop)
        .filter(|&rgb| {
            let c = hsv(rgb);
            (65.0..=135.0).contains(&c.h_deg) && c.s >= 0.35 && c.v >= 0.45
        })
        .count();
    ((hits as f32 / HSV_SAMPLE_COUNT) >= 0.05).then(|| rect_center_i32(crop.rect()))
}

pub fn observe_factor_result(
    frame: &Frame,
    mapper: &ViewportMapper,
    layout: &FactorResultLayout,
    boxes: &[OcrTextBox],
) -> Option<ObservedFactorScreen> {
    observe_factor_result_with_list(frame, mapper, layout, &FactorListLayout::default(), boxes)
}

pub fn observe_factor_result_with_list(
    frame: &Frame,
    mapper: &ViewportMapper,
    layout: &FactorResultLayout,
    list: &FactorListLayout,
    boxes: &[OcrTextBox],
) -> Option<ObservedFactorScreen> {
    let mut confirm_tap = probe_button(frame, mapper, &layout.confirm_button, boxes, 0.9)
        .map(|h| (h.tap_center.0 as i32, h.tap_center.1 as i32));

    let offer::Offer { tap: reroll_tap, remaining: reroll_remaining, price } = offer::observe(frame, layout, mapper, boxes);
    let (mut carousel_index, mut carousel_count, mut carousel_prev_tap, mut carousel_next_tap, mut carousel_title) =
        (None, None, None, None, None);
    if let Some(dots_reg) = layout.carousel_dots_region
        && let Some((idx, cnt)) = detect_carousel_dots(frame, mapper, dots_reg)
    {
        confirm_tap = layout.carousel_confirm_button.as_ref()
            .and_then(|b| probe_button(frame, mapper, b, boxes, 0.9))
            .map(|h| (h.tap_center.0 as i32, h.tap_center.1 as i32))
            .or(confirm_tap);
        carousel_index = idx;
        carousel_count = Some(cnt);
        carousel_prev_tap = layout
            .carousel_prev_button
            .and_then(|r| probe_arrow_button(frame, mapper, r));
        carousel_next_tap = layout
            .carousel_next_button
            .and_then(|r| probe_arrow_button(frame, mapper, r));
        if let Some(title_rect) = (AnchoredRegion {
            corners: [0.30, 0.095, 0.70, 0.138],
            zone: AnchorZone::Scale,
        })
        .pixels(mapper)
        {
            carousel_title = boxes
                .iter()
                .filter(|b| b.centered_in(title_rect))
                .filter_map(|b| {
                    b.confident_text(0.85)
                        .map(|t| ((b.confidence * 1000.0) as u32, t.to_owned()))
                })
                .max_by_key(|(c, _)| *c)
                .map(|(_, t)| t);
        }
    }

    let continue_tap = if confirm_tap.is_none() && reroll_tap.is_none() {
        let (w, h) = (frame.width, frame.height);
        let mut hits = boxes.iter().filter(|b| {
            let cx = b.rect_px.x + b.rect_px.width / 2;
            let cy = b.rect_px.y + b.rect_px.height / 2;
            cx >= w * 25 / 100
                && cx <= w * 75 / 100
                && cy >= h * 78 / 100
                && cy <= h * 96 / 100
                && b.confident_text(0.90)
                    .is_some_and(|t| matches!(t, "继续" | "下一页"))
                && crate::universal_modal::is_green_button(frame, b.rect_px)
        });
        hits.next()
            .filter(|_| hits.next().is_none())
            .map(|b| rect_center_i32(b.rect_px))
    } else {
        None
    };

    if confirm_tap.is_none() && reroll_tap.is_none() && continue_tap.is_none() {
        return None;
    }

    let mut out = ObservedFactorScreen {
        confirm_tap,
        continue_tap,
        reroll_tap,
        reroll_remaining,
        reroll_tp: price.as_ref().and_then(|p| p.tp),
        reroll_coins: price.as_ref().and_then(|p| p.coins),
        reroll_carrots: price.as_ref().and_then(|p| p.carrots),
        reroll_free: price.is_some_and(|p| p.free),
        rerolled: reroll_title(mapper, boxes),
        carousel_index,
        carousel_count,
        carousel_prev_tap,
        carousel_next_tap,
        carousel_title,
        ..Default::default()
    };
    let occupied = observe_rows(frame, mapper, layout, boxes, &mut out);
    out.viewport = list.observe(frame, mapper, boxes, occupied > 0 && occupied < layout.max_rows);
    Some(out)
}

fn reroll_title(mapper: &ViewportMapper, boxes: &[OcrTextBox]) -> bool {
    let header = AnchoredRegion { corners: [0.10, 0.0, 0.90, 0.10], zone: AnchorZone::Scale };
    header.pixels(mapper).is_some_and(|rect| {
        boxes.iter().any(|b| b.centered_in(rect) && b.confident_text(0.90) == Some("重新获得因子"))
    })
}

#[cfg(test)]
#[path = "factor_scan_tests.rs"]
mod tests;
