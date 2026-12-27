//! Controls over the landscape concert. The first touch shows them, the menu
//! button opens a column, and one entry in it leaves the concert.
use crate::{HsvRange, OcrTextBox, color_probe::hsv, region::Crop};
use uma_core::{Frame, StageRect, ViewportMapper};

const WHITE: HsvRange = HsvRange { hue_deg: [0., 360.], saturation: [0., 0.12], value: [0.88, 1.] };
const BROWN: HsvRange = HsvRange { hue_deg: [14., 34.], saturation: [0.5, 0.95], value: [0.36, 0.8] };

/// Centre and radius of the round menu button in a 1280x720 picture.
const MENU: (u32, u32, u32) = (1212, 658, 35);
/// No recording shows the open column. The one entry that is recorded, 拍摄, has its name printed on it,
/// so the way out is looked for by name as well.
const LEAVE: [&str; 2] = ["退出", "离开"];

pub(crate) fn control(frame: &Frame, mapper: &ViewportMapper, boxes: &[OcrTextBox]) -> Option<(i32, i32)> {
    leave(boxes).or_else(|| menu_button(frame, mapper))
}

fn scaled(mapper: &ViewportMapper, x: u32, y: u32) -> (u32, u32) {
    let s = mapper.stage;
    (s.x + x * s.width / 1280, s.y + y * s.height / 720)
}

/// Three brown bars on a white disc.
fn menu_button(frame: &Frame, mapper: &ViewportMapper) -> Option<(i32, i32)> {
    let (cx, cy, r) = MENU;
    let (x0, y0) = scaled(mapper, cx - r, cy - r);
    let (x1, y1) = scaled(mapper, cx + r, cy + r);
    let crop = Crop::new(frame, StageRect { x: x0, y: y0, width: x1 - x0, height: y1 - y0 })?;
    // One line down the middle crosses the bars, one beside them only the disc.
    let line = |at: usize| (0..70usize).map(move |i| (at, i));
    let is = |range: &HsvRange, (x, y): (usize, usize)| range.contains(hsv(crop.sample(x, y, 70, 70)));
    let mut bars = 0;
    let mut inside = false;
    for p in line(35).filter(|&(_, y)| (8..62).contains(&y)) {
        let brown = is(&BROWN, p);
        bars += usize::from(brown && !inside);
        inside = brown;
    }
    let disc = [(35, 6), (35, 62), (6, 35), (63, 35), (14, 16), (55, 16), (14, 54), (55, 54)];
    (bars == 3 && disc.into_iter().filter(|&p| is(&WHITE, p)).count() >= 6)
        .then(|| { let (x, y) = scaled(mapper, cx, cy); (x as i32, y as i32) })
}

fn leave(boxes: &[OcrTextBox]) -> Option<(i32, i32)> {
    boxes.iter().find(|b| b.confident_text(0.85).is_some_and(|text| LEAVE.contains(&text.trim()))).map(|b| {
        let r = b.rect_px;
        ((r.x + r.width / 2) as i32, (r.y + r.height / 2) as i32)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use uma_core::PixelFormat;

    fn picture(paint: impl Fn(i32, i32) -> Option<[u8; 3]>) -> (Frame, ViewportMapper) {
        let mut bytes = [60u8, 70, 90, 255].repeat(1280 * 720);
        for y in 0..720 {
            for x in 0..1280 {
                if let Some(rgb) = paint(x, y) {
                    bytes[((y * 1280 + x) * 4) as usize..][..3].copy_from_slice(&rgb);
                }
            }
        }
        let mapper = ViewportMapper::detect_from_rgba(1280, 720, &bytes).unwrap();
        let frame = Frame { frame_id: 1, width: 1280, height: 720, captured_at_ms: 0, format: PixelFormat::Rgba8, bytes: bytes.into() };
        (frame, mapper)
    }

    #[test]
    fn the_menu_is_opened_before_anything_else_is_touched() {
        let disc = |x: i32, y: i32| (x - 1212).pow(2) + (y - 658).pow(2) < 36 * 36;
        let bar = |x: i32, y: i32| (1190..1235).contains(&x) && [640, 655, 671].iter().any(|t| (*t..t + 7).contains(&y));
        let (frame, mapper) = picture(|x, y| disc(x, y).then_some(if bar(x, y) { [0x9f, 0x5c, 0x2a] } else { [253; 3] }));
        assert_eq!(control(&frame, &mapper, &[]), Some((1212, 658)));
        // In the open column the way out comes before the button that would close it.
        let entry = |text: &str| OcrTextBox {
            text: text.into(), confidence: 0.95, rect_px: StageRect { x: 1190, y: 300, width: 40, height: 20 },
        };
        assert_eq!(control(&frame, &mapper, &[entry("拍摄"), entry("退出")]), Some((1210, 310)));
        assert_eq!(control(&frame, &mapper, &[entry("拍摄")]), Some((1212, 658)));
        // Hidden controls leave nothing to touch.
        let (bare, mapper) = picture(|_, _| None);
        assert_eq!(control(&bare, &mapper, &[]), None);
        let (blank, mapper) = picture(|x, y| disc(x, y).then_some([253; 3]));
        assert_eq!(control(&blank, &mapper, &[]), None);
    }
}
