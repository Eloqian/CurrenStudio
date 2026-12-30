//! The text panel of a career event, and what its lines say about conditions.
use crate::region::Crop;
use crate::trainee_conditions::{CHARMING, CLUMSY, POSITIVE, PRACTICE_GOOD, condition_id};
use crate::{AnchoredRegion, OcrEngine};
use uma_core::{AnchorZone, Frame, StageRect, ViewportMapper};

const TEXT: [f64; 4] = [0.09, 0.752, 0.91, 0.865];
/// White below the last line, then the rim. Its colour depends on the speaker.
const FLOOR: [f64; 4] = [0.15, 0.866, 0.85, 0.879];
const RIM: [f64; 4] = [0.15, 0.883, 0.85, 0.893];
const COLUMNS: usize = 64;

/// One still picture of the panel.
#[derive(Debug, Clone, PartialEq)]
pub struct EventPanel {
    lines: Vec<StageRect>,
    /// Lines with coloured words. Every effect has them, speech is plain brown.
    effects: Vec<StageRect>,
    ink: Vec<bool>,
}

impl EventPanel {
    /// The scene behind shines through a little, so single pixels may differ.
    pub fn same_text(&self, other: &Self) -> bool {
        let moved = |a: u32, b: u32| a.abs_diff(b) > 2;
        self.ink.len() == other.ink.len()
            && self.lines.len() == other.lines.len()
            && !self.lines.iter().zip(&other.lines).any(|(a, b)| moved(a.y, b.y) || moved(a.width, b.width))
            && self.ink.iter().zip(&other.ink).filter(|(a, b)| a != b).count() * 500 < self.ink.len()
    }

    pub fn has_effects(&self) -> bool {
        !self.effects.is_empty()
    }

    /// Every effect, or nothing while one of them is unread.
    pub fn read_effects(&self, frame: &Frame, ocr: &OcrEngine) -> Option<Vec<String>> {
        self.effects.iter().map(|&line| {
            Some(ocr.recognize_roi(frame, line).ok()??.confident_text(0.85)?.to_owned())
        }).collect()
    }
}

/// The recovery line alone also appears on outings. On the CN rest result
/// (turns 58 and 66, 26 December) the four-character title follows the portrait.
pub fn rest_result(frame: &Frame, mapper: &ViewportMapper, ocr: &OcrEngine, lines: &[String]) -> bool {
    if !matches!(lines, [line] if matches!(line.as_str(), "体力回复了50" | "体力恢复了50")) {
        return false;
    }
    let title = AnchoredRegion { corners: [0.15, 0.188, 0.34, 0.218], zone: AnchorZone::Top };
    title.pixels(mapper).and_then(|r| ocr.recognize_roi(frame, r).ok().flatten())
        .is_some_and(|hit| hit.confident_text(0.90) == Some("放松完毕"))
}

fn darkest(rgb: [f32; 3]) -> f32 {
    rgb.into_iter().fold(255.0, f32::min)
}

fn is_coloured(frame: &Frame, line: StageRect) -> bool {
    let Some(crop) = Crop::new(frame, line) else { return false };
    let hits = (0..line.height).flat_map(|y| (0..line.width).map(move |x| (x, y))).filter(|&(x, y)| {
        let rgb = crop.rgb(x, y);
        darkest(rgb) < 130.0 && rgb.into_iter().fold(0.0, f32::max) >= 215.0
    }).count() as u32;
    // A single coloured character covers more than this.
    hits * 8 > line.height * line.height
}

fn is_rim(crop: &Crop<'_>, y: u32) -> bool {
    let width = crop.rect().width;
    let row: Vec<[f32; 3]> = (0..COLUMNS).map(|i| crop.rgb((i as u32 * width) / COLUMNS as u32, y)).collect();
    let middle = row[COLUMNS / 2];
    let brightest = middle.into_iter().fold(0.0, f32::max);
    let even = row.iter().filter(|p| p.iter().zip(middle).all(|(a, b)| (a - b).abs() <= 28.0)).count();
    brightest > 0.0 && (brightest - darkest(middle)) / brightest >= 0.18 && even * 10 >= COLUMNS * 9
}

pub fn probe_event_panel(frame: &Frame, mapper: &ViewportMapper) -> Option<EventPanel> {
    let crop = |corners| AnchoredRegion { corners, zone: AnchorZone::Scale }.crop(frame, mapper);
    let rim = crop(RIM)?;
    if !(0..rim.rect().height).any(|y| is_rim(&rim, y)) {
        return None;
    }
    let floor = crop(FLOOR)?;
    let StageRect { width, height, .. } = floor.rect();
    if (0..height).any(|y| (0..COLUMNS).any(|i| darkest(floor.rgb(i as u32 * width / COLUMNS as u32, y)) < 205.0)) {
        return None;
    }
    let text = crop(TEXT)?;
    let area = text.rect();
    let ink: Vec<bool> = (0..area.height).flat_map(|y| (0..area.width).map(move |x| (x, y)))
        .map(|(x, y)| darkest(text.rgb(x, y)) < 150.0).collect();
    let rows: Vec<&[bool]> = ink.chunks_exact(area.width as usize).collect();
    let mut lines = Vec::new();
    let mut top = None;
    for y in 0..=rows.len() {
        let inked = rows.get(y).is_some_and(|row| row.iter().filter(|&&dark| dark).count() > 2);
        match (inked, top) {
            (true, None) => top = Some(y),
            (false, Some(from)) => {
                top = None;
                lines.extend(line_rect(&rows[from..y], from as u32, area));
            }
            _ => {}
        }
    }
    let effects = lines.iter().copied().filter(|&line| is_coloured(frame, line)).collect();
    (!lines.is_empty()).then_some(EventPanel { lines, effects, ink })
}

/// `None` for a sliver. A list in motion cuts its first or last line, the others count.
fn line_rect(rows: &[&[bool]], top: u32, area: StageRect) -> Option<StageRect> {
    let height = rows.len() as u32;
    if height * 100 < area.height * 11 {
        return None;
    }
    let left = rows.iter().filter_map(|r| r.iter().position(|&d| d)).min()? as u32;
    let right = rows.iter().filter_map(|r| r.iter().rposition(|&d| d)).max()? as u32;
    let pad = height / 6;
    let (x, y) = (left.saturating_sub(pad), top.saturating_sub(pad));
    Some(StageRect {
        x: area.x + x, y: area.y + y,
        width: (right + pad + 1).min(area.width) - x,
        height: (top + height + pad).min(area.height) - y,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConditionNews {
    Gained(u8),
    /// The event would have given a condition that is already there.
    Held(u8),
    Cured(u8),
    /// About a condition, in words that do not settle which or what.
    Unclear,
}

/// `None` for a line that is not about a condition.
pub fn condition_news(line: &str) -> Option<ConditionNews> {
    let (kind, name): (fn(u8) -> ConditionNews, &str) = if let Some(name) = line.strip_prefix("获得了状态") {
        (ConditionNews::Gained, name)
    } else if let Some(name) = line.strip_prefix("当前已成为") {
        (ConditionNews::Held, name)
    } else if let Some(name) = line.strip_suffix("已改善") {
        (ConditionNews::Cured, name)
    } else {
        let wanted = [CLUMSY, CHARMING, PRACTICE_GOOD, POSITIVE];
        return crate::trainee_conditions::mentions(line, &wanted).then_some(ConditionNews::Unclear);
    };
    let name = name.trim_matches(|c: char| !('\u{4e00}'..='\u{9fff}').contains(&c));
    Some(condition_id(name).map_or(ConditionNews::Unclear, kind))
}

#[cfg(test)]
#[path = "event_panel_tests.rs"]
mod tests;
