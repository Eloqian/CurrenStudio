//! Active training tile detail scanner (stat gains, fail rate, facility level, energy preview delta, partners, and GM spirit).

mod gain;
mod glyphs;
mod restriction;
mod risk;
pub use restriction::goldship_restrict_check;
use gain::{ink_bounds, blue_upper_bonus, ocr_tight_band, over1200_gold_rois, sum_gain_boxes};
#[cfg(test)]
use risk::slot_band_rect;

use serde::{Deserialize, Serialize};
use uma_core::{Frame, ViewportMapper};

use crate::{
    AnchoredRegion, HsvRange, OcrTextBox,
    card_matcher::{ObservedPartner, PartnerSlotLayout, inspect_partner},
    color_probe::hsv,
    ocr::single_label,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EnergyPreviewBar {
    pub region: AnchoredRegion,
    pub remaining: HsvRange,
    pub consume_preview: HsvRange,
    pub gain_preview: HsvRange,
    pub track: HsvRange,
}

impl EnergyPreviewBar {
    /// Pulse brightness moves through both legacy envelopes. Within their
    /// shared saturation band the mint/cyan hue belongs exclusively to gains.
    fn preview_masks(&self, px: crate::HsvColor) -> (bool, bool) {
        let consume = self.consume_preview.contains(px);
        let gain = px.s > 0.0 && self.gain_preview.contains(px);
        let mint = (90.0..=195.0).contains(&px.h_deg);
        (consume && (!gain || !mint), gain && (!consume || mint))
    }

    pub(crate) fn strip<'a>(&self, frame: &'a Frame, mapper: &ViewportMapper) -> Option<crate::region::Crop<'a>> {
        crate::turn_reader::energy_strip(frame, mapper, self.region, |p| {
            let (consume, gain) = self.preview_masks(p);
            self.remaining.contains(p) || self.track.contains(p) || consume || gain
        }).map(|(crop, _)| crop)
    }

    /// Returns exact percentage delta (`< 0` consumption, `> 0` gain, `0.0` neutral) only on an
    /// unambiguous left-to-right transition `[remaining][consume|gain]?[track]`.
    pub fn observe_delta_pct(&self, frame: &Frame, mapper: &ViewportMapper) -> Option<f32> {
        let crop = self.strip(frame, mapper)?;
        let rect = crop.rect();
        let y = rect.height / 2;
        #[derive(Clone, Copy, PartialEq, Eq)]
        enum Stage {
            Remaining,
            Preview,
            Track,
        }
        let mut stage = Stage::Remaining;
        let mut consume_px = 0u32;
        let mut gain_px = 0u32;
        let max_seam_run = (rect.width / 100).clamp(2, 4);
        let max_total_seam = max_seam_run * 2;
        let (mut seam_run, mut total_seam) = (0u32, 0u32);
        let mut bright_edge = true;
        for x in 0..rect.width {
            let px = hsv(crop.rgb(x, y));
            let rem = self.remaining.contains(px);
            let (con, gain) = self.preview_masks(px);
            // A recovery preview near full vitality is orange too. Only a new
            // warm fringe confined to the final seam can be the rounded cap.
            let cap = gain_px == 0 && rect.width - x <= max_seam_run
                && px.s < 0.45 && (px.h_deg <= 35.0 || px.h_deg >= 330.0);
            let trk = self.track.contains(px);
            match (rem, con, gain && !cap, trk) {
                (true, false, false, false) if stage == Stage::Remaining => seam_run = 0,
                (false, true, false, false)
                    if stage != Stage::Track && (gain_px == 0
                        || (bright_edge && gain_px <= max_seam_run
                            && total_seam + gain_px <= max_total_seam)) =>
                {
                    // A thin flash at the remaining/spend boundary can be as bright
                    // as a recovery. Exclude only that leading seam, never mixed bars.
                    total_seam += gain_px;
                    gain_px = 0;
                    seam_run = 0;
                    stage = Stage::Preview;
                    consume_px += 1;
                }
                (false, false, true, false)
                    if consume_px == 0 && matches!(stage, Stage::Remaining | Stage::Preview) =>
                {
                    seam_run = 0;
                    stage = Stage::Preview;
                    bright_edge &= px.v >= self.remaining.value[0];
                    gain_px += 1;
                }
                (false, false, false, true) => {
                    seam_run = 0;
                    stage = Stage::Track;
                }
                (false, false, false, false) => {
                    seam_run += 1;
                    total_seam += 1;
                    if seam_run > max_seam_run || total_seam > max_total_seam {
                        return None;
                    }
                }
                _ => return None,
            }
        }
        if total_seam == rect.width {
            return None;
        }
        let width = rect.width as f32;
        if consume_px > 0 {
            Some(-(consume_px as f32 * 100.0 / width))
        } else if gain_px > 0 {
            Some(gain_px as f32 * 100.0 / width)
        } else {
            Some(0.0)
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SelectedTileLayout {
    pub stat_gains: [Option<AnchoredRegion>; 5],
    pub skill_pt_gain: Option<AnchoredRegion>,
    pub gain_ink: Option<HsvRange>,
    pub fail_rate: Option<AnchoredRegion>,
    pub facility_level: Option<AnchoredRegion>,
    pub facility_level_header: Option<AnchoredRegion>,
    pub energy_preview: Option<EnergyPreviewBar>,
    pub partners: Vec<PartnerSlotLayout>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ObservedTileDetail {
    pub slot: usize,
    pub stat_gains: [Option<u16>; 5],
    pub skill_pt_gain: Option<u16>,
    pub fail_rate: Option<u8>,
    pub facility_level: Option<u8>,
    pub vital_delta_pct: Option<f32>,
    pub partners: Vec<ObservedPartner>,
}

/// The game caps the lower and the upper number of a gain at 100 each. A sparkle beside a
/// number can be read as one more digit.
const MAX_LABEL_GAIN: u16 = 100;

fn parse_gain(s: &str) -> Option<u16> {
    let clean = s.trim().strip_prefix('+').unwrap_or(s.trim());
    if clean.is_empty() || !clean.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    clean.parse().ok().filter(|&v| v <= MAX_LABEL_GAIN)
}

// A conflicting full-frame read must not be overwritten by a single ROI result.
fn unique_parsed<T>(
    ctx: &GainCtx<'_>,
    rect: uma_core::StageRect,
    parse: impl Fn(&str) -> Option<T>,
    if_absent: impl FnOnce() -> Option<T>,
) -> Option<T> {
    if !(0.0..=1.0).contains(&ctx.min_confidence) {
        return None;
    }
    let mut hits = ctx
        .boxes
        .iter()
        .filter(|b| b.centered_in(rect))
        .filter_map(|b| b.confident_text(ctx.min_confidence).and_then(&parse));
    let Some(first) = hits.next() else {
        return if_absent();
    };
    hits.next().is_none().then_some(first)
}

struct GainCtx<'a> {
    frame: &'a Frame,
    mapper: &'a ViewportMapper,
    gain_ink: Option<HsvRange>,
    boxes: &'a [OcrTextBox],
    ocr: Option<&'a crate::OcrEngine>,
    min_confidence: f32,
}

const PINK_BONUS_PILL_INK: HsvRange = HsvRange { hue_deg: [338.0, 24.0], saturation: [0.38, 1.0], value: [0.82, 1.0] };
const PINK_PILL_DIGIT_INK: HsvRange = HsvRange { hue_deg: [345.0, 20.0], saturation: [0.65, 1.0], value: [0.38, 0.78] };

/// A reading counts only with as many digits as are drawn. Otherwise the number is read once more
/// without anything beside it.
fn counted(ctx: &GainCtx<'_>, seen: Option<glyphs::Written>, read: impl FnOnce() -> Option<u16>) -> Option<u16> {
    let Some(seen) = seen else { return read() };
    let fits = |value: &u16| value.checked_ilog10().unwrap_or(0) + 1 == seen.digits;
    read().filter(fits).or_else(|| gain::at_place(ctx, seen.rect).filter(fits)).or_else(|| gain::drawn(ctx, &seen.picture).filter(fits))
}

/// The label behind a bonus has a warm line along both edges and white between them. Orange hair
/// has no such frame. Measured on 5776 labels, also on blurred ones.
fn label_drawn(crop: &crate::region::Crop<'_>, height: u32) -> bool {
    let width = crop.rect().width;
    let run = |rows: std::ops::Range<u32>, on: &dyn Fn([f32; 3]) -> bool| rows.map(|y| {
        (0..width).fold((0, 0), |(best, run), x| {
            let run = if on(crop.rgb(x, y)) { run + 1 } else { 0 };
            (best.max(run), run)
        }).0 * 100 / width
    }).max().unwrap_or(0);
    let warm = |rgb| { let c = hsv(rgb); (c.h_deg <= 60.0 || c.h_deg >= 335.0) && c.s >= 0.35 && c.v >= 0.85 };
    let white = |[r, g, b]: [f32; 3]| r.min(g).min(b) >= 215.0 && r.max(g).max(b) - r.min(g).min(b) <= 40.0;
    let (top, bottom) = (0..height * 45 / 100, height * 60 / 100..height);
    run(top.clone(), &warm) >= 30 && run(bottom, &warm) >= 38 && run(top, &white) >= 5
}

/// From 1000 on the `value` can be over 1200 with the gain, which puts an arrow before the number.
fn read_gain(
    region: Option<AnchoredRegion>,
    ctx: &GainCtx<'_>,
    panel_rendered: bool,
    value: Option<u16>,
) -> Option<u16> {
    let (may_lead, has_to_lead) = (value >= Some(1000), value >= Some(1200));
    let region = region?;
    let Some(ink) = ctx.gain_ink else {
        return sum_gain_boxes(region.pixels(ctx.mapper)?, ctx.boxes, ctx.min_confidence)
            .or_else(|| single_label(region.pixels(ctx.mapper)?, ctx.boxes, ctx.min_confidence).and_then(parse_gain));
    };
    let crop = region.crop(ctx.frame, ctx.mapper)?;
    let crect = crop.rect();
    let has_upper_band = (region.corners[3] - region.corners[1]) >= 0.055 && crect.height >= 24;
    let split_y = if has_upper_band {
        (crect.height * 58 / 100).clamp(1, crect.height)
    } else {
        0
    };
    let upper_top = if has_upper_band { (crect.height * 18 / 100).min(split_y.saturating_sub(1)) } else { 0 };
    let lower_h = crect.height - split_y;
    let (mut p_count, mut pd_count, mut o_count) = (0u32, 0u32, 0u32);
    let mut p_cols = vec![(0u32, split_y.max(1), 0u32); crect.width as usize];
    let mut pd_cols = vec![(0u32, split_y.max(1), 0u32); crect.width as usize];
    let mut o_cols = vec![(0u32, lower_h.max(1), 0u32); crect.width as usize];
    let (x_min, x_max, pd_min_y) = (crect.width * 12 / 100, crect.width * 88 / 100, (crect.height * 20 / 100).min(split_y));
    for y in 0..crect.height {
        for x in 0..crect.width {
            let c = hsv(crop.rgb(x, y));
            if has_upper_band && y < split_y {
                if PINK_BONUS_PILL_INK.contains(c) {
                    p_count += 1;
                    let col = &mut p_cols[x as usize];
                    *col = (col.0 + 1, col.1.min(y), col.2.max(y));
                }
                if y >= pd_min_y && x >= x_min && x <= x_max && PINK_PILL_DIGIT_INK.contains(c) {
                    pd_count += 1;
                    let col = &mut pd_cols[x as usize];
                    *col = (col.0 + 1, col.1.min(y), col.2.max(y));
                }
                continue;
            }
            let ly = y - split_y;
            if ink.contains(c) {
                o_count += 1;
                let col = &mut o_cols[x as usize];
                *col = (col.0 + 1, col.1.min(ly), col.2.max(ly));
            }
        }
    }
    let upper_area = crect.width.saturating_mul(split_y);
    let lower_area = crect.width.saturating_mul(if has_upper_band { lower_h } else { crect.height });
    let has_upper_label = has_upper_band && p_count > 0 && p_count.saturating_mul(20) >= upper_area;
    let has_orange = o_count > 0 && o_count.saturating_mul(200) >= lower_area;

    let upper_rect = uma_core::StageRect { x: crect.x, y: crect.y + upper_top, width: crect.width, height: split_y.saturating_sub(upper_top).max(1) };
    let lower_rect = if has_upper_band && lower_h > 0 {
        uma_core::StageRect { x: crect.x, y: crect.y + split_y, width: crect.width, height: lower_h }
    } else {
        crect
    };
    let over1200 = |rect| may_lead.then(|| over1200_gold_rois(ctx.frame, rect, false)).flatten();
    let over1200_lower = over1200(lower_rect);
    let unit = ctx.mapper.stage.width as f32 / 720.0;
    let upper_bounds = || {
        ink_bounds(&pd_cols, pd_count, split_y)
            .or_else(|| ink_bounds(&p_cols, p_count, split_y))
            .map(|(x0, y0, x1, y1)| (x0, y0.saturating_sub(upper_top), x1, y1.saturating_sub(upper_top)))
    };
    let lower_bounds = || has_orange.then(|| ink_bounds(&o_cols, o_count, lower_rect.height)).flatten();

    let upper = || ocr_tight_band(ctx, upper_rect, upper_bounds(), true, over1200(upper_rect))
        .or_else(|| gain::at_fixed_place(ctx, upper_rect, false))
        .or_else(|| gain::at_fixed_place(ctx, upper_rect, true).filter(|_| may_lead));
    let lower = || ocr_tight_band(ctx, lower_rect, lower_bounds(), true, over1200_lower)
        .or_else(|| gain::at_fixed_place(ctx, lower_rect, true).filter(|_| may_lead));
    let upper = || counted(ctx, glyphs::written(ctx.frame, upper_rect, unit, &glyphs::UPPER, has_to_lead), upper);
    let lower = || counted(ctx, glyphs::written(ctx.frame, lower_rect, unit, &glyphs::LOWER, has_to_lead), lower);
    if has_upper_band {
        // The heading below reaches into the lower row. It is purple, orange, blue or teal, and hair
        // has these colours too, so colour is no proof of a number. A place counts as empty only when
        // nothing in it looks like one. Anything unclear stays unknown until a better picture.
        // While a page comes into focus its plus cannot be seen yet, but its number may be read.
        // However unsure, that reading speaks against an empty place. It never gives the value.
        let blurred = |rect| ctx.boxes.iter().any(|b| b.centered_in(rect)
            && b.text.trim().strip_prefix('+').is_some_and(|n| !n.is_empty() && n.bytes().all(|d| d.is_ascii_digit())));
        // A badge can cover the plus of a bonus. Its label then still says that it has to be read.
        let bonus = match glyphs::place(ctx.frame, upper_rect, unit, &glyphs::UPPER) {
            glyphs::Place::Empty if has_upper_label && label_drawn(&crop, split_y) => Some(upper()?),
            glyphs::Place::Number | glyphs::Place::Unclear => Some(upper()?),
            glyphs::Place::Empty if !blurred(upper_rect) => None,
            _ => return None,
        };
        let base = match glyphs::place(ctx.frame, lower_rect, unit, &glyphs::LOWER) {
            glyphs::Place::Number => Some(lower()?),
            glyphs::Place::Empty if !blurred(lower_rect) => None,
            _ => return None,
        };
        return match (bonus, base) {
            (None, None) => panel_rendered.then_some(0),
            (None, Some(base)) => Some(base.saturating_add(blue_upper_bonus(ctx, upper_rect, may_lead)?)),
            (Some(bonus), None) => Some(bonus),
            (Some(bonus), Some(base)) => Some(bonus.saturating_add(base)),
        };
    }
    match has_orange || over1200_lower.is_some() {
        true => lower(),
        false => {
            // The status header (including its icon) can enter the last row
            // of this band after rounding. A verified heading in the same
            // column bounds the blank check. Faint ink above it still vetoes.
            let bottom = crect.y + crect.height;
            let header = ctx.boxes.iter().find_map(|b| {
                let r = b.rect_px;
                let cx = r.x + r.width / 2;
                ((crect.x..crect.x + crect.width).contains(&cx)
                    && r.y < bottom && r.y + r.height > bottom
                    && matches!(b.confident_text(ctx.min_confidence),
                        Some("速度" | "耐力" | "力量" | "毅力" | "智力" | "技能点数")))
                    .then_some(r.y)
            });
            let has_ocr = ctx.boxes.iter().any(|b| b.centered_in(crect)
                && b.rect_px.y < header.unwrap_or(bottom) && !b.text.trim().is_empty());
            sum_gain_boxes(crect, ctx.boxes, ctx.min_confidence)
                .or_else(|| single_label(crect, ctx.boxes, ctx.min_confidence).and_then(parse_gain))
                .or_else(|| (panel_rendered && !has_ocr).then_some(0))
        }
    }
}

/// Same-frame evidence and active scenario geometry used to inspect a training tile.
#[derive(Clone, Copy)]
pub struct TilePartnerRefs<'a> {
    pub rows: &'a [crate::RowBand],
    pub deck_vectors: &'a [Option<Vec<f32>>; 6],
    pub npc_vectors: &'a [Option<Vec<f32>>; 2],
    pub ocr: Option<&'a crate::OcrEngine>,
    pub five_status: [Option<u16>; 5],
}

/// Portraits stand from the top down without a gap, so one that is seen proves those above it.
/// The hint mark of a portrait jumps over the bond bar above it, which alone shows an unknown one.
fn observe_partners(
    frame: &Frame, mapper: &ViewportMapper, slots: &[PartnerSlotLayout], refs: TilePartnerRefs<'_>,
) -> Vec<ObservedPartner> {
    let look = |slot, occupied| inspect_partner(frame, mapper, slot, refs.deck_vectors, refs.npc_vectors, occupied);
    let mut seen: Vec<_> = slots.iter().map(|slot| look(slot, false)).collect();
    seen.truncate(seen.iter().rposition(Option::is_some).map_or(0, |last| last + 1));
    seen.into_iter().zip(slots).filter_map(|(partner, slot)| partner.or_else(|| look(slot, true))).collect()
}

pub fn observe_selected_tile(
    slot: usize,
    frame: &Frame,
    mapper: &ViewportMapper,
    layout: &SelectedTileLayout,
    boxes: &[OcrTextBox],
    min_confidence: f32,
    refs: TilePartnerRefs<'_>,
) -> ObservedTileDetail {
    let gain_ctx = GainCtx {
        frame,
        mapper,
        gain_ink: layout.gain_ink,
        boxes,
        ocr: refs.ocr,
        min_confidence,
    };
    let (fail_rate, facility_level) = risk::observe(&gain_ctx, refs.rows, slot, layout);
    let panel_rendered = fail_rate.is_some()
        && (layout.facility_level.is_none() || facility_level.is_some());
    let gain = |region, value| read_gain(region, &gain_ctx, panel_rendered, value);
    let (stat_gains, skill_pt_gain) = std::thread::scope(|scope| {
        let stats: [_; 5] = std::array::from_fn(|i| {
            scope.spawn(move || gain(layout.stat_gains[i], refs.five_status[i]))
        });
        let points = gain(layout.skill_pt_gain, None);
        (stats.map(|job| job.join().expect("gain reader")), points)
    });
    let vital_delta_pct = layout
        .energy_preview
        .as_ref()
        .and_then(|bar| bar.observe_delta_pct(frame, mapper));
    let partners = observe_partners(frame, mapper, &layout.partners, refs);

    ObservedTileDetail {
        slot,
        stat_gains,
        skill_pt_gain,
        fail_rate,
        facility_level,
        vital_delta_pct,
        partners,
    }
}

#[test]
fn preview_masks_partition_the_calibrated_pulse() {
    let layouts: serde_json::Value = serde_json::from_str(include_str!(
        "../../../resources/vision_refs/control_layouts.json"
    )).unwrap();
    let bar: EnergyPreviewBar = serde_json::from_value(
        layouts["training"]["selected_tile"]["energy_preview"].clone()
    ).unwrap();
    // Exercise every integer hue at both edges and inside the overlapping S/V band.
    for h in 0..360 {
        for s in [0.45, 0.5, 0.599] {
            for v in [0.62, 0.70, 0.779] {
                let px = crate::HsvColor { h_deg: h as f32, s, v };
                let (consume, gain) = bar.preview_masks(px);
                assert!(consume ^ gain, "{px:?}");
            }
        }
    }
}

#[cfg(test)]
#[path = "training_scan_tests.rs"]
mod tests;
