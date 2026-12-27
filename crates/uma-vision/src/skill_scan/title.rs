//! Read the text and the thin circular grade glyph independently.
use crate::{OcrEngine, OcrTextBox, region::Crop};
use uma_core::{Frame, StageRect};

/// The detector may return the grade and the stem as adjacent boxes.
pub(super) fn line(parts: &[&OcrTextBox]) -> Option<(String, f32, StageRect)> {
    let mut rect = parts.first()?.rect_px;
    let mut text = String::new();
    let mut confidence = 1.0_f32;
    for b in parts {
        let r = b.rect_px;
        let end = rect.x + rect.width;
        let bottom = rect.y + rect.height;
        if r.x > end + rect.height || r.y >= bottom || r.y + r.height <= rect.y {
            return None;
        }
        text.push_str(b.confident_text(super::TITLE_MIN_CONFIDENCE)?);
        confidence = confidence.min(b.confidence);
        rect.y = rect.y.min(r.y);
        rect.height = bottom.max(r.y + r.height) - rect.y;
        rect.width = end.max(r.x + r.width) - rect.x;
    }
    Some((text, confidence, rect))
}

/// Include the next character cell when the line detector drops the suffix.
fn split_ring(frame: &Frame, mut rect: StageRect) -> Option<(StageRect, char)> {
    rect.width = (rect.width + rect.height).min(frame.width.checked_sub(rect.x)?);
    let crop = Crop::new(frame, rect)?;
    let strong = |x, y| {
        let [r, g, b] = crop.rgb(x, y);
        // Selection dims the entire card. Chroma relative to the dominant
        // channel is invariant under that shading, unlike an absolute delta.
        r > g && g > b && r - b >= 0.17 * r && g < 182.0
    };
    // Preserve the strong-ink seed, then reconstruct anti-aliased strokes
    // from the local peak. At small sizes the ring is only one pixel thick.
    let seed = (0..rect.width).rev().find(|&x| (0..rect.height).any(|y| strong(x, y)))?;
    let chroma = |x, y| {
        let [r, g, b] = crop.rgb(x, y);
        if r > g && g > b { (r - b) / r } else { 0.0 }
    };
    let peak = (seed.saturating_sub(rect.height / 3)..=seed)
        .flat_map(|x| (0..rect.height).map(move |y| chroma(x, y)))
        .fold(0.0_f32, f32::max);
    let ink = |x, y| chroma(x, y) * 3.0 >= peak;
    let occupied = |x| (0..rect.height).any(|y| ink(x, y));
    let right = (0..rect.width).rev().find(|&x| occupied(x))?;
    let left = (0..right).rev().find(|&x| !occupied(x))? + 1;
    let width = right + 1 - left;
    if width < 8 || width * 10 < rect.height * 4 || width * 10 > rect.height * 9 {
        return None;
    }
    let mut rows = (0..rect.height).filter(|&y| (left..=right).any(|x| ink(x, y)));
    let top = rows.next()?;
    let bottom = rows.next_back()?;
    let height = bottom + 1 - top;
    if width.abs_diff(height) * 5 > width || top == 0 || bottom + 1 == rect.height || right + 1 == rect.width {
        return None;
    }
    let mut outer = 0u16;
    let mut inner = 0u8;
    for y in top..=bottom {
        for x in left..=right {
            if !ink(x, y) {
                continue;
            }
            let dx = (2 * x) as f32 - (left + right) as f32;
            let dy = (2 * y) as f32 - (top + bottom) as f32;
            let radius = (dx / width as f32).hypot(dy / height as f32);
            let sector = dy.atan2(dx) / std::f32::consts::FRAC_PI_4;
            if (0.76..=1.10).contains(&radius) {
                outer |= 1 << ((sector * 2.0).round() as i32).rem_euclid(16);
            } else if (0.31..0.67).contains(&radius) {
                inner |= 1 << (sector.round() as i32).rem_euclid(8);
            } else if !(0.67..0.76).contains(&radius) {
                return None;
            }
        }
    }
    let grade = match (outer, inner) {
        (u16::MAX, 0) => '○',
        (u16::MAX, u8::MAX) => '◎',
        _ => return None,
    };
    // Normalize the stem crop by its own ink height. The full-line detector
    // includes different amounts of whitespace as the same card scrolls.
    let left_ink = (0..left).find(|&x| (0..rect.height).any(|y| strong(x, y)))?;
    let mut lines = (0..rect.height).filter(|&y| (left_ink..left).any(|x| strong(x, y)));
    let first = lines.next()?;
    let last = lines.next_back()?;
    let h = last + 1 - first;
    let x = (rect.x + left_ink).saturating_sub(h / 2);
    let y = (rect.y + first).saturating_sub(h / 3);
    let stem = StageRect {
        x,
        y,
        width: rect.x + left - x,
        height: (rect.y + last + 1 + h / 3).min(frame.height) - y,
    };
    Some((stem, grade))
}

/// Read one physical card title. The visual reference provides a name
/// candidate even when the detector omits the box; it never supplies a grade.
pub fn read_skill_title(
    frame: &Frame,
    band: StageRect,
    boxes: &[OcrTextBox],
    ocr: Option<&OcrEngine>,
    index: Option<&super::SkillTitleIndex>,
) -> Option<(String, f32)> {
    let mut hits: Vec<_> = boxes.iter().filter(|b| b.centered_in(band)).collect();
    hits.sort_by_key(|b| b.rect_px.x);
    if hits.iter().any(|b| b.confident_text(super::TITLE_MIN_CONFIDENCE).is_some()) {
        return verify(frame, ocr, index, line(&hits)?);
    }
    // A region with no legible box can still be anchored by the card. The
    // index and a new recognition of the cropped stem must agree below.
    let rect = super::signatures::stem_bounds(frame, band)?;
    let pad = rect.height / 4;
    let (x, y) = (rect.x.saturating_sub(pad), rect.y.saturating_sub(pad));
    let padded = StageRect {
        x,
        y,
        width: (rect.x + rect.width + pad).min(frame.width) - x,
        height: (rect.y + rect.height + pad).min(frame.height) - y,
    };
    let candidate = index?.recognize(frame, padded)?;
    verify(frame, ocr, index, (candidate.to_owned(), 0.0, padded))
}

pub(super) fn verify(
    frame: &Frame,
    ocr: Option<&OcrEngine>,
    index: Option<&super::SkillTitleIndex>,
    (mut text, confidence, rect): (String, f32, StageRect),
) -> Option<(String, f32)> {
    let Some(engine) = ocr else { return (confidence > 0.0).then_some((text, confidence)) };
    if text.ends_with(['〇', '◯']) {
        text.pop();
        text.push('○');
    }
    let ring = split_ring(frame, rect);
    let declared = text.chars().next_back().filter(|c| matches!(c, '○' | '◎'));
    let grade = ring.map(|(_, grade)| grade);
    if declared.is_some() && declared != grade || grade.is_some() && text.ends_with(['×', '✕', '✖']) {
        return None;
    }
    let roi = ring.map_or(rect, |(stem, _)| stem);
    // A ring is sometimes transcribed as a Latin symbol. Only discard that
    // token after measuring the ring; the stem must still pass a separate read.
    let expected = if grade.is_some() {
        text.strip_suffix(['○', '◎', '@', '＠', 'O', 'o', '0']).unwrap_or(&text)
    } else {
        &text
    };
    let candidate = index.and_then(|index| index.recognize(frame, rect));
    // The recognizer never prints 踌躇: 领跑踌躇 reads as a sure 领跑. The index saw
    // the strokes of the whole title and the text proves the rest of it.
    if let Some(name) = candidate.filter(|s| confidence >= 0.90 && s.strip_suffix("踌躇") == Some(expected)) {
        return Some((name.to_owned(), confidence));
    }
    let conflict = candidate.is_some_and(|s| s != expected);
    if confidence >= 0.90 {
        if conflict {
            return None;
        }
        if declared == grade {
            return Some((text, confidence));
        }
    }
    // Only a matching independent crop can recover a dropped ring or replace
    // weak OCR with the reference candidate. Keep its measured confidence.
    if let Ok(Some(hit)) = engine.recognize_roi(frame, roi)
        && let Some(second) = hit.confident_text(0.90)
    {
        let mut name = second.split_whitespace().collect::<String>();
        if name == candidate.unwrap_or(expected) {
            if let Some(grade) = grade {
                name.push(grade);
            }
            return Some((name, hit.confidence));
        }
    }
    (confidence > 0.0 && grade.is_none() && !conflict).then_some((text, confidence))
}
