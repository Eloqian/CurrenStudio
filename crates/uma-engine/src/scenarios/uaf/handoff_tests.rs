use super::*;
use crate::flow::TurnOption;
use crate::runtime_parity::state::RuntimeController;
use crate::vision_career_uaf::{note_uaf_dispatched, on_consult_reconciled};
use uma_core::{AppConfig, ScenarioKind, SourceEpoch, UafSportColor::*};
use uma_vision::VisionTurnObservation;

const PRE: [UafSportColor; 5] = [Red, Yellow, Red, Blue, Blue];
const POST: [UafSportColor; 5] = [Blue, Yellow, Blue, Blue, Blue];

fn observe(rt: &mut RuntimeController, scene: SceneId, turn: u16, uaf: UafObservation) {
    let controls = ObservedControls {
        hud_turn: Some(VisionTurnObservation {
            turn: Some(turn),
            ..Default::default()
        }),
        uaf,
        ..Default::default()
    };
    rt.vision_tracker.observe_frame(
        "test",
        SourceEpoch(1),
        "run",
        ScenarioKind::Uaf,
        scene,
        &controls);
}

fn runtime() -> RuntimeController {
    let mut rt = RuntimeController::from_config(&AppConfig {
        ..Default::default()
    });
    observe(
        &mut rt,
        SceneId::Training,
        20,
        UafObservation {
            training: Some(UafTrainingObservation {
                consultations_remaining: Some(3),
                training_colors: PRE.map(Some),
                heat_charges: [Some(2); 3],
                color_totals: [Some(51); 3],
                ..Default::default()
            }),
            ..Default::default()
        },
    );
    rt
}

fn select(rt: &mut RuntimeController, train: i32) {
    let option = TurnOption {
        train,
        target: (100, 200),
        visual_score: None,
        consumes: None,
    };
    let intent = ActionIntent::Tap {
        x: 100,
        y: 200,
        reason: "select turn option".into(),
    };
    note_uaf_dispatched(&mut rt.vision_tracker, 20, &intent, &[option]);
}

#[test]
fn paused_race_entry_cancelled_for_manual_training_discards_stale_heat() {
    let mut rt = runtime();
    select(&mut rt, 9);
    assert!(rt.vision_tracker.uaf.history.pending_action.is_none());
    rt.invalidate_selections();
    observe(
        &mut rt,
        SceneId::CultivationLobby,
        20,
        UafObservation::default(),
    );
    observe(&mut rt, SceneId::Training, 20, UafObservation::default());
    observe(
        &mut rt,
        SceneId::CultivationLobby,
        21,
        UafObservation::default(),
    );
    let history = &rt.vision_tracker.uaf.history;
    assert_eq!(history.buff_num, [None; 3]);
    assert_eq!(history.heat_active, [None; 3]);
    assert_eq!(history.color_totals, [None; 3]);
    assert_eq!(history.last_turn_not_train, None);
    assert_eq!(history.non_race_turns, 0);
}

#[test]
fn handoff_preserves_only_an_observed_race_outcome() {
    let mut rt = runtime();
    select(&mut rt, 6);
    assert!(rt.vision_tracker.uaf.history.pending_action.is_some());
    rt.invalidate_selections();
    assert!(rt.vision_tracker.uaf.history.pending_action.is_none());
    select(&mut rt, 9);
    observe(&mut rt, SceneId::RaceResult, 20, UafObservation::default());
    assert!(rt.vision_tracker.uaf.history.pending_action.is_none());
    observe(
        &mut rt,
        SceneId::RaceResult,
        20,
        UafObservation {
            race_rank_visible: true,
            ..Default::default()
        },
    );
    rt.invalidate_selections();
    observe(
        &mut rt,
        SceneId::CultivationLobby,
        21,
        UafObservation::default(),
    );
    let history = &rt.vision_tracker.uaf.history;
    assert_eq!(history.buff_num, [Some(2); 3]);
    assert_eq!(history.last_turn_not_train, Some(true));
    assert_eq!(history.non_race_turns, 0);
}

#[test]
fn handoff_revokes_unsent_consultation_and_requires_a_fresh_board() {
    let mut rt = runtime();
    rt.vision_tracker.bundle.as_mut().unwrap().sweep_complete = true;
    assert!(
        rt.router
            .uaf
            .plan_consultation("run", 20, UafConsultationKind::RedToBlue, 3, PRE, 0)
    );
    rt.invalidate_selections();
    assert!(!rt.router.uaf.has_pending());
    assert_eq!(rt.vision_tracker.uaf.history.training_colors, [None; 5]);
    assert!(!rt.vision_tracker.bundle.as_ref().unwrap().sweep_complete);
}

#[test]
fn an_unsettled_swap_closes_only_an_open_confirmation_that_got_no_answer() {
    let game = crate::StateCommitter::new("test", uma_core::StateSource::Vision)
        .commit(crate::runtime_tests::proposal("run")).unwrap();
    let screen = ScreenSnapshot { frame_id: 1, scene: SceneId::UafConsultation, confidence: 1., stable: true };
    let config = AppConfig::default();
    for (resumed, confirm, cancel, closes) in [
        (true, true, Some((3, 4)), true),
        (false, true, Some((3, 4)), false),
        (true, false, Some((3, 4)), false),
        (true, true, None, false),
    ] {
        let mut ctx = ScenarioContext::new(&game, &screen, &config, 0);
        ctx.awaiting_receipt = true;
        ctx.receipt_resumed = resumed;
        ctx.uaf.consultation = Some(UafConsultationObservation {
            modal_visible: true, is_confirm_submodal: confirm, cancel_button: cancel,
            confirm_button: Some((5, 6)), ..Default::default()
        });
        match VisionUafConsultController::default().decide(&ctx, None) {
            ActionIntent::Tap { x, y, .. } => assert!(closes && (x, y) == (3, 4)),
            other => assert!(!closes && matches!(other, ActionIntent::Wait { .. }), "{other:?}"),
        }
    }
}

#[test]
fn handoff_between_swaps_retains_receipt_and_usage_but_revokes_step_two() {
    for before_receipt in [true, false] {
        let mut rt = runtime();
        assert!(
            rt.router
                .uaf
                .plan_consultation("run", 20, UafConsultationKind::AllToBlue, 3, PRE, 0)
        );
        let key = rt.router.uaf.active.as_ref().unwrap().action_key.clone();
        rt.router.uaf.note_dispatched(&key);
        if before_receipt {
            rt.invalidate_selections();
            assert!(rt.router.uaf.active.as_ref().unwrap().dispatched);
            assert_eq!(rt.router.uaf.pre_swap_colors(), Some(PRE));
            assert!(rt.router.uaf.queued.is_empty());
        }
        let mut controls = ObservedControls::default();
        controls.uaf.training = Some(UafTrainingObservation {
            consultations_remaining: Some(2),
            training_colors: POST.map(Some),
            ..Default::default()
        });
        let (rem, colors) = on_consult_reconciled(
            &mut rt.vision_tracker,
            &mut rt.vision_sweeper,
            &controls,
            &key,
        );
        rt.router.uaf.on_reconciled(&key, rem, colors);
        if !before_receipt {
            assert_eq!(rt.router.uaf.active.as_ref().unwrap().from, Yellow);
            rt.invalidate_selections();
        }
        let ctrl = &mut rt.router.uaf;
        assert!(!ctrl.has_pending());
        assert_eq!(rt.vision_tracker.uaf.history.consulted_steps_this_turn, 1);
        assert!(ctrl.plan_consultation("run", 20, UafConsultationKind::BlueToRed, 2, POST, 1));
        assert_eq!(ctrl.active.as_ref().unwrap().from, Blue);
    }
}

/// Both swaps of one choice are made before its training. Every other state ends the choice.
#[test]
fn a_choice_with_two_swaps_is_kept_until_anything_differs() {
    let kind = UafConsultationKind::AllToBlue;
    let start = || {
        let mut ctrl = VisionUafConsultController::default();
        assert!(ctrl.plan_consultation("run", 20, kind, 3, PRE, 0));
        ctrl.promise(1, kind, 0);
        ctrl
    };
    let all = [Blue; 5].map(Some);
    let mut ctrl = start();
    assert_eq!(ctrl.promised("run", 20, PRE.map(Some), Some(3), 0), None, "nothing has been swapped");
    let first = ctrl.active.as_ref().unwrap().action_key.clone();
    ctrl.on_reconciled(&first, Some(2), Some(POST));
    assert_eq!(ctrl.promised("run", 20, POST.map(Some), Some(2), 1), Some(super::promise::Promised { slot: 1, swaps_left: true }));
    let second = ctrl.active.as_ref().unwrap().action_key.clone();
    ctrl.on_reconciled(&second, Some(1), Some([Blue; 5]));
    let done = Some(super::promise::Promised { slot: 1, swaps_left: false });
    assert_eq!(ctrl.promised("run", 20, all, Some(1), 2), done);
    for (run, turn, board, count) in [
        ("other", 20, all, Some(1)), ("run", 21, all, Some(1)), ("run", 20, POST.map(Some), Some(1)),
        ("run", 20, all, Some(0)), ("run", 20, all, None), ("run", 20, [None; 5], Some(1)),
    ] {
        assert_eq!(ctrl.promised(run, turn, board, count, 2), None);
    }
    ctrl.clear_uncommitted();
    assert_eq!(ctrl.promised("run", 20, all, Some(1), 2), None);
}
