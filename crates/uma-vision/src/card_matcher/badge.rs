//! The symbol at the top left of a training portrait, separate from the face and the ring.
use crate::{HsvColor, HsvRange, color_probe::hsv, region::Crop};

const SIDE: usize = 11;
type Grid = [[HsvColor; SIDE]; SIDE];

fn white(c: HsvColor) -> bool {
    c.s <= 0.22 && c.v >= 0.88
}

/// The uncovered rim runs diagonally through the badge area and has a darker inner edge.
/// A missing or blurred symbol alone cannot tell us that the portrait is bare.
fn uncovered_rim(pixels: &Grid) -> bool {
    (2..SIDE).all(|x| white(pixels[12 - x][x]))
        && (3..SIDE).all(|x| white(pixels[13 - x][x]))
        && (7..SIDE).all(|x| !white(pixels[16 - x][x]))
}

struct Mark {
    kind: u8,
    hue: [f32; 2],
    points: [&'static [u8; SIDE]; SIDE],
}

impl Mark {
    fn matches(&self, pixels: &Grid) -> bool {
        let ink = HsvRange { hue_deg: self.hue, saturation: [0.36, 1.0], value: [0.45, 1.0] };
        let mut missed = 0;
        for (points, row) in self.points.iter().zip(pixels) {
            for (&point, &pixel) in points.iter().zip(row) {
                if point == b'W' && !white(pixel) || point == b'C' && !ink.contains(pixel) {
                    missed += 1;
                    // Up to three sampled edges change with the row. A different symbol of
                    // the same colour missed at least twelve points in the calibration set.
                    if missed > 3 {
                        return false;
                    }
                }
            }
        }
        true
    }
}

pub(super) fn read(crop: &Crop<'_>) -> (Option<u8>, bool) {
    let pixels: Grid = std::array::from_fn(|y| std::array::from_fn(|x| hsv(crop.sample(x, y, SIDE, SIDE))));
    let kind = MARKS.iter().find(|m| m.matches(&pixels)).map(|m| m.kind);
    (kind, kind.is_none() && uncovered_rim(&pixels))
}

// Measured on our CN captures. Align the inner 21 px square of each badge across the
// five rows, sample at 11 x 11 pixel centres and keep the stable white (W) and coloured
// (C) positions. Dots omit antialiased edges. Group uses the same mark on the deck
// page, scaled to this grid. The friend and group symbols have distinct colours and shapes.
const MARKS: [Mark; 7] = [
    Mark { // Speed
        kind: 0, hue: [185., 230.],
        points: [
            b"CCCCCCCCCCC", b"CCCCCCCCCCC", b"CCCCC.WW..C", b"CCCCCC....C",
            b"CCCCCWW..CC", b"CC..WWWWWCC", b"C..WWWWWWCC", b"CW.C..WW.CC",
            b"CCC...CCCCC", b"CCCCCC..CCC", b"CCCCCCCCCCC",
        ],
    },
    Mark { // Stamina
        kind: 1, hue: [349., 16.],
        points: [
            b"CCCCCCCCCCC", b"CCCCCCCCCCC", b"CC...C...CC", b"C..WW..WW.C",
            b"C.WWWWWWW..", b"CCWWWWWWW.C", b"CC.WWWWW.CC", b"CCC.WWW.CCC",
            b"CCCC.W.CCCC", b"CCCCC.CCCCC", b"CCCCCCCCCCC",
        ],
    },
    Mark { // Power
        kind: 2, hue: [17., 46.],
        points: [
            b"CCCCCCCCCCC", b"CCCC...CCCC", b"CCC.WW.CCCC", b"CCCW..CCCCC",
            b"CCCW.CCCCCC", b"CC.W.CCCCCC", b"CC.W.C.WW.C", b"CCWW..WWW.C",
            b"C.WWW.WWWWC", b"CC.......CC", b"CCCCCCCCCCC",
        ],
    },
    Mark { // Guts
        kind: 3, hue: [318., 348.],
        points: [
            b"CCCCCCCCCCC", b"CCCC..CCCCC", b"CCCC..CCCCC", b"CCC.WW..CCC",
            b"CC.WWWWWCCC", b"CC.WWWWW.CC", b"CCWWWWWW.CC", b"CCWW...W.CC",
            b"CC.WCC.W.CC", b"CCC.CC..CCC", b"CCCCCCCCCCC",
        ],
    },
    Mark { // Wit
        kind: 4, hue: [140., 180.],
        points: [
            b"CCCCCCCCCCC", b"CCCCCCCCCCC", b"CCC.WWW..CC", b"C.WWWWWWW.C",
            b"C..WWWWWWCC", b"CC...C.C..C", b"CCWWWWW.C.C", b"CCWWWWW.WCC",
            b"CC..WW..WCC", b"CCCCCCC..CC", b"CCCCCCCCCCC",
        ],
    },
    Mark { // Friend
        kind: 5, hue: [39., 46.],
        points: [
            b".WWWW.WWWWW", b"WWW.CCCCWWW", b"WW.CCCCCC.W", b"W.CCCCCCC.W",
            b"W.C..CC.CCW", b"W.CCCCCCCC.", b"W.CC.CC.CCW", b"WW.CCCCCC.W",
            b"WW..CCCC.WW", b"WWW.CCCC.WW", b".W.CCCCC.WW",
        ],
    },
    Mark { // Group
        kind: 6, hue: [65., 135.],
        points: [
            b".WWWWWWWWW.", b"WWW.CCC.WWW", b"WW.CCCCCWWW", b".CCCCC.CCC.",
            b"CCCCCCCCCCC", b"CCCCCC.CCCC", b"CCCCCCCCCC.", b".CC.CCCCCCW",
            b"CCCCCCCCCC.", b"CCCCCCCCCC.", b"WWW.....WWW",
        ],
    },
];
