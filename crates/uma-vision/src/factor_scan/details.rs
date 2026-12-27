//! The final question that prints the whole chosen card.
use super::*;
use crate::universal_modal::{is_green_button, is_white_button, unique_label};

pub const CHOICE_CONFIRM_TAG: u16 = 33;

/// Accept and cancel. After a reroll the title is 选择因子确认, without one 确定因子确认.
pub(crate) fn choice_confirm_buttons(
    frame: &Frame, mapper: &ViewportMapper, boxes: &[OcrTextBox],
) -> Option<((i32, i32), (i32, i32))> {
    let within = |corners, wanted: &[&str]| {
        let area = AnchoredRegion { corners, zone: AnchorZone::Scale }.pixels(mapper)?;
        unique_label(boxes, 0.90, |b, t| b.centered_in(area) && wanted.contains(&t.trim_end_matches(['?', '？', '!', '！'])))
            .map(|b| b.rect_px)
    };
    within([0.25, 0.02, 0.75, 0.09], &["选择因子确认", "确定因子确认"])?;
    within([0.20, 0.80, 0.80, 0.86], &["是否确定获得该因子"])?;
    let cancel = within([0.08, 0.89, 0.48, 0.96], &["取消"]).filter(|&r| is_white_button(frame, r))?;
    let accept = within([0.52, 0.89, 0.92, 0.96], &["确定"]).filter(|&r| is_green_button(frame, r))?;
    Some((rect_center_i32(accept), rect_center_i32(cancel)))
}

/// Rows of the card about to be kept. A longer card scrolls, so these are its first ones.
pub fn observe_choice_confirm(
    frame: &Frame, mapper: &ViewportMapper, layout: &FactorResultLayout, boxes: &[OcrTextBox],
) -> Option<ObservedFactorScreen> {
    choice_confirm_buttons(frame, mapper, boxes)?;
    let mut out = ObservedFactorScreen::default();
    let panel = FactorResultLayout { row_y_start: 0.139, max_rows: 10, ..layout.clone() };
    observe_rows(frame, mapper, &panel, boxes, &mut out);
    Some(out)
}
