use super::{TurnLayout, integer};
use crate::{AnchoredRegion, OcrTextBox, color_probe::hsv};
use uma_core::{Frame, StageRect, ViewportMapper};

const BROWN: std::ops::RangeInclusive<f32> = 19.0..=31.0;
const GOLD: std::ops::RangeInclusive<f32> = 34.0..=50.0;

/// Crop both kinds of status digits, ignoring the dark column divider.
/// In these hue ranges red is the largest channel and blue the smallest.
pub(super) fn status_ink(c: crate::HsvColor) -> bool {
    (BROWN.contains(&c.h_deg) || GOLD.contains(&c.h_deg)) && (c.s * c.v * 255.).round() >= 32.
}

/// The digits on the CN status bar are right aligned. Across the five
/// columns the leading ink starts in the left ninth for four digits,
/// between 1/7 and 1/3 for three, and farther right for two. Sample the
/// middle of the line to leave the cap below and the heading above out.
pub(super) fn printed_value(
    frame: &Frame, mapper: &ViewportMapper, region: AnchoredRegion, text: &str,
) -> Option<u16> {
    let value = whole_value(text)?;
    let crop = region.crop(frame, mapper)?;
    let r = crop.rect();
    // Sampled from the centres of the brown and gold strokes on CN captures.
    // A white fade narrows the red-blue difference but preserves the hue.
    let hue = if value >= 1200 { GOLD } else { BROWN };
    let rows = r.height / 5..(3 * r.height + 2) / 4;
    let width = r.width;
    let ink = |columns: std::ops::Range<u32>| {
        let mut hits = 0;
        for y in rows.clone() {
            for x in columns.clone() {
                let rgb = crop.rgb(x, y);
                if rgb[0] - rgb[2] >= 32. && hue.contains(&hsv(rgb).h_deg) {
                    hits += 1;
                }
            }
        }
        hits > 0 && hits * 12 >= columns.len() * rows.len()
    };
    // A fade hid the first digit of 1217. A tap hid the last digit of 946.
    let digits = if ink(0..width / 9) { 4 } else if ink(width / 7..width / 3) { 3 } else { 2 };
    (digits == text.trim().len() && ink(5 * width / 7..9 * width / 10)).then_some(value)
}

/// The page boxes without the status values that lost a digit.
pub(super) fn without_cut_values(
    layout: &TurnLayout, frame: &Frame, mapper: &ViewportMapper, boxes: &[OcrTextBox],
) -> Vec<OcrTextBox> {
    let fields: Vec<_> = layout.five_status.iter().chain(&layout.five_status_variants).flatten()
        .filter_map(|&region| Some((region, region.pixels(mapper)?))).collect();
    let countdown = layout.turn_countdown.and_then(|region| region.pixels(mapper));
    boxes.iter().filter(|b| {
        !(countdown.is_some_and(|rect| b.centered_in(rect)) && lacks_a_digit(b))
            && !fields.iter().any(|&(region, rect)| b.centered_in(rect) && digits_beside(frame, mapper, region, b.rect_px))
    }).cloned().collect()
}

/// The page pass can read the 11 turns before the debut as a single 1, which is ten turns
/// later. The box still covers both digits, and one digit is never wider than tall.
fn lacks_a_digit(label: &OcrTextBox) -> bool {
    integer::<u8>(label.text.trim()).is_some_and(|n| n < 10) && label.rect_px.width * 4 > label.rect_px.height * 5
}

/// 24 December: a 1 at 0.932 in a box of 48 by 30, over the digits 11.
#[test]
fn a_single_digit_over_two_digits_is_no_countdown() {
    let label = |text: &str, width| OcrTextBox {
        text: text.into(), confidence: 0.932, rect_px: StageRect { x: 30, y: 79, width, height: 30 },
    };
    assert!(lacks_a_digit(&label("1", 48)));
    assert!(!lacks_a_digit(&label("1", 24)));
    assert!(!lacks_a_digit(&label("11", 48)));
    assert!(!lacks_a_digit(&label("比赛日", 90)));
}

/// The page pass can miss a digit on a still, clear picture: 184 as 84 at 1.000. The digit then
/// stands beside the box. On recorded pages it holds at least 14 % of the brown ink of the line,
/// and beside a box that covers all digits at most 2 %. A box can also cut a digit while its
/// text is right. The crop then reads the same number again.
fn digits_beside(frame: &Frame, mapper: &ViewportMapper, region: AnchoredRegion, label: StageRect) -> bool {
    let Some(crop) = region.crop(frame, mapper) else { return false };
    let r = crop.rect();
    let (mut all, mut beside) = (0, 0);
    for y in label.y.max(r.y)..(label.y + label.height).min(r.y + r.height) {
        for x in r.x..r.x + r.width {
            let c = hsv(crop.rgb(x - r.x, y - r.y));
            if (12.0..=50.0).contains(&c.h_deg) && c.s >= 0.50 && c.v <= 0.75 {
                all += 1;
                beside += u32::from(!(label.x..label.x + label.width).contains(&x));
            }
        }
    }
    beside * 20 > all
}

/// Even a single visible digit can pass OCR. All status values start at 50 or higher.
pub(super) fn whole_value(s: &str) -> Option<u16> {
    integer::<u16>(s.trim()).filter(|v| (50..=2000).contains(v))
}

/// The slash proves that this is the limit. While a training plays, the bar stands one
/// line lower and the values themselves pass through the limit fields.
pub(super) fn parse_stat_cap(s: &str) -> Option<u16> {
    integer::<u16>(s.trim().strip_prefix('/')?.trim()).filter(|v| (1000..=2000).contains(v))
}
