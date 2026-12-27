use super::*;
use crate::scenarios::uaf::{VisionUafConsultController, match_consult_receipt};
use crate::vision_sweep::VisionTrainingSweeper;
use crate::{
    ObservedControls, ScenarioContext, StateCommitter, StateProposal, VisionObservationValidity,
};
use uma_core::{
    ActionIntent, SceneId, SourceEpoch, StateSource, UafConsultationKind, UafSportColor::*,
};
use uma_vision::{
    ObservedDeckSlot, ObservedTileDetail, ScreenSnapshot, UafConsultationObservation,
    VisionTurnObservation,
};

#[path = "vision_uaf_race_tests.rs"]
mod race_tests;
#[path = "vision_uaf_refused_tests.rs"] mod refused_tests;
#[path = "vision_uaf_calendar_tests.rs"] mod calendar_tests;

fn tracker() -> VisionCareerTracker {
    let mut tracker = VisionCareerTracker::default();
    let controls = ObservedControls {
        hud_turn: Some(VisionTurnObservation {
            turn: Some(1),
            vital_pct: Some(30.0),
            mood: Some(4),
            skill_pt: Some(100),
            five_status: [Some(120); 5],
            ..Default::default()
        }),
        ..Default::default()
    };
    tracker.observe_frame(
        "local", SourceEpoch(1), "run", ScenarioKind::Uaf, SceneId::CultivationLobby, &controls,
    );
    tracker.bundle.as_mut().unwrap().sweep_complete = true;
    tracker.uma_id = Some(100101);
    tracker.deck_slots = std::array::from_fn(|slot| Some(ObservedDeckSlot {
        slot, card_id: Some(30001 + slot as u32), limit_break: Some(1), live_vector: None,
    }));
    tracker.uaf.history.init_turn1();
    tracker.uaf.history.training_colors = [Some(Blue); 5];
    tracker
}

fn catalog() -> GameCatalog {
    let mut cat = uma_brain::game_data::GameData::decode(&crate::runtime_tests::game_data_files()).unwrap().catalog;
    cat.set_races_for_test(vec![
        uma_brain::CatalogRaceCourse {
            id: 1,
            turns: vec![10, 15, 26, 32, 72],
            grade: "G1".into(),
            surface: "turf".into(),
            distance: 2000,
            ..Default::default()
        },
        uma_brain::CatalogRaceCourse {
            id: 2,
            turns: vec![32],
            grade: "G2".into(),
            surface: "dirt".into(),
            distance: 1600,
            ..Default::default()
        },
    ]);
    cat
}

fn table_rows(change: impl FnOnce(&mut Vec<serde_json::Value>)) -> Result<uma_brain::game_data::GameData, String> {
    let mut files = crate::runtime_tests::game_data_files();
    let mut cards:serde_json::Value = serde_json::from_slice(&files["cards.json"]).unwrap();
    change(cards["entries"].as_array_mut().unwrap());
    files.insert("cards.json".into(),serde_json::to_vec(&cards).unwrap());
    uma_brain::game_data::GameData::decode(&files)
}

const DECK:[u32;6]=[30187,30173,30175,30141,30161,30160];

fn with_verified_deck() -> VisionCareerTracker {
    let mut tr=tracker();
    for (slot,id) in tr.deck_slots.iter_mut().zip(DECK) { slot.as_mut().unwrap().card_id=Some(id); }
    tr
}

#[test]
fn omitted_hint_list_blocks_the_package_but_explicit_empty_is_valid() {
    let absent=table_rows(|rows| { rows.iter_mut().find(|r|r["id"]==DECK[0]).unwrap()["effects"].as_object_mut().unwrap().remove("hint_skills"); });
    assert!(absent.err().unwrap().contains("hint_skills"));
    let data=table_rows(|rows|rows.iter_mut().find(|r|r["id"]==DECK[0]).unwrap()["effects"]["hint_skills"]=serde_json::json!([])).unwrap();
    let prefs=uma_core::SkillPrefConfig {must_buy_skill_ids:vec![200332], ..Default::default()};
    assert_eq!(data.cards.uaf_hint_target(DECK[0] as i32,&prefs,Some(&data.catalog)),Some(0.));
}

#[test]
fn a_partner_bonus_the_game_never_shows_does_not_hold_up_the_turn() {
    let db = crate::runtime_tests::packaged_cards();
    let mut tr = tracker();
    tr.bundle.as_mut().unwrap().max_vital = Some(100);
    (tr.uaf.history.tile_level_gains[2], tr.uaf.history.level_drift_dirty) = (Some(1), true);
    let partner = uma_vision::ObservedPartner { occupied: true, deck_slot: Some(0), bond_pct: Some(50), ..Default::default() };
    tr.bundle.as_mut().unwrap().tiles[2] = Some(ObservedTileDetail { slot: 2, stat_gains: [Some(1); 5], fail_rate: Some(0),
        skill_pt_gain: Some(1), vital_delta_pct: Some(-10.), partners: vec![partner], ..Default::default() });
    // The first follows the turn, the second the levels that the overview shows.
    for (id, known) in [(30086, true), (30107, false)] {
        tr.deck_slots[0].as_mut().unwrap().card_id = Some(id);
        let (input, needs) = tr.assemble_uaf_input(&Default::default(), None, Some(db), Default::default()).unwrap();
        assert_eq!(input.tiles[2].unwrap().is_complete(), known, "{id}");
        assert_eq!(needs.raw.iter().any(|raw| raw == "tile_3"), !known, "{id}");
        let item = crate::follow::FollowMissing::new("training_partner_multiplier", Some(2), false);
        assert_eq!(needs.items.contains(&item), !known, "{id}");
    }
}

#[test]
fn readiness_requires_six_filled_limit_breaks_and_projects_hint_target() {
    let data = crate::runtime_tests::data_with_effectless_card();
    let mut tr=with_verified_deck();
    let b = tr.bundle.as_mut().unwrap();
    b.restriction = Some(uma_brain::TrainingRestriction::Unrestricted);
    b.max_vital = Some(100);
    b.lobby_vital = Some(30);
    b.caps = [Some(1500); 5];
    b.conditions = Some(crate::vision_uaf_conditions::UafConditions {
        failure_bias: 0, charming: false, positive: false,
    });
    tr.zhong_ma_blue = Some([0, 9, 9, 0, 0]);
    tr.card_bonds = [Some(80); 8];
    tr.uaf.history.tile_level_gains = [Some(3); 5];
    for slot in 0..5 {
        tr.record_swept_tile(slot, ObservedTileDetail {
            slot, stat_gains: [Some(1); 5], fail_rate: Some(0), skill_pt_gain: Some(0), vital_delta_pct: Some(-12.), ..Default::default()
        }, None, Default::default());
    }
    let mut prefs=uma_core::SkillPrefConfig::default();
    prefs.skill_priorities.insert(200332,2);
    let assemble=|tracker:&VisionCareerTracker|tracker.build_uaf_output_with_static(&RaceScheduleConfig::default(),
        Some(&data.catalog),Some(&data.cards),UafProfile {trainee_id:None,goal:Some(&prefs)}).unwrap();
    let (input,ready,missing)=assemble(&tr);
    assert!(ready,"{missing:?}");
    let card=&input.cards[0];
    assert_eq!(input.saihou,14.0);
    assert_eq!(card.desired_hint_weight,0.75);
    assert_eq!(&card.card_params[64..70], &[0.5;6]);
    assert_eq!(card.card_params[3],1.);
    assert_eq!(card.card_params[7],26.0*0.04);
    assert_eq!(card.card_params[13],0.5);
    assert_eq!(card.card_params[22],0.75);
    assert_eq!(card.card_params[49],1.0);
    for unreadable in [None, Some(5)] {
        tr.deck_slots[5].as_mut().unwrap().limit_break = unreadable;
        let (input, ready, missing) = assemble(&tr);
        assert!(!ready);
        assert!(missing.iter().any(|field| field == "uaf_card_params"));
        assert!(input.missing_cards.is_empty());
    }
    tr.deck_slots[5].as_mut().unwrap().limit_break = Some(1);
    tr.deck_slots[1].as_mut().unwrap().card_id = Some(crate::runtime_tests::EFFECTLESS_CARD);
    let (input, ready, missing) = assemble(&tr);
    assert!(!ready);
    assert!(missing.iter().any(|field| field == "support_card_missing"));
    assert_eq!(input.missing_cards, [uma_brain::uaf_input::MissingCard { card_id: crate::runtime_tests::EFFECTLESS_CARD, limit_break: 1 }]);
}

#[test]
fn missing_database_and_unknown_deck_member_do_not_accuse_cards_with_verified_effects() {
    let data = crate::runtime_tests::data_with_effectless_card();
    let mut tracker = with_verified_deck();
    let assemble = |t: &VisionCareerTracker, db: Option<&CardDatabase>| {
        t.assemble_uaf_input(&RaceScheduleConfig::default(), Some(&data.catalog), db, UafProfile::default())
            .unwrap()
    };
    let (input, needs) = assemble(&tracker, None);
    assert!(input.missing_cards.is_empty());
    assert!(needs.items.contains(&crate::follow::FollowMissing::new("game_data_missing", None, true)));
    assert!(!needs.items.iter().any(|m| m.code == "support_card_effects"));

    // DECK[0] scales its unique bonus by card type counts. The identity of its
    // last teammate is missing, while the first card still has its full table.
    tracker.deck_slots[5].as_mut().unwrap().card_id = None;
    let (input, needs) = assemble(&tracker, Some(&data.cards));
    assert!(data.cards.has_effects(DECK[0] as i32));
    assert_eq!(input.cards[0].card_params, [0.; 77]);
    assert!(input.missing_cards.is_empty());
    assert!(needs.items.contains(&crate::follow::FollowMissing::new("support_card_id", Some(5), true)));
    assert!(!needs.items.iter().any(|m| matches!(m.code.as_str(), "support_card_effects" | "game_data_missing")));

    tracker.deck_slots[5].as_mut().unwrap().card_id = Some(crate::runtime_tests::EFFECTLESS_CARD);
    let (input, needs) = assemble(&tracker, Some(&data.cards));
    let slots: Vec<_> = needs.items.iter().filter(|m| m.code == "support_card_effects")
        .map(|m| m.slot).collect();
    assert_eq!(slots, [Some(5)]);
    assert_eq!(input.missing_cards, [uma_brain::uaf_input::MissingCard {
        card_id: crate::runtime_tests::EFFECTLESS_CARD, limit_break: 1,
    }]);
}

#[test]
fn career_calendar_separates_mandatory_requested_available_and_unknown_history() {
    let mut tr = tracker();
    let cat = catalog();
    let races = RaceScheduleConfig {
        target_races_by_turn: [(32, 2)].into(),
        ..Default::default()
    };
    tr.bundle.as_mut().unwrap().turn = 17;
    let assemble = |tr: &VisionCareerTracker| {
        tr.build_uaf_output_with_static(&races, Some(&cat), None, Default::default())
            .unwrap()
    };

    let input = assemble(&tr).0;
    assert!(input.is_racing_turn[26] && !input.is_racing_turn[15]);
    let sched = input.schedule.unwrap();
    assert!(sched.enforce_catalog);
    assert_eq!(
        (
            sched.slot_type[10],
            sched.slot_type[15],
            sched.slot_type[26],
            sched.slot_type[72]
        ),
        (0, 3, 1, 0)
    );
    assert_eq!(
        (sched.slot_type[32], sched.grade[32], sched.surface[32]),
        (2, 2, 2)
    );
}

#[test]
fn uncertain_advance_masks_cached_totals_until_overview_and_never_assumes_max_vital() {
    let mut tr = tracker();
    tr.uaf.history.on_turn_advance(1, 3, [None; 5]);
    let b = tr.bundle.as_mut().unwrap();
    b.turn = 3;
    b.swept_mask = 1;
    b.tiles[0] = Some(ObservedTileDetail {
        stat_gains: [Some(1); 5],
        skill_pt_gain: Some(5),
        vital_delta_pct: Some(-10.0),
        fail_rate: Some(0),
        ..Default::default()
    });
    let build = |t: &VisionCareerTracker| {
        t.build_uaf_output_with_static(&Default::default(), None, None, Default::default())
            .unwrap()
    };
    let (input, _, missing) = build(&tr);
    assert_eq!(input.vital, None);
    assert_eq!(input.rule_turn.vitality, Some(30));
    assert!(input.tiles[0].is_none());
    for field in ["max_vital", "tile_1"] {
        assert!(missing.iter().any(|m| m == field));
    }

    assert_eq!(input.state.color_totals, [None; 3]);
    assert_eq!(input.buff_num, [None; 3]);
    assert_eq!(input.state.heat_active, [None; 3]);
    let spec = uma_brain::compile_objective(&Default::default());
    let buf = uma_brain::encode_uaf_nn_v2(&input, &spec, &uma_brain::legal_action_mask(&input));
    assert_eq!(&buf[584..587], &[0.0; 3]);
    tr.uaf.history.apply_sport_levels(3, [Some(3); 15], true);
    let b = tr.bundle.as_mut().unwrap();
    b.max_vital = Some(120);
    b.lobby_vital = Some(36);
    tr.uaf.history.tile_level_gains[0] = Some(2);
    let (input, _, missing) = build(&tr);
    assert_eq!(input.state.color_totals, [Some(15); 3]);
    assert_eq!(input.tiles[0].unwrap().vital_change, -12);
    assert_eq!(input.tiles[0].unwrap().card_multiplier, None);
    assert!(missing.iter().any(|m| m == "tile_1") && !missing.iter().any(|m| m == "max_vital"));
    let buf = uma_brain::encode_uaf_nn_v2(&input, &spec, &uma_brain::legal_action_mask(&input));
    assert_eq!((buf[1078], buf[1086]), (1.0, 0.0));
}

#[test]
fn missing_pair_or_incomplete_preview_never_spends_or_advances_consultation() {
    let game = game();
    let sc = ScreenSnapshot {
        frame_id: 1,
        scene: game.scene,
        confidence: 1.0,
        stable: true,
    };
    let cfg = uma_core::AppConfig::default();
    let mut ctx = ScenarioContext::new(&game, &sc, &cfg, 1);
    let mut controller = VisionUafConsultController::default();
    let pre = [Red, Yellow, Red, Blue, Blue];
    assert!(controller.plan_consultation("run", 1, UafConsultationKind::AllToBlue, 2, pre, 0));
    let key = controller.active.as_ref().unwrap().action_key.clone();
    let after = [Blue, Yellow, Blue, Blue, Blue].map(Some);
    for (current_board, after_board) in [
        ([None; 5], [None; 5]), (pre.map(Some), [None; 5]), ([None; 5], after),
    ] {
        ctx.uaf.consultation = Some(UafConsultationObservation {
            modal_visible: true,
            remaining: Some(2),
            is_confirm_submodal: true,
            current_board,
            after_board,
            confirm_button: Some((8, 10)),
            ..Default::default()
        });
        assert!(matches!(
            controller.decide(&ctx, None),
            ActionIntent::Wait { .. }
        ));
    }
    let mut tr = tracker();
    let rev = tr.bundle.as_ref().unwrap().input_rev;
    let mut controls = ObservedControls::default();
    for colors in [[None; 5], [Some(Blue); 5]] {
        controls.uaf.consultation = Some(UafConsultationObservation {
            modal_visible: true,
            remaining: Some(1),
            current_board: colors,
            after_board: after,
            projected_remaining: Some(0),
            ..Default::default()
        });
        assert!(!tr.observe_frame(
            "local",
            SourceEpoch(1),
            "run",
            ScenarioKind::Uaf,
            sc.scene,
            &controls));
        assert_eq!(tr.uaf.history.consultations_remaining, Some(3));
        assert!(
            match_consult_receipt(&key, &controls, &game, &sc, Some(sc.scene), Some(pre)).is_none()
        );
        if colors[0].is_none() {
            let (rem, cols) = crate::vision_career_uaf::on_consult_reconciled(
                &mut tr,
                &mut VisionTrainingSweeper::default(),
                &controls,
                &key,
            );
            controller.on_reconciled(&key, rem, cols);
            assert_eq!(tr.bundle.as_ref().unwrap().input_rev, rev);
            assert_eq!(controller.active.as_ref().unwrap().action_key, key);
            assert_eq!(controller.queued.len(), 1);
        }
    }
    controls
        .uaf
        .consultation
        .as_mut()
        .unwrap()
        .current_board = [Blue, Yellow, Blue, Blue, Blue].map(Some);
    assert!(
        match_consult_receipt(&key, &controls, &game, &sc, Some(sc.scene), Some(pre)).is_some()
    );
}

fn game() -> crate::CommittedSnapshot {
    let mut committer = StateCommitter::new("local", StateSource::Vision);
    committer
        .commit(StateProposal {
            run_id: "run".into(),
            source: StateSource::Vision,
            source_epoch: committer.current_epoch(),
            scenario: ScenarioKind::Uaf,
            scene: SceneId::UafConsultation,
            turn: 1,
            max_turn: 78,
            input_rev: 1,
            vital: 50,
            mood: 3,
            skill_pt: 0,
            five_status: [300; 5],
            has_illness: false,
            conversion_phase: "Training".into(),
            conversion_ready: true,
            validity: Some(VisionObservationValidity::ALL),
        })
        .unwrap()
}

#[test]
fn a_deck_without_card_data_is_not_ready() {
    let (_, ready, _) = tracker()
        .build_uaf_output_with_static(&Default::default(), Some(&catalog()), None, Default::default())
        .unwrap();
    assert!(!ready);
}

#[test]
fn a_compulsory_race_leaves_no_legal_action() {
    let (mut input, _, _) = tracker()
        .build_uaf_output_with_static(&Default::default(), Some(&catalog()), None, Default::default())
        .unwrap();
    input.rule_turn.mandatory_race = Some(true);
    assert!(!uma_brain::legal_action_mask(&input).into_iter().any(|legal| legal));
}

#[test]
fn direct_pair_preview_is_reversible_until_confirm_and_cannot_be_a_receipt() {
    let game = game();
    let screen = ScreenSnapshot { frame_id: 2, scene: game.scene, confidence: 1.0, stable: true };
    let cfg = uma_core::AppConfig::default();
    let mut ctx = ScenarioContext::new(&game, &screen, &cfg, 0);
    let mut ctrl = VisionUafConsultController::default();
    let pre = [Red, Blue, Yellow, Red, Yellow];
    let after = [Blue, Blue, Yellow, Blue, Yellow].map(Some);
    assert!(ctrl.plan_consultation("run", 1, UafConsultationKind::RedToBlue, 2, pre, 0));
    let key = ctrl.active.as_ref().unwrap().action_key.clone();
    let mut cm = UafConsultationObservation {
        modal_visible: true, no_selection: true, remaining: Some(2), current_board: pre.map(Some),
        pair_buttons: vec![(Blue, Red, (1, 2)), (Red, Blue, (3, 4))],
        execute_button: Some((5, 6)), cancel_button: Some((9, 10)), ..Default::default()
    };
    ctx.uaf.consultation = Some(cm.clone());
    assert!(matches!(ctrl.decide(&ctx, None), ActionIntent::Tap { x: 3, y: 4, .. }));
    cm.no_selection = false;
    cm.after_board = after;
    cm.projected_remaining = Some(1);
    ctx.uaf.consultation = Some(cm.clone());
    assert!(matches!(ctrl.decide(&ctx, None), ActionIntent::Tap { x: 5, y: 6, .. }));
    let mut controls = ObservedControls::default();
    controls.uaf.consultation = Some(cm.clone());
    let receipt = |c: &ObservedControls| match_consult_receipt(&key, c, &game, &screen, Some(game.scene), Some(pre));
    assert_eq!(receipt(&controls), None);
    // A counter OCR anomaly alone still cannot substitute the preview for today's board.
    controls.uaf.consultation.as_mut().unwrap().remaining = Some(1);
    assert_eq!(receipt(&controls), None);
    cm.is_confirm_submodal = true;
    cm.execute_button = None;
    cm.confirm_button = Some((7, 8));
    ctx.scene_subpage = Some(uma_vision::UAF_SUBPAGE_CONSULT_CONFIRM);
    for missing in 0..2 {
        let mut partial = cm.clone();
        match missing {
            0 => partial.current_board[1] = None,
            _ => partial.after_board[3] = None,
        }
        ctx.uaf.consultation = Some(partial);
        assert!(matches!(ctrl.decide(&ctx, None), ActionIntent::Wait { .. }));
    }
    ctx.uaf.consultation = Some(cm.clone());
    assert!(matches!(ctrl.decide(&ctx, None), ActionIntent::ConsumableTap { x: 7, y: 8, .. }));
    // A misread digit beside the right cards drops nothing.
    let counts = UafConsultationObservation { remaining: Some(1), projected_remaining: Some(2), ..cm.clone() };
    ctx.uaf.consultation = Some(counts);
    assert!(matches!(ctrl.decide(&ctx, None), ActionIntent::ConsumableTap { x: 7, y: 8, .. }));
    for wrong in 0..2 {
        let mut conflict = cm.clone();
        match wrong {
            0 => conflict.current_board[4] = Some(Blue),
            _ => conflict.after_board[3] = Some(Red),
        }
        assert!(ctrl.contradicted_by(&conflict));
        ctx.uaf.consultation = Some(conflict);
        assert!(matches!(ctrl.decide(&ctx, None), ActionIntent::Tap { x: 9, y: 10, .. }));
    }
    controls.uaf.consultation.as_mut().unwrap().current_board = after;
    assert!(receipt(&controls).is_some());
    controls.uaf.consultation.as_mut().unwrap().is_confirm_submodal = true;
    assert_eq!(receipt(&controls), None);
}
