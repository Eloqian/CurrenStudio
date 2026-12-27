//! The orange "+N" badge on top of a sport card.
use super::*;
use crate::color_probe::HsvRange;
use crate::region::Crop;
use uma_core::StageRect;

pub(super) fn gain(text: &str) -> Option<u8> {
    let digits = text.trim().strip_prefix(['+', '＋'])?.trim_start_matches(['+', '＋']);
    ((1..=2).contains(&digits.len()) && digits.bytes().all(|b| b.is_ascii_digit()))
        .then(|| digits.parse().ok())?
        .filter(|g| (1..=50).contains(g))
}

/// The bubble is (255, 109, 35). The wooden floor behind it reaches (233, 166, 91).
const BUBBLE: HsvRange = HsvRange { hue_deg: [8., 26.], saturation: [0.75, 1.], value: [0.8, 1.] };
const DIGIT: HsvRange = HsvRange { hue_deg: [0., 360.], saturation: [0., 0.35], value: [0.85, 1.] };

/// Text recognition can end a doubled digit after the first one, so +11 reads +1.
/// The bubble still shows the next digit right of the text. Its width, if any.
fn cut_digit(frame: &Frame, text: StageRect) -> Option<u32> {
    let height = text.height;
    let area = StageRect {
        x: text.x + text.width.saturating_sub(height / 8), y: text.y + height * 3 / 10,
        width: height * 3 / 2, height: height * 2 / 5,
    };
    let crop = Crop::new(frame, area)?;
    let mut run = 0;
    let mut bubble = false;
    for x in 0..area.width {
        let count = |range: HsvRange| (0..area.height).filter(|&y| range.contains(hsv(crop.rgb(x, y)))).count() as u32;
        if count(DIGIT) * 4 >= area.height {
            // Without the bubble in front this is the first digit itself, or the rim.
            run += u32::from(bubble);
        } else if count(BUBBLE) * 5 >= area.height * 4 {
            if run > 0 {
                return Some(run);
            }
            bubble = true;
        } else if run == 0 && bubble {
            return None;
        }
    }
    None
}

pub(super) fn bubble_gain(frame: &Frame, b: &OcrTextBox, confidence: f32) -> Option<u8> {
    let read = gain(b.confident_text(confidence)?)?;
    if read >= 10 {
        return Some(read);
    }
    match cut_digit(frame, b.rect_px) {
        None => Some(read),
        // Only a 1 is this narrow.
        Some(width) if width * 3 <= b.rect_px.height => gain(&format!("+{read}1")),
        Some(_) => None,
    }
}

/// The badge directly above a card's level label. Its white rim closes the orange
/// shape, which no other orange thing around the cards has in this form.
pub(super) fn find_bubble(frame: &Frame, column: StageRect, label: StageRect) -> Option<StageRect> {
    let h = label.height;
    let x = column.x.saturating_sub(h / 2);
    let area = StageRect { x, y: label.y.checked_sub(2 * h)?, width: column.x + column.width - x, height: h * 5 / 2 };
    let crop = Crop::new(frame, area)?;
    let (width, height) = (area.width as usize, area.height as usize);
    let mut orange: Vec<bool> = (0..area.height)
        .flat_map(|y| (0..area.width).map(move |x| (x, y)))
        .map(|(x, y)| BUBBLE.contains(hsv(crop.rgb(x, y))))
        .collect();
    let mut found = None;
    for start in 0..orange.len() {
        if !std::mem::take(&mut orange[start]) {
            continue;
        }
        let [mut left, mut top, mut right, mut bottom] = [start % width, start / width, start % width, start / width];
        let mut open = vec![start];
        while let Some(at) = open.pop() {
            let (x, y) = (at % width, at / width);
            (left, top, right, bottom) = (left.min(x), top.min(y), right.max(x), bottom.max(y));
            for (next, inside) in [
                (at.wrapping_sub(1), x > 0), (at + 1, x + 1 < width),
                (at.wrapping_sub(width), y > 0), (at + width, y + 1 < height),
            ] {
                if inside && std::mem::take(&mut orange[next]) {
                    open.push(next);
                }
            }
        }
        let (w, h) = ((right + 1 - left) as u32, (bottom + 1 - top) as u32);
        let closed = left > 0 && top > 0 && right + 1 < width && bottom + 1 < height;
        // 52 by 25 beside a label of 22 to 25 at the size of 720 by 1280.
        if closed && h * 4 >= label.height * 3 && (h * 19 / 10..=h * 12 / 5).contains(&w) {
            let bubble = StageRect { x: area.x + left as u32, y: area.y + top as u32, width: w, height: h };
            if found.replace(bubble).is_some() {
                return None;
            }
        }
    }
    found
}

/// The text in the middle of the badge. The round ends would be read as brackets.
pub(super) fn line_of(bubble: StageRect) -> StageRect {
    let end = bubble.height / 3;
    StageRect { x: bubble.x + end, width: bubble.width - 2 * end, ..bubble }
}

#[cfg(test)]
mod tests {
    use super::*;
    use uma_core::PixelFormat;

    const ORANGE: [u8; 3] = [255, 109, 35];
    const FLOOR: [u8; 3] = [233, 166, 91];

    struct Page(Vec<u8>);

    impl Page {
        fn new(rgb: [u8; 3]) -> Self {
            Self([rgb[0], rgb[1], rgb[2], 255].repeat(720 * 1280))
        }

        fn fill(&mut self, xs: std::ops::Range<usize>, ys: std::ops::Range<usize>, rgb: [u8; 3]) {
            for y in ys {
                for x in xs.clone() {
                    self.0[(y * 720 + x) * 4..][..3].copy_from_slice(&rgb);
                }
            }
        }

        /// A badge of 52 by 25 with its rim, at the place of an idle third card.
        fn badge(rgb: [u8; 3]) -> Self {
            let mut page = Self::new(rgb);
            page.fill(301..357, 994..1023, [255; 3]);
            page.fill(303..355, 996..1021, ORANGE);
            page
        }

        fn frame(self) -> Frame {
            Frame {
                frame_id: 1, width: 720, height: 1280, captured_at_ms: 0,
                format: PixelFormat::Rgba8, bytes: self.0.into(),
            }
        }
    }

    fn text(text: &str, confidence: f32, [x, y, width, height]: [u32; 4]) -> OcrTextBox {
        OcrTextBox { text: text.into(), confidence, rect_px: StageRect { x, y, width, height } }
    }

    #[test]
    fn a_doubled_digit_cut_by_the_text_reader_is_completed() {
        let read = |second: Option<std::ops::Range<usize>>| {
            let mut page = Page::new([90; 3]);
            page.fill(50..104, 978..1006, [255, 110, 35]);
            page.fill(69..73, 984..1000, [255; 3]);
            if let Some(xs) = second {
                page.fill(xs, 984..1000, [255; 3]);
            }
            bubble_gain(&page.frame(), &text("+1", 0.99, [56, 982, 22, 19]), 0.9)
        };
        assert_eq!(read(None), Some(1));
        assert_eq!(read(Some(78..82)), Some(11));
        assert_eq!(read(Some(78..90)), None);
    }

    /// 24 December, 12:12:16: the rim of a "+3" in front of the wooden floor
    /// passed for a narrow digit, and the gain became 31.
    #[test]
    fn the_rim_before_a_wooden_floor_is_no_digit() {
        let mut page = Page::badge(FLOOR);
        page.fill(335..345, 1000..1017, [255; 3]);
        let frame = page.frame();
        assert_eq!(bubble_gain(&frame, &text("+3", 0.991, [318, 999, 27, 21]), 0.9), Some(3));
    }

    /// 24 December, 16:53:31: the page reader left out the "+7" of the third card.
    #[test]
    fn a_badge_without_text_is_found_by_its_closed_shape() {
        let column = StageRect { x: 303, y: 966, width: 110, height: 91 };
        let label = StageRect { x: 306, y: 1021, width: 83, height: 26 };
        let find = |page: Page| find_bubble(&page.frame(), column, label);
        let badge = StageRect { x: 303, y: 996, width: 52, height: 25 };
        for behind in [FLOOR, [200, 30, 40], [90; 3]] {
            assert_eq!(find(Page::badge(behind)), Some(badge));
        }
        assert_eq!(line_of(badge), StageRect { x: 311, y: 996, width: 36, height: 25 });
        // Nothing drawn, orange clothes that run on, and a badge still growing.
        assert_eq!(find(Page::new(FLOOR)), None);
        assert_eq!(find(Page::new(ORANGE)), None);
        let mut small = Page::new(FLOOR);
        small.fill(315..345, 1000..1014, ORANGE);
        assert_eq!(find(small), None);
    }
}
