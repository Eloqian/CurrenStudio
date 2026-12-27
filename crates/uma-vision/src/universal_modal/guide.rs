use crate::color_probe::{HsvRange, hsv, samples};
use crate::{AnchoredRegion, OcrTextBox, is_green_button, is_white_button};
use uma_core::{AnchorZone, Frame, ViewportMapper};

const ACTIVE: HsvRange = HsvRange { hue_deg: [70., 95.], saturation: [0.75, 1.], value: [0.75, 1.] };
const OTHER: HsvRange = HsvRange { hue_deg: [15., 35.], saturation: [0.65, 1.], value: [0.35, 0.60] };
const PITCH: f64 = 0.0222;
const MAX_PAGES: usize = 12;

/// Illustrated explanations show one green page dot, with a brown one for every other page, centred
/// above a single centred button. Reading them changes nothing in the game.
pub(crate) fn guide_page(frame: &Frame, mapper: &ViewportMapper, boxes: &[OcrTextBox]) -> Option<(i32, i32)> {
    let area = AnchoredRegion { corners: [0.40, 0.92, 0.60, 0.97], zone: AnchorZone::Scale }.pixels(mapper)?;
    let mut buttons = boxes.iter().filter(|b| b.centered_in(area));
    let button = buttons.next()?;
    if buttons.next().is_some()
        || !matches!(button.confident_text(0.90)?.trim(), "继续" | "下一步" | "关闭")
        || !(is_green_button(frame, button.rect_px) || is_white_button(frame, button.rect_px))
    {
        return None;
    }
    // Page dots are centred as a row, so their count fixes every position.
    (1..=MAX_PAGES).any(|count| page_dots(frame, mapper, count)).then(|| {
        let r = button.rect_px;
        ((r.x + r.width / 2) as i32, (r.y + r.height / 2) as i32)
    })
}

fn page_dots(frame: &Frame, mapper: &ViewportMapper, count: usize) -> bool {
    let mut active = 0;
    // The place just outside the row must be empty, or a longer row would match.
    for i in 0..=count {
        let x = 0.5 + (i as f64 - (count - 1) as f64 / 2.0) * PITCH;
        let dot = AnchoredRegion { corners: [x - 0.003, 0.9015, x + 0.003, 0.9045], zone: AnchorZone::Scale };
        let Some(crop) = dot.crop(frame, mapper) else { return false };
        let (mut green, mut brown, mut total) = (0, 0, 0);
        for pixel in samples(&crop) {
            let color = hsv(pixel);
            green += usize::from(ACTIVE.contains(color));
            brown += usize::from(OTHER.contains(color));
            total += 1;
        }
        let filled = |hits: usize| hits * 10 >= total * 8;
        match (i == count, filled(green), filled(brown)) {
            (true, false, false) | (false, false, true) => {}
            (false, true, false) => active += 1,
            _ => return false,
        }
    }
    active == 1
}

#[cfg(test)]
mod tests {
    use super::*;
    use uma_core::PixelFormat;

    fn page(green: usize, brown: &[usize], count: usize, label: &str) -> Option<(i32, i32)> {
        let (w, h) = (720u32, 1280u32);
        let mapper = ViewportMapper::from_size(w, h).unwrap();
        let mut bytes = vec![235u8; (w * h * 4) as usize];
        let mut fill = |x0: u32, y0: u32, x1: u32, y1: u32, c: [u8; 3]| {
            for y in y0..y1 {
                for x in x0..x1 {
                    let p = ((y * w + x) * 4) as usize;
                    bytes[p..p + 3].copy_from_slice(&c);
                }
            }
        };
        fill(220, 1170, 500, 1230, [100, 220, 30]);
        let mut dot = |i: usize, c| {
            let x = (320.0 + (i as f64 - (count as f64 - 6.0) / 2.0) * 16.0) as u32;
            fill(x - 5, 1151, x + 5, 1161, c);
        };
        dot(green, [156, 222, 24]);
        brown.iter().for_each(|&i| dot(i, [121, 64, 22]));
        let frame = Frame {
            frame_id: 1, captured_at_ms: 0, width: w, height: h, format: PixelFormat::Rgba8, bytes: bytes.into(),
        };
        let button = OcrTextBox {
            text: label.into(), confidence: 0.99,
            rect_px: uma_core::StageRect { x: 320, y: 1190, width: 82, height: 38 },
        };
        guide_page(&frame, &mapper, &[button])
    }

    #[test]
    fn a_dotted_guide_page_offers_only_its_button() {
        assert_eq!(page(0, &[1, 2, 3, 4, 5], 6, "继续"), Some((361, 1209)));
        assert_eq!(page(5, &[0, 1, 2, 3, 4], 6, "关闭"), Some((361, 1209)));
        assert_eq!(page(0, &[1, 2, 3, 4, 5], 6, "确定"), None);
        assert_eq!(page(0, &[1, 2, 4, 5], 6, "继续"), None);
        assert_eq!(page(0, &[], 6, "继续"), None);
        assert_eq!(page(0, &[], 1, "关闭"), Some((361, 1209)));
    }
}
