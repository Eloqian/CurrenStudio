//! Read-only in-career formation summary. All six slots share one row, as on the last page
//! before a career starts.
use crate::{
    AnchoredRegion, CardSignature, CardSignatureIndex, ColorMarker, HsvRange, ObservedDeckSlot,
    OcrTextBox, chrome, is_white_button, universal_modal::{system_notice, unique_label},
};
use uma_core::{AnchorZone, Frame, ViewportMapper};

#[derive(Debug)]
pub struct ObservedFormationModal {
    pub deck_slots: [ObservedDeckSlot; 6],
    pub trainee_vector: Option<Vec<f32>>,
    pub trainee_name: AnchoredRegion,
    pub close_button: (i32, i32),
}

const fn region(corners: [f64; 4]) -> AnchoredRegion {
    AnchoredRegion { corners, zone: AnchorZone::Scale }
}

/// Height of the support card heading that the regions below are measured from.
/// The page starts with the scenario, and its title moves the rest down.
const CARDS_HEADING: f64 = 0.4853;
/// The heading is found to within two pixels at 720p, the art needs one.
const ART_SHIFTS: [f64; 5] = [0.0, -1.0, 1.0, -2.0, 2.0];
/// The pink label under the borrowed card moves its marks up, and the banner of a scenario card
/// into the art.
const BORROWED: usize = 5;
/// Corners of the first limit break mark of a card, and the step to the next one.
type Marks = ([f64; 4], f64);
const FORMATION_MARKS: Marks = ([0.0629, 0.5945, 0.0724, 0.6020], 0.0125);
/// Before the start they are drawn larger.
const CONFIRM_MARKS: Marks = ([0.0615, 0.5919, 0.0740, 0.5999], 0.0158);
const BORROWED_MARKS: Marks = ([0.8167, 0.5795, 0.8292, 0.5875], 0.0158);
const ROWS_ABOVE_BANNER: usize = 13;

pub fn probe_formation_modal(
    frame: &Frame,
    mapper: &ViewportMapper,
    boxes: &[OcrTextBox],
    support_index: Option<&CardSignatureIndex>,
) -> Option<ObservedFormationModal> {
    let title = region([0.15, 0.01, 0.85, 0.10]).pixels(mapper)?;
    let body = region([0.0, 0.10, 1.0, 0.85]).pixels(mapper)?;
    let contains = |rect, label: &str| boxes.iter().any(|b| {
        b.centered_in(rect) && b.confident_text(0.85).is_some_and(|t| t.contains(label))
    });
    if !contains(title, "编成信息")
        || !contains(body, "养成优俊少女")
        || !contains(body, "协助卡")
        || system_notice(frame, mapper, boxes).is_some()
        || chrome::detect_modal_header(frame, mapper)?.kind != chrome::ModalHeaderKind::UmaGreen
    {
        return None;
    }
    let close = unique_label(boxes, 0.90, |b, t| {
        t == "关闭" && b.rect_px.y + b.rect_px.height / 2 >= frame.height * 85 / 100
            && is_white_button(frame, b.rect_px)
    })?.rect_px;
    let (deck_slots, dy) = card_row(frame, mapper, boxes, support_index, FORMATION_MARKS)?;
    let region = |[l, t, r, b]: [f64; 4]| region([l, t + dy, r, b + dy]);
    Some(ObservedFormationModal {
        deck_slots,
        trainee_vector: CardSignature::from_region(
            frame, mapper, region([0.0837, 0.1317, 0.1959, 0.1948]),
        ),
        trainee_name: region([0.25, 0.12, 0.75, 0.24]),
        close_button: ((close.x + close.width / 2) as i32, (close.y + close.height / 2) as i32),
    })
}

/// The last page before the career starts: the deck it will be played with.
pub fn probe_confirmed_deck(
    frame: &Frame, mapper: &ViewportMapper, boxes: &[OcrTextBox], support_index: Option<&CardSignatureIndex>,
) -> Option<[ObservedDeckSlot; 6]> {
    card_row(frame, mapper, boxes, support_index, CONFIRM_MARKS).map(|(slots, _)| slots)
}

/// The six cards under their heading, and how far below the usual place it is.
fn card_row(
    frame: &Frame, mapper: &ViewportMapper, boxes: &[OcrTextBox], support_index: Option<&CardSignatureIndex>, marks: Marks,
) -> Option<([ObservedDeckSlot; 6], f64)> {
    let body = region([0.0, 0.10, 1.0, 0.85]).pixels(mapper)?;
    let heading = unique_label(boxes, 0.85, |b, t| t.contains("协助卡") && b.centered_in(body))?.rect_px;
    let dy = (f64::from(heading.y) + f64::from(heading.height) / 2.0 - f64::from(mapper.stage.y))
        / f64::from(mapper.stage.height) - CARDS_HEADING;
    let slots = std::array::from_fn(|slot| {
        let dx = slot as f64 * 0.1510;
        let art = |shift: f64| {
            let y = shift / 1280.0 + dy;
            CardSignature::from_region(frame, mapper, region([0.0725 + dx, 0.5217 + y, 0.1725 + dx, 0.5779 + y]))
        };
        let matched = support_index.and_then(|index| ART_SHIFTS.into_iter().filter_map(|shift| {
            let vector = art(shift)?;
            let (id, score) = if slot == BORROWED { index.match_upper(&vector, ROWS_ABOVE_BANNER, 0.70, 0.20) }
                else { index.match_vector(&vector, 0.70, 0.20) }?;
            Some((id, vector, shift, score))
        }).max_by(|a, b| a.3.total_cmp(&b.3)));
        let (card_id, live_vector, shift) = match matched {
            Some((id, vector, shift, _)) => (Some(id), Some(vector), shift),
            None => (None, art(0.0), 0.0),
        };
        // The marks are small, and the art tells the place better than the heading does.
        let ([l, t, r, b], step) = if slot == BORROWED { BORROWED_MARKS } else { marks };
        let limit_break = (0..4).try_fold(0u8, |count, d| {
            let right = f64::from(d) * step + if slot == BORROWED { 0.0 } else { dx };
            let down = dy + shift / 1280.0;
            let filled = diamond([l + right, t + down, r + right, b + down]).observe(frame, mapper)?;
            // Filled diamonds form a prefix.
            (!filled || count == d).then_some(count + u8::from(filled))
        });
        ObservedDeckSlot { slot, card_id, limit_break, live_vector }
    });
    Some((slots, dy))
}

fn diamond([l, t, r, b]: [f64; 4]) -> ColorMarker {
    // The corners of a diamond expose the card art. Sample inside it only.
    let (dx, dy) = ((r - l) / 4.0, (b - t) / 4.0);
    ColorMarker {
        region: region([l + dx, t + dy, r - dx, b - dy]),
        present: HsvRange { hue_deg: [165.0, 205.0], saturation: [0.38, 1.0], value: [0.70, 1.0] },
        absent: HsvRange { hue_deg: [0.0, 360.0], saturation: [0.0, 0.18], value: [0.35, 0.85] },
    }
}
