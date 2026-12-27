//! Initial inheritance on the two-parent selection page.
use crate::color_probe::dominant;
use crate::{AnchoredRegion, HsvRange, OcrEngine, OcrTextBox};
use uma_core::{AnchorZone, Frame, StageRect, ViewportMapper};

const CONFIDENCE: f32 = 0.90;
const COLUMNS: [f64; 5] = [0.139, 0.321, 0.503, 0.684, 0.866];
const UAF_CAPS: [u16; 5] = [1700, 1500, 1500, 1500, 1300];
const COLORS: [HsvRange; 2] = [
    HsvRange {
        hue_deg: [190., 206.],
        saturation: [0.62, 1.],
        value: [0.78, 1.],
    },
    HsvRange {
        hue_deg: [326., 341.],
        saturation: [0.44, 0.72],
        value: [0.8, 1.],
    },
];

struct LegacyFactors {
    stars: [i32; 5],
    cap_gains: [u16; 5],
    caps: [Option<u16>; 5],
}

impl LegacyFactors {
    fn bubble_stars(&self) -> [i32; 5] {
        self.stars
    }

    fn uaf_stars(&self) -> Option<[i32; 5]> {
        (0..5)
            .all(|i| self.caps[i] == Some(UAF_CAPS[i] + self.cap_gains[i]))
            .then(|| self.bubble_stars())
    }
}

/// A value is published only when both three-horse families and all five UAF caps agree.
pub fn observe(
    frame: &Frame,
    mapper: &ViewportMapper,
    boxes: &[OcrTextBox],
    ocr: Option<&OcrEngine>,
) -> Option<[i32; 5]> {
    read(frame, mapper, boxes, ocr)?.uaf_stars()
}

/// The parents' blue stars from the five limits of the career. Until the first inheritance
/// a limit only holds the scenario's own value and what the six horses add to it, one blue
/// factor each. Several readings of the same limits prove nothing.
pub fn stars_from_caps(caps: [u16; 5]) -> Option<[i32; 5]> {
    let mut found = vec![(0u16, Vec::new())];
    for (cap, base) in caps.into_iter().zip(UAF_CAPS) {
        let gain = cap.checked_sub(base)?;
        let ways: Vec<_> = (0..=6u16)
            .flat_map(|one| (0..=6 - one).flat_map(move |two| (0..=6 - one - two).map(move |three| (one, two, three))))
            .filter(|(one, two, three)| 4 * one + 9 * two + 16 * three == gain)
            .collect();
        found = found.iter()
            .flat_map(|(horses, stars)| ways.iter().map(move |(one, two, three)| {
                let mut stars = stars.clone();
                stars.push(i32::from(one + 2 * two + 3 * three));
                (horses + one + two + three, stars)
            }))
            .filter(|(horses, _)| *horses <= 6)
            .collect();
    }
    let mut stars = found.into_iter().filter(|(horses, _)| *horses == 6).map(|(_, stars)| stars);
    let first = stars.next()?;
    stars.all(|other| other == first).then(|| first.try_into().expect("five limits"))
}

fn region(left: f64, top: f64, right: f64, bottom: f64) -> AnchoredRegion {
    AnchoredRegion {
        corners: [left, top, right, bottom],
        zone: AnchorZone::Top,
    }
}

fn branch_gain(text: &str) -> Option<u16> {
    let digits = text.trim().strip_prefix(['+', '＋'])?;
    (!digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
        .then(|| digits.parse().ok())?
}

fn cap(text: &str) -> Option<u16> {
    let value = text.trim();
    // A raised cap has a double arrow in front, which OCR may read as W or V.
    let digits = value.strip_prefix(['/', '／', '↑', '⬆', '▲', 'W', 'V']).unwrap_or(value);
    (digits.len() == 4 && digits.bytes().all(|b| b.is_ascii_digit()))
        .then(|| digits.parse().ok())?
}

fn number(
    frame: &Frame,
    rect: StageRect,
    boxes: &[OcrTextBox],
    ocr: Option<&OcrEngine>,
    parse: fn(&str) -> Option<u16>,
) -> Option<u16> {
    // Icons around the number can leave short fragments in the same cell.
    let mut hits = boxes
        .iter()
        .filter(|b| b.centered_in(rect))
        .filter_map(|b| b.confident_text(CONFIDENCE).and_then(parse));
    if let Some(n) = hits.next() {
        return hits.next().is_none().then_some(n);
    }
    let line = ocr?.recognize_roi(frame, rect).ok()??;
    parse(line.confident_text(CONFIDENCE)?)
}

// Counts of one-, two- and three-star factors uniquely determine the displayed gain.
// Enumerate only one to three horses from this family.
fn decode(gain: u16) -> Option<(u8, i32, u16)> {
    for one in 0u16..=3 {
        for two in 0..=3 - one {
            for three in 0..=3 - one - two {
                let count = one + two + three;
                if count != 0 && 5 * one + 12 * two + 21 * three == gain {
                    return Some((
                        count as u8,
                        i32::from(one + 2 * two + 3 * three),
                        4 * one + 9 * two + 16 * three,
                    ));
                }
            }
        }
    }
    None
}

fn read(
    frame: &Frame,
    mapper: &ViewportMapper,
    boxes: &[OcrTextBox],
    ocr: Option<&OcrEngine>,
) -> Option<LegacyFactors> {
    let title = region(0., 0.10, 0.40, 0.17).crop(frame, mapper)?.rect();
    let expected_title =
        |text: &str| matches!(text.trim(), "选择继承优俊少女" | "继承优俊少女选择");
    if !boxes
        .iter()
        .any(|b| b.centered_in(title) && b.confident_text(CONFIDENCE).is_some_and(expected_title))
    {
        return None;
    }
    let mut counts = [0u8; 2];
    let mut result = LegacyFactors {
        stars: [0; 5],
        cap_gains: [0; 5],
        caps: [None; 5],
    };
    for (column, x) in COLUMNS.into_iter().enumerate() {
        // A single bubble is centered. Paired bubbles extend past both edges of a single bubble.
        let marker = |cx: f64| {
            dominant(
                &region(cx - 0.004, 0.340, cx + 0.004, 0.348).crop(frame, mapper)?,
                &COLORS,
            )
        };
        let mut record = |family: usize, cx: f64| -> Option<()> {
            let r = region(cx - 0.043, 0.333, cx + 0.043, 0.355).pixels(mapper)?;
            let (n, stars, cap_gain) = decode(number(frame, r, boxes, ocr, branch_gain)?)?;
            counts[family] += n;
            result.stars[column] += stars;
            result.cap_gains[column] += cap_gain;
            Some(())
        };
        match (marker(x - 0.080), marker(x + 0.080)) {
            (Some(blue), Some(pink)) if blue != pink => {
                record(blue, x - 0.045)?;
                record(pink, x + 0.045)?;
            }
            (None, None) => {
                // White digits cover the centre, so look at the padding on both sides.
                match (marker(x - 0.032), marker(x + 0.032)) {
                    (Some(a), Some(b)) if a == b => record(a, x)?,
                    (None, None) => {}
                    _ => return None,
                }
            }
            _ => return None,
        }
    }
    if counts != [3, 3] {
        return None;
    }
    for (column, x) in COLUMNS.into_iter().enumerate() {
        let r = region(x - 0.057, 0.393, x + 0.077, 0.416).pixels(mapper)?;
        result.caps[column] = number(frame, r, boxes, ocr, cap);
    }
    Some(result)
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod replay;
