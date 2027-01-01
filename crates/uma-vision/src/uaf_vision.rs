//! Pure, side-effect-free cold observers for U.A.F. Ready! Set! GO! (`scenario_id = 7`).
//!
//! All coordinates and HSV ranges come from external versioned JSON templates (`uaf_roi_layout.json`
//! and `uaf_cn_lexicon.json`). Missing/null entries and ambiguous observations always fail closed
//! to `None`; `verified_on_live_cn` defaults to `false` until calibrated on live CN captures.

#[path = "uaf_schema.rs"]
pub mod schema;
pub use schema::*;

use uma_core::{Frame, SceneId, UafSportColor, ViewportMapper};

use crate::{
    AnchoredRegion, ButtonSpec, OcrTextBox,
    color_probe::{hsv, samples},
    ocr::single_label,
    probe_button,
};

pub const UAF_SUBPAGE_OVERVIEW_LEVELS: u16 = 0xF720;
pub const UAF_SUBPAGE_CONSULT_IDLE: u16 = 0xF722;
pub const UAF_SUBPAGE_CONSULT_CONFIRM: u16 = 0xF723;
pub const UAF_SUBPAGE_TOURNAMENT_OPEN: u16 = 0xF724;
pub const UAF_SUBPAGE_TOURNAMENT_RESULT: u16 = 0xF725;
pub const UAF_SUBPAGE_HEAT_CUTIN: u16 = 0xF726;
pub const UAF_SUBPAGE_CONCERT_PROMPT: u16 = 0xF727;
pub const UAF_SUBPAGE_TOURNAMENT_CUTIN: u16 = 0xF728;
pub const UAF_SUBPAGE_TRAINING: u16 = 0xF729;

pub type PixelPoint = (i32, i32);

#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct UafLobbyObservation {
    pub color_totals: [Option<u16>; 3],
    pub heat_active: [Option<bool>; 3],
    pub heat_charges: [Option<u8>; 3],
    pub consultations_remaining: Option<u8>,
    pub consultation_button: Option<PixelPoint>,
    pub sport_overview_button: Option<PixelPoint>,
    pub ability_button: Option<PixelPoint>,
    /// The friend badge on the outing button.
    pub friend_badge: Option<bool>,
    pub tournament_open_button: Option<PixelPoint>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct UafTrainingObservation {
    pub training_colors: [Option<UafSportColor>; 5],
    /// `Some(true)` if locked/dimmed marker matched positively, `Some(false)` if absent, `None` if unknown.
    pub tile_locked: [Option<bool>; 5],
    pub tile_sport_levels: [Option<u8>; 5],
    pub tile_level_gains: [Option<u8>; 5],
    pub color_totals: [Option<u16>; 3],
    pub heat_active: [Option<bool>; 3],
    pub heat_charges: [Option<u8>; 3],
    pub consultations_remaining: Option<u8>,
    pub consultation_button: Option<PixelPoint>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct UafConsultationObservation {
    pub modal_visible: bool,
    pub is_confirm_submodal: bool,
    pub remaining: Option<u8>,
    pub projected_remaining: Option<u8>,
    pub current_board: [Option<UafSportColor>; 5],
    pub after_board: [Option<UafSportColor>; 5],
    pub no_selection: bool,
    pub pair_buttons: Vec<(UafSportColor, UafSportColor, PixelPoint)>,
    pub execute_button: Option<PixelPoint>,
    pub confirm_button: Option<PixelPoint>,
    pub cancel_button: Option<PixelPoint>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct UafSportOverviewObservation {
    pub visible: bool,
    pub target_level: Option<u8>,
    pub color_totals: [Option<u16>; 3],
    pub sport_levels: [Option<u8>; 15],
    pub close_button: Option<PixelPoint>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct UafTournamentResultObservation {
    pub visible: bool,
    pub total_wins: Option<u8>,
    pub results: [Option<bool>; 15],
    pub advance_button: Option<PixelPoint>,
}

fn btn_point(f: &Frame, m: &ViewportMapper, s: &ButtonSpec, b: &[OcrTextBox], c: f32) -> Option<PixelPoint> {
    let (x, y) = probe_button(f, m, s, b, c)?.tap_center;
    Some((i32::try_from(x).ok()?, i32::try_from(y).ok()?))
}

fn matches_any(text: &str, needles: &[String]) -> bool {
    let norm = text.trim().to_ascii_lowercase();
    !norm.is_empty() && needles.iter().any(|n| {
        let t = n.trim().to_ascii_lowercase();
        !t.is_empty() && norm.contains(&t)
    })
}

fn region_label<'a>(m: &ViewportMapper, r: AnchoredRegion, b: &'a [OcrTextBox], c: f32) -> Option<&'a str> {
    single_label(r.pixels(m)?, b, c)
}

fn parse_single_uint(text: &str) -> Option<u16> {
    let mut run: Option<u32> = None;
    let mut in_run = false;
    for ch in text.chars() {
        if let Some(d) = ch.to_digit(10) {
            if !in_run && run.is_some() {
                return None;
            }
            in_run = true;
            run = Some(run.unwrap_or(0).saturating_mul(10).saturating_add(d));
        } else {
            in_run = false;
        }
    }
    run.and_then(|v| u16::try_from(v).ok())
}

fn parse_region_u16(m: &ViewportMapper, r: AnchoredRegion, b: &[OcrTextBox], c: f32, max: u16) -> Option<u16> {
    parse_single_uint(region_label(m, r, b, c)?).filter(|&v| v <= max)
}

/// Classify a UAF color badge strictly using calibrated HSV ranges, coverage floor, and margin.
/// Fails closed to `None` unless all 3 HSV ranges are configured and a unique winner clears margin.
pub fn classify_uaf_color(
    frame: &Frame,
    mapper: &ViewportMapper,
    region: AnchoredRegion,
    cfg: &UafColorClassifier,
) -> Option<UafSportColor> {
    if !(cfg.min_coverage > 0.0 && cfg.min_coverage <= 1.0 && cfg.min_margin >= 0.0 && cfg.min_margin <= 1.0) {
        return None;
    }
    classify_crop(&region.crop(frame, mapper)?, cfg)
}

fn classify_crop(crop: &crate::region::Crop<'_>, cfg: &UafColorClassifier) -> Option<UafSportColor> {
    let ranges = [cfg.blue?, cfg.red?, cfg.yellow?];
    let (mut counts, mut total) = ([0u32; 3], 0u32);
    for rgb in samples(crop) {
        let px = hsv(rgb);
        for (cnt, r) in counts.iter_mut().zip(ranges) {
            *cnt += u32::from(r.contains(px));
        }
        total += 1;
    }
    if total == 0 {
        return None;
    }
    let cov = counts.map(|n| n as f32 / total as f32);
    let mut ranked = [(0usize, cov[0]), (1, cov[1]), (2, cov[2])];
    ranked.sort_by(|a, b| b.1.total_cmp(&a.1));
    let (best_idx, best) = ranked[0];
    let second = ranked[1].1;
    (best >= cfg.min_coverage && best > second && (best - second) >= cfg.min_margin)
        .then(|| UafSportColor::from_index(best_idx))
        .flatten()
}

/// "剩余N次" stands above a sport only while its heat lasts.
fn heat_charges(
    m: &ViewportMapper, regions: [Option<AnchoredRegion>; 3], totals: [Option<u16>; 3], b: &[OcrTextBox], c: f32,
) -> [Option<u8>; 3] {
    std::array::from_fn(|i| {
        let rect = regions[i]?.pixels(m)?;
        let label = b.iter().any(|b| b.centered_in(rect) && b.text.contains(['剩', '余', '次']));
        if label { parse_region_u16(m, regions[i]?, b, c, 20).map(|v| v as u8) } else { totals[i].map(|_| 0) }
    })
}

pub fn observe_uaf_lobby(
    f: &Frame, m: &ViewportMapper, lay: &UafRoiLayout, b: &[OcrTextBox], c: f32,
) -> UafLobbyObservation {
    let l = &lay.lobby;
    let color_totals = l.color_totals.map(|r| r.and_then(|r| parse_region_u16(m, r, b, c, 500)));
    let consultation_button = [&l.consultation_button, &l.camp_consultation_button].into_iter()
        .find_map(|s| btn_point(f, m, s.as_ref()?, b, c));
    UafLobbyObservation {
        color_totals,
        heat_active: l.heat_markers.map(|mk| mk.and_then(|mk| mk.observe(f, m))),
        heat_charges: heat_charges(m, l.heat_charge_counts, color_totals, b, c),
        // The start gate of a race day is drawn where the badge would be.
        consultations_remaining: consultation_button.and_then(|_| l.badge_region(m, consultation_button)).and_then(|r| parse_region_u16(m, r, b, c, 3)).map(|v| v as u8),
        consultation_button,
        sport_overview_button: l.sport_overview_button.as_ref().and_then(|s| btn_point(f, m, s, b, c)),
        ability_button: crate::skill_scan::status_button::lobby(f, m, b),
        friend_badge: l.friend_outing_badge
            // Without the button under it, the corner says nothing. In summer
            // camp the word stands higher up, on the button that rests.
            .filter(|mk| mk.region.pixels(m).is_some_and(|r| {
                b.iter().any(|b| b.rect_px.y >= r.y + r.height && b.confident_text(c) == Some("外出"))
            }))
            // While the page fades in the badge is pale. That is not a button without one.
            .and_then(|mk| mk.observe_open_background(f, m).filter(|&shown| shown || {
                let mut pale = mk;
                pale.present.saturation[0] = 0.25;
                pale.observe_open_background(f, m) == Some(false)
            })),
        tournament_open_button: l.tournament_open_button.as_ref().and_then(|s| btn_point(f, m, s, b, c)),
    }
}

pub fn observe_uaf_training(
    f: &Frame, m: &ViewportMapper, lay: &UafRoiLayout, b: &[OcrTextBox], c: f32,
    ocr: Option<&crate::OcrEngine>,
) -> UafTrainingObservation {
    let t = &lay.training;
    let selected = training::selected_by_color(f, m, lay);
    let color_totals = t.sidebar_color_totals.map(|r| r.and_then(|r| parse_region_u16(m, r, b, c, 500)));
    let read_line = |line| ocr?.recognize_roi(f, line).ok()?;
    let cards: [training::SportCard; 5] = std::array::from_fn(|slot| {
        training::sport_card(f, m, lay, slot, selected == Some(slot), b, c, &read_line).unwrap_or_default()
    });
    UafTrainingObservation {
        training_colors: cards.map(|card| card.color),
        // A closed facility loses its colour, so a coloured title bar is an open one.
        tile_locked: std::array::from_fn(|i| {
            t.tile_lock_markers[i].and_then(|mk| mk.observe(f, m)).or(cards[i].color.map(|_| false))
        }),
        tile_sport_levels: cards.map(|card| card.level),
        tile_level_gains: cards.map(|card| card.gain),
        color_totals,
        heat_active: t.sidebar_heat_markers.map(|mk| mk.and_then(|mk| mk.observe(f, m))),
        heat_charges: heat_charges(m, t.sidebar_heat_charge_counts, color_totals, b, c),
        consultations_remaining: t.consultation_remaining.and_then(|r| parse_region_u16(m, r, b, c, 3)).map(|v| v as u8),
        consultation_button: t.consultation_button.as_ref().and_then(|s| btn_point(f, m, s, b, c)),
    }
}

fn header(
    m: &ViewportMapper, region: Option<AnchoredRegion>, text: &[String], b: &[OcrTextBox], c: f32,
) -> bool {
    region.and_then(|r| region_label(m, r, b, c)).is_some_and(|h| matches_any(h, text))
}

fn consult_page(
    m: &ViewportMapper, cfg: &UafConsultModalLayout, words: &UafConsultLexicon, b: &[OcrTextBox], c: f32,
) -> Option<u16> {
    // A foreground confirmation can leave the selection page visible behind it.
    if header(m, cfg.confirmation.header_region, &words.confirm_title, b, c) {
        Some(UAF_SUBPAGE_CONSULT_CONFIRM)
    } else if header(m, cfg.selection.header_region, &words.title, b, c) {
        Some(UAF_SUBPAGE_CONSULT_IDLE)
    } else {
        None
    }
}

pub fn observe_uaf_consultation(
    f: &Frame, m: &ViewportMapper, lay: &UafRoiLayout, lex: Option<&UafLexicon>, b: &[OcrTextBox], c: f32,
) -> UafConsultationObservation {
    let cm = &lay.consultation_modal;
    let Some(words) = lex.map(|l| &l.consultation_modal) else { return Default::default() };
    let Some(page) = consult_page(m, cm, words, b, c) else { return Default::default() };
    let confirm = page == UAF_SUBPAGE_CONSULT_CONFIRM;
    let screen = if confirm { &cm.confirmation } else { &cm.selection };
    let no_selection = !confirm && header(m, cm.no_selection_region, &words.no_selection, b, c);
    let remaining_region = if no_selection { cm.remaining_before_selection } else { screen.remaining_region };
    let count = |r: Option<AnchoredRegion>| r.and_then(|r| parse_region_u16(m, r, b, c, 3)).map(|v| v as u8);
    let board = |regions: [Option<AnchoredRegion>; 5]| {
        regions.map(|r| r.and_then(|r| classify_uaf_color(f, m, r, &lay.color_classifier)))
    };
    let mut pair_buttons = Vec::new();
    if !confirm {
        for from in UafSportColor::ALL {
            for to in UafSportColor::ALL {
                if let Some(spec) = cm.pair_buttons.get(from, to)
                    && let Some(pt) = btn_point(f, m, spec, b, c)
                {
                    pair_buttons.push((from, to, pt));
                }
            }
        }
    }
    let action = screen.action_button.as_ref().and_then(|s| btn_point(f, m, s, b, c));
    UafConsultationObservation {
        modal_visible: true,
        is_confirm_submodal: confirm,
        remaining: count(remaining_region),
        projected_remaining: if no_selection { None } else { count(screen.projected_remaining_region) },
        current_board: board(screen.current_board),
        after_board: if no_selection { [None; 5] } else { board(screen.after_board) },
        no_selection,
        pair_buttons,
        execute_button: if confirm { None } else { action },
        confirm_button: if confirm { action } else { None },
        cancel_button: screen.cancel_button.as_ref().and_then(|s| btn_point(f, m, s, b, c)),
    }
}

/// Every "等级N" on the page with the middle of its place. Neighbours can be read as one
/// text: from 100 on the number is so wide that it always touches the next one.
fn printed_levels(boxes: &[OcrTextBox], c: f32) -> Vec<(u32, u32, u8)> {
    let mut found = Vec::new();
    for b in boxes {
        let Some(text) = b.confident_text(c) else { continue };
        let (all, r) = (text.chars().count() as u32, b.rect_px);
        let mut parts = text.split("等级");
        // The box can begin inside the last 0 of the level on its left: ）等级84.
        let mut before = parts.next().map_or(0, |front| front.chars().count() as u32);
        for digits in parts {
            let chars = 2 + digits.chars().count() as u32;
            if let Some(level) = parse_single_uint(digits).filter(|v| (1..=100).contains(v)) {
                found.push((r.x + r.width * (2 * before + chars) / (2 * all), r.y + r.height / 2, level as u8));
            }
            before += chars;
        }
    }
    found
}

pub fn observe_uaf_sport_overview(
    f: &Frame, m: &ViewportMapper, lay: &UafRoiLayout, lex: Option<&UafLexicon>, b: &[OcrTextBox], c: f32,
) -> UafSportOverviewObservation {
    observe_uaf_sport_overview_with_ocr(f, m, lay, lex, b, c, None)
}

/// In a narrow overview the characters 等级 and the number share one OCR
/// score. The digits alone occupy the right half, clear of both adjacent icons.
fn level_digits(
    cell: uma_core::StageRect, boxes: &[OcrTextBox], confidence: f32,
    read: impl FnOnce(uma_core::StageRect) -> Option<OcrTextBox>,
) -> Option<u8> {
    let left = cell.width.div_ceil(2);
    let inset = (cell.height + 2) / 5;
    let hit = read(uma_core::StageRect {
        x: cell.x + left, width: cell.width - left,
        y: cell.y + inset, height: cell.height - 2 * inset,
    })?;
    let text = hit.confident_text(confidence)?;
    if text.starts_with('0') || !text.bytes().all(|b| b.is_ascii_digit()) { return None; }
    let value = text.parse::<u8>().ok().filter(|n| (1..=100).contains(n))?;
    // A clipped 100, two readings in one cell, or a different visible
    // number cannot be resolved by a narrower crop alone.
    let mut labels = boxes.iter().filter(|b| b.centered_in(cell) && b.text.bytes().any(|c| c.is_ascii_digit()));
    if let Some(label) = labels.next()
        && (labels.next().is_some() || parse_single_uint(&label.text) != Some(u16::from(value)))
    {
        return None;
    }
    Some(value)
}

pub fn observe_uaf_sport_overview_with_ocr(
    f: &Frame, m: &ViewportMapper, lay: &UafRoiLayout, lex: Option<&UafLexicon>, b: &[OcrTextBox], c: f32,
    ocr: Option<&crate::OcrEngine>,
) -> UafSportOverviewObservation {
    let ov = &lay.sport_overview;
    if !lex.is_some_and(|l| header(m, ov.header_region, &l.sport_overview.title, b, c)) {
        return Default::default();
    }
    let levels = printed_levels(b, c);
    let level_in = |cell: AnchoredRegion| {
        let r = cell.pixels(m)?;
        let mut hits = levels.iter().filter(|(x, y, _)| {
            (r.x..r.x + r.width).contains(x) && (r.y..r.y + r.height).contains(y)
        });
        if let Some(hit) = hits.next() {
            return hits.next().is_none().then_some(hit.2);
        }
        let engine = ocr?;
        level_digits(r, b, c, |rect| engine.recognize_roi(f, rect).ok().flatten())
    };
    UafSportOverviewObservation {
        visible: true,
        target_level: ov.target_level_region.and_then(|r| parse_region_u16(m, r, b, c, 50)).map(|v| v as u8),
        color_totals: ov.color_totals.map(|r| r.and_then(|r| parse_region_u16(m, r, b, c, 500))),
        sport_levels: std::array::from_fn(|i| ov.sport_level_cells[i / 5][i % 5].and_then(level_in)),
        close_button: ov.close_button.as_ref().and_then(|s| btn_point(f, m, s, b, c)),
    }
}

#[path = "uaf_gain.rs"]
mod gain;

#[path = "uaf_training.rs"]
mod training;
pub use training::{uaf_preview_landed, uaf_preview_still, uaf_selected_training, uaf_training_rows, uaf_training_tap};

#[path = "uaf_badge.rs"]
mod badge;
pub use badge::{uaf_badge_is_one, uaf_badge_shown};

#[path = "uaf_pages.rs"]
mod pages;
pub use pages::{observe_uaf_prompt, observe_uaf_tournament_result, probe_uaf_scene_tag, UafPrompt};

#[cfg(test)]
#[path = "uaf_vision_tests.rs"]
mod tests;
