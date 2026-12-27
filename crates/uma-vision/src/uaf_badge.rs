//! The white count on the round pink badge of the consultation button.
use crate::color_probe::{HsvRange, hsv};
use crate::{AnchoredRegion, region::Crop};
use uma_core::{Frame, ViewportMapper};

const PINK: HsvRange = HsvRange { hue_deg: [320., 352.], saturation: [0.5, 1.], value: [0.8, 1.] };
const WHITE: HsvRange = HsvRange { hue_deg: [0., 360.], saturation: [0., 0.35], value: [0.85, 1.] };

/// Text detection drops a lone 1. No other digit up to 3 is so narrow.
pub fn uaf_badge_is_one(frame: &Frame, mapper: &ViewportMapper, region: AnchoredRegion) -> bool {
    let Some(rect) = region.pixels(mapper) else { return false };
    let Some(crop) = Crop::new(frame, rect) else { return false };
    let (w, h) = (rect.width as usize, rect.height as usize);
    // The badge jumps now and then, so the region is taller than it. A window of its size keeps
    // pink clothes above or below it out.
    (0..=h.saturating_sub(w)).step_by(2).any(|top| one_in(&crop, [w, h], top))
}

fn one_in(crop: &Crop<'_>, [w, h]: [usize; 2], first: usize) -> bool {
    let last = h.min(first + w);
    let bounds = |range: HsvRange, [x0, y0, x1, y1]: [usize; 4]| {
        let mut found: Option<[usize; 4]> = None;
        for y in y0..y1 {
            for x in (x0..x1).filter(|&x| range.contains(hsv(crop.sample(x, y, w, h)))) {
                let b = found.get_or_insert([x, y, x, y]);
                *b = [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)];
            }
        }
        found
    };
    let Some([left, top, right, bottom]) = bounds(PINK, [0, first, w, last]) else { return false };
    let (width, height) = (right - left + 1, bottom - top + 1);
    // A cut or merged badge is not round. A landing one is flattened to 32 by 25 pixels.
    if width.min(height) * 4 < width.max(height) * 3 || height * 2 < last - first {
        return false;
    }
    // The square inside the circle leaves out the scene behind it.
    let inner = [left + width / 5, top + height / 6, right + 1 - width / 5, bottom + 1 - height / 6];
    bounds(WHITE, inner).is_some_and(|[l, t, r, b]| {
        let (digit_w, digit_h) = (r - l + 1, b - t + 1);
        digit_h * 10 >= height * 4 && digit_w * 100 <= digit_h * 65
    })
}

/// Whether the pink badge is drawn at all. The button has none at zero.
pub fn uaf_badge_shown(frame: &Frame, mapper: &ViewportMapper, region: AnchoredRegion) -> Option<bool> {
    let rect = region.pixels(mapper)?;
    let crop = Crop::new(frame, rect)?;
    let (w, h) = (rect.width as usize, rect.height as usize);
    let pink = (0..h).flat_map(|y| (0..w).map(move |x| (x, y)))
        .filter(|&(x, y)| PINK.contains(hsv(crop.sample(x, y, w, h)))).count();
    Some(pink * 100 >= w * h * 5)
}

#[cfg(test)]
mod tests {
    use super::*;
    use uma_core::{AnchorZone, PixelFormat};

    fn badge(digit_width: usize) -> bool {
        badge_at(digit_width, 677, 0)
    }

    /// Clothes reach up to `clothes` rows below the badge region's lower edge.
    fn badge_at(digit_width: usize, top: usize, clothes: usize) -> bool {
        let mut bytes = vec![240u8; 720 * 1280 * 4];
        for y in 707 - clothes..707 {
            for x in 124..157 {
                let p = (y * 720 + x) * 4;
                bytes[p..p + 3].copy_from_slice(&[215, 60, 95]);
            }
        }
        for y in 0..28usize {
            for x in 0..28usize {
                let inside = (x as i32 - 14).pow(2) + (y as i32 - 14).pow(2) < 196;
                let digit = (7..21).contains(&y) && (14 - digit_width / 2..14 + digit_width / 2).contains(&x);
                let color = match (inside, digit) { (false, _) => continue, (_, true) => [255, 255, 255], _ => [245, 50, 130] };
                let p = ((top + y) * 720 + 126 + x) * 4;
                bytes[p..p + 3].copy_from_slice(&color);
            }
        }
        let frame = Frame { frame_id: 1, width: 720, height: 1280, format: PixelFormat::Rgba8, captured_at_ms: 0, bytes: bytes.into() };
        let region = AnchoredRegion { corners: [0.172, 0.51, 0.218, 0.552], zone: AnchorZone::Center };
        uaf_badge_is_one(&frame, &ViewportMapper::from_size(720, 1280).unwrap(), region)
    }

    #[test]
    fn a_bare_button_has_no_badge() {
        let bytes = [255u8, 170, 40, 255].repeat(720 * 1280);
        let frame = Frame { frame_id: 1, width: 720, height: 1280, format: PixelFormat::Rgba8, captured_at_ms: 0, bytes: bytes.into() };
        let region = AnchoredRegion { corners: [0.172, 0.5275, 0.218, 0.5525], zone: AnchorZone::Center };
        assert_eq!(uaf_badge_shown(&frame, &ViewportMapper::from_size(720, 1280).unwrap(), region), Some(false));
    }

    #[test]
    fn only_a_narrow_digit_is_a_one() {
        assert!(badge(8));
        assert!(!badge(12));
        assert!(!badge(0));
        // In the air, 22 pixels higher, with clothes of nearly the same colour in the rest of the region.
        assert!(badge_at(8, 655, 0) && badge_at(8, 655, 18));
    }
}
