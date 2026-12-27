//! Pure-vision scanner for `赛事一览` race cards, grades, fans, selection brackets, and goal urgency.

use serde::{Deserialize, Serialize};
use uma_core::{AnchorZone, Frame, StageRect, ViewportMapper};

use crate::color_probe::{HsvRange, hsv, samples};
use crate::{AnchoredRegion, OcrTextBox, is_green_button, is_white_button};

mod confirm;
mod course;
mod details;
mod grade;
use grade::classify_grade;
pub use details::{RaceCardLayout, RaceDetailsLayout, observe_first_win_missing, observe_goal_places_missing};
pub use confirm::{PrintedCourse, RaceConfirmKind, RaceConfirmLayout, RaceConfirmModal, observe_race_confirm};

const LIST: [f64; 4] = [0.025, 0.540, 0.975, 0.805];
/// A card reaches this far above and below the middle of its course line.
const CARD_ABOVE: f64 = 0.025;
const CARD_BELOW: f64 = 0.082;
const HSV_SAMPLES: f32 = 512.0;
/// What a trainee still lacks for the next goal race.
const GOAL_LINE: [f64; 4] = [0.48, 0.075, 0.88, 0.110];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ObservedRaceGrade {
    G1,
    G2,
    G3,
    Op,
    PreOp,
    Special,
    Maiden,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ObservedRaceCard {
    pub name_ocr: String,
    pub grade: Option<ObservedRaceGrade>,
    pub surface: Option<String>,
    pub distance_m: Option<u32>,
    pub distance_type: Option<String>,
    pub track_prefix: Option<String>,
    pub expected_fans: Option<u32>,
    #[serde(default)]
    pub expected_points: Option<u32>,
    /// Raw number of gold hits for existing diagnostic readers. May be partial.
    pub aptitude_stars: u8,
    /// Only known when both suitability indicators can be read.
    #[serde(default)]
    pub aptitude_marks: Option<u8>,
    /// Independent letter evidence, unavailable on mark-only cards.
    #[serde(default)]
    pub surface_grade: Option<char>,
    #[serde(default)]
    pub distance_grade: Option<char>,
    pub is_selected: bool,
    pub is_goal: bool,
    pub is_reserved: bool,
    pub is_unavailable: bool,
    pub tap_center: (i32, i32),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ObservedRaceList {
    pub current_fans: Option<u32>,
    pub goal_fans_remaining: Option<u32>,
    pub is_race_day: bool,
    pub selected_preview_name: Option<String>,
    pub cards: Vec<ObservedRaceCard>,
    /// A card is wholly inside the list, but its course line could not be read.
    #[serde(default)]
    pub unread_card: bool,
    pub enter_button: Option<(i32, i32)>,
    pub back_button: Option<(i32, i32)>,
    pub list_rect_px: Option<StageRect>,
    pub scroll_strip_px: Option<StageRect>,
}

fn region_rect(mapper: &ViewportMapper, corners: [f64; 4], zone: AnchorZone) -> Option<StageRect> {
    AnchoredRegion { corners, zone }.pixels(mapper)
}
fn rect_center(r: StageRect) -> (i32, i32) {
    (r.x.saturating_add(r.width / 2) as i32, r.y.saturating_add(r.height / 2) as i32)
}

fn hsv_cov(frame: &Frame, mapper: &ViewportMapper, corners: [f64; 4], zone: AnchorZone, range: HsvRange) -> f32 {
    let Some(crop) = (AnchoredRegion { corners, zone }).crop(frame, mapper) else {
        return 0.0;
    };
    samples(&crop).filter(|&rgb| range.contains(hsv(rgb))).count() as f32 / HSV_SAMPLES
}

fn is_latin_subtitle(s: &str) -> bool {
    let t = s.trim();
    t.is_ascii()
        && t.bytes().filter(u8::is_ascii_alphabetic).count() >= 4
        && !["Pre-OP", "L'Arc"].iter().any(|name| t.eq_ignore_ascii_case(name))
}

fn join_ocr(boxes: &[OcrTextBox], rect: StageRect, min_conf: f32, exclude: &[&str]) -> String {
    let mut hits: Vec<&OcrTextBox> = boxes
        .iter()
        .filter(|b| {
            b.centered_in(rect)
                && b.confident_text(min_conf)
                    .is_some_and(|t| !exclude.iter().any(|e| t.contains(e)))
        })
        .collect();
    // Strip English/French logo subtitles only alongside a localized title.
    // Short abbreviations like NHK and grade symbols can be part of the name.
    if hits.iter().any(|b| b.text.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c))) {
        // ASCII GI/GII are detached emblems in the confirmation logo. The
        // localized GⅠ/GⅡ/GⅢ forms and G1/G2/G3 remain valid title tokens.
        hits.retain(|b| !is_latin_subtitle(&b.text) && !matches!(b.text.trim(), "GI" | "GII"));
    }
    hits.sort_by_key(|b| (b.rect_px.y, b.rect_px.x));
    hits.into_iter().map(|b| b.text.trim()).collect()
}

fn parse_uint_commas(text: &str) -> Option<u32> {
    let start = text.find(|c: char| c.is_ascii_digit())?;
    // A clipped comma can read as a period. Either way it separates thousands.
    let is_separator = |c: char| matches!(c, ',' | '，' | '.');
    let run = &text[start..];
    let end = run.find(|c: char| !c.is_ascii_digit() && !is_separator(c)).unwrap_or(run.len());
    let mut groups = run[..end].split(is_separator);
    let mut digits = groups.next()?.to_owned();
    for group in groups {
        if group.len() != 3 {
            return None;
        }
        digits.push_str(group);
    }
    digits.parse().ok()
}

fn goal_fans_remaining(boxes: &[OcrTextBox], rect: StageRect) -> Option<u32> {
    let labels = boxes.iter().filter(|b| b.centered_in(rect)).filter_map(|b| b.confident_text(0.85));
    let achieved = labels.clone().any(|t| t.contains("参赛条件已达成"));
    if !labels.clone().any(|t| t.contains("剩余")) {
        return achieved.then_some(0);
    }
    let mut deficits = labels.filter(|t| t.contains('人')).filter_map(parse_uint_commas);
    let first = deficits.next()?;
    ((!achieved || first == 0) && deficits.all(|n| n == first)).then_some(first)
}

fn parse_spec_line(text: &str) -> (Option<String>, Option<u32>, Option<String>, Option<String>) {
    let (surface, surf_idx) = if let Some(i) = text.find("草地") {
        (Some("草地".to_owned()), Some(i))
    } else if let Some(i) = text.find("泥地") {
        (Some("泥地".to_owned()), Some(i))
    } else {
        (None, None)
    };
    let track_prefix = surf_idx
        // The grade badge can run into the line: OP东京草地2000米.
        .map(|i| text[..i].trim_start_matches(|c| !('\u{4e00}'..='\u{9fff}').contains(&c)).trim().to_owned())
        .filter(|s| !s.is_empty());
    let distance_m = text.find('米').and_then(|mi| {
        let before = &text[..mi];
        let start = before.rfind(|c: char| !c.is_ascii_digit()).map_or(0, |i| i + before[i..].chars().next().map_or(1, char::len_utf8));
        before[start..].parse().ok()
    });
    let distance_type = ["短距离", "英里", "中距离", "长距离"]
        .into_iter()
        .find(|d| text.contains(d))
        .map(str::to_owned);
    (surface, distance_m, distance_type, track_prefix)
}

fn read_marks(frame: &Frame, mapper: &ViewportMapper, y: f64) -> (u8, Option<u8>) {
    const STAR_GOLD: HsvRange = HsvRange { hue_deg: [25.0, 58.0], saturation: [0.45, 1.0], value: [0.65, 1.0] };
    let mut hits = 0;
    let mut readable = true;
    for (top, bottom) in [(0.020, 0.044), (0.044, 0.068)] {
        let region = AnchoredRegion {
            corners: [0.793, y + top, 0.832, y + bottom],
            zone: AnchorZone::Scale,
        };
        let Some(crop) = region.crop(frame, mapper) else {
            readable = false;
            continue;
        };
        let mut gold = 0;
        let mut white = 0;
        for rgb in samples(&crop) {
            let color = hsv(rgb);
            gold += u32::from(STAR_GOLD.contains(color));
            white += u32::from(crate::paddock_and_evo::CARD_WHITE.contains(color));
        }
        let marked = gold as f32 / HSV_SAMPLES >= 0.12;
        hits += u8::from(marked);
        // An absent mark requires visible card background. A clipped or
        // occluded slot is not evidence of zero suitability.
        readable &= y + bottom <= LIST[3] && (marked || (gold == 0 && white as f32 > HSV_SAMPLES / 2.0));
    }
    (hits, readable.then_some(hits))
}

fn find_unique_green_or_white(
    frame: &Frame,
    mapper: &ViewportMapper,
    boxes: &[OcrTextBox],
    corners: [f64; 4],
    label: &str,
    want_green: bool,
) -> Option<(i32, i32)> {
    let rect = region_rect(mapper, corners, AnchorZone::Bottom)?;
    let mut hits = boxes.iter().filter(|b| {
        b.centered_in(rect)
            && b.confident_text(0.85) == Some(label)
            && if want_green { is_green_button(frame, b.rect_px) } else { is_white_button(frame, b.rect_px) }
    });
    let first = hits.next()?;
    hits.next().is_none().then(|| rect_center(first.rect_px))
}

/// Observes `赛事一览` race list cards, selection brackets, fan header, and action buttons.
pub fn observe_race_list(
    frame: &Frame,
    mapper: &ViewportMapper,
    boxes: &[OcrTextBox],
) -> Option<ObservedRaceList> {
    let header_r = region_rect(mapper, [0.00, 0.00, 0.24, 0.045], AnchorZone::Top)?;
    let bottom_r = region_rect(mapper, [0.00, 0.78, 1.00, 1.00], AnchorZone::Bottom)?;
    // The heading can be read in two pieces that share a glyph: 赛事一 + 一览.
    let headed = |part| boxes.iter().any(|b| b.centered_in(header_r) && b.confident_text(0.85).is_some_and(|t| t.contains(part)));
    let button = |label| boxes.iter().any(|b| b.centered_in(bottom_r) && b.confident_text(0.85) == Some(label));
    let (forecast, plan) = (button("预测"), button("参赛计划"));
    // No other page has both buttons, so a poorly read heading does not matter there.
    let titled = headed("赛事一") && headed("一览") && (forecast || plan || button("返回"));
    if !titled && !(forecast && plan)
        || confirm::detect_kind(boxes).is_some()
    {
        return None;
    }

    let full_scale_r = region_rect(mapper, [0.0, 0.0, 1.0, 1.0], AnchorZone::Scale)?;
    let scale_h = f64::from(full_scale_r.height.max(1));
    let scale_y0 = f64::from(full_scale_r.y);

    let fans_r = region_rect(mapper, [0.04, 0.425, 0.32, 0.465], AnchorZone::Scale)?;
    let current_fans = boxes
        .iter()
        .filter(|b| b.centered_in(fans_r))
        .filter_map(|b| b.confident_text(0.85).filter(|t| t.contains('人')).and_then(parse_uint_commas))
        .next();

    let goal_r = region_rect(mapper, [0.50, 0.075, 0.88, 0.110], AnchorZone::Top)?;
    let goal_fans_remaining = goal_fans_remaining(boxes, goal_r);

    let race_day_r = region_rect(mapper, [0.03, 0.05, 0.21, 0.10], AnchorZone::Top)?;
    let is_race_day = boxes.iter().any(|b| b.centered_in(race_day_r) && b.confident_text(0.85).is_some_and(|t| t.contains("比赛日")));

    let preview_r = region_rect(mapper, [0.48, 0.22, 0.92, 0.34], AnchorZone::Scale)?;
    let preview_txt = join_ocr(boxes, preview_r, 0.80, &[]);
    let selected_preview_name = (!preview_txt.is_empty()).then_some(preview_txt);

    let (lines, unread_card) = course::course_lines(mapper, boxes)?;

    const BRACKET_GREEN: HsvRange = HsvRange { hue_deg: [65.0, 125.0], saturation: [0.45, 1.0], value: [0.65, 1.0] };

    let mut cards = Vec::new();
    for course::CourseLine { y: spec_ny, course } in lines {
        let card_y0 = (spec_ny - CARD_ABOVE).clamp(0.0, 1.0);
        let card_y1 = (spec_ny + CARD_BELOW).clamp(0.0, 1.0);
        let name_ocr = region_rect(mapper, [0.05, (card_y0 + 0.015).min(card_y1), 0.36, card_y1], AnchorZone::Scale)
            .map(|r| join_ocr(boxes, r, 0.72, &["目标", "推荐", "预约"]))
            .unwrap_or_default();
        let (surface, distance_m, distance_type, track_prefix) = course;
        let expected_fans = region_rect(mapper, [0.43, (spec_ny + 0.018).min(card_y1), 0.68, card_y1], AnchorZone::Scale)
            .and_then(|r| {
                // Scenario points can fill the row above. Only fans are counted in people.
                boxes.iter().filter(|b| b.centered_in(r))
                    .filter_map(|b| b.confident_text(0.80).filter(|t| t.contains('人')).and_then(parse_uint_commas))
                    .next()
            });
        let (aptitude_stars, aptitude_marks) = read_marks(frame, mapper, spec_ny);
        let is_selected = hsv_cov(frame, mapper, [0.025, (card_y0 - 0.005).max(0.0), 0.060, card_y0 + 0.025], AnchorZone::Scale, BRACKET_GREEN) >= 0.18
            || hsv_cov(frame, mapper, [0.025, (card_y1 - 0.020).max(0.0), 0.060, (card_y1 + 0.012).min(1.0)], AnchorZone::Scale, BRACKET_GREEN) >= 0.18;
        let is_goal = region_rect(mapper, [0.06, (card_y0 - 0.012).max(0.0), 0.34, spec_ny], AnchorZone::Scale)
            .is_some_and(|r| boxes.iter().any(|b| b.centered_in(r) && b.confident_text(0.80) == Some("目标")));
        let is_reserved = region_rect(mapper, [0.65, (card_y0 - 0.015).max(0.0), 0.96, spec_ny], AnchorZone::Scale)
            .is_some_and(|r| boxes.iter().any(|b| b.centered_in(r) && b.confident_text(0.75).is_some_and(|t| t.contains("预约"))));
        let is_unavailable = region_rect(mapper, [0.03, card_y0, 0.96, card_y1], AnchorZone::Scale).is_some_and(|r| {
            boxes.iter().any(|b| {
                b.centered_in(r)
                    && b.confident_text(0.75).is_some_and(|t| {
                        ["出走不可能", "无法参赛", "条件不足", "粉丝数不足"].iter().any(|k| t.contains(k))
                    })
            })
        });
        cards.push(ObservedRaceCard {
            name_ocr,
            grade: classify_grade(frame, mapper, boxes, spec_ny),
            surface,
            distance_m,
            distance_type,
            track_prefix,
            expected_fans,
            expected_points: None,
            aptitude_stars,
            aptitude_marks,
            surface_grade: None,
            distance_grade: None,
            is_selected,
            is_goal,
            is_reserved,
            is_unavailable,
            tap_center: (
                full_scale_r.x as i32 + full_scale_r.width as i32 / 2,
                (scale_y0 + (spec_ny + 0.030) * scale_h).round() as i32,
            ),
        });
    }

    Some(ObservedRaceList {
        current_fans,
        goal_fans_remaining,
        is_race_day,
        selected_preview_name,
        cards,
        unread_card,
        enter_button: find_unique_green_or_white(frame, mapper, boxes, [0.30, 0.81, 0.70, 0.88], "参赛", true),
        back_button: find_unique_green_or_white(frame, mapper, boxes, [0.03, 0.93, 0.21, 0.99], "返回", false),
        list_rect_px: region_rect(mapper, LIST, AnchorZone::Scale),
        scroll_strip_px: region_rect(mapper, [0.060, 0.555, 0.940, 0.790], AnchorZone::Scale),
    })
}

/// Reads the turns to the next career goal and the fans it still lacks.
pub fn observe_goal_fan_urgency(
    frame: &Frame,
    mapper: &ViewportMapper,
    boxes: &[OcrTextBox],
) -> Option<(u16, u32)> {
    observe_goal_fan_urgency_with_ocr(frame, mapper, boxes, None)
}

/// Fast-path variant of `observe_goal_fan_urgency` supporting two tight ROI OCR calls when `boxes` is empty.
pub fn observe_goal_fan_urgency_with_ocr(
    frame: &Frame,
    mapper: &ViewportMapper,
    boxes: &[OcrTextBox],
    ocr: Option<&crate::OcrEngine>,
) -> Option<(u16, u32)> {
    let cd_r = region_rect(mapper, [0.025, 0.045, 0.16, 0.098], AnchorZone::Top)?;
    let goal_r = region_rect(mapper, GOAL_LINE, AnchorZone::Top)?;
    let mut roi_buf = Vec::new();
    let effective_boxes: &[OcrTextBox] = if !boxes.is_empty() {
        boxes
    } else if let Some(engine) = ocr {
        for r in [cd_r, goal_r] {
            if let Ok(Some(b)) = engine.recognize_roi(frame, r) {
                roi_buf.push(b);
            }
        }
        &roi_buf
    } else {
        boxes
    };
    let mut counts = effective_boxes.iter()
        .filter(|b| b.centered_in(cd_r))
        .filter_map(|b| crate::turn_reader::parse_countdown(b.confident_text(0.85)?));
    let turns = counts.next()?;
    if !(1..=30).contains(&turns) || counts.any(|n| n != turns) {
        return None;
    }
    Some((turns, goal_fans_remaining(effective_boxes, goal_r)?))
}

#[cfg(test)]
mod regressions;

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use uma_core::PixelFormat;

    pub(super) fn mk_frame(w: u32, h: u32, paints: &[([f64; 4], [u8; 4])]) -> (Frame, ViewportMapper) {
        let mut buf = vec![245u8; (w * h * 4) as usize];
        for (n, rgba) in paints {
            let (x0, y0) = ((n[0] * f64::from(w)) as u32, (n[1] * f64::from(h)) as u32);
            let (x1, y1) = ((n[2] * f64::from(w)) as u32, (n[3] * f64::from(h)) as u32);
            for y in y0..y1 {
                for x in x0..x1 {
                    let i = ((y * w + x) * 4) as usize;
                    buf[i..i + 4].copy_from_slice(rgba);
                }
            }
        }
        (
            Frame { frame_id: 1, width: w, height: h, format: PixelFormat::Rgba8, captured_at_ms: 0, bytes: Arc::from(buf) },
            ViewportMapper::from_size(w, h).unwrap(),
        )
    }

    pub(super) fn ocr(text: &str, n: [f64; 4], w: u32, h: u32) -> OcrTextBox {
        let (x0, y0) = ((n[0] * f64::from(w)) as u32, (n[1] * f64::from(h)) as u32);
        let (x1, y1) = ((n[2] * f64::from(w)) as u32, (n[3] * f64::from(h)) as u32);
        OcrTextBox { text: text.into(), confidence: 0.99, rect_px: StageRect { x: x0, y: y0, width: x1 - x0, height: y1 - y0 } }
    }

    #[test]
    fn parses_race_cards_grades_selection_brackets_and_goal_fan_urgency() {
        let (w, h) = (720, 1280);
        let (f, m) = mk_frame(w, h, &[
            ([0.365, 0.570, 0.445, 0.590], [20, 130, 240, 255]),
            ([0.365, 0.690, 0.445, 0.710], [20, 190, 100, 255]),
            ([0.793, 0.600, 0.832, 0.648], [240, 190, 30, 255]),
            ([0.025, 0.550, 0.060, 0.580], [90, 220, 30, 255]),
            ([0.30, 0.81, 0.70, 0.88], [90, 220, 30, 255]),
            ([0.03, 0.93, 0.21, 0.99], [248, 248, 248, 255]),
        ]);
        let boxes = vec![
            ocr("赛事一览", [0.03, 0.01, 0.16, 0.03], w, h),
            ocr("3", [0.05, 0.055, 0.11, 0.09], w, h),
            ocr("达成条件剩余", [0.52, 0.085, 0.69, 0.103], w, h),
            ocr("1,775人", [0.70, 0.084, 0.84, 0.104], w, h),
            ocr("1,225人", [0.06, 0.435, 0.22, 0.459], w, h),
            ocr("大井泥地2000米（中距离）顺", [0.44, 0.570, 0.89, 0.590], w, h),
            ocr("全国泥地", [0.10, 0.579, 0.29, 0.610], w, h),
            ocr("德比", [0.14, 0.605, 0.25, 0.639], w, h),
            ocr("+1,300", [0.45, 0.595, 0.55, 0.612], w, h),
            ocr("+4,500人", [0.45, 0.615, 0.60, 0.635], w, h),
            ocr("中京草地1200米（短距离）逆", [0.44, 0.690, 0.89, 0.710], w, h),
            ocr("中部广播奖", [0.10, 0.713, 0.30, 0.742], w, h),
            ocr("+1,300", [0.45, 0.735, 0.60, 0.753], w, h),
            ocr("参赛", [0.44, 0.83, 0.56, 0.86], w, h),
            ocr("返回", [0.07, 0.95, 0.17, 0.98], w, h),
        ];
        let parsed = observe_race_list(&f, &m, &boxes).unwrap();
        assert_eq!((parsed.current_fans, parsed.goal_fans_remaining), (Some(1225), Some(1775)));
        assert_eq!(parsed.cards.len(), 2);
        // The scenario points above the fans, or alone on a clipped row, are not fans.
        assert_eq!(parsed.cards.iter().map(|c| c.expected_fans).collect::<Vec<_>>(), [Some(4500), None]);
        for (text, value) in [("+10,500人", Some(10_500)), ("+10.500人", Some(10_500)), ("+10,50", None), ("+700", Some(700))] {
            assert_eq!(parse_uint_commas(text), value, "{text}");
        }
        assert_eq!(parsed.cards[0].aptitude_marks, Some(2));
        assert_eq!(parsed.cards[1].aptitude_marks, Some(0));
        assert_eq!((parsed.cards[0].name_ocr.as_str(), parsed.cards[0].grade, parsed.cards[0].aptitude_stars, parsed.cards[0].is_selected), ("全国泥地德比", Some(ObservedRaceGrade::G1), 2, true));
        assert_eq!((parsed.cards[1].name_ocr.as_str(), parsed.cards[1].grade, parsed.cards[1].is_selected), ("中部广播奖", Some(ObservedRaceGrade::G3), false));
        assert!(parsed.enter_button.is_some() && parsed.back_button.is_some());
        assert_eq!(observe_goal_fan_urgency(&f, &m, &boxes), Some((3, 1775)));
        assert!(is_latin_subtitle("Prix de 'Arede riomp") && !is_latin_subtitle("NHK"));
    }
}
