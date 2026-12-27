use super::*;
use crate::scenarios::LegacySummary;
use uma_vision::card_matcher::portrait_signature;

/// How often a parent can still be borrowed today. The number stands behind its label or below
/// it. The race points at the top of the page look like such a number, too.
pub(crate) fn guest_allowance(boxes: &[OcrTextBox]) -> Option<u8> {
    const LABELS: [&str; 5] = ["今日还可借用", "剩余借用次数为", "剩余借用次数", "剩余租借次数", "可借用次数"];
    let read = |b: &OcrTextBox| {
        b.confident_text(0.85).map(|t| t.chars().filter(|c| !c.is_whitespace()).collect::<String>())
    };
    let mut allowance = None;
    for label in boxes {
        let Some(text) = read(label).filter(|t| LABELS.iter().any(|l| t.contains(l))) else { continue };
        let at = label.rect_px;
        let below = || {
            boxes.iter().filter(|b| {
                let (x, y) = (b.rect_px.x + b.rect_px.width / 2, b.rect_px.y + b.rect_px.height / 2);
                (at.x..at.x + at.width).contains(&x) && (at.y + at.height..at.y + 3 * at.height).contains(&y)
            }).find_map(|b| {
                let text = read(b)?.replace('／', "/");
                let (left, daily) = text.split_once('/')?;
                let (left, daily) = (left.parse::<u8>().ok()?, daily.parse::<u8>().ok()?);
                (left <= daily).then_some(left)
            })
        };
        let left = parse_prefixed_count(&text, &LABELS).or_else(below)?;
        if allowance.replace(left).is_some_and(|other| other != left) {
            return None;
        }
    }
    allowance
}

fn empty_plus(frame: &Frame, mapper: &ViewportMapper, x: f64, y: f64) -> bool {
    let bounds = [x - 0.055, y - 0.031, x + 0.055, y + 0.031];
    // A plus needs a white centre and surrounding green. Two sampled
    // pixels cannot resolve the cross from a portrait edge.
    let (green, white) = scale_hsv_ratios(frame, mapper, bounds);
    green >= 0.38 && white >= 0.08
        && scale_rect(mapper, bounds).is_some_and(|r| r.width >= 3 && r.height >= 3)
        && scale_hsv_ratios(frame, mapper, [x - 0.01, y - 0.006, x + 0.01, y + 0.006]).1 >= 0.6
}

pub(super) fn bind_summary(
    ctx: &mut ScenarioContext<'_>,
    frame: &Frame,
    mapper: &ViewportMapper,
    controls: &ObservedControls,
    stage: StageRect,
) {
    use uma_core::viewport::{CANONICAL_HEIGHT, CANONICAL_WIDTH};
    let boxes = &controls.prep_ocr_boxes;
    // Only a footer the game refuses proves that a parent is missing.
    let mut summary = LegacySummary {
        incomplete: boxes.iter().any(|b| {
            in_scale(b, mapper, [0.05, 0.80, 0.95, 0.98])
                && b.confident_text(0.90) == Some("继续")
                && is_disabled_green_button(frame, b.rect_px)
        }),
        ..Default::default()
    };
    let obs = &mut ctx.prep;
    if ctx.config.prep.preserve_current_parents_and_deck {
        obs.confirm_button = crate::vision_prep::summary_button(frame, mapper, boxes, &["继续"]);
        obs.legacy_summary = Some(summary);
        return;
    }
    obs.confirm_button = controls.continue_button;
    // This button is always there and would replace a chosen pair.
    summary.recommend = find_scale_btn(frame, mapper, boxes, &["自动选择"], [0.50, 0.70, 0.96, 0.80], true)
        .filter(|_| summary.incomplete);
    let middle = stage.x + stage.width / 2;
    for (i, x) in [0.25, 0.75].into_iter().enumerate() {
        let mut change = None;
        let mut empty = empty_plus(frame, mapper, x, 0.61).then(|| Geo::to_point(mapper, x, 0.61));
        for b in boxes.iter().filter(|b| {
            in_scale(b, mapper, [0.06, 0.35, 0.94, 0.84])
                && if i == 0 {
                    b.rect_px.x.saturating_add(b.rect_px.width) <= middle
                } else {
                    b.rect_px.x >= middle
                }
        }) {
            let target = center(b);
            match b.confident_text(0.85) {
                Some("+" | "＋" | "选择") if is_green_button(frame, b.rect_px) || is_white_button(frame, b.rect_px) => {
                    empty = Some(target);
                }
                Some("更改") if is_white_button(frame, b.rect_px) => {
                    // The portrait moves with its button on the summary page.
                    let (cx, cy) = mapper.to_canonical(target.0.into(), target.1.into(), AnchorZone::Scale);
                    let x = cx / f64::from(CANONICAL_WIDTH);
                    let y = cy / f64::from(CANONICAL_HEIGHT) - 0.11;
                    let art = AnchoredRegion {
                        corners: [x - 0.12, y - 0.075, x + 0.12, y + 0.075],
                        zone: AnchorZone::Scale,
                    };
                    if !empty_plus(frame, mapper, x, y) && portrait_signature(frame, mapper, art).is_some() {
                        change = Some(target);
                    }
                }
                _ => {}
            }
        }
        summary.occupied[i] = change.is_some() && empty.is_none();
        summary.openers[i] = empty.or(change);
    }
    if obs.confirm_button.is_some() || summary.incomplete || summary.openers != [None; 2] {
        obs.legacy_summary = Some(summary);
    }
}
