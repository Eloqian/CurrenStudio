use crate::{AnchoredRegion, OcrTextBox};
use uma_core::{AnchorZone, StageRect, ViewportMapper};

/// Read one positive finish position, without inferring a result from an unreadable numeral.
pub fn parse_race_rank(text: &str) -> Option<u8> {
    let digits = text.trim().strip_prefix('第')?.strip_suffix('名')?.trim();
    if !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok().filter(|&n| n > 0)
}

/// The overlay can still be dismissed when its numeral is unreadable.
pub fn is_race_rank_overlay(
    mapper: &ViewportMapper,
    boxes: &[OcrTextBox],
    min_confidence: f32,
) -> bool {
    rank_band(mapper, boxes, min_confidence).is_some()
}

/// The reward page after a race can outlast the artwork that identifies it.
/// On the 31 December 皋月奖 frames the white letters of 前往演出 stand
/// on a pink strip opposite Next. The little runner can hide the Next label.
pub fn concert_next(frame: &uma_core::Frame, mapper: &ViewportMapper, boxes: &[OcrTextBox]) -> Option<StageRect> {
    use crate::color_probe::{HsvRange, dominant};
    if !boxes.iter().any(|b| b.confident_text(0.90) == Some("获得道具")) {
        return None;
    }
    let band = |corners| AnchoredRegion { corners, zone: AnchorZone::Bottom };
    let left = band([0.12, 0.95, 0.45, 0.98]).crop(frame, mapper)?;
    let pink = HsvRange { hue_deg: [315., 355.], saturation: [0.35, 1.], value: [0.70, 1.] };
    if !boxes.iter().any(|b| b.centered_in(left.rect()) && b.confident_text(0.90) == Some("前往演出"))
        || dominant(&left, &[pink]).is_none()
    {
        return None;
    }
    let right = band([0.52, 0.94, 0.90, 0.985]).pixels(mapper)?;
    let center = StageRect { x: right.x + right.width / 2, y: right.y + right.height / 2, width: 1, height: 1 };
    crate::is_green_button(frame, center).then_some(right)
}

/// The full standings: margins and popularity row by row over a green Next.
/// The coach's advice above them names skills and races, which means nothing here.
pub fn is_race_standings(frame: &uma_core::Frame, boxes: &[OcrTextBox]) -> bool {
    let height = |b: &OcrTextBox| (b.rect_px.y + b.rect_px.height / 2) * 100 / frame.height.max(1);
    let rows = boxes.iter().filter(|b| (45..88).contains(&height(b)))
        .filter(|b| b.confident_text(0.85).is_some_and(|t| t.contains("身位") || t.contains("人气第"))).count();
    rows >= 3 && boxes.iter().any(|b| {
        height(b) >= 88 && b.confident_text(0.90) == Some("下一页") && crate::is_green_button(frame, b.rect_px)
    })
}

/// The list of career goals after one is met or missed. The coach's advice on it
/// names the deck and inheritance, which are pages of their own elsewhere.
pub fn is_goal_report(frame: &uma_core::Frame, boxes: &[OcrTextBox]) -> bool {
    boxes.iter().any(|b| b.confident_text(0.85).is_some_and(|t| t.contains("目标达成数")))
        && boxes.iter().any(|b| {
            (b.rect_px.y + b.rect_px.height / 2) * 100 / frame.height.max(1) >= 80
                && b.confident_text(0.90) == Some("继续") && crate::is_green_button(frame, b.rect_px)
        })
}

pub fn observe_race_rank(
    mapper: &ViewportMapper,
    boxes: &[OcrTextBox],
    min_confidence: f32,
) -> Option<u8> {
    let band = rank_band(mapper, boxes, min_confidence)?;
    let mut parts: Vec<_> = boxes.iter().filter(|b| b.centered_in(band)).collect();
    parts.sort_by_key(|b| b.rect_px.x);
    let mut text = String::new();
    for part in parts {
        text.push_str(part.confident_text(min_confidence)?);
    }
    parse_race_rank(&text)
}

/// Middle of the golden numeral on a 720x1280 page: position and color. Text recognition
/// does not read that numeral. The same six places as in the older scripts.
const FIRST_PLACE: [(f64, f64, [f32; 3]); 6] = [
    (187., 301., [231., 153., 8.]), (188., 326., [192., 116., 2.]), (203., 329., [255., 213., 68.]),
    (202., 282., [255., 255., 173.]), (217., 300., [230., 155., 8.]), (217., 338., [170., 98., 0.]),
];
/// Every recorded first place stays within 4, every other place is beyond 130.
const FIRST_PLACE_TOLERANCE: f32 = 40.;

/// Where the page that stays after a race shows the place.
pub const PLACE_BADGE: AnchoredRegion = AnchoredRegion { corners: [0.12, 0.19, 0.44, 0.30], zone: AnchorZone::Scale };

/// The place on the page that stays after the race. It is there for seconds, while the
/// animated overlay before it can pass between two frames.
pub fn observe_settled_rank(
    frame: &uma_core::Frame,
    mapper: &ViewportMapper,
    boxes: &[OcrTextBox],
    min_confidence: f32,
) -> Option<u8> {
    let region = |corners| AnchoredRegion { corners, zone: AnchorZone::Scale };
    let badge = PLACE_BADGE.pixels(mapper)?;
    let find = |label: &str| boxes.iter().find(|b| b.centered_in(badge) && b.confident_text(min_confidence) == Some(label));
    let (di, ming) = (find("第")?.rect_px, find("名")?.rect_px);
    let numeral = boxes.iter().find(|b| {
        let x = b.rect_px.x + b.rect_px.width / 2;
        b.centered_in(badge) && (di.x + di.width..ming.x).contains(&x)
    });
    if let Some(text) = numeral.and_then(|b| b.confident_text(min_confidence)) {
        return parse_race_rank(&format!("第{text}名"));
    }
    FIRST_PLACE.iter().all(|&(x, y, color)| {
        region([x / 720., y / 1280., (x + 0.5) / 720., (y + 0.5) / 1280.]).crop(frame, mapper).is_some_and(|spot| {
            spot.rgb(0, 0).iter().zip(color).all(|(seen, want)| (seen - want).abs() <= FIRST_PLACE_TOLERANCE)
        })
    }).then_some(1)
}

fn rank_band(
    mapper: &ViewportMapper,
    boxes: &[OcrTextBox],
    min_confidence: f32,
) -> Option<StageRect> {
    if !(0.0..=1.0).contains(&min_confidence) {
        return None;
    }
    if boxes.is_empty() || boxes.len() > 5 {
        return None;
    }
    let rank_band = AnchoredRegion {
        corners: [0.18, 0.54, 0.82, 0.72],
        zone: AnchorZone::Scale,
    }
    .pixels(mapper)?;
    let tap_band = AnchoredRegion {
        corners: [0.35, 0.76, 0.65, 0.88],
        zone: AnchorZone::Scale,
    }
    .pixels(mapper)?;
    if boxes.iter().any(|b| {
        b.confident_text(min_confidence).is_some()
            && !b.centered_in(rank_band)
            && !b.centered_in(tap_band)
    }) {
        return None;
    }
    let has_di = boxes.iter().any(|b| {
        b.centered_in(rank_band)
            && b.confident_text(min_confidence)
                .is_some_and(|t| t.contains('第'))
    });
    let has_ming = boxes.iter().any(|b| {
        b.centered_in(rank_band) && b.confident_text(0.50).is_some_and(|t| t.contains('名'))
    });
    (has_di && has_ming).then_some(rank_band)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finish_requires_one_positive_readable_rank() {
        assert_eq!(parse_race_rank("第1名"), Some(1));
        assert_eq!(parse_race_rank("第 12 名"), Some(12));
        for text in ["第0名", "第?名", "第256名", "1名", "第+1名", "第2名第3名"] {
            assert_eq!(parse_race_rank(text), None);
        }
    }

    #[test]
    fn split_rank_uses_confident_numeral_in_reading_order() {
        let mapper = ViewportMapper::from_size(720, 1280).unwrap();
        let label = |text: &str, x| OcrTextBox {
            text: text.into(),
            confidence: 0.95,
            rect_px: StageRect {
                x,
                y: 790,
                width: 40,
                height: 40,
            },
        };
        let mut boxes = [label("名", 360), label("第", 240), label("2", 300)];
        assert_eq!(observe_race_rank(&mapper, &boxes, 0.9), Some(2));
        boxes[2].confidence = 0.6;
        assert!(is_race_rank_overlay(&mapper, &boxes, 0.9));
        assert_eq!(observe_race_rank(&mapper, &boxes, 0.9), None);
    }
}

#[test]
fn the_settled_page_gives_the_place_even_when_the_golden_numeral_is_no_text() {
    let page = |gold: bool| {
        let mut bytes = [235u8; 4].repeat(720 * 1280);
        for (x, y, color) in FIRST_PLACE.iter().filter(|_| gold) {
            let at = (*y as usize * 720 + *x as usize) * 4;
            bytes[at..at + 3].copy_from_slice(&color.map(|c| c as u8));
        }
        uma_core::Frame { frame_id: 1, width: 720, height: 1280, format: uma_core::PixelFormat::Rgba8, captured_at_ms: 0, bytes: bytes.into() }
    };
    let mapper = ViewportMapper::from_size(720, 1280).unwrap();
    let text = |text: &str, x, confidence| OcrTextBox { text: text.into(), confidence, rect_px: StageRect { x, y: 300, width: 60, height: 62 } };
    let mut boxes = vec![text("第", 100, 0.99), text("名", 240, 0.99)];
    let read = |gold, boxes: &[OcrTextBox]| observe_settled_rank(&page(gold), &mapper, boxes, 0.9);
    assert_eq!(read(true, &boxes), Some(1));
    assert_eq!(read(false, &boxes), None);
    boxes.push(text("1", 165, 0.74));
    assert_eq!((read(true, &boxes), read(false, &boxes)), (Some(1), None));
    boxes[2] = text("5", 165, 0.99);
    assert_eq!(read(false, &boxes), Some(5));
    boxes.remove(0);
    assert_eq!(read(true, &boxes), None);
}

#[test]
fn a_missed_goal_is_reported_past_the_coachs_advice() {
    let mut bytes = [255u8; 4].repeat(720 * 1280);
    for y in 1150..1212 { for x in 222..500 { bytes[(y * 720 + x) * 4..][..3].copy_from_slice(&[110, 200, 20]); } }
    let frame = uma_core::Frame { frame_id: 1, width: 720, height: 1280, format: uma_core::PixelFormat::Rgba8, captured_at_ms: 0, bytes: bytes.into() };
    let text = |text: &str, y| OcrTextBox { text: text.into(), confidence: 0.99, rect_px: StageRect { x: 319, y, width: 83, height: 38 } };
    let mut boxes = vec![text("根据优俊少女的适应性重新思考编成和继承吧！", 198), text("目标达成数", 978), text("继续", 1163)];
    assert!(is_goal_report(&frame, &boxes));
    boxes.remove(1);
    assert!(!is_goal_report(&frame, &boxes));
}
