//! The course line of each card: 东京 草地 1600米（英里）逆.
use super::*;
use crate::ocr::line_label;

/// Surface, distance, distance type and track.
type Course = (Option<String>, Option<u32>, Option<String>, Option<String>);

pub(super) struct CourseLine {
    /// Middle of the line as a share of the picture height.
    pub y: f64,
    pub course: Course,
}

/// From the middle of the course line to the middle of the fans printed below it.
const FANS_BELOW: f64 = 0.0455;
/// The surface and distance marks of a card stand right of this.
const MARKS_LEFT: f64 = 0.79;

/// Whether the game prints this distance together with this type.
fn agree(distance: u32, kind: Option<&str>) -> bool {
    match kind {
        Some("短距离") => (1000..=1400).contains(&distance),
        Some("英里") => (1500..=1800).contains(&distance),
        Some("中距离") => (1900..=2400).contains(&distance),
        Some("长距离") => (2500..=3600).contains(&distance),
        _ => false,
    }
}

/// The line that the page reader cut into this box and others beside it. Two boxes can
/// share an edge, and the edge of 地 then reads as one more digit: 11600米（英里）.
/// Only a distance that agrees with the printed type is taken.
fn joined(row: StageRect, boxes: &[OcrTextBox]) -> Option<Course> {
    let (surface, distance, kind, track) = parse_spec_line(&line_label(row, boxes, 0.80)?);
    let pieces = || boxes.iter().filter(|b| b.centered_in(row) && b.confident_text(0.80).is_some());
    let shared_edge = || pieces().any(|number| {
        number.text.trim().starts_with(|c: char| c.is_ascii_digit())
            && pieces().any(|b| b.rect_px.x < number.rect_px.x && number.rect_px.x < b.rect_px.x + b.rect_px.width)
    });
    let printed = distance.filter(|&m| agree(m, kind.as_deref())).or_else(|| {
        distance.filter(|m| (10_000..100_000).contains(m)).map(|m| m % 10_000)
            .filter(|&m| agree(m, kind.as_deref()) && shared_edge())
    })?;
    Some((Some(surface?), Some(printed), kind, track))
}

/// The readable course lines from top to bottom, and whether a card that is wholly
/// inside the list has none. A card cut by the edge of the list does not count.
pub(super) fn course_lines(mapper: &ViewportMapper, boxes: &[OcrTextBox]) -> Option<(Vec<CourseLine>, bool)> {
    let page = region_rect(mapper, [0.0, 0.0, 1.0, 1.0], AnchorZone::Scale)?;
    let column = region_rect(mapper, [0.42, 0.550, 0.96, 0.790], AnchorZone::Scale)?;
    let beside_marks = region_rect(mapper, [0.42, 0.550, MARKS_LEFT, 0.790], AnchorZone::Scale)?;
    let fans = region_rect(mapper, [0.43, LIST[1], 0.68, LIST[3]], AnchorZone::Scale)?;
    let middle = |b: &OcrTextBox| {
        (f64::from(b.rect_px.y) + f64::from(b.rect_px.height) * 0.5 - f64::from(page.y)) / f64::from(page.height.max(1))
    };

    let mut lines = Vec::new();
    let mut unread = Vec::new();
    for b in boxes.iter().filter(|b| b.centered_in(column)) {
        let Some(text) = b.confident_text(0.80) else { continue };
        let (on_ground, measured) = (text.contains("草地") || text.contains("泥地"), text.contains('米'));
        let y = middle(b);
        let whole = (on_ground && measured).then(|| parse_spec_line(text));
        let row = StageRect { x: column.x, width: column.width, ..b.rect_px };
        let course = if whole.as_ref().is_some_and(|(.., track)| track.is_some()) {
            whole
        } else if whole.is_some() {
            // Only the track is missing. Half of its name, as beside a touch, does not help.
            joined(row, boxes).filter(|(.., track)| track.as_ref().is_some_and(|t| t.chars().count() > 1)).or(whole)
        } else if (on_ground || measured) && b.centered_in(beside_marks) {
            joined(row, boxes)
        } else {
            continue;
        };
        match course {
            Some(course) => lines.push(CourseLine { y, course }),
            None => unread.push(y),
        }
    }
    lines.sort_by(|a, b| a.y.total_cmp(&b.y));
    lines.dedup_by(|b, a| b.y - a.y < 0.06);

    unread.extend(boxes.iter().filter(|b| {
        b.centered_in(fans) && b.confident_text(0.80).is_some_and(|t| t.contains('人') && parse_uint_commas(t).is_some())
    }).map(|b| middle(b) - FANS_BELOW));
    let unread_card = unread.iter().any(|y| {
        y - CARD_ABOVE >= LIST[1] && y + CARD_BELOW <= LIST[3] && lines.iter().all(|line| (line.y - y).abs() >= 0.06)
    });
    Some((lines, unread_card))
}
