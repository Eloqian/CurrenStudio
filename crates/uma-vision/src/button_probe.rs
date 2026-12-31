//! Cold button evidence in normalized scene regions. Slot indices retain their layout order.
use crate::{
    AnchoredRegion, HsvRange, OcrTextBox,
    color_probe::{hsv, samples},
    ocr::{line_label, single_label},
};
use serde::{Deserialize, Serialize};
use uma_core::{Frame, StageRect, ViewportMapper};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ButtonSpec {
    pub region: AnchoredRegion,
    pub background: HsvRange,
    /// Minimum fraction of sampled pixels matching the background, in (0, 1].
    pub min_coverage: f32,
    /// Minimum sampled luminance span, in (0, 1].
    pub min_contrast: f32,
    /// When present, require one confident OCR box with this exact trimmed label.
    #[serde(default)]
    pub expected_label: Option<String>,
}

#[derive(Debug, PartialEq)]
pub struct ButtonHit {
    pub bounds_px: StageRect,
    pub tap_center: (u32, u32),
    pub label: Option<String>,
}

pub fn probe_button(
    frame: &Frame,
    mapper: &ViewportMapper,
    spec: &ButtonSpec,
    boxes: &[OcrTextBox],
    min_confidence: f32,
) -> Option<ButtonHit> {
    probe_button_with_ocr(frame, mapper, spec, boxes, None, min_confidence)
}

fn matches_expected_label(actual: &str, expected: &str) -> bool {
    let trimmed = expected.trim();
    actual == trimmed
        || (!trimmed.is_ascii()
            && actual.split_whitespace().collect::<String>()
                == trimmed.split_whitespace().collect::<String>())
}

/// Like `probe_button`, falling back to a single tight `recognize_roi` when `boxes` is empty.
pub fn probe_button_with_ocr(
    frame: &Frame,
    mapper: &ViewportMapper,
    spec: &ButtonSpec,
    boxes: &[OcrTextBox],
    ocr: Option<&crate::OcrEngine>,
    min_confidence: f32,
) -> Option<ButtonHit> {
    if ![spec.min_coverage, spec.min_contrast]
        .iter()
        .all(|&v| v > 0.0 && v <= 1.0)
    {
        return None;
    }
    let crop = spec.region.crop(frame, mapper)?;
    let bounds_px = crop.rect();
    let mut matching = 0;
    let mut total = 0;
    let (mut low, mut high) = (1.0f32, 0.0f32);
    for rgb in samples(&crop) {
        matching += usize::from(spec.background.contains(hsv(rgb)));
        total += 1;
        let [r, g, b] = rgb;
        let luma = (0.299 * r + 0.587 * g + 0.114 * b) / 255.0;
        low = low.min(luma);
        high = high.max(luma);
    }
    if (matching as f32) < spec.min_coverage * total as f32 || high - low < spec.min_contrast {
        return None;
    }
    let roi_box;
    let mut label = single_label(bounds_px, boxes, min_confidence);
    if spec.expected_label.is_some()
        && boxes.is_empty()
        && label.is_none()
        && let Some(engine) = ocr
    {
        let inner = crate::AnchoredRegion {
            corners: {
                let [l, t, r, b] = spec.region.corners;
                let (mw, mh) = ((r - l) * 0.12, (b - t) * 0.20);
                [l + mw, t + mh, r - mw, b - mh]
            },
            zone: spec.region.zone,
        };
        let is_ink = |c: crate::HsvColor| {
            if spec.background.saturation[0] < 0.25 {
                c.v <= 0.65 && c.s <= 0.72
            } else {
                c.s <= 0.25 && c.v >= 0.82
            }
        };
        let tight = crate::turn_reader::tight_ink_rect(frame, mapper, inner, 0.35, 0.28, is_ink);
        for roi in tight.into_iter().chain(std::iter::once(bounds_px)) {
            if let Ok(Some(hit)) = engine.recognize_roi(frame, roi)
                && let Some(txt) = hit.confident_text(min_confidence)
                && spec
                    .expected_label
                    .as_ref()
                    .is_some_and(|e| matches_expected_label(txt, e))
            {
                roi_box = hit;
                label = roi_box.confident_text(min_confidence);
                break;
            }
        }
    }
    // One label is sometimes detected as two pieces: 商 + 量.
    let joined;
    if label.is_none() && spec.expected_label.is_some() {
        let mut parts: Vec<_> = boxes.iter().filter(|b| b.centered_in(bounds_px))
            .filter_map(|b| Some((b.rect_px.x, b.confident_text(min_confidence)?))).collect();
        parts.sort_by_key(|&(x, _)| x);
        joined = parts.into_iter().map(|(_, text)| text).collect::<String>();
        label = Some(&joined);
    }
    if spec
        .expected_label
        .as_ref()
        .is_some_and(|e| {
            !label.is_some_and(|txt| matches_expected_label(txt, e))
                && !line_label(bounds_px, boxes, min_confidence)
                    .is_some_and(|txt| matches_expected_label(&txt, e))
        })
    {
        return None;
    }
    Some(ButtonHit {
        bounds_px,
        tap_center: (
            bounds_px.x + bounds_px.width / 2,
            bounds_px.y + bounds_px.height / 2,
        ),
        label: label.map(str::to_owned),
    })
}

#[derive(Debug, PartialEq)]
pub struct ConfirmCancelModal {
    pub confirm: ButtonHit,
    pub cancel: ButtonHit,
}

pub fn probe_confirm_cancel_modal(
    frame: &Frame,
    mapper: &ViewportMapper,
    confirm: &ButtonSpec,
    cancel: &ButtonSpec,
    boxes: &[OcrTextBox],
    min_confidence: f32,
) -> Option<ConfirmCancelModal> {
    let confirm = probe_button(frame, mapper, confirm, boxes, min_confidence)?;
    let cancel = probe_button(frame, mapper, cancel, boxes, min_confidence)?;
    let (a, b) = (confirm.bounds_px, cancel.bounds_px);
    let separate = a.x + a.width <= b.x
        || b.x + b.width <= a.x
        || a.y + a.height <= b.y
        || b.y + b.height <= a.y;
    separate.then_some(ConfirmCancelModal { confirm, cancel })
}

pub fn probe_slot_grid(
    frame: &Frame,
    mapper: &ViewportMapper,
    slots: &[ButtonSpec],
    boxes: &[OcrTextBox],
    min_confidence: f32,
) -> Vec<Option<ButtonHit>> {
    slots
        .iter()
        .map(|spec| probe_button(frame, mapper, spec, boxes, min_confidence))
        .collect()
}

/// A catalog ordinal and its original physical slot. A missing label never
/// changes either index or the observed tap target.
#[derive(Debug, PartialEq)]
pub struct EventChoiceRow {
    pub slot: usize,
    pub ordinal: i64,
    pub tap: (i32, i32),
    pub label: Option<String>,
    /// The entire line including weak fragments. Dropping a prefix can change which event it belongs to.
    pub text: String,
}

/// `complete_span` is the independently verified range of physical rows.
/// Pass None for clipped, scrolling, or unverified layouts. Never derive the
/// span from the first and last successful button probes.
pub fn event_choice_rows(
    hits: &[Option<ButtonHit>],
    complete_span: Option<std::ops::Range<usize>>,
    boxes: &[OcrTextBox],
    min_confidence: f32,
) -> Option<Vec<EventChoiceRow>> {
    let span = complete_span?;
    if !(1..=5).contains(&span.len())
        || span.end > hits.len()
        || hits[..span.start].iter().chain(&hits[span.end..]).any(Option::is_some)
    {
        return None;
    }
    let mut rows = Vec::with_capacity(span.len());
    let mut bottom = 0;
    for (ordinal, slot) in span.enumerate() {
        let hit = hits[slot].as_ref()?;
        if hit.bounds_px.y < bottom {
            return None;
        }
        bottom = hit.bounds_px.y.checked_add(hit.bounds_px.height)?;
        let mut parts: Vec<_> = boxes
            .iter()
            .filter(|b| b.centered_in(hit.bounds_px))
            .collect();
        parts.sort_by_key(|b| (b.rect_px.y, b.rect_px.x));
        let label: String = parts.iter().filter_map(|b| b.confident_text(min_confidence)).collect();
        let text = parts.iter().map(|b| b.text.trim()).collect();
        rows.push(EventChoiceRow {
            slot,
            ordinal: ordinal as i64,
            tap: (
                hit.tap_center.0.try_into().ok()?,
                hit.tap_center.1.try_into().ok()?,
            ),
            label: (!label.is_empty()).then_some(label),
            text,
        });
    }
    Some(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_weak_word_cannot_turn_an_answer_into_another_events_shorter_line() {
        let hits = [Some(ButtonHit {
            bounds_px: StageRect { x: 10, y: 20, width: 220, height: 40 }, tap_center: (120, 40), label: None,
        })];
        let text = |x, value: &str, confidence| OcrTextBox {
            text: value.into(), confidence, rect_px: StageRect { x, y: 26, width: 22, height: 24 },
        };
        let boxes = [text(55, "三冠路线", 0.99), text(15, "走", 0.84)];
        let rows = event_choice_rows(&hits, Some(0..1), &boxes, 0.90).unwrap();
        assert_eq!(rows[0].text, "走三冠路线");
        assert_eq!(rows[0].label.as_deref(), Some("三冠路线"));
    }
}
