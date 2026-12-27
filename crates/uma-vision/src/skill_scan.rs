//! Pure-vision scanner for the Skill Shop (`"技能获取"`) viewport, card rows, and controls.

use serde::{Deserialize, Serialize};
use uma_core::{Frame, StageRect, ViewportMapper};

use crate::color_probe::HsvRange;
pub use crate::skill_scrollbar::{ObservedScrollbar, ScrollbarState};
use crate::{AnchoredRegion, ButtonSpec, OcrTextBox, probe_button};

mod row_evidence;
mod checkout;
mod signatures;
mod title;
pub use signatures::SkillTitleIndex;
pub use title::read_skill_title;
pub use checkout::{SkillReview, empty_skill_cart, observe_skill_review, parse_skill_balance};
#[path = "skill_status_button.rs"]
pub(crate) mod status_button;
use row_evidence::{RowAnchor, card_hint_discount, collect_right_anchors};

const HEADER_MIN_CONFIDENCE: f32 = 0.75;
const SP_MIN_CONFIDENCE: f32 = 0.85;
const TITLE_MIN_CONFIDENCE: f32 = 0.75;
const COST_MIN_CONFIDENCE: f32 = 0.85;
const ACQUIRED_MIN_CONFIDENCE: f32 = 0.80;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SkillPlusState {
    Available,
    Disabled,
    Acquired,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SkillShopCard {
    /// An empty title marks an unreadable row. It cannot authorize a tap.
    pub name_ocr: String,
    pub confidence: f32,
    pub cost: Option<u32>,
    pub state: SkillPlusState,
    /// Colour of the card. None when it is neither gold nor white.
    #[serde(default)]
    pub gold: Option<bool>,
    pub hint_discount_pct: Option<u8>,
    pub card_y_norm: f64,
    pub plus_tap: Option<(i32, i32)>,
    /// Shown while the row is in the cart, whether its darkened title is readable or not.
    pub minus_tap: Option<(i32, i32)>,
}

// Checkpoint readers use the physical plus state. Only a live minus can
// distinguish a staged row from a disabled, unaffordable one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SkillCartState { Unstaged, Staged }

impl SkillShopCard {
    pub fn cart_state(&self) -> SkillCartState {
        if self.state == SkillPlusState::Disabled && self.minus_tap.is_some() {
            SkillCartState::Staged
        } else { SkillCartState::Unstaged }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SkillShopLayout {
    #[serde(skip)]
    pub title_index: Option<std::sync::Arc<SkillTitleIndex>>,
    pub header_region: AnchoredRegion,
    pub sp_region: AnchoredRegion,
    pub list_viewport: AnchoredRegion,
    pub scroll_strip: AnchoredRegion,
    #[serde(default)]
    pub scrollbar_region: Option<AnchoredRegion>,
    pub plus_active_hsv: HsvRange,
    pub plus_min_coverage: f32,
    pub confirm_button: ButtonSpec,
    #[serde(default)]
    pub reset_button: Option<ButtonSpec>,
    #[serde(default)]
    pub status_button: Option<ButtonSpec>,
    pub back_button: ButtonSpec,
    #[serde(default)]
    pub back_button_variants: Vec<ButtonSpec>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ObservedSkillShop {
    pub skill_pt: Option<u32>,
    pub cards: Vec<SkillShopCard>,
    pub confirm_tap: Option<(i32, i32)>,
    pub reset_tap: Option<(i32, i32)>,
    #[serde(default)]
    pub status_tap: Option<(i32, i32)>,
    pub back_tap: Option<(i32, i32)>,
    pub list_rect_px: Option<StageRect>,
    pub scroll_strip: AnchoredRegion,
    #[serde(default)]
    pub scrollbar: ObservedScrollbar,
}

fn box_center(r: StageRect) -> (u32, u32) {
    (
        r.x.saturating_add(r.width / 2),
        r.y.saturating_add(r.height / 2),
    )
}

fn rect_center_i32(r: StageRect) -> (i32, i32) {
    let (cx, cy) = box_center(r);
    (cx as i32, cy as i32)
}

/// The page heading or the label in front of the points names the page. Either
/// one is enough when the other is misread.
fn names_shop(mapper: &ViewportMapper, layout: &SkillShopLayout, boxes: &[OcrTextBox]) -> bool {
    let shows = |region: AnchoredRegion, words: &[&str]| {
        region.pixels(mapper)
            .and_then(|rect| crate::ocr::line_label(rect, boxes, HEADER_MIN_CONFIDENCE))
            .is_some_and(|text| words.iter().any(|w| text.contains(w)))
    };
    let [left, top, _, bottom] = layout.sp_region.corners;
    shows(layout.header_region, &["技能获取", "技能獲得"])
        || shows(AnchoredRegion { corners: [0.38, top, left, bottom], ..layout.sp_region }, &["当前技能点数"])
}

/// A shimmer over the label can spoil its text. The button itself still shows
/// where it is, as long as only one of the two layouts has one.
fn find_back_button(
    frame: &Frame,
    mapper: &ViewportMapper,
    layout: &SkillShopLayout,
    boxes: &[OcrTextBox],
) -> Option<(i32, i32)> {
    let specs = || std::iter::once(&layout.back_button).chain(&layout.back_button_variants);
    let hit = specs().find_map(|b| probe_button(frame, mapper, b, boxes, 0.9)).or_else(|| {
        let mut plain = specs().filter_map(|b| {
            let shape = ButtonSpec { expected_label: None, ..b.clone() };
            probe_button(frame, mapper, &shape, boxes, 0.9)
        });
        plain.next().filter(|_| plain.next().is_none())
    })?;
    Some((hit.tap_center.0 as i32, hit.tap_center.1 as i32))
}

fn read_skill_pt(
    mapper: &ViewportMapper,
    sp_region: AnchoredRegion,
    boxes: &[OcrTextBox],
) -> Option<u32> {
    let rect = sp_region.pixels(mapper)?;
    boxes
        .iter()
        .filter(|b| b.centered_in(rect))
        .find_map(|b| {
            let txt = b.confident_text(SP_MIN_CONFIDENCE)?;
            let clean: String = txt.chars().filter(|c| c.is_ascii_digit()).collect();
            (!clean.is_empty() && clean.len() == txt.chars().filter(|c| !c.is_whitespace()).count())
                .then(|| clean.parse::<u32>().ok())
                .flatten()
        })
}

pub fn observe_skill_shop(
    frame: &Frame,
    mapper: &ViewportMapper,
    layout: &SkillShopLayout,
    boxes: &[OcrTextBox],
) -> Option<ObservedSkillShop> {
    observe_skill_shop_with_ocr(frame, mapper, layout, boxes, None)
}

/// Text detection drops a balance of one digit and frames a longer one loosely, which
/// costs confidence. The orange ink shows where the digits are.
fn read_lone_skill_pt(
    frame: &Frame, mapper: &ViewportMapper, sp_region: AnchoredRegion, ocr: &crate::OcrEngine,
) -> Option<u32> {
    let ink = |c: crate::HsvColor| (15.0..=45.0).contains(&c.h_deg) && c.s >= 0.55 && c.v >= 0.80;
    let line = crate::turn_reader::tight_ink_rect(frame, mapper, sp_region, 0.6, 0.28, ink)?;
    parse_lone_skill_pt(&ocr.recognize_roi(frame, line).ok()??)
}

/// A lone 0 looks like the letter and reads weakly. A balance this small buys
/// nothing, and each purchase is checked against the points it takes.
fn parse_lone_skill_pt(line: &OcrTextBox) -> Option<u32> {
    let one_digit = line.text.trim().len() == 1;
    let digits = line.confident_text(if one_digit { 0.50 } else { SP_MIN_CONFIDENCE })?;
    digits.bytes().all(|b| b.is_ascii_digit()).then(|| digits.parse().ok())?
}

pub fn observe_skill_shop_with_ocr(
    frame: &Frame,
    mapper: &ViewportMapper,
    layout: &SkillShopLayout,
    boxes: &[OcrTextBox],
    ocr: Option<&crate::OcrEngine>,
) -> Option<ObservedSkillShop> {
    let back_tap = names_shop(mapper, layout, boxes)
        .then(|| find_back_button(frame, mapper, layout, boxes))??;
    let skill_pt = read_skill_pt(mapper, layout.sp_region, boxes)
        .or_else(|| read_lone_skill_pt(frame, mapper, layout.sp_region, ocr?));
    let list_rect = layout.list_viewport.pixels(mapper);
    let mut cards = Vec::new();
    if let Some(lr) = list_rect {
        let plus_strip = StageRect {
            x: lr.x + lr.width * 908 / 1000,
            width: (lr.width * 976 / 1000 - lr.width * 908 / 1000).max(1),
            ..lr
        };
        let plus_x = rect_center_i32(plus_strip).0;
        let minus_x = (lr.x + lr.width * 738 / 1000) as i32;
        let rows = collect_right_anchors(frame, lr, plus_strip, layout, boxes);
        for RowAnchor { cy, state, cost, minus_active } in rows {
            // Keep the row anchor for overlap checks even when its title is unreadable.
            let (name_ocr, confidence) = row_evidence::read_title(
                frame, lr, cy, boxes, ocr, layout.title_index.as_deref(),
            ).unwrap_or_default();
            let readable = confidence >= TITLE_MIN_CONFIDENCE;
            cards.push(SkillShopCard {
                name_ocr,
                confidence,
                cost,
                state,
                gold: row_evidence::card_is_gold(frame, lr, cy),
                hint_discount_pct: card_hint_discount(lr, cy, boxes),
                card_y_norm: f64::from(cy) / f64::from(frame.height),
                plus_tap: (readable && state == SkillPlusState::Available)
                    .then_some((plus_x, cy as i32)),
                minus_tap: minus_active.then_some((minus_x, cy as i32)),
            });
        }
    }

    let confirm_tap = probe_button(frame, mapper, &layout.confirm_button, boxes, 0.9)
        .map(|h| (h.tap_center.0 as i32, h.tap_center.1 as i32));
    let reset_tap = layout
        .reset_button
        .as_ref()
        .and_then(|rb| {
            probe_button(frame, mapper, rb, boxes, 0.9).or_else(|| {
                confirm_tap?;
                let engine = ocr?;
                let [x0, y0, x1, y1] = rb.region.corners;
                let (dx, dy) = ((x1 - x0) * 0.15, (y1 - y0) * 0.18);
                let inner = AnchoredRegion {
                    corners: [x0 + dx, y0 + dy, x1 - dx, y1 - dy],
                    zone: rb.region.zone,
                };
                let roi = crate::turn_reader::tight_ink_rect(
                    frame,
                    mapper,
                    inner,
                    0.35,
                    0.28,
                    |c| c.v <= 0.70,
                )
                .or_else(|| inner.pixels(mapper))?;
                let hit = engine.recognize_roi(frame, roi).ok().flatten()?;
                probe_button(frame, mapper, rb, &[hit], 0.9)
            })
        })
        .map(|h| (h.tap_center.0 as i32, h.tap_center.1 as i32));

    let scrollbar = crate::skill_scrollbar::probe_skill_scrollbar(frame, mapper, layout.scrollbar_region);
    Some(ObservedSkillShop {
        skill_pt,
        cards,
        confirm_tap,
        reset_tap,
        status_tap: status_button::probe(frame, mapper, layout.status_button.as_ref(), boxes),
        back_tap: Some(back_tap),
        list_rect_px: list_rect,
        scroll_strip: layout.scroll_strip,
        scrollbar,
    })
}

#[cfg(test)]
#[path = "skill_scan/tests.rs"]
mod tests;
