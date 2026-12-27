//! Router progress and pending training previews.
use super::*;

impl ScenarioRouter {
    pub(crate) fn observe_progress(&mut self, ctx: &ScenarioContext<'_>, scene: SceneId) {
        // Unsettled frames arrive as Unknown and cannot acknowledge a page change.
        if scene != SceneId::Unknown && self.last_nav_tap.is_some_and(|tap| tap.0 != scene) {
            self.last_nav_tap = None;
        }
        self.results.observe_evolution_scene(scene);
        let game = ctx.game;
        let progress_sp = if scene == SceneId::SkillPurchase {
            game.skill_pt
        } else {
            0
        };
        if game.fresh
            && scene != SceneId::Unknown
            && self
                .progress
                .as_ref()
                .is_none_or(|(run, turn, last, sub, sp)| {
                    run != &game.identity.run_id
                        || *turn != game.turn
                        || *last != scene
                        || *sub != ctx.scene_subpage
                        || *sp != progress_sp
                })
        {
            self.watchdog.record_progress(ctx.now_ms);
            self.progress = Some((
                game.identity.run_id.clone(),
                game.turn,
                scene,
                ctx.scene_subpage,
                progress_sp,
            ));
        }
    }

    pub(super) fn track_training_preview(
        &mut self,
        ctx: &ScenarioContext<'_>,
        scene: SceneId,
        intent: &mut ActionIntent,
    ) {
        if scene != SceneId::Training {
            return;
        }
        if matches!(intent, ActionIntent::Wait { .. }) {
            return;
        }
        let ActionIntent::Tap { x, y, .. } = intent else {
            self.pending_select = None;
            return;
        };
        let pt = (*x, *y);
        let Some(slot) = ctx
            .flow_input
            .turn_options
            .iter()
            .find(|option| option.target == pt && (0..5).contains(&option.train))
        else {
            self.pending_select = None;
            return;
        };
        let game = ctx.game;
        if let Some((ref run_id, turn, sent, at_ms, previous)) = self.pending_select
            && run_id == &game.identity.run_id
            && turn == game.turn
            && previous == pt
            // SS may disappear from the generic actions for a partial roster.
            // Its second tap is a spend, never a retry of an unverified highlight.
            && ctx.now_ms.saturating_sub(at_ms) < 650
            && (ctx.screen.frame_id <= sent || ctx.flow_input.selected_training != Some(slot.train))
        {
            *intent = wait("await preview selection settlement");
            return;
        }
        self.pending_select = Some((
            game.identity.run_id.clone(),
            game.turn,
            ctx.screen.frame_id,
            ctx.now_ms,
            pt,
        ));
    }
}

#[test]
fn training_preview_follows_the_observed_slot_independently_of_the_reason() {
    use crate::runtime_tests::{proposal, screen};
    let game = crate::StateCommitter::new("test", uma_core::StateSource::Vision)
        .commit(proposal("preview"))
        .unwrap();
    let cfg = AppConfig::default();
    let observed = screen(SceneId::Training);
    let mut ctx = ScenarioContext::new(&game, &observed, &cfg, 1000);
    ctx.flow_input.turn_options = &[crate::flow::TurnOption {
        train: 2,
        target: (102, 200),
        visual_score: None,
        consumes: None,
    }];
    let mut router = ScenarioRouter::new(Default::default(), Watchdog::new(5000, 20000, 60000, 0));
    let mut select = tap((102, 200), "preview");
    router.track_training_preview(&ctx, observed.scene, &mut select);
    assert!(matches!(select, ActionIntent::Tap { .. }));
    let mut repeat = tap((102, 200), "renamed preview");
    router.track_training_preview(&ctx, observed.scene, &mut repeat);
    assert!(matches!(repeat, ActionIntent::Wait { .. }));
}


#[test]
fn resume_resets_watchdog_even_after_external_pause() {
    let mut router = ScenarioRouter::new(Default::default(), Watchdog::new(5_000, 20_000, 60_000, 0));
    assert_eq!(router.evaluate_watchdog(120_000, SceneId::Home, false).level, StallLevel::Critical);
    router.resume(120_000);
    assert_eq!(router.evaluate_watchdog(120_500, SceneId::Home, false).level, StallLevel::Healthy);
}

#[test]
fn a_lowered_number_of_careers_lets_the_running_one_end() {
    use crate::runtime_tests::{proposal, screen};
    let game = crate::StateCommitter::new("test", uma_core::StateSource::Vision).commit(proposal("second")).unwrap();
    let cfg = AppConfig::default();
    let mut router = ScenarioRouter::new(BatchPolicy { max_runs: 3 }, Watchdog::new(5_000, 20_000, 60_000, 0));
    let first = SnapshotIdentity { run_id: "first".into(), ..game.identity.clone() };
    assert!(router.mark_vision_run_completed(&first));
    router.set_policy(BatchPolicy { max_runs: 1 });
    let mut ends = |scene| matches!(router.decide(&ScenarioContext::new(&game, &screen(scene), &cfg, 0)).intent,
        ActionIntent::Stop { reason } if reason == "batch complete");
    for scene in [SceneId::RaceResult, SceneId::SystemModal, SceneId::Unknown, SceneId::FactorResult] {
        assert!(!ends(scene), "{scene:?}");
    }
    assert!(ends(SceneId::Home));
    router.resume(0);
    let mut ends = |scene| matches!(router.decide(&ScenarioContext::new(&game, &screen(scene), &cfg, 0)).intent,
        ActionIntent::Stop { reason } if reason == "batch complete");
    assert!(ends(SceneId::PrepTrainee));
}
