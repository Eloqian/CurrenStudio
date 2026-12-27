//! Optional, calibrated numeric headers and per-card letter evidence.
use super::*;
use crate::ocr::single_label;

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct RaceDetailsLayout {
    pub cards: Vec<RaceCardLayout>,
}

/// The row identifies a single detected card by its tap center, even after scrolling.
#[derive(Deserialize)]
pub struct RaceCardLayout {
    pub row: AnchoredRegion,
    pub surface_grade: Option<AnchoredRegion>,
    pub distance_grade: Option<AnchoredRegion>,
    pub expected_points: Option<AnchoredRegion>,
}

fn number(text: &str) -> Option<u32> {
    let mut groups = text.split(',');
    let first = groups.next()?;
    if first.is_empty() || !first.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let mut result = first.parse::<u32>().ok()?;
    for group in groups {
        if first.len() > 3 || group.len() != 3 || !group.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        result = result.checked_mul(1000)?.checked_add(group.parse().ok()?)?;
    }
    Some(result)
}

/// Whether the goal line still asks for the first win. The game prints
/// 零胜战第1名 there until the trainee has won, and 参赛条件已达成 once
/// nothing is missing. Any other text leaves it unknown.
pub fn observe_first_win_missing(mapper: &ViewportMapper, boxes: &[OcrTextBox]) -> Option<bool> {
    let line = region_rect(mapper, GOAL_LINE, AnchorZone::Top)?;
    let mut labels = boxes.iter().filter(|b| b.centered_in(line)).filter_map(|b| b.confident_text(0.85));
    if labels.clone().any(|t| t.contains("零胜战")) {
        return Some(true);
    }
    labels.any(|t| t.contains("参赛条件已达成")).then_some(false)
}

/// The finishes a goal still lacks and the place they need, from the notice before its deadline:
/// 还需在重赏赛事2次进入第3.
pub fn observe_goal_places_missing(boxes: &[OcrTextBox]) -> Option<(u8, u8)> {
    let mut lines = boxes.iter().filter_map(|b| b.confident_text(0.85));
    lines.clone().find(|t| t.contains("目标达成次数不足"))?;
    let (count, place) = lines.find_map(|t| t.split_once("还需在")?.1.split_once("次进入第"))?;
    let no_digit = |c: char| !c.is_ascii_digit();
    Some((count.rsplit(no_digit).next()?.parse().ok()?, place.split(no_digit).next()?.parse().ok()?))
}

impl RaceDetailsLayout {
    pub fn bind_cards(
        &self,
        list: &mut ObservedRaceList,
        mapper: &ViewportMapper,
        boxes: &[OcrTextBox],
        confidence: f32,
    ) {
        let label = |r: Option<AnchoredRegion>| single_label(r?.pixels(mapper)?, boxes, confidence);
        let grade = |r| match label(r)?.as_bytes() {
            [ch @ (b'A'..=b'G' | b'S')] => Some(char::from(*ch)),
            _ => None,
        };
        let contains = |region: AnchoredRegion, card: &ObservedRaceCard| {
            region.pixels(mapper).is_some_and(|r| {
                let (x, y) = card.tap_center;
                (r.x..r.x + r.width).contains(&(x as u32))
                    && (r.y..r.y + r.height).contains(&(y as u32))
            })
        };
        for index in 0..list.cards.len() {
            let mut rows = self
                .cards
                .iter()
                .filter(|r| contains(r.row, &list.cards[index]));
            let Some(row) = rows.next().filter(|r| {
                rows.next().is_none()
                    && list.cards.iter().filter(|c| contains(r.row, c)).count() == 1
            }) else {
                continue;
            };
            let card = &mut list.cards[index];
            card.surface_grade = grade(row.surface_grade);
            card.distance_grade = grade(row.distance_grade);
            card.expected_points = label(row.expected_points).and_then(number);
        }
    }
}
