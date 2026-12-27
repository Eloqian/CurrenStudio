use super::*;
use crate::StateCommitter;
use uma_brain::TrainingRestriction;
use crate::runtime_tests::{proposal, screen};
use uma_brain::RuleTraining;
use uma_core::{AppConfig, ScenarioKind, StateSource};
use uma_vision::VisionTurnObservation;

fn game(scenario: ScenarioKind) -> CommittedSnapshot {
    let mut p = proposal("run");
    p.scenario = scenario;
    p.max_turn = scenario.max_turn();
    StateCommitter::new("test", StateSource::Vision)
        .commit(p)
        .unwrap()
}

#[test]
fn persisted_vision_and_partial_hud_fill_individual_fields_and_tiles() {
    let game = game(ScenarioKind::Uaf);
    let screen = screen(SceneId::CultivationLobby);
    let mut persisted = RuleTurnInput {
        fresh: true,
        turn: Some(game.turn),
        vitality: Some(0),
        illness: Some(false),
        stats: [Some(320), None, Some(60), None, None],
        mood: Some(2),
        mandatory_race: Some(true),
        restriction: Some(TrainingRestriction::Only(3)),
        ..Default::default()
    };
    let tile = |gain, risk| RuleTraining {
        gains: [gain; 5],
        failure_rate: risk,
        skill_points: 4,
        low_bonds: 0,
        rainbows: 1,
        hints: 2,
    };
    persisted.trainings[0] = Some(tile(8, Some(11)));
    persisted.trainings[1] = Some(tile(17, None));
    persisted.trainings[3] = Some(tile(5, None));
    let mut controls = ObservedControls {
        illness: Some(true),
        hud_turn: Some(VisionTurnObservation {
            five_status: [Some(300), Some(44), None, None, None],
            vital_pct: Some(51.0),
            mood: Some(4),
            training_failure_pct: [None, None, None, Some(9), None],
            ..Default::default()
        }),
        ..Default::default()
    };
    controls.trainings[0] = Some(tile(1, None));
    controls.trainings[1] = Some(tile(1, Some(7)));
    controls.trainings[2] = Some(tile(4, Some(0)));
    let turn = live_rule_turn(&game, &screen, &controls, Some(&persisted), Default::default());
    assert!(turn.fresh);
    assert_eq!(turn.stats, [Some(320), Some(44), Some(60), None, None]);
    assert_eq!(
        (turn.vitality, turn.mood, turn.illness),
        (Some(0), Some(2), Some(false))
    );
    // Training screen ignores preview vital_pct and keeps cached turn vitality.
    assert_eq!(
        live_rule_turn(&game, &self::screen(SceneId::Training), &controls, Some(&persisted), Default::default()).vitality,
        Some(0)
    );
    assert_eq!(turn.mandatory_race, Some(true));
    assert_eq!(turn.restriction, Some(TrainingRestriction::Only(3)));
    assert_eq!(
        turn.trainings
            .map(|t| t.map(|t| (t.gains[0], t.failure_rate))),
        [
            Some((1, Some(11))),
            Some((1, Some(7))),
            Some((4, Some(0))),
            Some((5, Some(9))),
            None
        ]
    );
}


#[test]
fn vision_sweep_populates_rule_turn_and_unstable_frame_preserves_pending_slot() {
    use crate::EngineService;
    use uma_core::{ActionIntent, Frame, InputLease, PixelFormat, ViewportMapper};
    use uma_vision::{ObservedTileDetail, VisionTurnObservation};

    let mut p = proposal("uaf-run");
    p.scenario = ScenarioKind::Uaf;
    p.scene = SceneId::CultivationLobby;
    p.turn = 13;
    p.max_turn = 78;
    p.vital = 74;
    p.mood = 5;
    p.skill_pt = 251;
    p.five_status = [307, 116, 361, 179, 190];
    p.has_illness = true;
    let mut comm = StateCommitter::new("test", StateSource::Vision);
    comm.switch_input_lease(InputLease::Auto);
    let g = comm.commit(p).unwrap();

    let cfg = AppConfig {
        ..Default::default()
    };
    let svc = EngineService::new(cfg.clone());
    let mut rt = crate::runtime_parity::state::RuntimeController::from_config(&cfg);
    rt.card_db = Some(crate::runtime_tests::data_with_effectless_card().cards);
    let obs = ObservedControls {
        hud_turn: Some(VisionTurnObservation {
            turn: Some(13),
            vital_pct: Some(74.0),
            mood: Some(5),
            skill_pt: Some(251),
            five_status: [Some(307), Some(116), Some(361), Some(179), Some(190)],
            ..Default::default()
        }),
        illness: Some(true),
        training_entry: Some((270, 760)),
        ..Default::default()
    };
    rt.vision_tracker.observe_frame(
        "test",
        g.identity.source_epoch,
        "uaf-run",
        ScenarioKind::Uaf,
        SceneId::CultivationLobby,
        &obs);
    let frame = Frame {
        frame_id: 1,
        width: 540,
        height: 960,
        format: PixelFormat::Rgba8,
        captured_at_ms: 1000,
        bytes: std::sync::Arc::from(vec![0u8; 540 * 960 * 4]),
    };
    let mapper = ViewportMapper::from_size(540, 960).unwrap();
    let lobby = screen(SceneId::CultivationLobby);
    let mut ctx = ScenarioContext::new(&g, &lobby, &cfg, 1000);
    let (tap, _) = drive_vision_turn(
        None,
        &svc.runtime_views,
        &mut rt,
        &mut ctx,
        &obs,
        &frame,
        &mapper,
        1000,
    )
    .expect("vision turn should tap into training");
    assert!(matches!(tap, ActionIntent::Tap { reason, .. } if reason == "enter training for vision sweep"));

    for slot in 0..5 {
        let mut detail = ObservedTileDetail { slot, fail_rate: Some(0), skill_pt_gain: Some(4), ..Default::default() };
        detail.stat_gains[slot] = Some(10 + slot as u16);
        for (i, g_opt) in detail.stat_gains.iter_mut().enumerate() {
            if i != slot { *g_opt = Some(0); }
        }
        rt.vision_tracker.record_swept_tile(slot, detail, None, Default::default());
    }
    rt.vision_tracker.deck_slots[0] = Some(uma_vision::ObservedDeckSlot {
        slot: 0,
        card_id: Some(crate::runtime_tests::EFFECTLESS_CARD),
        limit_break: Some(3),
        live_vector: None,
    });
    rt.vision_tracker.bundle.as_mut().unwrap().conditions =
        Some(crate::vision_uaf_conditions::UafConditions { failure_bias: 0, charming: false, positive: false });
    // The first training stayed unread and was left out.
    let b = rt.vision_tracker.bundle.as_mut().unwrap();
    (b.tiles[0], b.unread_mask, b.swept_mask, b.target_mask) = (None, 1, 0b1_1110, 0b1_1110);
    b.restriction = Some(TrainingRestriction::Unrestricted);
    let tr_scr = screen(SceneId::Training);
    let mut done_ctx = ScenarioContext::new(&g, &tr_scr, &cfg, 2000);
    let (next, _) = drive_vision_turn(
            None,
            &svc.runtime_views,
            &mut rt,
            &mut done_ctx,
            &ObservedControls::default(),
            &frame,
            &mapper,
            2000,
        )
        .expect("incomplete tiles require a measured reread");
    assert!(matches!(next, ActionIntent::Wait { reason, .. } if reason == "read what is missing once more"));
    let b = rt.vision_tracker.bundle.as_ref().unwrap();
    assert_eq!((b.unread_mask, b.target_mask, b.swept_mask & 1), (0, 0b1_1111, 0));
    assert!(b.lobby_vital_pct.is_none(), "the way leads through the lobby");

    let snapshot = serde_json::to_value(svc.snapshot()).unwrap();
    let status = &snapshot["vision_parity"];
    assert_eq!(status["solver_tier"], "uaf_stopped");
    assert_eq!(status["degradation_reason"], "uaf_input_incomplete");
    assert!(status["missing_fields"].as_array().unwrap().iter().any(|m| m == "support_card_missing"));
    assert!(snapshot["latest_ai_advice"].is_null());
    assert_eq!(
        status["missing_cards"],
        serde_json::json!([{"card_id": crate::runtime_tests::EFFECTLESS_CARD, "limit_break": 3}])
    );

    // Unstable transition frames must not enter vision_sweeper or wipe pending_target_slot().
    rt.vision_tracker.invalidate_current_turn_sweep();
    rt.vision_sweeper.note_dispatched(1, 1000, &g, &ActionIntent::Tap { x: 1, y: 2, reason: "preview training slot 4".into() });
    assert_eq!(rt.vision_sweeper.pending_target_slot(), Some(4));
    let mut unstable = screen(SceneId::CultivationLobby);
    unstable.stable = false;
    let mut u_ctx = ScenarioContext::new(&g, &unstable, &cfg, 1050);
    assert!(drive_vision_turn(None, &svc.runtime_views, &mut rt, &mut u_ctx, &ObservedControls::default(), &frame, &mapper, 1050).is_none());
    assert_eq!(rt.vision_sweeper.pending_target_slot(), Some(4));
}

#[test]
fn bind_turn_propagates_skill_evolution_plan_or_skip() {
    use uma_brain::GameCatalog;
    use uma_core::{ActionIntent, ConsumableKind, ScenarioKind, StateSource};
    use uma_vision::{ObservedEvolutionOption, ObservedSkillEvolution};
    let mut cfg = AppConfig::default();
    let mut p = proposal("r-evo");
    p.source = StateSource::Vision;
    p.scenario = ScenarioKind::Uaf;
    p.scene = SceneId::SkillEvolution;
    p.turn = 78;
    p.max_turn = 78;
    let game = crate::StateCommitter::new("vm2", StateSource::Vision).commit(p).unwrap();
    let state = VisionCareerTracker::default();
    let mut router = crate::ScenarioRouter::new(Default::default(), crate::Watchdog::new(5_000, 20_000, 60_000, 0));
    let evo_scr = screen(SceneId::SkillEvolution);

    let evo_ctrl = ObservedControls {
        skill_evolution: Some(ObservedSkillEvolution {
            is_confirm_modal: false,
            options: vec![
                ObservedEvolutionOption { label: "进化技能A".into(), checked: false, target: (100, 400) },
                ObservedEvolutionOption { label: "进化技能B".into(), checked: false, target: (100, 540) },
            ],
            confirm_tap: Some((520, 1180)),
            skip_tap: Some((180, 1180)),
            ..Default::default()
        }),
        ..Default::default()
    };
    // Without a catalog (or with unmatched OCR labels), fail closed and never synthesize fake IDs.
    let mut no_cat_ctx = ScenarioContext::new(&game, &evo_scr, &cfg, 150);
    bind_turn(&mut no_cat_ctx, &state, &evo_ctrl, Default::default(), None);
    assert!(no_cat_ctx.skill_list.evolution.is_empty());
    assert!(no_cat_ctx.skill_list.evolution_select_tap.is_none());

    let catalog = GameCatalog::from_parts(
        vec![],
        vec![
            uma_brain::CatalogSkill { id: 200011, name: "进化技能A".into(), group_id: 20001, rarity: 4, rate: 1, grade: 500, cost: 0, display_order: 1, category: 0 },
            uma_brain::CatalogSkill { id: 200021, name: "进化技能B".into(), group_id: 20002, rarity: 4, rate: 1, grade: 500, cost: 0, display_order: 2, category: 0 },
        ]);
    cfg.skill_prefs.skill_priorities.insert(200021, 10);
    let mut evo_ctx = ScenarioContext::new(&game, &evo_scr, &cfg, 200);
    bind_turn(&mut evo_ctx, &state, &evo_ctrl, Default::default(), Some(&catalog));
    assert!(matches!(router.decide(&evo_ctx).intent, ActionIntent::Tap { x: 100, y: 540, reason } if reason == "select planned evolution"));

    cfg.skill_prefs.skip_skill_evolution = true;
    let mut skip_ctx = ScenarioContext::new(&game, &evo_scr, &cfg, 300);
    bind_turn(&mut skip_ctx, &state, &evo_ctrl, Default::default(), Some(&catalog));
    assert!(matches!(router.decide(&skip_ctx).intent, ActionIntent::Tap { x: 180, y: 1180, reason } if reason == "skip skill evolution"));

    // Confirm modal requires a matched real catalog skill ID; empty/unmatched fails closed.
    cfg.skill_prefs.skip_skill_evolution = false;
    let empty_modal = ObservedControls {
        skill_evolution: Some(ObservedSkillEvolution { is_confirm_modal: true, options: vec![], confirm_tap: Some((520, 820)), skip_tap: Some((180, 820)), ..Default::default() }),
        ..Default::default()
    };
    let mut empty_modal_ctx = ScenarioContext::new(&game, &evo_scr, &cfg, 350);
    bind_turn(&mut empty_modal_ctx, &state, &empty_modal, Default::default(), Some(&catalog));
    assert!(empty_modal_ctx.skill_list.evolution_confirm.is_none());

    let modal_ctrl = ObservedControls {
        skill_evolution: Some(ObservedSkillEvolution {
            is_confirm_modal: true,
            options: vec![ObservedEvolutionOption { label: "进化技能B".into(), checked: true, target: (100, 540) }],
            confirm_tap: Some((520, 820)),
            skip_tap: Some((180, 820)),
            ..Default::default()
        }),
        ..Default::default()
    };
    let mut modal_ctx = ScenarioContext::new(&game, &evo_scr, &cfg, 400);
    bind_turn(&mut modal_ctx, &state, &modal_ctrl, Default::default(), Some(&catalog));
    // A checked row visible behind the modal cannot establish ownership. The choice is made again.
    assert!(matches!(router.decide(&modal_ctx).intent, ActionIntent::Tap { x: 180, y: 820, reason } if reason == "go back to the evolution choice"));

    // Confirm modal with empty options resolves real catalog ID from modal_skill_labels (never fake IDs).
    let label_modal = ObservedControls {
        skill_evolution: Some(ObservedSkillEvolution {
            is_confirm_modal: true,
            modal_skill_labels: vec!["进化技能B".into()],
            confirm_tap: Some((520, 820)),
            skip_tap: Some((180, 820)),
            ..Default::default()
        }),
        ..Default::default()
    };
    let mut label_ctx = ScenarioContext::new(&game, &evo_scr, &cfg, 450);
    bind_turn(&mut label_ctx, &state, &label_modal, Default::default(), Some(&catalog));
    assert!(matches!(router.propose(&label_ctx).intent, ActionIntent::Tap { x: 180, y: 820, reason } if reason == "go back to the evolution choice"));
    let mut list = ScenarioContext::new(&game, &evo_scr, &cfg, 450);
    let mut single = evo_ctrl.clone();
    let option = single.skill_evolution.as_mut().unwrap();
    option.options.remove(0);
    option.scrollbar = uma_vision::skill_scan::ScrollbarState::NoBar;
    bind_turn(&mut list, &state, &single, Default::default(), Some(&catalog));
    let selection = router.propose(&list);
    router.note_evolution_dispatched(&selection.identity, &selection.intent);
    assert!(matches!(router.decide(&label_ctx).intent, ActionIntent::ConsumableTap { consumable: ConsumableKind::PurchaseSkill, action_key, .. } if action_key == "evolve-200021"));
    // Until the receipt is there, the dialog is neither confirmed again nor cancelled.
    label_ctx.awaiting_receipt = true;
    bind_turn(&mut label_ctx, &state, &label_modal, Default::default(), Some(&catalog));
    assert!(matches!(router.propose(&label_ctx).intent, ActionIntent::Wait { .. }));
}

#[test]
fn critical_sweep_watchdog_stops_both_wait_and_navigation() {
    use uma_core::{ActionIntent, Frame, PixelFormat};
    let cfg = AppConfig::default();
    let mut rt = crate::runtime_parity::state::RuntimeController::from_config(&cfg);
    rt.router = crate::ScenarioRouter::new(Default::default(), crate::Watchdog::new(1, 2, 3, 0));
    let game = game(ScenarioKind::Uaf);
    let screen = screen(SceneId::Training);
    let ctx = ScenarioContext::new(&game, &screen, &cfg, 10);
    let frame = Frame { frame_id: 1, width: 24, height: 24, captured_at_ms: 0,
        format: PixelFormat::Rgba8, bytes: vec![0; 24 * 24 * 4].into() };
    for action in [crate::scenarios::wait("await training preview"), crate::scenarios::tap((2,3), "preview training slot 0")] {
        let (intent, stall) = guard_navigation(&mut rt, &ctx, &frame, 10, action);
        assert_eq!(stall.level, crate::StallLevel::Critical);
        assert_eq!(intent, ActionIntent::Stop { reason: stall.reason });
    }
}

#[test]
fn a_full_hall_stops_at_once_under_its_own_name() {
    let svc = crate::EngineService::new(AppConfig::default());
    let game = game(ScenarioKind::Uaf);
    let page = screen(SceneId::VeteranRoster);
    let cfg = AppConfig::default();
    let (frame, mapper) = (
        uma_core::Frame { frame_id: 1, width: 720, height: 1280, format: uma_core::PixelFormat::Rgba8, captured_at_ms: 0, bytes: vec![0; 720 * 1280 * 4].into() },
        uma_core::ViewportMapper::from_size(720, 1280).unwrap(),
    );
    let mut rt = svc.runtime.lock().unwrap();
    let mut see = |seen| {
        let controls = ObservedControls { veteran_screen: Some(seen), ..Default::default() };
        let mut ctx = ScenarioContext::new(&game, &page, &cfg, 0);
        drive_vision_turn(None, &svc.runtime_views, &mut rt, &mut ctx, &controls, &frame, &mapper, 0)
    };
    let full = see(uma_vision::ObservedVeteranScreen::FullModal { transfer_button: None, close_button: None });
    assert!(matches!(full, Some((uma_core::ActionIntent::Stop { reason }, _)) if reason == "veteran_roster_full"));
    // The list itself is a page like any other.
    assert!(see(uma_vision::ObservedVeteranScreen::RosterHub { transfer_entry: None, back_button: None }).is_none());
    assert!(!crate::capture_loop::stop_needs_proof("veteran_roster_full"));
}
