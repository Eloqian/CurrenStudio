//! The trainee choice of the CN client: five cards a row in a list that can stand
//! at any height. The gold card frames give the rows. All lengths are canonical pixels.
use super::{CardSignature, CardSignatureIndex, cosine_similarity, portrait_key, portrait_signature};
use crate::{AnchoredRegion, color_probe::hsv, region::Crop};
use uma_core::{
    AnchorZone, Frame, StageRect, ViewportMapper,
    viewport::{CANONICAL_HEIGHT, CANONICAL_WIDTH},
};

pub const TRAINEE_COLUMNS: usize = 5;
const CARD_LEFT: f64 = 28.0;
const CARD_PITCH: f64 = 135.0;
/// The upright sides of a card frame, from its left edge.
const FRAME_SIDES: [f64; 2] = [4.0, 115.0];
/// Between the aptitude table and the filter bar.
const WINDOW: [f64; 2] = [641.0, 967.0];
/// The face the signatures were made from: left, top, width and height within a card.
/// The name of the scenario and the awakening level lie below it.
const FACE: [f64; 4] = [16.0, 2.0, 86.0, 66.0];
/// The game places every bust a little differently in its card.
const SHIFT_X: [f64; 5] = [0.0, -6.0, 6.0, -3.0, 3.0];
const SHIFT_Y: [f64; 7] = [-9.0, -3.0, 3.0, 9.0, -6.0, 0.0, 6.0];
/// The first shifts of both lists choose the outfits that are compared at every shift.
const COARSE: [usize; 2] = [3, 4];
const FINALISTS: usize = 12;
/// Measured on 260 recorded cards: the right outfit always came first, with at least
/// 0.52 and a lead of 0.054. The page header proves the choice after the tap.
const MIN_SCORE: f32 = 0.50;
const MIN_LEAD: f32 = 0.05;

#[derive(Debug, Clone, Copy)]
pub struct TraineeGridCell {
    /// None for a card that is covered or not known.
    pub card_id: Option<u32>,
    pub center: (i32, i32),
    pub score: f32,
}

/// Device coordinates only. The engine owns dispatch and swipe direction.
#[derive(Debug, Clone, Copy)]
pub struct ListSwipe {
    pub from: (i32, i32),
    pub to: (i32, i32),
    pub duration_ms: u32,
}

#[derive(Debug)]
pub struct ObservedTraineeGrid {
    pub cells: Vec<TraineeGridCell>,
    /// The cards in reading order, without their height on the screen.
    pub page_signature: String,
    /// Device height of the first readable row. It stands still when the list does.
    pub top: i32,
    pub scroll_swipe: ListSwipe,
}

fn device(mapper: &ViewportMapper, x: f64, y: f64) -> (i32, i32) {
    mapper.to_device(x, y, AnchorZone::Scale)
}

fn card_left(col: usize) -> f64 {
    CARD_LEFT + CARD_PITCH * col as f64
}

/// Whether most card sides are gold at this height.
fn on_frames(image: &Crop<'_>, mapper: &ViewportMapper, y: f64) -> bool {
    let gold = |x: f64| {
        let hits = [-1.0, 0.0, 1.0].into_iter().filter(|dx| {
            let (x, y) = device(mapper, x + dx, y);
            let c = hsv(image.rgb(x as u32, y as u32));
            (30.0..=58.0).contains(&c.h_deg) && c.s >= 0.28 && c.v >= 0.80
        });
        hits.count() >= 2
    };
    let sides = (0..TRAINEE_COLUMNS)
        .flat_map(|col| FRAME_SIDES.map(|side| card_left(col) + side))
        .filter(|&x| gold(x));
    sides.count() >= 6
}

/// The first gold line of every row whose faces are inside the window.
fn row_tops(image: &Crop<'_>, mapper: &ViewportMapper) -> Vec<f64> {
    let [start, end] = WINDOW;
    let lines: Vec<bool> = (0..=(end - start) as usize)
        .map(|i| on_frames(image, mapper, start - 1.0 + i as f64))
        .collect();
    let face = (FACE[1] + FACE[3]) as usize;
    let mut rows = Vec::new();
    let mut i = 1;
    while i + face < lines.len() {
        // An ornament can cover some sides for a few lines.
        let gold = lines[i..i + face - 5].iter().filter(|line| **line).count();
        if lines[i] && !lines[i - 1] && gold * 10 >= (face - 5) * 9 {
            rows.push(start - 1.0 + i as f64);
            i += face;
        }
        i += 1;
    }
    rows
}

fn face(left: f64, top: f64, dx: f64, dy: f64) -> Option<AnchoredRegion> {
    let [x, y, width, height] = FACE;
    let (x, y) = (left + x + dx, top + y + dy);
    let (w, h) = (f64::from(CANONICAL_WIDTH), f64::from(CANONICAL_HEIGHT));
    (y >= WINDOW[0] && y + height <= WINDOW[1]).then_some(AnchoredRegion {
        corners: [x / w, y / h, (x + width) / w, (y + height) / h],
        zone: AnchorZone::Scale,
    })
}

/// The outfit that fits best at any shift, if it leads every other one clearly.
fn identify(shifts: &[(usize, usize, Vec<f32>)], index: &CardSignatureIndex) -> Option<(u32, f32)> {
    let fit = |vector: &[f32], coarse: bool| {
        shifts
            .iter()
            .filter(|(x, y, _)| !coarse || (*x < COARSE[0] && *y < COARSE[1]))
            .map(|(_, _, seen)| cosine_similarity(seen, vector))
            .fold(f32::MIN, f32::max)
    };
    let best_first = |a: &(f32, &CardSignature), b: &(f32, &CardSignature)| b.0.total_cmp(&a.0);
    let mut entries: Vec<_> = index.entries.iter().map(|e| (fit(&e.vector, true), e)).collect();
    entries.sort_by(best_first);
    entries.truncate(FINALISTS);
    for (score, entry) in &mut entries {
        *score = fit(&entry.vector, false);
    }
    entries.sort_by(best_first);
    let &(score, CardSignature { id, .. }) = entries.first()?;
    let id = *id;
    let other = entries.iter().find(|(_, e)| e.id != id).map_or(f32::MIN, |(score, _)| *score);
    (id > 0 && score >= MIN_SCORE && score - other >= MIN_LEAD).then_some((id, score))
}

pub fn scan_trainee_grid(
    frame: &Frame,
    mapper: &ViewportMapper,
    index: &CardSignatureIndex,
) -> ObservedTraineeGrid {
    let whole = StageRect { x: 0, y: 0, width: frame.width, height: frame.height };
    let same_size = (frame.width, frame.height) == (mapper.raw_width, mapper.raw_height);
    let rows = Crop::new(frame, whole)
        .filter(|_| same_size)
        .map(|image| row_tops(&image, mapper))
        .unwrap_or_default();
    let mut cells = Vec::new();
    let mut keys = Vec::new();
    for &top in &rows {
        for col in 0..TRAINEE_COLUMNS {
            let left = card_left(col);
            let see = |dx, dy| portrait_signature(frame, mapper, face(left, top, dx, dy)?);
            // The last row can end early.
            let Some(plain) = see(0.0, 0.0) else { continue };
            let mut shifts = Vec::with_capacity(SHIFT_X.len() * SHIFT_Y.len());
            for (i, &dx) in SHIFT_X.iter().enumerate() {
                for (j, &dy) in SHIFT_Y.iter().enumerate() {
                    shifts.extend(see(dx, dy).map(|vector| (i, j, vector)));
                }
            }
            let hit = identify(&shifts, index);
            keys.push(hit.map_or_else(|| format!("~{}", portrait_key(&plain)), |(id, _)| id.to_string()));
            cells.push(TraineeGridCell {
                card_id: hit.map(|(id, _)| id),
                center: device(
                    mapper,
                    left + FACE[0] + FACE[2] / 2.0,
                    top + FACE[1] + FACE[3] / 2.0,
                ),
                score: hit.map_or(0.0, |(_, score)| score),
            });
        }
    }
    let middle = f64::from(CANONICAL_WIDTH) / 2.0;
    ObservedTraineeGrid {
        cells,
        page_signature: keys.join("|"),
        top: rows.first().map_or(0, |&top| device(mapper, 0.0, top).1),
        // The list runs on by up to a quarter of the way after the swipe. A row is
        // readable over 258 pixels, so none can pass between two pages.
        scroll_swipe: ListSwipe {
            from: device(mapper, middle, 905.0),
            to: device(mapper, middle, 710.0),
            duration_ms: 450,
        },
    }
}

/// The frame sides and the face of one card, for test pictures without artwork.
pub fn trainee_card(top: f64, col: usize) -> ([AnchoredRegion; 2], AnchoredRegion) {
    let (w, h) = (f64::from(CANONICAL_WIDTH), f64::from(CANONICAL_HEIGHT));
    let side = |x: f64| AnchoredRegion {
        corners: [(card_left(col) + x - 3.0) / w, top / h, (card_left(col) + x + 3.0) / w, (top + 110.0) / h],
        zone: AnchorZone::Scale,
    };
    let face = face(card_left(col), top, 0.0, 0.0).expect("a row inside the window");
    (FRAME_SIDES.map(side), face)
}
