use super::rect_center;
use crate::{AnchoredRegion, ButtonSpec, OcrTextBox, ocr::single_label, probe_button};
use serde::{Deserialize, Serialize};
use uma_core::{Frame, ViewportMapper};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RaceConfirmKind {
    Registration,
    ConsecutiveWarning,
    /// CN warning that states the streak and consequence, without naming a race.
    ConsecutiveSummary,
}

/// The CN question before a third race in a row. Its heading identifies it, also while
/// a touch still shines over a button. The sentences only have to be free of any cost.
fn cn_streak_question(mapper: &ViewportMapper, boxes: &[OcrTextBox]) -> Option<Option<u8>> {
    let area = |corners| AnchoredRegion { corners, zone: uma_core::AnchorZone::Scale }.pixels(mapper);
    let (heading, body) = (area([0.22, 0.29, 0.78, 0.35])?, area([0.06, 0.29, 0.94, 0.61])?);
    let lines: Vec<_> = boxes.iter().filter(|b| b.centered_in(body)).cloned().collect();
    if !lines.iter().any(|b| b.centered_in(heading) && b.confident_text(0.85).is_some_and(|t| t.contains("连续参赛")))
        || lines.iter().any(|b| b.text.contains('费')) || crate::universal_modal::has_protected_modal_text(&lines) {
        return None;
    }
    Some(lines.iter().filter_map(|b| b.confident_text(0.85)?.split_once("达到")).find_map(|(_, count)| {
        count.trim().strip_suffix('次')?.trim().parse().ok()
    }))
}

/// Venue, surface and distance. An overlay can hide just the venue on either page.
pub type PrintedCourse = (Option<String>, String, u32);

fn printed_course(boxes: &[OcrTextBox]) -> Option<PrintedCourse> {
    let mut lines = boxes.iter().filter_map(|b| b.confident_text(0.85))
        .filter(|t| (t.contains("草地") || t.contains("泥地")) && t.contains('米'));
    let (surface, distance, _, track) = super::parse_spec_line(lines.next()?);
    lines.next().is_none().then_some((track, surface?, distance?))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RaceConfirmModal {
    pub premium_currency: bool,
    pub kind: RaceConfirmKind,
    /// Drawn as artwork, so a misreading is common.
    pub displayed_title: Option<String>,
    pub course: Option<PrintedCourse>,
    pub streak: Option<u8>,
    pub proceed: Option<(i32, i32)>,
    pub cancel: Option<(i32, i32)>,
}

/// Supplied only after fixture verification for the corresponding modal.
/// Both buttons require exact labels. The optional streak region covers digits only.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RaceConfirmLayout {
    pub kind: RaceConfirmKind,
    pub title: AnchoredRegion,
    pub streak: Option<AnchoredRegion>,
    pub proceed: ButtonSpec,
    pub cancel: ButtonSpec,
}

impl RaceConfirmLayout {
    /// The text between this modal's identified title and action row belongs to the registration.
    fn has_premium_currency(&self, mapper: &ViewportMapper, boxes: &[OcrTextBox]) -> bool {
        let (Some(title), Some(cancel), Some(proceed)) = (
            self.title.pixels(mapper), self.cancel.region.pixels(mapper), self.proceed.region.pixels(mapper),
        ) else { return false };
        let left = title.x.min(cancel.x).min(proceed.x);
        let right = (title.x + title.width).max(cancel.x + cancel.width).max(proceed.x + proceed.width);
        let body = uma_core::StageRect {
            x: left, y: title.y, width: right - left, height: cancel.y.min(proceed.y).saturating_sub(title.y),
        };
        boxes.iter().any(|b| b.centered_in(body) && b.confident_text(0.90)
            .is_some_and(|t| t.contains("萝卜") || t.contains("宝石")))
    }
}

pub(super) fn detect_kind(boxes: &[OcrTextBox]) -> Option<RaceConfirmKind> {
    let mut kind = None;
    let mut has_detail = false;
    let mut has_prompt = false;
    for text in boxes.iter().filter_map(|b| b.confident_text(0.85)) {
        if text.contains("连续参赛") || text.contains("连续出赛") {
            return Some(RaceConfirmKind::ConsecutiveWarning);
        }
        if matches!(text, "参赛确认" | "出赛确认") {
            kind = Some(RaceConfirmKind::Registration);
        } else if text == "赛事详情" {
            has_detail = true;
        } else if matches!(text, "要参加比赛吗？" | "是否参加比赛？") {
            has_prompt = true;
        }
    }
    kind.or_else(|| (has_detail && has_prompt).then_some(RaceConfirmKind::Registration))
}

/// A known heading alone identifies an overlay but never enables a tap.
pub fn observe_race_confirm<'a>(
    frame: &Frame,
    mapper: &ViewportMapper,
    boxes: &[OcrTextBox],
    layouts: impl IntoIterator<Item = &'a RaceConfirmLayout>,
) -> Option<RaceConfirmModal> {
    let kind = detect_kind(boxes)?;
    let label = |region: AnchoredRegion| single_label(region.pixels(mapper)?, boxes, 0.85);
    let target = |spec: &ButtonSpec| {
        spec.expected_label.as_ref()?;
        let hit = probe_button(frame, mapper, spec, boxes, 0.85)?;
        Some(rect_center(hit.bounds_px))
    };
    let read_layout = |l: &RaceConfirmLayout| {
        let proceed = target(&l.proceed);
        let cancel = target(&l.cancel);
        let premium_currency = l.has_premium_currency(mapper, boxes);
        if kind == RaceConfirmKind::ConsecutiveWarning
            && let Some(streak) = cn_streak_question(mapper, boxes)
        {
            return RaceConfirmModal {
                premium_currency,
                kind: RaceConfirmKind::ConsecutiveSummary,
                displayed_title: None,
                course: None,
                streak,
                proceed,
                cancel,
            };
        }
        let streak = if kind == RaceConfirmKind::ConsecutiveWarning {
            l.streak.and_then(label).and_then(|digits| {
                digits
                    .bytes()
                    .all(|b| b.is_ascii_digit())
                    .then(|| digits.parse().ok().filter(|&n| n > 0))
                    .flatten()
            })
        } else {
            None
        };
        let displayed_title = l.title.pixels(mapper).and_then(|rect| {
            let joined = super::join_ocr(boxes, rect, 0.85, &[]);
            (!joined.is_empty()).then_some(joined)
        });
        RaceConfirmModal {
            premium_currency,
            kind,
            displayed_title,
            course: printed_course(boxes),
            streak,
            proceed,
            cancel,
        }
    };
    let candidates: Vec<RaceConfirmModal> = layouts
        .into_iter()
        .filter(|layout| layout.kind == kind)
        .map(read_layout)
        .collect();
    if candidates.len() == 1 {
        return candidates.into_iter().next();
    }
    let mut active = candidates
        .into_iter()
        .filter(|m| m.proceed.is_some() || m.cancel.is_some());
    if let Some(hit) = active.next()
        && active.next().is_none()
    {
        return Some(hit);
    }
    Some(RaceConfirmModal {
        premium_currency: false,
        kind,
        displayed_title: None,
        course: None,
        streak: None,
        proceed: None,
        cancel: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn streak_question_needs_no_exact_sentence_but_no_cost_either() {
        let mapper = ViewportMapper::from_size(720, 1280).unwrap();
        let line = |text: &str, y| OcrTextBox {
            text: text.to_owned(),
            confidence: 0.99,
            rect_px: uma_core::StageRect { x: 210, y, width: 300, height: 24 },
        };
        let read = |lines: &[(&str, u32)]| {
            cn_streak_question(&mapper, &lines.iter().map(|&(text, y)| line(text, y)).collect::<Vec<_>>())
        };
        let (title, advice) = (("连续参赛", 396), ("连续参赛3回合或更多，可能导致干劲低下，请注意", 641));
        assert_eq!(read(&[title, ("9若本月选择参赛，连续参赛次数将达到3次", 473), advice]), Some(Some(3)));
        // Two pieces, or a misread sentence.
        assert_eq!(read(&[title, ("若本月选择参赛，", 473), ("连续参赛次数将达到4次", 474), advice]), Some(Some(4)));
        assert_eq!(read(&[title, ("若本月选择参赛，连续参塞次数将达", 473)]), Some(None));
        for cost in ["参赛费30", "消耗30宝石"] {
            assert_eq!(read(&[title, advice, (cost, 545)]), None, "{cost}");
        }
    }
}
