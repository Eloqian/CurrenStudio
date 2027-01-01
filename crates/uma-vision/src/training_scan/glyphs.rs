//! How many digits a gain has, counted by shape.
//!
//! A text reader takes a slit of floor between two sleeves for a 7, or drops the second digit of
//! "+14". The game draws these numbers in one way only: a square plus, then digits of one height at
//! a fixed distance, all with a white rim, centred in the column. Measured on 1099 recorded numbers.
use uma_core::{Frame, PixelFormat, StageRect};

use crate::{HsvRange, color_probe::hsv, region::Crop};

/// The fill runs from yellow to red, on both rows.
const FILL: HsvRange = HsvRange { hue_deg: [345.0, 52.0], saturation: [0.42, 1.0], value: [0.5, 1.0] };

/// Sizes at a page width of 720.
pub(super) struct Row {
    plus: f32,
    step: f32,
}

pub(super) const UPPER: Row = Row { plus: 17.5, step: 23.0 };
pub(super) const LOWER: Row = Row { plus: 22.0, step: 25.3 };

pub(super) struct Written {
    pub digits: u32,
    /// The number with its rim and nothing else.
    pub rect: StageRect,
    /// The same in black on white, without what lies behind it.
    pub picture: Frame,
}

struct Shape {
    left: f32,
    top: f32,
    width: f32,
    height: f32,
    /// All four corners are empty, as in a plus and not in the arrow before a value over 1200.
    cross: bool,
    /// How much of its surroundings is white. A number on a page in focus has at least 0.3.
    rim: f32,
    /// Its pixels in the crop.
    piece: Vec<usize>,
}

impl Shape {
    fn centre(&self) -> (f32, f32) {
        (self.left + self.width / 2.0, self.top + self.height / 2.0)
    }
}

/// Connected pieces of the fill, in units of a page 720 wide.
fn shapes(crop: &Crop<'_>, unit: f32) -> Vec<Shape> {
    let (width, height) = (crop.rect().width as usize, crop.rect().height as usize);
    let at = |i: usize| crop.rgb((i % width) as u32, (i / width) as u32);
    let mut open: Vec<bool> = (0..width * height).map(|i| FILL.contains(hsv(at(i)))).collect();
    let white: Vec<bool> = (0..width * height).map(|i| {
        let [r, g, b] = at(i);
        let low = r.min(g).min(b);
        low >= 195.0 && r.max(g).max(b) - low <= 60.0
    }).collect();
    let mut found = Vec::new();
    for start in 0..open.len() {
        if !std::mem::take(&mut open[start]) {
            continue;
        }
        let (mut piece, mut next) = (vec![start], 0);
        while let Some(&i) = piece.get(next) {
            next += 1;
            let (x, y) = (i % width, i / width);
            for (j, inside) in [
                (i.wrapping_sub(1), x > 0), (i + 1, x + 1 < width),
                (i.wrapping_sub(width), y > 0), (i + width, y + 1 < height),
            ] {
                if inside && std::mem::take(&mut open[j]) {
                    piece.push(j);
                }
            }
        }
        let bounds = |part: fn(usize, usize) -> usize| {
            let all = piece.iter().map(|&i| part(i, width));
            all.fold((usize::MAX, 0), |(low, high), v| (low.min(v), high.max(v)))
        };
        let ((left, right), (top, bottom)) = (bounds(|i, w| i % w), bounds(|i, w| i / w));
        let mut shape = Shape {
            rim: 0.0,
            piece: Vec::new(),
            left: left as f32 / unit, top: top as f32 / unit,
            width: (right + 1 - left) as f32 / unit, height: (bottom + 1 - top) as f32 / unit,
            cross: {
                let (w, h) = (right + 1 - left, bottom + 1 - top);
                // By the middle of each pixel, so that both sides are equally wide.
                let outer = |v: usize, all: usize| (2 * v + 1) * 2 < all || (2 * v + 1) * 2 > all * 3;
                piece.iter().filter(|&&i| outer(i % width - left, w) && outer(i / width - top, h)).count() * 8 < w * h / 4
            },
        };
        if (6.0..=28.0).contains(&shape.width) && (13.0..=32.0).contains(&shape.height)
        {
            shape.rim = rim(&piece, &white, width, height, (2.0 * unit).round().max(1.0) as usize);
            shape.piece = piece;
            found.push(shape);
        }
    }
    found
}

/// How much of the band around a piece is white.
fn rim(piece: &[usize], white: &[bool], width: usize, height: usize, reach: usize) -> f32 {
    let mut state = vec![0u8; white.len()];
    for &i in piece {
        let (x, y) = (i % width, i / width);
        for y in y.saturating_sub(reach)..=(y + reach).min(height - 1) {
            for x in x.saturating_sub(reach)..=(x + reach).min(width - 1) {
                state[y * width + x] = 1;
            }
        }
    }
    for &i in piece {
        state[i] = 0;
    }
    let (mut all, mut bright) = (0u32, 0u32);
    for (&near, &white) in state.iter().zip(white) {
        all += u32::from(near);
        bright += u32::from(near) * u32::from(white);
    }
    bright as f32 / all.max(1) as f32
}

fn plus(s: &Shape, row: &Row) -> bool {
    s.cross && (s.width - row.plus).abs() <= 4.0 && (s.height - row.plus).abs() <= 4.0
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Place {
    /// It begins with its plus, whether it can be read or not.
    Number,
    /// Something like a digit is left of a number under an effect.
    Unclear,
    Empty,
}

pub(super) fn place(frame: &Frame, column: StageRect, unit: f32, row: &Row) -> Place {
    let Some(crop) = Crop::new(frame, column) else { return Place::Unclear };
    let (shapes, rimless): (Vec<_>, Vec<_>) = shapes(&crop, unit).into_iter().partition(|s| s.rim >= 0.3);
    let width = crop.rect().width as f32 / unit;
    // Digits keep to the middle. What the edge of the column cuts off belongs to the scenery.
    let digit = |s: &Shape| !s.cross && (22.0..=31.0).contains(&s.height) && s.top > 0.0
        && s.left > 0.0 && s.left + s.width < width - 0.5 && (s.centre().0 - width / 2.0).abs() <= 38.0;
    if shapes.iter().any(|s| plus(s, row)) {
        Place::Number
    } else if shapes.iter().any(digit) || rimless.iter().any(|s| plus(s, row)) {
        // The rim fades first while a page is out of focus.
        Place::Unclear
    } else {
        Place::Empty
    }
}

/// A badge touching the ribbon can join the gold arrow to the background. Its
/// lower chevron is still visible one glyph before the plus. On the measured
/// ribbon, both gold arms end below the point and about half a plus height
/// separates the brown ridges. A plain gold patch cannot supply the prefix.
fn outlined_arrow(crop: &Crop<'_>, unit: f32, row: &Row, plus: &Shape) -> Option<f32> {
    use super::gain::{OVER1200_GOLD_FILL, OVER1200_GOLD_OUTLINE};
    let centre = plus.centre().0 - row.step;
    let left = centre - row.plus / 2.0;
    if left < 0.0 { return None; }
    let px = |v: f32| (v * unit).round() as u32;
    let edge = |x: f32| {
        let x = px(x);
        let brown = |y| OVER1200_GOLD_OUTLINE.contains(hsv(crop.rgb(x, y)));
        let bottom = (px(plus.top)..px(plus.top + plus.height).min(crop.rect().height)).rev().find(|&y| brown(y))?;
        let fill = bottom.checked_sub(px(row.plus / 4.0))?;
        let second = (bottom.saturating_sub(px(2.0 * row.plus / 3.0))..bottom.saturating_sub(px(row.plus / 3.0))).any(brown);
        OVER1200_GOLD_FILL.contains(hsv(crop.rgb(x, fill))).then_some((bottom, second))
    };
    let arm = row.plus / 3.0;
    let (west, top_left) = edge(centre - arm)?;
    let (tip, top_tip) = edge(centre)?;
    let (east, top_right) = edge(centre + arm)?;
    let double = top_left || top_tip || top_right;
    (double && tip + px(row.plus / 8.0) <= west.min(east)).then_some(left)
}

/// None when the number cannot be made out.
///
/// The arrow is drawn when the value with this gain is over 1200, and a badge often covers it. A
/// missing arrow moves the middle as far as a missing last digit does, the other way. So where an
/// arrow `has_to_lead`, only a number with its arrow is counted.
pub(super) fn written(frame: &Frame, column: StageRect, unit: f32, row: &Row, has_to_lead: bool) -> Option<Written> {
    let crop = Crop::new(frame, column)?;
    let shapes: Vec<_> = shapes(&crop, unit).into_iter().filter(|s| s.rim >= 0.3).collect();
    let mut best: Option<Written> = None;
    for plus in shapes.iter().filter(|s| plus(s, row)) {
        let (mut x, middle) = plus.centre();
        // The arrow has a place of its own and belongs to what stands in the middle.
        let arrow = shapes.iter().find(|s| {
            !s.cross && (17.0..=31.0).contains(&s.height) && (x - s.centre().0 - row.step).abs() <= 5.0
        });
        let arrow = arrow.map(|s| s.left).or_else(|| outlined_arrow(&crop, unit, row, plus));
        if has_to_lead && arrow.is_none() {
            continue;
        }
        let first = arrow.unwrap_or(plus.left);
        let (mut digits, mut top, mut bottom) = (0, plus.top, plus.top + plus.height);
        let mut ink = plus.piece.clone();
        while let Some(digit) = shapes.iter().find(|s| {
            (22.0..=31.0).contains(&s.height) && (s.centre().0 - x - row.step).abs() <= 3.6 && (s.centre().1 - middle).abs() <= 8.0
        }) {
            (x, digits) = (digit.centre().0, digits + 1);
            (top, bottom) = (top.min(digit.top), bottom.max(digit.top + digit.height));
            ink.extend(&digit.piece);
        }
        // Every digit has a place of the same width, however narrow it is itself.
        let right = x + 10.5;
        let shift = (first + right) / 2.0 - column.width as f32 / unit / 2.0;
        // One digit too few or too many would move the middle by twelve.
        if digits == 0 || !(-9.0..=5.0).contains(&shift) || best.as_ref().is_some_and(|b| b.digits >= digits) {
            continue;
        }
        let px = |v: f32, limit: u32| ((v * unit).round().max(0.0) as u32).min(limit);
        let (x0, x1) = (px(plus.left - 4.0, column.width), px(right + 4.0, column.width));
        let (y0, y1) = (px(top - 4.0, column.height), px(bottom + 4.0, column.height));
        let place = StageRect { x: x0, y: y0, width: x1 - x0, height: y1 - y0 };
        best = Some(Written {
            digits,
            rect: StageRect { x: column.x + x0, y: column.y + y0, ..place },
            picture: picture(frame, &ink, column.width, place),
        });
    }
    best
}

fn picture(frame: &Frame, ink: &[usize], width: u32, place: StageRect) -> Frame {
    let mut bytes = vec![255; (place.width * place.height * 4) as usize];
    for &i in ink {
        let (x, y) = ((i as u32 % width).wrapping_sub(place.x), (i as u32 / width).wrapping_sub(place.y));
        if x < place.width && y < place.height {
            bytes[((y * place.width + x) * 4) as usize..][..3].fill(0);
        }
    }
    Frame { width: place.width, height: place.height, format: PixelFormat::Rgba8, bytes: bytes.into(), ..*frame }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FLOOR: [u8; 3] = [215, 195, 150];
    const SLEEVE: [u8; 3] = [190, 35, 70];
    const INK: [u8; 3] = [250, 170, 60];
    /// The lower row of a column at a page width of 720.
    const COLUMN: StageRect = StageRect { x: 0, y: 0, width: 109, height: 45 };

    struct Page(Vec<u8>);

    impl Page {
        fn new() -> Self {
            Self([SLEEVE[0], SLEEVE[1], SLEEVE[2], 255].repeat(109 * 45))
        }

        fn fill(mut self, [x, y, width, height]: [usize; 4], rgb: [u8; 3]) -> Self {
            for row in y..(y + height).min(45) {
                for column in x..(x + width).min(109) {
                    self.0[(row * 109 + column) * 4..][..3].copy_from_slice(&rgb);
                }
            }
            self
        }

        fn drawn(self, [x, y, width, height]: [usize; 4]) -> Self {
            self.fill([x - 3, y - 3, width + 6, height + 6], [255; 3]).fill([x, y, width, height], INK)
        }

        fn plus(self, x: usize) -> Self {
            self.fill([x + 5, 7, 12, 28], [255; 3]).fill([x - 3, 15, 28, 12], [255; 3])
                .fill([x + 8, 10, 6, 22], INK).fill([x, 18, 22, 6], INK)
        }

        fn frame(self) -> Frame {
            Frame {
                width: 109, height: 45, frame_id: 1, captured_at_ms: 0,
                format: uma_core::PixelFormat::Rgba8, bytes: self.0.into(),
            }
        }

        fn digits(self) -> Option<u32> {
            self.digits_when(false)
        }

        fn digits_when(self, has_to_lead: bool) -> Option<u32> {
            written(&self.frame(), COLUMN, 1.0, &LOWER, has_to_lead).map(|seen| {
                assert!(seen.rect.x + seen.rect.width <= 86 + 12 * seen.digits, "{:?}", seen.rect);
                seen.digits
            })
        }
    }

    /// The leading arrow may touch the top of a ribbon even when the plus and
    /// digit still stand alone. Without the HUD, its outline must prove its place.
    #[test]
    fn a_gold_arrow_joined_to_a_ribbon_still_positions_the_bonus() {
        let drawn = || Page::new().fill([35, 12, 26, 24], [255; 3])
            .fill([44, 16, 7, 17], INK).fill([39, 21, 18, 7], INK)
            .drawn([60, 6, 20, 27]);
        let marker = |mut p: Page, double: bool, fill| {
            for x in 16usize..35 {
                let y = 18 + 2 * x.abs_diff(25) / 3;
                p = p.fill([x, y, 1, 8], fill).fill([x, y + 8, 1, 2], [125, 70, 25]);
                if double { p = p.fill([x, y, 1, 2], [125, 70, 25]); }
            }
            p
        };
        let read = |p: Page| written(&p.frame(), COLUMN, 1.0, &UPPER, false).map(|n| n.digits);
        assert_eq!(read(marker(drawn(), true, INK)), Some(1));
        assert_eq!(read(drawn()), None);
        assert_eq!(read(marker(drawn(), false, INK)), None);
        assert_eq!(read(marker(drawn(), true, [255; 3])), None);
        assert_eq!(read(marker(drawn().fill([60, 6, 20, 27], [255; 3]), true, INK)), None);
    }

    /// 28 December, a player's video: the floor between two sleeves beside a "+2" was read as a 7.
    #[test]
    fn a_slit_beside_the_number_is_no_digit() {
        let two = || Page::new().plus(29).drawn([57, 8, 20, 27]);
        assert_eq!(two().digits(), Some(1));
        assert_eq!(two().fill([84, 12, 10, 27], FLOOR).digits(), Some(1));
        // In the colour of the digits, but without their rim.
        assert_eq!(two().fill([83, 8, 20, 27], INK).digits(), Some(1));
        // Rimmed scraps between the digits stand off their places.
        assert_eq!(Page::new().plus(16).drawn([46, 8, 13, 27]).drawn([70, 8, 20, 27]).digits(), Some(2));
    }

    /// Over 1200 an arrow stands before the plus. It is neither the plus nor a digit.
    #[test]
    fn the_arrow_of_a_value_over_1200_is_no_digit() {
        let page = || Page::new().drawn([5, 10, 22, 25]).plus(31).drawn([60, 8, 13, 27]).drawn([82, 8, 20, 27]);
        assert_eq!(page().digits(), Some(2));
        assert_eq!(page().digits_when(true), Some(2));
    }

    /// With its arrow under a badge and its last digit lost, "+47" stands in the middle as "+4".
    #[test]
    fn a_number_that_may_lack_its_arrow_is_left_to_the_text_reader() {
        let page = || Page::new().plus(31).drawn([60, 8, 13, 27]);
        assert_eq!(page().digits(), Some(1));
        assert_eq!(page().digits_when(true), None);
    }

    #[test]
    fn a_number_begins_with_its_plus() {
        let seen = |page: Page| place(&page.frame(), COLUMN, 1.0, &LOWER);
        assert_eq!(seen(Page::new().plus(29)), Place::Number);
        assert_eq!(seen(Page::new()), Place::Empty);
        // The small plus of the upper row, one pixel wider than high.
        let small = Page::new().fill([38, 7, 12, 23], [255; 3]).fill([32, 13, 24, 12], [255; 3])
            .fill([41, 10, 6, 17], INK).fill([35, 16, 18, 6], INK);
        assert_eq!(place(&small.frame(), COLUMN, 1.0, &UPPER), Place::Number);
        // A flash hides the plus of "+30", so the place is not empty.
        assert_eq!(seen(Page::new().drawn([57, 8, 20, 27])), Place::Unclear);
        assert_eq!(seen(Page::new().drawn([92, 8, 17, 27])), Place::Empty);
    }

    /// Without its second digit the number would not stand in the middle.
    #[test]
    fn a_number_out_of_the_middle_is_left_to_the_text_reader() {
        assert_eq!(Page::new().plus(16).drawn([46, 8, 13, 27]).digits(), None);
        assert_eq!(Page::new().digits(), None);
    }
}
