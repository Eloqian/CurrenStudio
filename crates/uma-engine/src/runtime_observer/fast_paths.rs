use super::*;

const FAST_CONFIDENCE: f32 = 0.9;

pub(super) fn probe_btn_ocr(
    frame: &Frame,
    mapper: &ViewportMapper,
    spec: &uma_vision::ButtonSpec,
    boxes: &[uma_vision::OcrTextBox],
    ocr: Option<&uma_vision::OcrEngine>,
) -> Option<(i32, i32)> {
    let (x, y) = uma_vision::probe_button_with_ocr(frame, mapper, spec, boxes, ocr, FAST_CONFIDENCE)?
        .tap_center;
    Some((i32::try_from(x).ok()?, i32::try_from(y).ok()?))
}

fn probe_any_btn(
    primary: &Option<uma_vision::ButtonSpec>,
    variants: &[uma_vision::ButtonSpec],
    frame: &Frame,
    mapper: &ViewportMapper,
    boxes: &[uma_vision::OcrTextBox],
    ocr: Option<&uma_vision::OcrEngine>,
) -> Option<(i32, i32)> {
    primary
        .as_ref()
        .and_then(|s| probe_btn_ocr(frame, mapper, s, boxes, ocr))
        .or_else(|| {
            variants
                .iter()
                .find_map(|s| probe_btn_ocr(frame, mapper, s, boxes, ocr))
        })
}

pub(super) struct FastObsCtx<'a> {
    pub runtime: &'a Mutex<crate::runtime_parity::state::RuntimeController>,
    pub boxes: &'a [uma_vision::OcrTextBox],
}

pub(super) fn try_observe_fast(
    scene: SceneId,
    layout: &SceneControlLayout,
    frame: &Frame,
    mapper: &ViewportMapper,
    ctx: FastObsCtx<'_>,
) -> Option<ObservedControls> {
    match scene {
        SceneId::Inheritance | SceneId::Home => {
            observe_simple_nav_fast(scene, layout, frame, mapper, ctx)
        }
        _ => None,
    }
}

fn observe_simple_nav_fast(
    scene: SceneId,
    layout: &SceneControlLayout,
    frame: &Frame,
    mapper: &ViewportMapper,
    ctx: FastObsCtx<'_>,
) -> Option<ObservedControls> {
    if scene == SceneId::Home && uma_vision::structural_screen::has_home_bottom_modal_button(frame, mapper) {
        return None;
    }
    let boxes = ctx.boxes;
    let rt = ctx.runtime.lock().expect("runtime mutex poisoned");
    let ocr = rt.ocr.as_ref();
    if scene == SceneId::Home && ocr.is_some() && (layout.daily.is_some() || layout.standalone.is_some()) {
        return None;
    }
    let continue_button = match scene {
        SceneId::Inheritance => uma_vision::structural_screen::inheritance_button(frame, mapper),
        _ => None,
    }.or_else(|| probe_any_btn(&layout.advance, &layout.advance_variants, frame, mapper, boxes, ocr))?;
    let dismiss_notice = probe_any_btn(&layout.dismiss, &layout.dismiss_variants, frame, mapper, boxes, ocr);
    let hud = layout.hud.observe_boxes_with_ocr(
        frame,
        mapper,
        boxes,
        ocr,
        FAST_CONFIDENCE,
        false,
    );
    Some(ObservedControls {
        continue_button: Some(continue_button),
        dismiss_notice,
        hud_turn: Some(hud.turn),
        daily: Some(OwnedDailyObservation {
            scene,
            stable: true,
            dismiss_modal: dismiss_notice,
            ..Default::default()
        }),
        ..Default::default()
    })
}


#[cfg(test)]
#[path = "fast_paths_tests.rs"]
mod tests;
