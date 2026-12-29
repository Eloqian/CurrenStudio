use super::harness::*;
use uma_core::{SceneId::*, *};
use uma_engine::flow::TurnOption;

pub fn option(s: &Sim, train: i32, slot: usize, score: i32) -> TurnOption {
    TurnOption {
        train,
        target: s.p(slot),
        visual_score: Some(score),
        consumes: None,
    }
}



/// Exercise ordinary training turns between scenario-specific encounters.
pub fn train_until(s: &mut Sim, cfg: &AppConfig, last: u16, next: SceneId) {
    let first = s.view().game.turn;
    assert!(first <= last);
    let model = uma_brain::UafDecision {
        forecast: None,
        source: uma_brain::UafDecisionSource::OnnxModel { provider: "fixture".into(), track: "breeder".into(), contract_version: "uaf_dual_v1".into(), schema_version: "uaf_nn_v2.1".into() },
        action: UafAction::Train { slot: 0, consultation: UafConsultationKind::None },
        value_mean: 0., value_stdev: 0., value: 0., top_candidates: vec![], elapsed_ms: 0.,
    };
    for turn in first..=last {
        assert_eq!((s.scene(), s.n("turn")), (Training, i32::from(turn)));
        let a = route!(s, cfg, |c| {
            let options = [option(s, 0, 0, 90), option(s, 9, 3, 0)];
            c.flow_input.turn_options = &options;
            c.flow_input.selected_training = Some(0);
            c.uaf_decision = Some(&model);
        });
        let dest = if turn == last { next } else { Training };
        let advance = i32::from(turn < s.view().game.max_turn);
        s.spend(
            a,
            ConsumableKind::CommitTraining,
            0,
            dest,
            &[("turn", advance), ("pt", 1), ("speed_gains", 1)],
        );
    }
}

pub fn settle_home(s: &mut Sim, cfg: &AppConfig, a: ActionIntent, slot: usize) {
    assert!(matches!(&a, ActionIntent::Tap { reason, .. } if reason == "return home after career"));
    s.tap(a, slot, Home, &[]);
    let home = s.view();
    assert!(s.router.mark_vision_run_completed(&home.game.identity));
    let a = s.decide(&home.context(cfg));
    s.quiet(a, true, "batch complete");
}
