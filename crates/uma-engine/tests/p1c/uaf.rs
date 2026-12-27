use super::*;
use crate::{
    StateCommitter,
    runtime_tests::{proposal, screen},
};
use uma_core::{AppConfig, ScenarioKind, StateSource};

/// 25 December, turn 62: the page itself says that the effect starts by itself.
#[test]
fn the_heat_prompt_is_left_by_the_button_that_is_there() {
    let mut p = proposal("heat");
    p.scenario = ScenarioKind::Uaf;
    let game = StateCommitter::new("local", StateSource::Vision)
        .commit(p)
        .unwrap();
    let (modal, cfg) = (screen(SceneId::SystemModal), AppConfig::default());
    for (next, close, wanted) in [(Some((42, 10)), None, Some(42)), (None, Some((7, 8)), Some(7)), (None, None, None)] {
        let mut ctx = ScenarioContext::new(&game, &modal, &cfg, 0);
        ctx.scene_subpage = Some(UAF_SUBPAGE_HEAT_CUTIN);
        (ctx.flow_input.continue_button, ctx.flow_input.dismiss_notice) = (next, close);
        match VisionUafConsultController::default().decide(&ctx, None) {
            ActionIntent::Tap { x, .. } => assert_eq!(Some(x), wanted),
            other => assert!(wanted.is_none() && matches!(other, ActionIntent::Wait { .. }), "{other:?}"),
        }
    }
}
