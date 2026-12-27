//! The count of consultations that are left, where the text of its badge was not read.
use crate::ObservedControls;
use uma_core::{Frame, ViewportMapper};
use uma_vision::UafRoiLayout;

pub(crate) fn read_consultation_badge(
    frame: &Frame, mapper: &ViewportMapper,
    layout: &UafRoiLayout, boxes: &[uma_vision::OcrTextBox], confidence: f32, controls: &mut ObservedControls,
) {
    // Once a training is started, the floor in the place of its button has the same colour.
    let button_shown = controls.uaf.training.is_none() || layout.training.consultation_button.as_ref().is_some_and(|spec| {
        let spec = uma_vision::ButtonSpec { expected_label: Some("商量".into()), ..spec.clone() };
        uma_vision::probe_button(frame, mapper, &spec, boxes, confidence).is_some()
    });
    let (count, region, button) = match (&mut controls.uaf.lobby, &mut controls.uaf.training) {
        (Some(l), None) => (&mut l.consultations_remaining, layout.lobby.badge_region(mapper, l.consultation_button), l.consultation_button),
        (None, Some(t)) => (&mut t.consultations_remaining, layout.training.consultation_remaining, t.consultation_button),
        _ => return,
    };
    let Some(region) = region.filter(|_| count.is_none() && button.is_some()) else { return };
    if uma_vision::uaf_badge_is_one(frame, mapper, region) {
        *count = Some(1);
    } else if button_shown && uma_vision::uaf_badge_shown(frame, mapper, region) == Some(false) {
        *count = Some(0);
    }
}
