use super::measure;
use crate::AnchoredRegion;
use crate::color_probe::{HsvRange, hsv, samples};
use crate::structural_screen::probe_event_choice_span;
use uma_core::{AnchorZone, Frame, ViewportMapper};

pub(crate) const SLOT_A: [f64; 4] = [0.752, 0.940, 0.812, 0.968];
pub(crate) const SLOT_B: [f64; 4] = [0.875, 0.940, 0.935, 0.968];

/// The films between arena races have the same button, higher up.
pub(crate) const SLOT_ARENA: [f64; 4] = [0.886, 0.902, 0.946, 0.930];

pub(crate) fn skip_icon(frame: &Frame, mapper: &ViewportMapper) -> Option<(i32, i32)> {
    skip_icon_at(frame, mapper, SLOT_B)
}

pub(crate) fn skip_icon_at(frame: &Frame, mapper: &ViewportMapper, slot: [f64; 4]) -> Option<(i32, i32)> {
    let icon = measure(frame, mapper, slot, AnchorZone::Bottom)?;
    ((0.45..=0.72).contains(&icon.white)
        && icon.brown >= 0.25
        && icon.bright_green < 0.05)
        .then_some(icon.center)
}

pub fn probe_cutscene_skip(frame: &Frame, mapper: &ViewportMapper) -> Option<(i32, i32)> {
    let icon = skip_icon(frame, mapper)?;
    (measure(frame, mapper, SLOT_A, AnchorZone::Bottom)?.white < 0.20).then_some(icon)
}

pub fn probe_dialogue_bubble(frame: &Frame, mapper: &ViewportMapper) -> Option<(i32, i32)> {
    let (bar, dimmed) = super::career_bar::read_career_bar(frame, mapper)?;
    dialogue_with_bar(frame, mapper, bar, dimmed)
}

/// Animation of the arrow or the speaker does not change the dialogue page.
/// Compare the readable body only, independent of OCR line breaks and punctuation.
pub fn dialogue_page(mapper: &ViewportMapper, boxes: &[crate::OcrTextBox]) -> Option<u64> {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let body = AnchoredRegion { corners: [0.08, 0.76, 0.90, 0.86], zone: AnchorZone::Scale }
        .pixels(mapper)?;
    let mut page = DefaultHasher::new();
    let mut seen = false;
    for line in boxes.iter().filter(|b| b.centered_in(body)) {
        for c in line.confident_text(0.85)?.chars().filter(|c| c.is_alphanumeric()) {
            c.hash(&mut page);
            seen = true;
        }
    }
    seen.then(|| page.finish())
}

pub(super) fn dialogue_with_bar(
    frame: &Frame, mapper: &ViewportMapper, bar: Option<super::CareerBarChrome>, dimmed: bool,
) -> Option<(i32, i32)> {
    let active = bar.is_some_and(|b| b.active_log_menu);
    if !active && !dimmed {
        return None;
    }
    let scale = |roi| measure(frame, mapper, roi, AnchorZone::Scale);
    let bubble = scale([0.08, 0.76, 0.90, 0.86])?;
    if bubble.white < 0.60 || bubble.bright_green >= 0.08 || probe_event_choice_span(frame, mapper).is_some() {
        return None;
    }
    // A light background above the text can be a stat animation or a choice.
    // Only the explicit advance marker can identify the former on its own.
    let ordinary = active && scale([0.032, 0.618, 0.968, 0.682])?.white < 0.50;
    (ordinary || has_advance_marker(frame, mapper)).then_some(bubble.center)
}

/// Inheritance dims the log and menu. The bubble itself stays interactive:
/// its mint rim crosses the wide head of a downward arrow with a narrow tip.
fn has_advance_marker(frame: &Frame, mapper: &ViewportMapper) -> bool {
    const MINT: HsvRange =
        HsvRange { hue_deg: [140., 170.], saturation: [0.22, 1.], value: [0.64, 1.] };
    let mint = |corners| {
        let crop = AnchoredRegion { corners, zone: AnchorZone::Scale }.crop(frame, mapper)?;
        let count = samples(&crop).filter(|&p| MINT.contains(hsv(p))).count();
        Some(count as f32 / super::SAMPLES_TOTAL)
    };
    mint([0.18, 0.884, 0.80, 0.890]).is_some_and(|v| v >= 0.18)
        && mint([0.850, 0.881, 0.882, 0.886]).is_some_and(|v| v >= 0.75)
        && mint([0.863, 0.892, 0.870, 0.897]).is_some_and(|v| v >= 0.75)
        && mint([0.840, 0.892, 0.892, 0.897]).is_some_and(|v| v < 0.55)
}
