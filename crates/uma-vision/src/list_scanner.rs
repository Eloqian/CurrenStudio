//! Row bands can describe skill, parent, shop, race, club, friend and veteran lists.
//! All indices refer to the current viewport. Supply same-frame OCR boxes in native pixels.
use crate::{AnchoredRegion, ColorMarker, OcrTextBox};
use serde::{Deserialize, Serialize};
use uma_core::{Frame, StageRect, ViewportMapper};

#[cfg(test)]
mod tests;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RowBand {
    pub region: AnchoredRegion,
    #[serde(default)]
    pub badges: Vec<(String, ColorMarker)>,
    #[serde(default)]
    pub selected: Option<ColorMarker>,
    #[serde(default)]
    pub selected_label_region: Option<AnchoredRegion>,
    #[serde(default)]
    pub unselected_label_region: Option<AnchoredRegion>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScannedRow {
    pub row_index: usize,
    pub bounds_px: StageRect,
    pub text: Option<String>,
    /// Each configured badge has a positive, negative, or unreadable observation.
    pub badges: Vec<(String, Option<bool>)>,
    pub is_selected: Option<bool>,
    pub tap_center: (u32, u32),
}

fn row_selection(
    frame: &Frame,
    mapper: &ViewportMapper,
    band: &RowBand,
    bounds_px: StageRect,
    boxes: &[OcrTextBox],
    min_confidence: f32,
) -> (Option<bool>, Option<bool>) {
    let in_bounds = |r: StageRect| {
        r.x >= bounds_px.x
            && r.y >= bounds_px.y
            && r.x + r.width <= bounds_px.x + bounds_px.width
            && r.y + r.height <= bounds_px.y + bounds_px.height
    };
    let marker = |m: &ColorMarker| {
        in_bounds(m.region.pixels(mapper)?)
            .then(|| m.observe(frame, mapper))
            .flatten()
    };
    let has_label = |region: &AnchoredRegion| -> Option<bool> {
        let r = region.pixels(mapper)?;
        in_bounds(r).then(|| {
            boxes
                .iter()
                .any(|b| b.centered_in(r) && b.confident_text(min_confidence).is_some())
        })
    };
    let label_selected = match (&band.selected_label_region, &band.unselected_label_region) {
        (Some(sel), Some(unsel)) => match (has_label(sel), has_label(unsel)) {
            (Some(true), Some(false)) => Some(true),
            (Some(false), Some(true)) => Some(false),
            _ => None,
        },
        _ => None,
    };
    let is_selected = label_selected.or_else(|| band.selected.as_ref().and_then(marker));
    (label_selected, is_selected)
}

/// Independently observes a single row band's explicit selection evidence (`Some(true)` /
/// `Some(false)` / `None` when absent or unreadable), even when text and badges are empty.
pub fn observe_row_selection(
    frame: &Frame,
    mapper: &ViewportMapper,
    band: &RowBand,
    boxes: &[OcrTextBox],
    min_confidence: f32,
) -> Option<bool> {
    let bounds_px = band.region.crop(frame, mapper)?.rect();
    row_selection(frame, mapper, band, bounds_px, boxes, min_confidence).1
}

pub fn scan_rows(
    frame: &Frame,
    mapper: &ViewportMapper,
    bands: &[RowBand],
    boxes: &[OcrTextBox],
    min_confidence: f32,
) -> Vec<ScannedRow> {
    bands
        .iter()
        .enumerate()
        .filter_map(|(row_index, band)| {
            let bounds_px = band.region.crop(frame, mapper)?.rect();
            let mut hits: Vec<_> = boxes.iter().filter(|b| b.centered_in(bounds_px)).collect();
            hits.sort_by_key(|b| (b.rect_px.y, b.rect_px.x));
            let text = (!hits.is_empty())
                .then(|| {
                    hits.iter()
                        .map(|b| b.confident_text(min_confidence))
                        .collect::<Option<Vec<_>>>()
                        .map(|parts| parts.join(" "))
                })
                .flatten();
            let in_bounds = |r: StageRect| {
                r.x >= bounds_px.x
                    && r.y >= bounds_px.y
                    && r.x + r.width <= bounds_px.x + bounds_px.width
                    && r.y + r.height <= bounds_px.y + bounds_px.height
            };
            let badges: Vec<_> = band
                .badges
                .iter()
                .map(|(name, m)| {
                    let obs = m
                        .region
                        .pixels(mapper)
                        .filter(|&r| in_bounds(r))
                        .and_then(|_| m.observe(frame, mapper));
                    (name.clone(), obs)
                })
                .collect();
            let (label_selected, is_selected) =
                row_selection(frame, mapper, band, bounds_px, boxes, min_confidence);
            if text.is_none()
                && label_selected.is_none()
                && is_selected != Some(true)
                && !badges.iter().any(|(_, v)| *v == Some(true))
            {
                return None;
            }
            Some(ScannedRow {
                row_index,
                bounds_px,
                text,
                badges,
                is_selected,
                tap_center: (
                    bounds_px.x + bounds_px.width / 2,
                    bounds_px.y + bounds_px.height / 2,
                ),
            })
        })
        .collect()
}

/// Zero-OCR raised training detector for five facilities and an optional sixth SS button.
/// Samples the middle horizontal core (`xm ± 0.04`) of each button so floating GM crystals
/// on the top-left corner never interfere. Fails closed unless one slot leads clearly.
pub fn detect_selected_training_slot(
    frame: &Frame,
    mapper: &ViewportMapper,
    bands: &[RowBand],
) -> Option<usize> {
    if !matches!(bands.len(), 5 | 6) {
        return None;
    }
    let white_frac = |xm: f64, y0: f64, y1: f64, zone| -> Option<f32> {
        let reg = AnchoredRegion {
            corners: [(xm - 0.04).max(0.0), y0, (xm + 0.04).min(1.0), y1],
            zone,
        };
        let crop = reg.crop(frame, mapper)?;
        let (mut white, mut total) = (0u32, 0u32);
        for rgb in crate::color_probe::samples(&crop) {
            total += 1;
            let px = crate::color_probe::hsv(rgb);
            if px.s < 0.15 && px.v > 0.88 {
                white += 1;
            }
        }
        (total > 0).then(|| white as f32 / total as f32)
    };
    let mut best = None::<(usize, f32, f32, f32)>;
    let mut second = f32::NEG_INFINITY;
    for (slot, band) in bands.iter().enumerate() {
        let xm = (band.region.corners[0] + band.region.corners[2]) * 0.5;
        let zone = band.region.zone;
        let bot = white_frac(xm, 0.885, 0.905, zone)?;
        let lv = white_frac(xm, 0.832, 0.852, zone)?;
        let unsel = white_frac(xm, 0.852, 0.872, zone)?;
        let score = bot + lv - unsel;
        if best.is_none_or(|(_, b, _, _)| score > b) {
            if let Some((_, prev, _, _)) = best {
                second = second.max(prev);
            }
            best = Some((slot, score, bot, lv));
        } else {
            second = second.max(score);
        }
    }
    let (slot, score, bot, lv) = best?;
    (bot >= 0.20 && lv >= 0.12 && score >= 0.30 && (score - second) >= 0.25).then_some(slot)
}

pub struct ScrollDelta<'a> {
    pub new_rows: &'a [ScannedRow],
    /// Two consecutive nonempty, fully identified pages at identical native positions.
    pub at_end: bool,
}

/// Compare consecutive top-to-bottom scans after a forward scroll. Only deduplicate
/// an unambiguous ordered suffix/prefix. Repeated labels in isolation carry no identity.
pub fn scroll_delta<'a>(previous: &[ScannedRow], current: &'a [ScannedRow]) -> ScrollDelta<'a> {
    let same = |a: &ScannedRow, b: &ScannedRow| {
        a.text.is_some()
            && a.text == b.text
            && a.badges == b.badges
            && a.badges.iter().all(|(_, present)| present.is_some())
    };
    let mut matches = (1..=previous.len().min(current.len())).filter(|&n| {
        previous[previous.len() - n..]
            .iter()
            .zip(current)
            .all(|(a, b)| same(a, b))
    });
    let overlap = matches
        .next()
        .filter(|_| matches.next().is_none())
        .unwrap_or(0);
    let at_end = overlap != 0
        && overlap == previous.len()
        && overlap == current.len()
        && previous
            .iter()
            .zip(current)
            .all(|(a, b)| a.bounds_px == b.bounds_px);
    ScrollDelta {
        new_rows: &current[overlap..],
        at_end,
    }
}
