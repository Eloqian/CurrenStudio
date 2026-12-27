//! Factor confirmation evidence is confined to the panel above the paired controls.
use super::{box_center_i32, is_green_button, is_white_button, unique_label};
use crate::factor_scan::{PROSE_CONFIRM_TAG, parse_blue_stat, parse_red_tag};
use crate::{AnchoredRegion, OcrTextBox, UniversalScreenHit as Hit};
use uma_core::{AnchorZone, Frame, StageRect, ViewportMapper};

const REROLL: &[&str] = &["重新获得因子", "再次获得因子"];

/// What a reroll takes from the TP, by the two numbers the question prints: before and after.
pub fn reroll_balance(frame: &Frame, mapper: &ViewportMapper, ocr: &crate::OcrEngine) -> Option<u32> {
    let read = |corners| {
        let field = AnchoredRegion { corners, zone: AnchorZone::Scale }.pixels(mapper)?;
        ocr.recognize_roi(frame, printed(frame, field)?).ok()?
    };
    debited(&read([0.458, 0.518, 0.561, 0.548])?, &read([0.608, 0.518, 0.719, 0.548])?)
}

/// Pale digits read weakly. Twice the same number still proves that nothing is taken, a
/// difference counts only between two clear ones.
fn debited(before: &OcrTextBox, after: &OcrTextBox) -> Option<u32> {
    let number = |b: &OcrTextBox| b.text.trim().parse::<u32>().ok();
    let taken = number(before)?.checked_sub(number(after)?)?;
    (taken == 0 || before.confidence.min(after.confidence) >= 0.90).then_some(taken)
}

/// The part of a light field that carries print, with some margin. The fields have room
/// for three digits, and a lone digit in all that white reads weakly.
fn printed(frame: &Frame, field: StageRect) -> Option<StageRect> {
    let light = |x: u32, y: u32| {
        let at = (y as usize * frame.width as usize + x as usize) * frame.channels();
        frame.bytes.get(at..at + 3)?.iter().copied().max()
    };
    let (mut paper, mut columns) = (0, Vec::with_capacity(field.width as usize));
    for x in field.x..field.x + field.width {
        let mut darkest = u8::MAX;
        for y in field.y..field.y + field.height {
            let v = light(x, y)?;
            paper = paper.max(v);
            darkest = darkest.min(v);
        }
        columns.push(darkest);
    }
    let inked = |v: &u8| paper.saturating_sub(*v) >= 24;
    let (first, last) = (columns.iter().position(inked)? as u32, columns.iter().rposition(inked)? as u32);
    let margin = field.height / 4;
    let x = field.x + first.saturating_sub(margin);
    Some(StageRect { x, width: (field.x + field.width).min(field.x + last + 1 + margin) - x, ..field })
}

/// After the last reroll a notice leads to the comparison of every roll. It has one
/// button and decides nothing. Any other line in the panel makes it something else.
pub(super) fn choice_notice(frame: &Frame, mapper: &ViewportMapper, boxes: &[OcrTextBox]) -> Option<(i32, i32)> {
    let area = |corners| AnchoredRegion { corners, zone: AnchorZone::Scale }.pixels(mapper);
    let (title, panel) = (area([0.30, 0.29, 0.70, 0.36])?, area([0.02, 0.29, 0.98, 0.70])?);
    let mut lines = boxes.iter().filter(|b| b.centered_in(panel));
    let mut next = None;
    let (mut titled, mut asked) = (false, false);
    lines.all(|b| match b.confident_text(0.90) {
        Some("因子选择") if b.centered_in(title) => !std::mem::replace(&mut titled, true),
        Some("请选择希望获得的因子") => !std::mem::replace(&mut asked, true),
        Some("继续") if is_green_button(frame, b.rect_px) => next.replace(box_center_i32(b.rect_px)).is_none(),
        _ => false,
    })
    .then_some(next)?
    .filter(|_| titled && asked)
}

enum Kind {
    Reroll,
    Selection,
}

pub(super) struct FactorDialog<'a> {
    frame: &'a Frame,
    boxes: &'a [OcrTextBox],
    body: StageRect,
    confirm: &'a OcrTextBox,
    cancel: &'a OcrTextBox,
    kind: Kind,
}

impl<'a> FactorDialog<'a> {
    fn rows(&self) -> impl Iterator<Item = &'a OcrTextBox> {
        self.boxes.iter().filter(|b| b.centered_in(self.body))
    }

    pub(super) fn hit(&self) -> Option<Hit> {
        let tap = box_center_i32(self.confirm.rect_px);
        let label = self.confirm.text.trim();
        let cancel = box_center_i32(self.cancel.rect_px);
        if matches!(self.kind, Kind::Reroll) {
            if self.rows().any(|b| b.text.contains("选择因子") || b.text.contains("确定因子"))
                || !matches!(label, "重新获得因子" | "重新获得" | "再次获得因子" | "重随" | "确定" | "OK")
            {
                return None;
            }
            let cost = crate::factor_price::reroll_cost(self.frame, &self.rows().collect::<Vec<_>>());
            return Some(Hit::FactorConfirmReroll { tap, cancel, cost, tag: 3 });
        }
        if !matches!(label, "确定因子" | "确定" | "决定" | "OK")
            || self.rows().any(|b| crate::factor_price::spend_or_reroll(&b.text))
        {
            return None;
        }
        let mut question = false;
        let mut title = false;
        let mut cues = false;
        for row in self.rows() {
            let t = row.text.trim();
            if identity_text(t) {
                // Uncertain evidence must never be mistaken for a prose-only panel.
                row.confident_text(0.90)?;
                cues = true;
            } else if let Some(t) = row.confident_text(0.85) {
                title |= t == "确定因子";
                question |= t.contains("是否") || t.contains("确认") || t.contains("确定要") || t.contains("确定吗")
                    || (t.contains("因子") && t.ends_with(['?', '？']));
            }
        }
        let tag = if title && !cues { PROSE_CONFIRM_TAG } else { 4 };
        question.then_some(Hit::FactorConfirmAccept { tap, cancel, tag })
    }
}

pub(super) fn dialog<'a>(frame: &'a Frame, mapper: &ViewportMapper, boxes: &'a [OcrTextBox]) -> Option<FactorDialog<'a>> {
    let stage = mapper.stage;
    let cancel = unique_label(boxes, 0.90, |b, t| {
        let r = b.rect_px;
        t == "取消"
            && r.x + r.width / 2 < stage.x + stage.width / 2
            && r.y + r.height / 2 > stage.y + stage.height / 2
            && is_white_button(frame, r)
    })?;
    let confirm = unique_label(boxes, 0.90, |b, _| {
        let r = b.rect_px;
        r.x + r.width / 2 > stage.x + stage.width / 2
            && (r.y + r.height / 2).abs_diff(cancel.rect_px.y + cancel.rect_px.height / 2) <= stage.height / 25
            && is_green_button(frame, r)
    })?;
    let mut body = AnchoredRegion { corners: [0.10, 0.18, 0.90, 0.78], zone: AnchorZone::Scale }.pixels(mapper)?;
    let controls_top = confirm.rect_px.y.min(cancel.rect_px.y);
    body.height = controls_top.checked_sub(body.y)?;

    // A price can share a line with the heading. Keep that row, never the HUD or button row.
    let (header, reroll) = boxes
        .iter()
        .filter(|b| b.centered_in(body))
        .filter_map(|b| {
            let t = b.confident_text(0.85)?;
            // The last question warns with 确定后将无法重新获得因子.
            let reroll = !t.contains("无法") && REROLL.iter().any(|word| t.contains(word)) || matches!(t, "重随" | "重随确认");
            (reroll || t.contains("确定因子") || t.contains("选择因子")).then_some((b, reroll))
        })
        .min_by_key(|(b, _)| b.rect_px.y)?;
    let y = header.rect_px.y.max(body.y);
    body.height -= y - body.y;
    body.y = y;
    let kind = if reroll { Kind::Reroll } else { Kind::Selection };
    Some(FactorDialog { frame, boxes, body, confirm, cancel, kind })
}

fn identity_text(text: &str) -> bool {
    text.contains(['★', '☆']) || text.chars().any(char::is_numeric)
        || parse_blue_stat(text).is_some() || parse_red_tag(text).is_some()
}

/// Unmerged observations keep conflicting rows visible to the owner of the selected card.
#[derive(Debug, PartialEq, Eq)]
pub struct FactorIdentityCue<'a> {
    pub text: &'a str,
    pub blue_stat: Option<u8>,
    pub red_tag: Option<&'static str>,
}

/// Call after resolving `FactorConfirmAccept`. An empty set cannot establish candidate identity.
/// Keep printed numbers and stars verbatim, without guessing an index or a star count.
pub fn factor_confirm_identity<'a>(
    frame: &'a Frame,
    mapper: &ViewportMapper,
    boxes: &'a [OcrTextBox],
) -> Option<Vec<FactorIdentityCue<'a>>> {
    let dialog = dialog(frame, mapper, boxes)?;
    if !matches!(dialog.hit(), Some(Hit::FactorConfirmAccept { .. })) {
        return None;
    }
    Some(
        dialog
            .rows()
            .filter_map(|b| {
                let text = b.confident_text(0.90)?;
                identity_text(text).then(|| FactorIdentityCue {
                    text,
                    blue_stat: parse_blue_stat(text),
                    red_tag: parse_red_tag(text),
                })
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_same_number_twice_is_free_and_a_price_needs_two_clear_ones() {
        let read = |(text, confidence): (&str, f32)| crate::OcrTextBox {
            text: text.into(), confidence, rect_px: uma_core::StageRect { x: 0, y: 0, width: 20, height: 12 },
        };
        for (before, after, taken) in [
            // Recorded: the first number alone stayed below the threshold.
            (("32", 0.862), ("32", 0.991), Some(0)),
            (("7", 0.95), ("7", 0.7), Some(0)),
            (("39", 0.99), ("9", 0.99), Some(30)),
            (("39", 0.99), ("9", 0.7), None),
            (("9", 0.99), ("39", 0.99), None),
            (("9→", 0.99), ("9", 0.99), None),
        ] {
            assert_eq!(super::debited(&read(before), &read(after)), taken, "{before:?} {after:?}");
        }
    }

    #[test]
    fn a_lone_digit_is_cut_out_of_its_wide_field() {
        use uma_core::{Frame, PixelFormat, StageRect};
        let mut bytes = vec![250u8; 100 * 40 * 4];
        for y in 10..30 { for x in 60..72 { bytes[(y * 100 + x) * 4..][..3].fill(205); } }
        let frame = Frame { frame_id: 1, captured_at_ms: 0, width: 100, height: 40, format: PixelFormat::Rgba8, bytes: bytes.into() };
        let field = StageRect { x: 10, y: 4, width: 80, height: 32 };
        assert_eq!(super::printed(&frame, field), Some(StageRect { x: 52, y: 4, width: 28, height: 32 }));
        assert_eq!(super::printed(&frame, StageRect { x: 0, y: 0, width: 50, height: 40 }), None);
    }
}
