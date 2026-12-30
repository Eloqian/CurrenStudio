//! The detector sometimes includes the stock-change arrow in the old balance.
use super::{Crop, Frame, OcrTextBox, StageRect};

/// In the recorded confirmation the gap before ▶ is wider than the arrow
/// itself. Its filled columns taper from a vertical base to a point. Cut in
/// the gap, keeping the padding around the digits, at any capture scale.
fn before_arrow(frame: &Frame, rect: StageRect) -> Option<StageRect> {
    let crop = Crop::new(frame, rect)?;
    let green = |x, y| crop.rgb(x, y)[1];
    let mut low = 255.0_f32;
    let mut high = 0.0_f32;
    for x in 0..rect.width {
        for y in 0..rect.height {
            let g = green(x, y);
            low = low.min(g);
            high = high.max(g);
        }
    }
    let columns: Vec<_> = (0..rect.width)
        .map(|x| (0..rect.height).filter(|&y| 2.0 * green(x, y) < low + high).count())
        .collect();
    let end = columns.iter().rposition(|&h| h > 0)? + 1;
    let start = columns[..end].iter().rposition(|&h| h == 0)? + 1;
    let digits = columns[..start].iter().rposition(|&h| h > 0)? + 1;
    let arrow = &columns[start..end];
    // A resampled vertical edge can begin with a faint column.
    let (peak, &base) = arrow.iter().enumerate().max_by_key(|&(_, h)| h)?;
    if start - digits < arrow.len()
        || base * 2 < rect.height as usize
        || peak * 3 >= arrow.len()
        || arrow[arrow.len() - 1] * 2 >= base
        || !arrow[peak..].is_sorted_by(|a, b| a >= b)
    {
        return None;
    }
    Some(StageRect { width: digits.midpoint(start) as u32, ..rect })
}

/// Re-read only a weak numeral in the left cell. A disagreement never
/// promotes it. Both the score and bounds come from the same clean crop.
pub(super) fn separate_arrow(
    frame: &Frame,
    boxes: &mut [OcrTextBox],
    read: impl FnOnce(StageRect) -> Option<OcrTextBox>,
) {
    let Some(label) = boxes.iter().find(|b| b.confident_text(0.85) == Some("持有数")) else {
        return;
    };
    let label = label.rect_px;
    let mut row = boxes.iter_mut().filter(|b| b.right_of(label));
    let (Some(a), Some(b), None) = (row.next(), row.next(), row.next()) else {
        return;
    };
    let left = if a.rect_px.x < b.rect_px.x { a } else { b };
    let digits = left.text.trim();
    if left.confident_text(0.85).is_none()
        && digits.bytes().all(|c| c.is_ascii_digit())
        && let Some(rect) = before_arrow(frame, left.rect_px)
        && let Some(clean) = read(rect)
        && clean.confident_text(0.85) == Some(digits)
    {
        *left = clean;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use uma_core::PixelFormat;

    // Vertical strokes followed by a gap and a separate symbol, all drawn
    // from scratch. The detector emits the cells in reverse order.
    fn sample(digits: &str, scale: u32, format: PixelFormat) -> (Frame, [OcrTextBox; 3]) {
        let width = 120 * scale;
        let height = 22 * scale;
        let channels = if format == PixelFormat::Bgr8 { 3 } else { 4 };
        let mut pixels = vec![244; (width * height) as usize * channels];
        let line = |x, w, text: &str, confidence| OcrTextBox {
            text: text.into(),
            confidence,
            rect_px: StageRect { x: x * scale, y: 3 * scale, width: w * scale, height: 16 * scale },
        };
        let end = 8 * digits.len() as u32;
        let left = line(32, end + 16, digits, 0.84);
        let mut ink = |x, y, shade| {
            let at = ((left.rect_px.y + y) * width + left.rect_px.x + x) as usize * channels;
            pixels[at..at + 3].fill(shade);
        };
        for y in 2 * scale..14 * scale {
            for x in 0..end * scale {
                if (2 * scale..6 * scale).contains(&(x % (8 * scale))) {
                    ink(x, y, 40);
                }
            }
            let span = 6 * scale - y.abs_diff(8 * scale);
            for x in 0..span {
                ink((end + 8) * scale + x, y, 128);
            }
        }
        let frame = Frame { width, height, format, frame_id: 1, captured_at_ms: 0, bytes: pixels.into() };
        (frame, [line(96, 20, "8", 0.99), left, line(1, 24, "持有数", 0.99)])
    }

    #[test]
    fn the_stock_crop_keeps_every_digit_and_excludes_the_arrow() {
        for (digits, scale, format) in
            [("9", 1, PixelFormat::Bgr8), ("100", 2, PixelFormat::Rgba8), ("4321", 3, PixelFormat::Bgr8)]
        {
            let (frame, mut boxes) = sample(digits, scale, format);
            let original = boxes.clone();
            separate_arrow(&frame, &mut boxes, |rect| {
                assert_eq!(rect.x, original[1].rect_px.x);
                let end = 8 * digits.len() as u32;
                assert!((end * scale..(end + 8) * scale).contains(&rect.width));
                Some(OcrTextBox { text: digits.into(), confidence: 0.97, rect_px: rect })
            });
            assert_eq!(boxes[1].confident_text(0.85), Some(digits));
            assert_eq!(boxes[0], original[0]);
            assert_eq!(boxes[2], original[2]);
        }
    }

    #[test]
    fn a_disagreement_or_another_weak_read_cannot_authorize_stock() {
        let (frame, original) = sample("42", 1, PixelFormat::Rgba8);
        for (text, confidence) in [("42", 0.84), ("4", 0.99), ("43", 0.99)] {
            let mut boxes = original.clone();
            separate_arrow(&frame, &mut boxes, |rect_px| {
                Some(OcrTextBox { text: text.into(), confidence, rect_px })
            });
            assert_eq!(boxes, original);
        }
    }

    #[test]
    fn leave_clear_numbers_other_rows_and_separated_digit_strokes_intact() {
        let (frame, original) = sample("11", 1, PixelFormat::Bgr8);
        let skip = |_| panic!("unexpected line recognition");
        let mut clear = original.clone();
        clear[1].confidence = 0.99;
        separate_arrow(&frame, &mut clear, skip);
        let mut split = original.clone();
        split[0].rect_px.y += split[0].rect_px.height;
        separate_arrow(&frame, &mut split, skip);
        let mut plain = original;
        plain[1].rect_px.width = 16;
        separate_arrow(&frame, &mut plain, skip);
    }
}
