use uma_core::{AptitudeProvenance, SceneId};
use crate::runtime_parity::state::RuntimeController;
use crate::{CommittedSnapshot, ObservedControls};

fn observed_trainee_id(rt: &RuntimeController, controls: &ObservedControls) -> Option<u32> {
    controls
        .observed_uma_id
        .and_then(|id| u32::try_from(id).ok())
        .or_else(|| rt.vision_tracker.uma_id.and_then(|id| u32::try_from(id).ok()))
}

pub(crate) fn sync_aptitudes(
    rt: &mut RuntimeController,
    game: &CommittedSnapshot,
    scene: SceneId,
    controls: &ObservedControls,
    pending: bool,
) {
    if rt.post_career_run_id.as_deref() != Some(game.identity.run_id.as_str())
        || matches!(
            scene,
            SceneId::Home
                | SceneId::PrepScenario
                | SceneId::PrepTrainee
                | SceneId::PrepLegacy
                | SceneId::PrepDeck
                | SceneId::PrepConfirm
                | SceneId::CultivationLobby
                | SceneId::Training
                | SceneId::Outing
                | SceneId::EventChoice
                | SceneId::Inheritance
                | SceneId::RaceEntry
                | SceneId::RaceResult
        )
    {
        rt.post_career_run_id = None;
    }
    if scene == SceneId::SkillPurchase
        && (controls.skill_open.is_some() || controls.career_completion.is_some())
    {
        rt.post_career_run_id = Some(game.identity.run_id.clone());
    }
    let post = rt.post_career_run_id.as_deref() == Some(game.identity.run_id.as_str());
    // The page behind the shop after the career counts as a shop scene too.
    let left_paid = !pending && (controls.skill_open.is_some() || controls.career_completion.is_some()
        || crate::vision_skill_shop::is_non_shop_career_scene(scene));
    rt.vision_skill_shop.observe_visit_phase(game, scene, post, left_paid);
    let trainee_id = observed_trainee_id(rt, controls);
    rt.aptitudes
        .invalidate_on_run_or_handoff(&game.identity, trainee_id, false);
    rt.aptitudes.note_scene(scene, game.valid_turn());
    let read = match scene {
        SceneId::PrepConfirm => controls.prep_confirm_aptitudes
            .map(|grades| (AptitudeProvenance::VisualPrepConfirm, grades)),
        _ => controls.trainee_status.as_ref()
            .map(|status| (AptitudeProvenance::VisualStatusPanel, status.grades)),
    };
    if let Some((source, grades)) = read {
        rt.aptitudes.record_visual(&game.identity, game.turn, trainee_id, source, grades);
    }
}
