//! Visual preparation and TP recovery.

use uma_brain::GameCatalog;
use uma_core::{Frame, SceneId, StageRect, ViewportMapper};
use uma_vision::{
    AnchoredRegion, CardSignatureIndex, OcrTextBox, is_green_button, is_white_button,
};

use crate::ObservedControls;
use crate::scenarios::{PrepToggle, ScenarioContext};

pub(crate) fn has_any(boxes: &[OcrTextBox], min_conf: f32, needles: &[&str]) -> bool {
    boxes.iter().any(|b| {
        b.confident_text(min_conf)
            .is_some_and(|t| needles.iter().any(|n| t.contains(n)))
    })
}

mod carousel;
mod friend_picker;
pub(crate) mod modal;
pub(crate) mod trainee;
mod trainee_grid;

fn bracketed_title(text: &str) -> Option<&str> {
    // Thin brackets can be decoded in different widths on the same label.
    let (_, rest) = text.split_once(['[', '［', '【'])?;
    let (title, _) = rest.split_once([']', '］', '】'])?;
    let title = title.trim();
    (!title.is_empty() && !title.contains(['[', '［', '【'])).then_some(title)
}

/// What of a name survives the text recognition: it loses spaces and marks, and the letters it does
/// not know lose their accents or, like 菈 and σ, vanish.
fn strip_norm(s: &str) -> String {
    s.to_lowercase().chars().filter(|c| c.is_alphanumeric() && !matches!(c, '菈' | 'σ')).map(|c| match c {
        'à'..='å' => 'a',
        'ç' => 'c',
        'è'..='ë' => 'e',
        'ì'..='ï' => 'i',
        'ñ' => 'n',
        'ò'..='ö' => 'o',
        'ù'..='ü' => 'u',
        c => c,
    }).collect()
}

#[path = "vision_prep_stamina.rs"]
mod stamina;
pub(crate) use stamina::{drink_offer, observe_tp, payment_dialog, recovery_warning};

fn checkbox_hsv_ratios(frame: &Frame, rect: StageRect) -> (f32, f32) {
    uma_vision::card_matcher::marker_ratios(frame, rect, |hsv| {
        (
            (65.0..=125.0).contains(&hsv.h_deg) && hsv.s >= 0.35 && hsv.v >= 0.50,
            hsv.s <= 0.15 && hsv.v >= 0.90,
        )
    })
}

pub(crate) fn rect_center(r: StageRect) -> (i32, i32) {
    ((r.x + r.width / 2) as i32, (r.y + r.height / 2) as i32)
}

/// Only a single enabled label in the summary footer can authorize continuation.
pub(crate) fn summary_button(
    frame: &Frame,
    mapper: &ViewportMapper,
    boxes: &[OcrTextBox],
    labels: &[&str],
) -> Option<(i32, i32)> {
    footer_button(frame, mapper, boxes, labels, is_green_button)
}

fn footer_button(
    frame: &Frame,
    mapper: &ViewportMapper,
    boxes: &[OcrTextBox],
    labels: &[&str],
    ground: fn(&Frame, StageRect) -> bool,
) -> Option<(i32, i32)> {
    let footer = uma_vision::AnchoredRegion {
        corners: [0.05, 0.80, 0.95, 0.98],
        zone: uma_core::AnchorZone::Scale,
    }
    .pixels(mapper)?;
    let mut enabled = boxes.iter().filter(|b| {
        b.centered_in(footer)
            && b.confident_text(0.90)
                .is_some_and(|text| labels.contains(&text))
            && ground(frame, b.rect_px)
    });
    let button = enabled.next()?;
    enabled
        .next()
        .is_none()
        .then(|| rect_center(button.rect_px))
}

pub(crate) fn bind_multiplier(
    prep: &mut crate::scenarios::PrepObservation,
    frame: &Frame,
    mapper: &ViewportMapper,
    boxes: &[OcrTextBox],
) {
    let band = AnchoredRegion {
        corners: [0.0, 0.66, 1.0, 0.82],
        zone: uma_core::AnchorZone::Scale,
    }
    .pixels(mapper);
    let mut rows = boxes.iter().filter(|b| {
        band.is_some_and(|area| b.centered_in(area)) && ["活动加速", "2倍训练值"].iter().any(|t| b.text.contains(t))
    }).peekable();
    prep.double_tp_row = rows.peek().is_some();
    if let Some(dbl) = rows.find(|b| b.confident_text(0.85).is_some()) {
        let label = dbl.rect_px;
        let dx = |per_mille: u32| (mapper.stage.width * per_mille).div_ceil(1000);
        let dy = mapper.stage.height * 4 / 1000;
        let Some(x) = label.x.checked_sub(dx(65)).filter(|&x| x >= mapper.stage.x) else {
            return;
        };
        let rect = StageRect {
            x,
            y: label.y.saturating_sub(dy),
            width: dx(45),
            height: label.height.saturating_add(2 * dy),
        };
        let (green, white) = checkbox_hsv_ratios(frame, rect);
        if green >= 0.20 || white >= 0.20 {
            prep.double_tp = Some(PrepToggle {
                enabled: green >= 0.20,
                button: rect_center(rect),
            });
        }
    }
}

#[cfg(test)]
pub(crate) fn bind_vision_prep(
    ctx: &mut ScenarioContext<'_>,
    frame: &Frame,
    mapper: &ViewportMapper,
    controls: &ObservedControls,
    catalog: Option<&GameCatalog>,
) {
    bind_vision_prep_with_indexes(ctx, frame, mapper, controls, catalog, None, None);
}

/// P2: carry the observer's two loaded indexes with the frame (shared Arcs).
/// In runtime_loop pass their as_deref() here, and the trainee index to the
/// stateful legacy binder on its separate branch.
pub(crate) fn bind_vision_prep_with_indexes(
    ctx: &mut ScenarioContext<'_>,
    frame: &Frame,
    mapper: &ViewportMapper,
    controls: &ObservedControls,
    catalog: Option<&GameCatalog>,
    trainee_index: Option<&CardSignatureIndex>,
    support_index: Option<&CardSignatureIndex>,
) {
    let scene = ctx.screen.scene;
    if scene == SceneId::SystemModal {
        ctx.prep.modal.clone_from(&controls.prep_modal);
        return;
    }
    if !matches!(
        scene,
        SceneId::PrepScenario
            | SceneId::PrepTrainee
            | SceneId::PrepLegacy
            | SceneId::PrepDeck
            | SceneId::PrepConfirm
            | SceneId::StaminaRecovery
    ) {
        return;
    }
    let boxes = &controls.prep_ocr_boxes;
    ctx.prep.run_id = Some(ctx.game.identity.run_id.clone());
    ctx.prep.frame_id = frame.frame_id;
    if scene == SceneId::PrepDeck {
        ctx.prep.current_tp = observe_tp(mapper, boxes);
    }
    if matches!(scene, SceneId::PrepScenario | SceneId::PrepConfirm) {
        bind_multiplier(&mut ctx.prep, frame, mapper, boxes);
    }
    match scene {
        SceneId::PrepScenario => carousel::bind(ctx, frame, mapper, controls),
        SceneId::PrepTrainee | SceneId::PrepConfirm => {
            trainee_grid::bind(ctx, frame, mapper, controls, catalog, trainee_index);
        }
        SceneId::PrepLegacy => {
            crate::vision_prep_legacy::bind_prep_legacy(ctx, frame, mapper, controls, &mut None, trainee_index)
        }
        SceneId::PrepDeck => {
            friend_picker::bind(ctx, frame, mapper, controls, catalog, support_index)
        }
        SceneId::StaminaRecovery => stamina::bind_stamina(ctx, frame, mapper, boxes),
        _ => {}
    }
}

#[cfg(test)]
#[path = "vision_prep_tests.rs"]
pub(crate) mod tests;

#[cfg(test)]
#[path = "vision_prep/tests.rs"]
mod regressions;
