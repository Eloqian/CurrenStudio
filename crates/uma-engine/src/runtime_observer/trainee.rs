//! Passive, stable-frame trainee observations, independent of auto mode.
use super::*;
use crate::runtime_parity::state::RuntimeController;
use uma_vision::{AnchoredRegion, CardSignature, CardSignatureIndex, OcrTextBox, aptitude_status};

/// The picture beside the title of a trainee's event shows who is trained.
pub(super) fn observe_event_picture(
    frame: &Frame, mapper: &ViewportMapper, controls: &mut ObservedControls,
    trainees: Option<&CardSignatureIndex>,
) {
    const PICTURE: AnchoredRegion = AnchoredRegion {
        corners: [30.0 / 720.0, 205.0 / 1280.0, 99.0 / 720.0, 264.0 / 1280.0], zone: uma_core::AnchorZone::Top,
    };
    if controls.event_owner == Some(uma_brain::EventOwner::Trainee) {
        // Two outfits of one character are alike up to 0.83.
        controls.event_trainee = trainees.and_then(|index| {
            Some(index.match_vector(&CardSignature::from_region(frame, mapper, PICTURE)?, 0.85, 0.10)?.0)
        });
    }
}

/// Share the loaded index with the prep binder so passive HUD
/// identity and active selection follow the same corroboration rules.
pub(super) fn observe_with_index(
    scene: SceneId,
    frame: &Frame,
    mapper: &ViewportMapper,
    boxes: &[OcrTextBox],
    rt: &RuntimeController,
    controls: &mut ObservedControls,
    index: Option<&uma_vision::CardSignatureIndex>,
) {
    let header = match scene {
        SceneId::SystemModal if controls.career_menu_formation.is_some() => return,
        SceneId::SystemModal if let Some(info) = uma_vision::formation_modal::probe_formation_modal(
            frame, mapper, boxes, controls.support_index.as_deref(),
        ) => {
            controls.formation_summary = true;
            controls.deck_slots = Some(info.deck_slots);
            controls.continue_button = None;
            controls.dismiss_notice = Some(info.close_button);
            let portrait = info.trainee_vector.as_deref()
                .and_then(|v| index?.match_vector(v, 0.65, 0.12)).map(|(id, _)| id);
            controls.observed_uma_id = rt.catalog.as_deref().and_then(|catalog| {
                crate::vision_prep::trainee::identify_formation(
                    info.trainee_name, portrait, catalog, frame, mapper, boxes, rt.ocr.as_ref(),
                )
            }).and_then(|id| i32::try_from(id).ok());
            return;
        }
        SceneId::PrepTrainee | SceneId::PrepConfirm => scene,
        SceneId::PrepLegacy => {
            controls.prep_legacy_blue = uma_vision::legacy_factors::observe(
                frame, mapper, boxes, rt.ocr.as_ref(),
            );
            // Only the trainee grid above the two parents describes the
            // post-inheritance grades. The lower menu includes a factor tab.
            let Some(grid) = (uma_vision::AnchoredRegion {
                corners: [0.03, 0.41, 0.98, 0.50],
                zone: uma_core::AnchorZone::Scale,
            })
            .pixels(mapper) else {
                return;
            };
            let labels: Vec<_> = boxes
                .iter()
                .filter(|b| b.centered_in(grid))
                .cloned()
                .collect();
            let grades = aptitude_status::read_aptitude_grid(frame, &labels);
            controls.prep_legacy_aptitudes = (grades != Default::default()).then_some(grades);
            return;
        }
        SceneId::SkillPurchase | SceneId::SystemModal if controls.skill_shop.is_none() => {
            let Some(status) =
                aptitude_status::read_trainee_status_with_ocr(frame, boxes, rt.ocr.as_ref())
            else {
                return;
            };
            controls.trainee_status = Some(status);
            controls.trainee_conditions =
                uma_vision::trainee_conditions::read_condition_page_with_ocr(frame, mapper, boxes, rt.ocr.as_ref());
            controls.dismiss_notice = None;
            SceneId::SystemModal
        }
        _ => return,
    };
    let title = rt.catalog.as_deref().and_then(|catalog| {
        crate::vision_prep::trainee::identify(
            header,
            catalog,
            frame,
            mapper,
            boxes,
            rt.ocr.as_ref(),
        )
    });
    controls.observed_uma_id =
        crate::vision_prep::trainee::corroborate(header, title, frame, mapper, index)
            .and_then(|id| i32::try_from(id).ok());
    if scene == SceneId::PrepConfirm {
        controls.deck_slots = uma_vision::formation_modal::probe_confirmed_deck(
            frame, mapper, boxes, controls.support_index.as_deref(),
        );
        // The tab of the automatic career is not known to show the trainee. The pages before it did.
        if matches!(&controls.parity.official_auto, Some(uma_vision::official_auto::OfficialPage::Start(tabs))
            if tabs.active == Some(uma_vision::official_auto::CareerTab::Automatic))
        {
            controls.observed_uma_id = controls.observed_uma_id.or(rt.vision_tracker.uma_id);
        }
        controls.prep_confirm_aptitudes =
            aptitude_status::read_prep_confirm_aptitudes(scene, frame, boxes).or_else(|| {
                let (id, grades) = rt.vision_tracker.prep_legacy_grades?;
                (Some(id) == controls.observed_uma_id).then_some(grades)
            });
    }
}
