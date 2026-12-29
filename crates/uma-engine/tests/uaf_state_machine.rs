use std::path::Path;
use std::sync::Arc;

use uma_brain::{UafOnnxProvider, UafSolver};
use uma_core::{
    ActionIntent, AppConfig, ConsumableKind, ScenarioKind, SceneId, StateSource,
    UafAction, UafConsultationKind, UafSportColor, UafTurnState,
};
use uma_engine::{
    EngineService, BatchPolicy, ScenarioContext, ScenarioRouter, StateCommitter, StateProposal,
    VisionObservationValidity, Watchdog,
};
use uma_vision::{
    ScreenSnapshot, UAF_SUBPAGE_CONCERT_PROMPT, UAF_SUBPAGE_CONSULT_CONFIRM,
    UAF_SUBPAGE_TOURNAMENT_OPEN, UafConsultationObservation, UafLexicon, UafRoiLayout,
    UafTrainingObservation,
};

fn uaf_game(run_id: &str, turn: u16, scene: SceneId, input_rev: u64) -> uma_engine::CommittedSnapshot {
    let mut c = StateCommitter::new("vm-uaf", StateSource::Vision);
    c.switch_input_lease(uma_core::InputLease::Auto);
    c.commit(StateProposal {
        run_id: run_id.into(),
        source: StateSource::Vision,
        source_epoch: c.current_epoch(),
        scenario: ScenarioKind::Uaf,
        scene,
        turn,
        max_turn: 78,
        input_rev,
        vital: 80,
        mood: 5,
        skill_pt: 250,
        five_status: [900, 700, 800, 600, 750],
        has_illness: false,
        conversion_phase: format!("{scene:?}|obs=3ff"),
        conversion_ready: true,
        validity: Some(VisionObservationValidity::ALL),
    })
    .unwrap()
}

fn stable(scene: SceneId) -> ScreenSnapshot {
    ScreenSnapshot { frame_id: 10, scene, confidence: 1.0, stable: true }
}

#[test]
fn vision_refs_manifest_includes_verified_uncalibrated_uaf_templates() {
    let refs_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../resources/vision_refs");
    let manifest_raw = std::fs::read_to_string(refs_dir.join("manifest.json")).unwrap();
    let v: serde_json::Value = serde_json::from_str(&manifest_raw).unwrap();
    let entries = v["entries"].as_array().unwrap();
    for id in ["uaf_cn_lexicon", "uaf_roi_layout"] {
        let e = entries.iter().find(|x| x["id"] == id).expect("manifest entry present");
        assert_eq!(e["scenario"], "uaf");
        assert_eq!(e["license"], "GPL-3.0-only");
        let rel = e["relative_path"].as_str().unwrap();
        let actual = uma_engine::sha256_file(&refs_dir.join(rel)).unwrap();
        assert_eq!(actual, e["sha256"].as_str().unwrap());
    }
    let lex: UafLexicon = serde_json::from_str(&std::fs::read_to_string(refs_dir.join("uaf_cn_lexicon.json")).unwrap()).unwrap();
    lex.validate().unwrap();
    let lay: UafRoiLayout = serde_json::from_str(&std::fs::read_to_string(refs_dir.join("uaf_roi_layout.json")).unwrap()).unwrap();
    lay.validate().unwrap();
    assert!(!lex.verified_on_live_cn);
    assert!(!lay.verified_on_live_cn);
}

#[test]
fn router_handles_uaf_subpages_and_never_confirms_an_unowned_consultation() {
    let cfg = AppConfig::default();
    let mut router = ScenarioRouter::new(BatchPolicy::default(), Watchdog::new(5000, 20000, 60000, 0));

    // Tournament opening subpage 0xF724 on SystemModal.
    let g24 = uaf_game("run-a", 24, SceneId::SystemModal, 1);
    let s_mod = stable(SceneId::SystemModal);
    let mut ctx = ScenarioContext::new(&g24, &s_mod, &cfg, 100);
    ctx.scene_subpage = Some(UAF_SUBPAGE_TOURNAMENT_OPEN);
    ctx.uaf.tournament_open = Some((360, 1000));
    assert_eq!(router.decide(&ctx).intent, ActionIntent::Tap { x: 360, y: 1000, reason: "open uaf tournament".into() });

    // Concert prompt subpage 0xF727 skips cleanly.
    let mut ctx2 = ScenarioContext::new(&g24, &s_mod, &cfg, 500);
    ctx2.scene_subpage = Some(UAF_SUBPAGE_CONCERT_PROMPT);
    ctx2.uaf.concert_skip = Some((200, 1100));
    assert_eq!(router.decide(&ctx2).intent, ActionIntent::Tap { x: 200, y: 1100, reason: "skip uaf concert prompt".into() });

    // A dialog nobody planned is waited for until its cancel button is read.
    let g_cm = uaf_game("run-a", 24, SceneId::UafConsultation, 1);
    let s_cm = stable(SceneId::UafConsultation);
    let mut ctx3 = ScenarioContext::new(&g_cm, &s_cm, &cfg, 900);
    ctx3.scene_subpage = Some(UAF_SUBPAGE_CONSULT_CONFIRM);
    ctx3.uaf.consultation = Some(UafConsultationObservation {
        modal_visible: true,
        is_confirm_submodal: true,
        remaining: Some(3),
        confirm_button: Some((500, 900)),
        ..Default::default()
    });
    assert!(matches!(router.decide(&ctx3).intent, ActionIntent::Wait { .. }));
}

#[test]
fn router_executes_owned_consultation_plan_with_two_step_confirm_modal() {
    use UafSportColor::{Blue, Red, Yellow};
    let cfg = AppConfig::default();
    let mut router = ScenarioRouter::new(BatchPolicy::default(), Watchdog::new(5000, 20000, 60000, 0));
    let g_tr = uaf_game("run-b", 15, SceneId::Training, 1);
    let s_tr = stable(SceneId::Training);
    let uaf_state = UafTurnState {
        consultations_remaining: Some(2),
        training_colors: [Some(Blue), Some(Red), Some(Red), Some(Yellow), Some(Blue)],
        ..Default::default()
    };
    let decision = uma_brain::UafDecision {
        forecast: None,
        source: uma_brain::UafDecisionSource::OnnxModel { provider: "fixture".into(), track: "breeder".into(), contract_version: "uaf_dual_v1".into(), schema_version: "uaf_nn_v2.1".into() },
        action: UafAction::Train { consultation: UafConsultationKind::RedToBlue, slot: 0 },
        value_mean: 100.0,
        value_stdev: 0.0,
        value: 100.0,
        top_candidates: vec![],
        elapsed_ms: 0.0,
    };
    let mut ctx = ScenarioContext::new(&g_tr, &s_tr, &cfg, 100);
    ctx.uaf_decision = Some(&decision);
    ctx.uaf_state = Some(&uaf_state);
    ctx.uaf.training = Some(UafTrainingObservation {
        consultation_button: Some((600, 200)),
        ..Default::default()
    });
    assert!(matches!(
        router.decide(&ctx).intent,
        ActionIntent::Tap { x: 600, y: 200, ref reason } if reason == "open uaf consultation modal"
    ));

    // Inside idle consultation modal with 2-step confirm sub-modal configured: execute is reversible Tap.
    let s_cm = stable(SceneId::UafConsultation);
    let mut ctx_idle = ScenarioContext::new(&g_tr, &s_cm, &cfg, 500);
    ctx_idle.uaf.consultation = Some(UafConsultationObservation {
        modal_visible: true,
        is_confirm_submodal: false,
        remaining: Some(2),
        current_board: uaf_state.training_colors,
        after_board: [Blue, Blue, Blue, Yellow, Blue].map(Some),
        projected_remaining: Some(1),
        execute_button: Some((450, 850)),
        cancel_button: Some((200, 850)),
        ..Default::default()
    });
    assert!(matches!(
        router.decide(&ctx_idle).intent,
        ActionIntent::Tap { x: 450, y: 850, ref reason } if reason == "open uaf consultation confirm"
    ));

    // Confirm sub-modal emits ConsumableTap with deterministic action_key.
    let mut ctx_conf = ScenarioContext::new(&g_tr, &s_cm, &cfg, 900);
    ctx_conf.scene_subpage = Some(UAF_SUBPAGE_CONSULT_CONFIRM);
    ctx_conf.uaf.consultation = Some(UafConsultationObservation {
        modal_visible: true,
        is_confirm_submodal: true,
        remaining: Some(2),
        current_board: uaf_state.training_colors,
        after_board: [Blue, Blue, Blue, Yellow, Blue].map(Some),
        projected_remaining: Some(1),
        confirm_button: Some((500, 900)),
        cancel_button: Some((200, 900)),
        ..Default::default()
    });
    assert!(matches!(
        router.decide(&ctx_conf).intent,
        ActionIntent::ConsumableTap {
            consumable: ConsumableKind::UseScenarioItem,
            ref action_key,
            ..
        } if action_key == "uaf-consult-run-b-t15-rem2-red-to-blue-pre-brryb"
    ));
}

#[test]
fn engine_service_accepts_a_solver_without_a_model_and_exposes_default_state() {
    let svc = EngineService::new(AppConfig::default());
    let solver = Arc::new(UafSolver::load(
        Path::new("does_not_exist_uaf.onnx"),
        None,
        UafOnnxProvider::Cpu,
    ));
    assert!(!solver.has_model());
    svc.attach_uaf_solver(Some(solver));
    let snap = svc.snapshot();
    assert_eq!(snap.latest_ai_advice, None);
    assert!(snap.uaf.is_none());
}
