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
    let [first, last] = star_scenarios(caps, 0)?;
    (first == last).then(|| first.map(i32::from))
}

/// Two six-horse scenarios in stat order. Before inheritance, both must
/// explain all five caps exactly. Later, observed caps only bound the initial
/// caps from above. Even matching scenarios then are estimates.
/// Prefer the closest simulated range, breaking ties toward opposite ends
/// of the star totals. Repeat the first vector only if no other one fits.
pub fn star_scenarios(caps: [u16; 5], inheritances: u8) -> Option<[[i16; 5]; 2]> {
    let first = best_scenario(caps, inheritances, None)?;
    let last = best_scenario(caps, inheritances, Some(first)).unwrap_or(first);
    Some([first, last])
}

struct BlueGroup {
    count: u8,
    stars: i16,
    gain: u16,
    limit: u16,
}

/// One blue factor per horse. A parent branch has three horses, both branches six.
fn groups(max: u16) -> impl Iterator<Item = BlueGroup> {
    (0..=max).flat_map(|count| {
        (0..=count).flat_map(move |one| {
            (0..=count - one).map(move |two| {
                let three = count - one - two;
                BlueGroup {
                    count: count as u8,
                    stars: (one + 2 * two + 3 * three) as i16,
                    gain: 5 * one + 12 * two + 21 * three,
                    limit: 4 * one + 9 * two + 16 * three,
                }
            })
        })
    })
}

#[derive(Clone, Copy, Default)]
struct Scenario {
    distance: u32,
    stars: [i16; 5],
}

impl Scenario {
    fn order(self) -> (i16, [i16; 5]) {
        (self.stars.iter().sum(), self.stars)
    }
}

fn best_scenario(caps: [u16; 5], inheritances: u8, exclude: Option<[i16; 5]>) -> Option<[i16; 5]> {
    // Keep just the best prefix per horse count. On the second pass keep a
    // separate prefix once its stars differ from the first solution.
    let mut best = [[None; 2]; 7];
    best[0][0] = Some(Scenario::default());
    let waves = i32::from(inheritances);
    for (i, (cap, base)) in caps.into_iter().zip(UAF_CAPS).enumerate() {
        let gain = cap.checked_sub(base)?;
        let mut next = [[None; 2]; 7];
        for group in groups(6) {
            let Some(extra) = gain.checked_sub(group.limit) else { continue };
            if waves == 0 && extra != 0 { continue; }
            // R9 adds 2*stars + [0,7] internal points per wave.
            // Above 1200 each displayed point costs two. This is
            // only a ranking hint, never a reason to reject a family.
            let residual = 2 * (i32::from(extra) - waves * i32::from(group.stars));
            let distance = residual.abs_diff(residual.clamp(0, 7 * waves));
            let differs = exclude.is_some_and(|v| v[i] != group.stars);
            for (dest, sources) in next[usize::from(group.count)..].iter_mut().zip(best.iter()) {
                for (changed, &prefix) in sources.iter().enumerate() {
                    let Some(mut candidate) = prefix else { continue };
                    candidate.distance += distance;
                    candidate.stars[i] = group.stars;
                    let slot = &mut dest[changed | usize::from(differs)];
                    if slot.is_none_or(|old: Scenario| {
                        if candidate.distance != old.distance { candidate.distance < old.distance }
                        else if exclude.is_some() { candidate.order() > old.order() }
                        else { candidate.order() < old.order() }
                    }) {
                        *slot = Some(candidate);
                    }
                }
            }
        }
        best = next;
    }
    Some(best[6][usize::from(exclude.is_some())]?.stars)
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
    let group = groups(3).find(|group| group.count != 0 && group.gain == gain)?;
    Some((group.count, i32::from(group.stars), group.limit))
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
