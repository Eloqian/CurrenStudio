//! Jewels on the single-race reward page. Read only the row under 获得道具.
use crate::{AnchoredRegion, OcrEngine, OcrTextBox, color_probe::hsv, region::Crop};
use uma_core::{AnchorZone, Frame, StageRect, ViewportMapper};

/// The title can move as the reward list scrolls. Its decoration, the balance
/// and the separate bonus row are never part of the prize.
pub fn observed_jewels(
    frame: &Frame,
    mapper: &ViewportMapper,
    boxes: &[OcrTextBox],
    confidence: f32,
    ocr: Option<&OcrEngine>,
) -> Option<u16> {
    let region = |corners| {
        AnchoredRegion {
            corners,
            zone: AnchorZone::Scale,
        }
        .pixels(mapper)
    };
    let heading = region([0.025, 0.48, 0.22, 0.74])?;
    let mut labels = boxes
        .iter()
        .filter(|b| b.centered_in(heading) && b.confident_text(confidence) == Some("获得道具"));
    let title = labels.next()?.rect_px;
    let rank = region([0.79, 0.32, 0.98, 0.41])?;
    let concert = region([0.12, 0.91, 0.46, 0.98])?;
    if labels.next().is_some()
        || !boxes.iter().any(|b| match b.confident_text(confidence) {
            Some("排名表") => b.centered_in(rank),
            Some("前往演出") => b.centered_in(concert),
            _ => false,
        })
    {
        return None;
    }
    // CN clear and rain reward frames: square cells occupy 1/6 of stage width,
    // left margin 5%, pitch 18.61%, top 5.14% below the heading centre.
    let s = mapper.stage;
    let px = |ratio: f64| (ratio * f64::from(s.width)).round() as u32;
    let side = px(1. / 6.);
    let top = title.y + title.height / 2 + px(0.0514);
    if top + side > s.y + s.height * 88 / 100 {
        return None;
    }
    let mut total = 0u16;
    for i in 0..5 {
        let cell = Crop::new(
            frame,
            StageRect {
                x: s.x + px(0.05 + f64::from(i) * 0.1861),
                y: top,
                width: side,
                height: side,
            },
        )?;
        if jewel(&cell) {
            total = total.checked_add(quantity(frame, &cell, boxes, confidence, ocr)?)?;
        }
    }
    (total > 0).then_some(total)
}

/// Measured on the CN home jewel scaled into the reward cells. Green leaves
/// above yellow and orange facets, then cyan and blue at the lower left.
/// The rainbow support-point ticket has a cyan face without the orange facet.
fn jewel(cell: &Crop<'_>) -> bool {
    let mut hits = [0; 5];
    for y in 2..21 {
        for x in 5..20 {
            let c = hsv(cell.sample(x, y, 24, 24));
            if c.s < 0.35 || c.v < 0.63 {
                continue;
            }
            match (x, y, c.h_deg) {
                (11..=19, 2..=7, 78.0..=132.0) => hits[0] += 1,
                (6..=13, 7..=13, 35.0..=75.0) => hits[1] += 1,
                (11..=17, 9..=15, 0.0..=34.0) => hits[2] += 1,
                (5..=11, 13..=19, 155.0..=201.0) => hits[3] += 1,
                (8..=14, 13..=19, 202.0..=264.0) => hits[4] += 1,
                _ => {}
            }
        }
    }
    hits.into_iter()
        .zip([4, 9, 4, 2, 2])
        .all(|(n, min)| n >= min)
}

fn number(text: &str, digits: usize) -> Option<u16> {
    let text = text.trim();
    (text.len() == digits && !text.starts_with('0') && text.bytes().all(|b| b.is_ascii_digit()))
        .then(|| text.parse().ok())?
}

fn quantity(
    frame: &Frame,
    cell: &Crop<'_>,
    boxes: &[OcrTextBox],
    confidence: f32,
    ocr: Option<&OcrEngine>,
) -> Option<u16> {
    let (line, digits) = amount_line(cell)?;
    // A short fragment can be certain yet omit a digit. Only compare
    // complete readings, with the number of digits the ink shows.
    let mut seen = boxes
        .iter()
        .filter(|b| b.centered_in(line))
        .filter_map(|b| b.confident_text(confidence))
        .filter_map(|text| number(text.strip_prefix(['x', 'X', '×']).unwrap_or(text), digits));
    if let Some(value) = seen.next() {
        return seen.next().is_none().then_some(value);
    }
    // Full-frame detection often skips a short ×2, or is unsure of the ×.
    // The measured ink columns separate the digits from it without presuming a count.
    let read = ocr?.recognize_roi(frame, line).ok()??;
    number(read.confident_text(confidence)?, digits)
}

/// On the native shoe, coin and support-point cards the brown quantity has
/// disjoint glyphs. Require its leading cross and a right-aligned digit run.
fn amount_line(cell: &Crop<'_>) -> Option<(StageRect, usize)> {
    let rect = cell.rect();
    let px = |percent| rect.width * percent / 100;
    let ink = |x, y| {
        let [r, g, b] = cell.rgb(x, y);
        (100.0..160.0).contains(&r)
            && (45.0..95.0).contains(&g)
            && b < 55.
            && r > g + 33.
            && g > b + 20.
    };
    let mut spans = Vec::new();
    let mut start = None;
    for x in px(8)..px(97) {
        let count = (px(68)..px(94)).filter(|&y| ink(x, y)).count() as u32;
        if count > px(2) {
            start.get_or_insert(x);
        } else if let Some(left) = start.take() {
            spans.push((left, x));
        }
    }
    let &[(left, right), (first, _), ..] = spans.as_slice() else {
        return None;
    };
    let digits = spans.len() - 1;
    let last = spans.last()?.1;
    if start.is_some() || digits > 5 || last < px(84) || right - left < px(6) {
        return None;
    }
    let rows = || (px(68)..px(94)).filter(|&y| (left..right).any(|x| ink(x, y)));
    let (top, bottom) = (rows().next()?, rows().next_back()?);
    let mid = (left + right) / 2;
    let edge = (right - left) / 3;
    let arms =
        |y| (left..left + edge).any(|x| ink(x, y)) && (right - edge..right).any(|x| ink(x, y));
    let dy = (bottom - top) / 5;
    if !arms(top + dy) || !arms(bottom - dy) || !ink(mid, (top + bottom) / 2) {
        return None;
    }
    let x = (first + right) / 2;
    Some((
        StageRect {
            x: rect.x + x,
            y: rect.y + px(70),
            width: last - x + px(3),
            height: px(22),
        },
        digits,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use uma_core::PixelFormat;

    fn label(text: &str, x: u32, y: u32) -> OcrTextBox {
        OcrTextBox {
            text: text.into(),
            confidence: 0.99,
            rect_px: StageRect {
                x,
                y,
                width: 32,
                height: 20,
            },
        }
    }

    // Separate colour patches and ink strokes, with no artwork or OCR model.
    fn card(frame: &mut [u8], x: usize, y: usize) {
        let mut paint = |left, top, w, h, rgb: [u8; 3]| {
            for j in y + top..y + top + h {
                for i in x + left..x + left + w {
                    frame[(j * 720 + i) * 4..][..3].copy_from_slice(&rgb);
                }
            }
        };
        paint(59, 18, 22, 15, [90, 215, 23]);
        paint(35, 44, 27, 17, [250, 220, 40]);
        paint(63, 54, 17, 15, [250, 100, 12]);
        paint(35, 75, 15, 14, [30, 227, 235]);
        paint(52, 77, 15, 13, [56, 104, 228]);
        let ink = [126, 67, 25];
        for row in 0..12 {
            paint(80 + row, 94 + row, 3, 1, ink);
            paint(91 - row, 94 + row, 3, 1, ink);
        }
        paint(97, 89, 12, 17, ink);
    }

    #[test]
    fn a_quantity_belongs_to_its_own_jewel_in_the_items_row() {
        let mapper = ViewportMapper::from_size(720, 1280).unwrap();
        let mut pixels = vec![255u8; 720 * 1280 * 4];
        card(&mut pixels, 36, 748);
        card(&mut pixels, 170, 942); // Bonus row.
        let frame = Frame {
            frame_id: 1,
            captured_at_ms: 0,
            width: 720,
            height: 1280,
            format: PixelFormat::Rgba8,
            bytes: pixels.into(),
        };
        let read = |boxes: &[OcrTextBox]| observed_jewels(&frame, &mapper, boxes, 0.90, None);
        let mut items = vec![
            label("排名表", 607, 459),
            label("获得道具", 31, 701),
            label("加成", 31, 895),
            label("×800", 246, 836),
            label("×60", 246, 1029),
        ];
        assert_eq!(read(&items), None);
        items.push(label("×5", 116, 836));
        assert_eq!(read(&items), Some(5));
        assert_eq!(read(&items[1..]), None);
        items.push(label("x3", 116, 836));
        assert_eq!(read(&items), None);
        items.pop();
        items.last_mut().unwrap().confidence = 0.89;
        assert_eq!(read(&items), None);
    }
}
