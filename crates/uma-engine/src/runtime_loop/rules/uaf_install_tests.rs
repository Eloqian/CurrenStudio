//! Local integration test. Real catalog + ORT, deterministic synthetic observation, no device.
use super::*;
use crate::{EngineService, runtime_parity::state::RuntimeController};
use std::sync::Arc;
use uma_core::UafSportColor;
use uma_vision::{ObservedDeckSlot, VisionTurnObservation};

#[test]
fn what_an_unwatched_turn_left_unknown_is_read_from_the_trainings() {
    let service = EngineService::new(uma_core::AppConfig::default());
    let mut proposal = crate::runtime_tests::proposal("unwatched");
    (proposal.scenario, proposal.max_turn, proposal.turn) = (ScenarioKind::Uaf, 78, 6);
    let game = service.commit_vision(proposal).unwrap();
    let mut rt = RuntimeController::from_config(&uma_core::AppConfig::default());
    let tracker = &mut rt.vision_tracker;
    let controls = ObservedControls {
        hud_turn: Some(VisionTurnObservation { turn: Some(6), ..Default::default() }), ..Default::default()
    };
    tracker.observe_frame(&game.identity.instance_id, game.identity.source_epoch, &game.identity.run_id,
        game.scenario, SceneId::CultivationLobby, &controls);
    let history = &mut tracker.uaf.history;
    history.sport_levels = [Some(10); 15];
    history.sport_level_last_turn = [Some(6); 15];
    history.training_colors = [Some(UafSportColor::Blue); 5];
    history.tile_level_gains = [Some(3); 5];
    let b = tracker.bundle.as_mut().unwrap();
    b.swept_mask = 31;
    b.tiles = std::array::from_fn(|slot| Some(uma_vision::ObservedTileDetail { slot, ..Default::default() }));
    // One of the two staff members trains along, and the bond was not read.
    b.tiles[3].as_mut().unwrap().partners = vec![uma_vision::ObservedPartner {
        occupied: true, npc_slot: Some(1), ..Default::default()
    }];
    let (status, needs) = materialize_vision_solve(None, &mut rt, &game, &Default::default()).unwrap();
    let first = status.missing_fields;
    assert!(!first.iter().any(|name| name == "previous_turn_action"), "{first:?}");
    assert!(first.iter().any(|name| name == "npc_bonds") && first.iter().any(|name| name == "tile_4"), "{first:?}");
    assert_eq!(rt.vision_tracker.uaf.history.last_turn_not_train, Some(false));
    let page = crate::follow::FollowMissing::new("npc_bonds", Some(3), true);
    assert!(needs.items.contains(&page), "the page with the staff member is read again");
    let report = rt.vision_tracker.diagnostic_report();
    let last = &report["current"]["page"]["last_assembly"];
    assert_eq!(last["tier"], "uaf_stopped");
    assert_eq!(last["friend_known"], false);
    assert!(last["outings_used"].is_null() && last["friend_stage"].is_null());
    assert_eq!(report["current"]["board"]["tiles"][3]["partners"][0]["npc_slot"], 1);
}

#[test]
#[ignore = "requires an explicit UAF session config and desktop preflight JSON, no device"]
fn uaf_preflight_in_process_loads_r83_and_validates_session() {
    let config = std::path::PathBuf::from(std::env::var_os("CURREN_UAF_SESSION").unwrap());
    let report = std::path::PathBuf::from(std::env::var_os("CURREN_UAF_PREFLIGHT").unwrap());
    let json: serde_json::Value = serde_json::from_slice(&std::fs::read(report).unwrap()).unwrap();
    let paths = &json["resolved_paths"];
    let path = |key: &str| std::path::PathBuf::from(paths[key].as_str().unwrap());
    let cfg = crate::load_config_file(&config).unwrap();
    let engine = EngineService::new(cfg);
    engine.attach_runtime_resources(serde_json::from_value(paths.clone()).unwrap());
    engine.load_game_data(&path("game_data")).unwrap();
    let ready = engine.snapshot().sidecars_ready;
    assert!(ready.ocr_engine && ready.game_catalog, "{ready:?}");
    let dll = path("ort_dll");
    engine
        .load_and_attach_skill_models(&path("skill_models"))
        .unwrap();
    assert_eq!(path("uaf_model"), path("skill_models").join(crate::UAF_MODEL_FILENAME));
    let solver = crate::load_uaf_solver(&path("skill_models"), engine.config_snapshot().scenario_extras.uaf_model,
        Some(&dll), crate::UafOnnxProvider::Cpu);
    assert_eq!(solver.revision(), Some("r9"));
    assert!(solver.has_model());
    engine.attach_uaf_solver(Some(solver));
    engine
        .attach_verified_vision_bundle(&path("vision_refs"))
        .unwrap();
    engine.validate_start_run().unwrap();
    let runtime = engine.runtime.lock().unwrap();
    assert!(runtime.card_db.is_some());
    assert!(
        runtime
            .catalog
            .as_ref()
            .is_some_and(|cat| cat.all_races().next().is_some())
    );
}

/// The installed network with the search program from CURREN_UAF_SEARCH_DIR, and their folder.
fn installed_solver() -> (Arc<uma_brain::UafSolver>, std::path::PathBuf) {
    let dir = |name: &str| std::path::PathBuf::from(std::env::var_os(name).expect(name));
    let (data, program) = (dir("CURREN_DATA_DIR"), dir("CURREN_UAF_SEARCH_DIR"));
    let dll = data.join("sidecars/onnxruntime.dll");
    let _ocr = uma_vision::OcrEngine::load(&dll, &data.join("ocr")).unwrap();
    // A previous test's program can still be unloading on Windows. Each
    // verification must start in a new directory without a checksum.
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let models = std::env::temp_dir().join(format!("uma-search-{}-{stamp}", std::process::id()));
    std::fs::create_dir(&models).unwrap();
    let network = program.join(crate::UAF_MODEL_FILENAME);
    let search_program = "uaf-search-r9/uaf-search.exe";
    let exe = models.join(search_program);
    std::fs::create_dir_all(exe.with_file_name("db")).unwrap();
    // The program lists the files it checks. The list and the program itself complete the folder.
    let listed: std::collections::BTreeMap<String, String> =
        serde_json::from_slice(&std::fs::read(program.join("data-hashes.json")).unwrap()).unwrap();
    for name in listed.keys().map(String::as_str).chain(["data-hashes.json", "uaf-search.exe"]) {
        std::fs::copy(program.join(name), exe.with_file_name(name)).unwrap();
    }
    std::fs::copy(network, models.join(crate::UAF_MODEL_FILENAME)).unwrap();
    let load = || crate::load_uaf_solver(&models, uma_core::UafSearchProfile::Fast, Some(&dll), crate::UafOnnxProvider::Cpu);
    let seal = |name: &str| {
        let file = models.join(name);
        std::fs::write(models.join(format!("{name}.sha256")), crate::sha256_file(&file).unwrap()).unwrap();
    };
    seal(crate::UAF_MODEL_FILENAME);
    assert!(!load().has_model(), "a program without its checksum is not started");
    seal(search_program);
    let solver = load();
    assert_eq!(solver.revision(), Some("r9"));
    (solver, models)
}

/// The first turn as the pages show it, with `people` naming the cards on each training.
fn opening(rt: &mut RuntimeController, game: &crate::CommittedSnapshot, deck: [(u32, u8); 6], people: [&[usize]; 5]) -> ObservedControls {
    let tracker = &mut rt.vision_tracker;
    tracker.uma_id = Some(101601);
    let controls = ObservedControls {
        restriction: Some(uma_brain::TrainingRestriction::Unrestricted),
        hud_turn: Some(VisionTurnObservation {
            turn: Some(1), vital_pct: Some(100.0), mood: Some(3), skill_pt: Some(120),
            five_status: [159, 94, 147, 101, 79].map(Some), ..Default::default()
        }),
        ..Default::default()
    };
    tracker.observe_frame(&game.identity.instance_id, game.identity.source_epoch, &game.identity.run_id,
        game.scenario, SceneId::CultivationLobby, &controls);
    tracker.deck_slots = std::array::from_fn(|slot| Some(ObservedDeckSlot {
        slot, card_id: Some(deck[slot].0), limit_break: Some(deck[slot].1), live_vector: None,
    }));
    tracker.uaf.history.init_turn1();
    tracker.uaf.history.tile_level_gains = [Some(3); 5];
    tracker.uaf.history.training_colors = [UafSportColor::Blue, UafSportColor::Red, UafSportColor::Yellow, UafSportColor::Blue, UafSportColor::Red].map(Some);
    tracker.card_bonds = [Some(20); 9];
    tracker.zhong_ma_blue = Some([3, 1, 4, 2, 0]);
    let b = tracker.bundle.as_mut().unwrap();
    (b.max_vital, b.lobby_vital, b.swept_mask, b.sweep_complete) = (Some(100), Some(100), 31, true);
    b.caps = [1716, 1504, 1517, 1509, 1300].map(Some);
    b.conditions = Some(crate::vision_uaf_conditions::UafConditions { failure_bias: 0, charming: false, positive: false });
    for (index, members) in people.into_iter().enumerate() {
        b.tiles[index] = Some(uma_vision::ObservedTileDetail {
            slot: index, stat_gains: [Some(8), Some(0), Some(4), Some(0), Some(2)], skill_pt_gain: Some(4),
            vital_delta_pct: Some(-20.), fail_rate: Some(0),
            partners: members.iter().map(|&member| uma_vision::ObservedPartner {
                occupied: true, deck_slot: Some(member), bond_pct: Some(20), is_rainbow: Some(false), ..Default::default()
            }).collect(),
            ..Default::default()
        });
    }
    controls
}

/// The search program rebuilds the whole board from our numbers and refuses any that do not
/// fit its own card, trainee and race tables. Its authors' request for the same deck is the reference.
#[test]
#[ignore = "requires OCR and CPU ORT under CURREN_DATA_DIR and the program in CURREN_UAF_SEARCH_DIR"]
fn the_search_accepts_an_input_built_from_our_own_tables() {
    let dir = |name: &str| std::path::PathBuf::from(std::env::var_os(name).expect(name));
    let (solver, models) = installed_solver();
    let reference: serde_json::Value =
        serde_json::from_slice(&std::fs::read(dir("CURREN_UAF_SEARCH_DIR").join("start.json")).unwrap()).unwrap();
    let package = uma_brain::game_data::GameData::decode(&crate::runtime_tests::game_data_files()).unwrap();
    let mut cfg = crate::load_config_file(&dir("CURREN_UAF_CONFIG")).unwrap();
    cfg.races.skip_won_repeats = true;
    let service = EngineService::new(cfg.clone());
    service.attach_uaf_solver(Some(solver));
    let mut proposal = crate::runtime_tests::proposal("uaf-search");
    (proposal.scenario, proposal.max_turn, proposal.turn) = (ScenarioKind::Uaf, 78, 1);
    let game = service.commit_vision(proposal).unwrap();
    let mut rt = RuntimeController::from_config(&cfg);
    rt.card_db = Some(package.cards);
    rt.catalog = Some(Arc::new(package.catalog));
    let controls = opening(&mut rt, &game, [(30188, 1), (30110, 1), (30178, 4), (30179, 3), (30154, 3), (30183, 4)],
        [&[2], &[1], &[5], &[0], &[3]]);
    let tracker = &mut rt.vision_tracker;
    let profile = crate::vision_career_uaf::UafProfile { trainee_id: None, goal: Some(&cfg.skill_prefs) };
    let (input, needs) = tracker.assemble_uaf_input(&cfg.races, rt.catalog.as_deref(), rt.card_db.as_ref(), profile).unwrap();
    assert_eq!(needs.raw, Vec::<String>::new());
    assert_eq!(input.unconfirmed_for_shared(), Vec::<&str>::new());
    assert_eq!(serde_json::json!(input.repeat_races), reference["meta"]["repeat_pairs"]);
    assert_eq!(serde_json::json!(input.support_ids), reference["meta"]["support_ids"]);
    let dates = uma_brain::resolve_planned_race_turns(&cfg.races, ScenarioKind::Uaf, rt.catalog.as_deref());
    let spec = uma_brain::compile_objective_with_races(&cfg.training, &dates);
    let mut legal = uma_brain::legal_action_mask(&input);
    legal[52] = false;
    let ours = uma_brain::encode_uaf_nn_v2(&input, &spec, &legal);
    let differs: Vec<(usize, f32, f64)> = reference["features"].as_array().unwrap().iter().enumerate()
        .map(|(i, v)| (i, ours[i], v.as_f64().unwrap())).filter(|(_, a, b)| (f64::from(*a) - b).abs() > 1e-4).collect();
    // Trainee, calendar and goals come from tables alone and must agree. The board is made up here.
    let calendar: Vec<_> = differs.iter().filter(|(i, ..)| (138..216).contains(i) || (625..1021).contains(i)).collect();
    assert!(calendar.is_empty(), "calendar differs from the reference: {calendar:?}");

    // As in a career: every frame asks, the turn waits, the answer becomes advice and then a tap.
    let solver = service.solve_runtime().uaf_solver();
    let (mut waited, begin) = (0, std::time::Instant::now());
    let status = loop {
        let asked = std::time::Instant::now();
        let (status, _) = materialize_vision_solve(solver.as_deref(), &mut rt, &game, &cfg).unwrap();
        assert!(asked.elapsed().as_millis() < 1_000, "a frame never waits for the search");
        assert_eq!(status.missing_fields, Vec::<String>::new());
        if status.solver_tier != UAF_SEARCHING {
            break status;
        }
        assert!(rt.vision_tracker.uaf.reading.advice().is_none());
        waited += 1;
        std::thread::sleep(std::time::Duration::from_millis(100));
    };
    assert!(waited > 0 && status.solver_tier == "uaf_nn");
    let advice = rt.vision_tracker.uaf.reading.advice().unwrap();
    assert_eq!((advice.engine.as_str(), advice.source), ("uaf_search_r9", uma_brain::DecisionSource::Model));
    assert_eq!(advice.identity, game.identity);
    let decision = &rt.vision_tracker.uaf.reading.decided.as_ref().unwrap().decision.clone();
    assert!(matches!(decision.source, uma_brain::UafDecisionSource::Search { rollouts, .. } if rollouts > 0));

    // Both the baseline and the chosen action survived the process boundary.
    let forecast = decision.forecast.as_ref().unwrap();
    assert!(forecast.baseline.is_finite() && forecast.gains.iter().any(|(a, _)| *a == decision.action));
    assert_eq!(rt.vision_tracker.log.luck.len(), 1);
    let screen = crate::runtime_tests::screen(SceneId::Training);
    let options: Vec<_> = [0, 1, 2, 3, 4, 6, 8].into_iter().map(|train| crate::flow::TurnOption {
        train, target: (100 + train * 10, 1000), visual_score: None, consumes: None,
    }).collect();
    let mut ctx = ScenarioContext::new(&game, &screen, &cfg, 100);
    ctx.flow_input.turn_options = &options;
    // Another training is open, so the chosen one still has to be tapped.
    ctx.flow_input.selected_training = Some(match decision.action {
        uma_core::UafAction::Train { slot: 0, .. } => 1,
        _ => 0,
    });
    ctx.uaf_decision = Some(decision);
    ctx.uaf_state = Some(&input.state);
    ctx.uaf.training = Some(uma_vision::UafTrainingObservation { consultation_button: Some((600, 200)), ..Default::default() });
    let mut router = crate::ScenarioRouter::new(crate::BatchPolicy::default(), crate::Watchdog::new(5_000, 20_000, 60_000, 0));
    let tap = router.decide(&ctx).intent;
    eprintln!("answered after {:?} and {waited} frames: {:?} ({} ms, {:?}) -> {tap:?}",
        begin.elapsed(), decision.action, decision.elapsed_ms, decision.source);
    let uma_core::ActionIntent::Tap { x, y, .. } = tap else { panic!("{tap:?}") };
    match decision.action {
        uma_core::UafAction::Train { consultation: uma_core::UafConsultationKind::None, slot } =>
            assert_eq!((x, y), (100 + i32::from(slot) * 10, 1000)),
        uma_core::UafAction::Train { .. } => assert_eq!((x, y), (600, 200)),
        uma_core::UafAction::Rest => assert_eq!((x, y), (160, 1000)),
        _ => assert_eq!((x, y), (180, 1000)),
    }
    // A player who has seen the same pages is told the same. The question is the same one,
    // down to its seed, so the program answers it alike.
    let mut follow = crate::follow::FollowSession::default();

    let begin = std::time::Instant::now();
    let told = loop {
        let told = follow.observe(&mut rt, &game, SceneId::Training, &controls, &cfg, solver.as_ref());
        if told.status.phase != crate::follow::FollowPhase::Searching {
            break told;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    };
    eprintln!("a player is told {:?} after {:?}", told.status.advice, begin.elapsed());
    assert_eq!((told.status.phase, told.status.turn), (crate::follow::FollowPhase::Ready, Some(1)));
    assert!(!told.status.missing.iter().any(|m| m.blocking), "{:?}", told.status.missing);
    assert_eq!(told.advice.unwrap().action, advice.action);
    let options = told.status.advice.unwrap().options;
    assert!(options[0].chosen && options.iter().filter(|o| o.chosen).count() == 1);
    assert!(options[0].behind == Some(0.) && options.iter().filter(|o| o.behind.is_some()).count() > 1, "{options:?}");
    // Play an evaluated training. The second board has a known change in
    // skill points. A cancelled or an unconfirmed tap cannot produce a point.
    let (slot, gain) = forecast.gains.iter().find_map(|(action, gain)| match action {
        uma_core::UafAction::Train { consultation: uma_core::UafConsultationKind::None, slot } => Some((*slot, gain)),
        _ => None,
    }).expect("a plain training was evaluated");
    let key = format!("turn-1-action-{slot}");
    rt.note_turn_action(&game, &uma_core::ActionIntent::ConsumableTap {
        x: 1, y: 1, consumable: uma_core::ConsumableKind::CommitTraining, action_key: key.clone(), reason: String::new(),
    }, &[]);
    let tracker = &mut rt.vision_tracker;
    crate::vision_career_uaf::advance_uaf_turn(tracker, 1, 2, &controls);
    tracker.record_receipt(uma_core::ConsumableKind::CommitTraining, &key, true);
    let mut next = input.clone();
    next.turn = 2;
    next.rule_turn.turn = Some(2);
    next.skill_pt = Some(130);
    next.last_turn_not_train = Some(false);
    let goal = uma_brain::compile_objective(&cfg.training);
    let result = loop {
        match solver.as_ref().unwrap().solve_nn(&next, &goal) {
            Err(pending) if pending == uma_brain::UAF_SEARCH_PENDING => std::thread::sleep(std::time::Duration::from_millis(10)),
            result => break result.unwrap(),
        }
    };
    tracker.forecast(&next, &goal.objective_hash, &result);
    let projected = result.forecast.unwrap().baseline;
    let value = projected - forecast.baseline - gain;
    assert_eq!(tracker.log.luck[1], crate::career_report::LuckPoint {
        turn: 2, projected_score: Some(projected.round() as i32), joined: true, total: value.round() as i32, gap: None,
    });
    drop(solver);
    service.attach_uaf_solver(None);
    let _ = std::fs::remove_dir_all(&models);
}

/// Every friend and group card, each beside 都留岐凉花 or another of them. The program refuses
/// any number that does not fit its own card table.
#[test]
#[ignore = "requires OCR and CPU ORT under CURREN_DATA_DIR and the program in CURREN_UAF_SEARCH_DIR"]
fn the_search_plays_with_every_friend_and_group_card() {
    let (solver, models) = installed_solver();
    let package = uma_brain::game_data::GameData::decode(&crate::runtime_tests::game_data_files()).unwrap();
    let cfg = uma_core::AppConfig::default();
    let service = EngineService::new(cfg.clone());
    let mut proposal = crate::runtime_tests::proposal("guests");
    (proposal.scenario, proposal.max_turn, proposal.turn) = (ScenarioKind::Uaf, 78, 1);
    let game = service.commit_vision(proposal).unwrap();
    let mut rt = RuntimeController::from_config(&cfg);
    rt.card_db = Some(package.cards);
    rt.catalog = Some(Arc::new(package.catalog));
    let friends = [10021, 10022, 10060, 10074, 10083, 10094, 20021, 30021, 30036, 30052, 30080, 30160];
    let groups = [30067, 30081, 30137, 30180];
    let spec = uma_brain::compile_objective(&cfg.training);
    let decks = friends.into_iter().chain(groups).flat_map(|id| [(id, 4, 30188), (id, 0, 30174), (id, 2, if id == 30137 { 30021 } else { 30137 })]);
    for (id, limit_break, beside) in decks {
        for shines in [false, true] {
            let group = groups.contains(&id);
            // One stands on a training, the last card on none.
            opening(&mut rt, &game, [(id, limit_break), (30110, 1), (30178, 4), (30179, 3), (30154, 3), (beside, 4)],
                [&[0, 2], &[1], &[], if id == 30160 { &[0] } else { &[] }, &[3]]);
            let tracker = &mut rt.vision_tracker;
            if id == 30160 {
                tracker.card_bonds[0] = Some(60);
            }
            for tile in tracker.bundle.as_mut().unwrap().tiles.iter_mut().flatten() {
                for person in tile.partners.iter_mut().filter(|p| p.deck_slot == Some(0)) {
                    (person.is_rainbow, person.bond_pct) = (Some(group && shines), tracker.card_bonds[0]);
                }
            }
            let profile = crate::vision_career_uaf::UafProfile { trainee_id: None, goal: Some(&cfg.skill_prefs) };
            let (input, needs) = tracker.assemble_uaf_input(&cfg.races, rt.catalog.as_deref(), rt.card_db.as_ref(), profile).unwrap();
            assert!(!needs.items.iter().any(|m| m.blocking), "{id}: {:?}", needs.items);
            assert_eq!(input.tiles[0].unwrap().shining, group && shines);
            let guest = if group && shines { uma_brain::UafGuest::Passion } else { uma_brain::UafGuest::Unseen };
            assert_eq!(input.cards[0].guest, Some(guest));
            let decision = loop {
                match solver.solve_nn(&input, &spec) {
                    Err(wait) if wait == uma_brain::UAF_SEARCH_PENDING => std::thread::sleep(std::time::Duration::from_millis(5)),
                    answer => break answer.unwrap_or_else(|reason| panic!("{id} beside {beside}: {reason}")),
                }
            };
            assert!(matches!(decision.source, uma_brain::UafDecisionSource::Search { rollouts, .. } if rollouts > 0));
        }
    }
    drop(solver);
    let _ = std::fs::remove_dir_all(&models);
}

/// Two successive previews of a career with no Ryoka card. A blue background
/// looked like the badge of the only speed card on the second training.
#[test]
fn ryoka_without_a_card_keeps_her_bond_but_never_adds_a_card_bonus() {
    let cfg = uma_core::AppConfig::default();
    let data = uma_brain::game_data::GameData::decode(&crate::runtime_tests::game_data_files()).unwrap();
    let service = EngineService::new(cfg.clone());
    let mut proposal = crate::runtime_tests::proposal("npc");
    (proposal.scenario, proposal.max_turn, proposal.turn) = (ScenarioKind::Uaf, 78, 1);
    let game = service.commit_vision(proposal).unwrap();
    let mut rt = RuntimeController::from_config(&cfg);
    let deck = [30173, 30010, 30178, 30179, 30183, 30187];
    opening(&mut rt, &game, deck.map(|id| (id, 4)), [&[]; 5]);
    let tracker = &mut rt.vision_tracker;
    tracker.card_bonds[8] = None;
    let index: uma_vision::CardSignatureIndex = serde_json::from_str(
        include_str!("../../../../../resources/vision_refs/partner_portrait_signatures.json")).unwrap();
    let refs = crate::PartnerReferences { cards: Some(&data.cards), portraits: Some(&index), deck_seen: true };
    let person = |id, card_type, bond_pct| uma_vision::ObservedPartner {
        occupied: true, card_type, bond_pct, portrait_vector: Some(index.entry_vectors(id).next().unwrap().to_vec()),
        ..Default::default()
    };
    let read = |tracker: &crate::vision_career::VisionCareerTracker| tracker.assemble_uaf_input(
        &cfg.races, Some(&data.catalog), Some(&data.cards), Default::default()).unwrap();
    for (slot, badge, bond) in [(3, None, None), (3, None, Some(0)), (2, Some(0), None), (2, Some(0), Some(8))] {
        let mut tile = tracker.bundle.as_ref().unwrap().tiles[slot].clone().unwrap();
        tile.partners = vec![person(104, badge, bond)];
        if slot == 2 {
            tile.partners.extend([person(30173, Some(1), Some(30)), person(30010, Some(4), Some(19))]);
        }
        tracker.record_swept_tile(slot, tile, None, refs);
        let (input, needs) = read(tracker);
        assert_eq!(input.npcs[2].friendship, bond);
        assert_eq!(input.npcs[2].at_train, std::array::from_fn(|i| i == slot));
        assert_eq!(input.friend.kind, 0);
        assert!(!input.cards[2].at_train[slot]);
        if let Some(bond) = bond {
            assert!(needs.complete(), "{:?}", needs.items);
            let x = uma_brain::encode_uaf_nn_v2(&input, &uma_brain::compile_objective(&cfg.training), &uma_brain::legal_action_mask(&input));
            assert!((x[275] - f32::from(bond) / 100.).abs() < 1e-6);
            assert_eq!(x[279 + slot], 1.);
            let expected = if slot == 3 { 1. } else { 1.43 };
            assert!((input.tiles[slot].unwrap().card_multiplier.unwrap() - expected).abs() < 1e-5);
        } else {
            assert!(needs.items.contains(&crate::follow::FollowMissing::new("npc_bonds", Some(slot), true)));
        }
        tracker.bundle.as_mut().unwrap().tiles[slot].as_mut().unwrap().partners.clear();
    }
    let (input, _) = read(tracker);
    assert_eq!((input.npcs[2].friendship, input.npcs[2].at_train), (Some(8), [false; 5]));
}

#[test]
fn partner_multiplier_and_confirmed_bonds_reach_the_r83_input() {
    let data = uma_brain::game_data::GameData::decode(&crate::runtime_tests::game_data_files()).unwrap();
    let mut cfg = uma_core::AppConfig::default();
    cfg.skill_prefs.must_buy_skill_ids = vec![200582];
    let service = EngineService::new(cfg.clone());
    let mut proposal = crate::runtime_tests::proposal("partner");
    (proposal.scenario, proposal.max_turn, proposal.turn) = (ScenarioKind::Uaf, 78, 1);
    let game = service.commit_vision(proposal).unwrap();
    let mut rt = RuntimeController::from_config(&cfg);
    rt.card_db = Some(data.cards);
    rt.catalog = Some(Arc::new(data.catalog));
    let tracker = &mut rt.vision_tracker;
    let controls = ObservedControls {
        restriction: Some(uma_brain::TrainingRestriction::Unrestricted),
        hud_turn: Some(VisionTurnObservation {
            turn: Some(1), vital_pct: Some(67.0), mood: Some(4), skill_pt: Some(125),
            five_status: [Some(300); 5], ..Default::default()
        }),
        ..Default::default()
    };
    tracker.observe_frame(&game.identity.instance_id, game.identity.source_epoch, &game.identity.run_id,
        game.scenario, SceneId::CultivationLobby, &controls);
    tracker.uma_id = Some(100101);
    let ids = [30188, 30172, 30161, 30178, 30187, 30173];
    tracker.deck_slots = std::array::from_fn(|slot| Some(ObservedDeckSlot {
        slot, card_id: Some(ids[slot]), limit_break: Some(4), live_vector: None,
    }));
    tracker.uaf.history.init_turn1();
    tracker.uaf.history.friend_stage = Some(0);
    tracker.uaf.history.tile_level_gains = [Some(3); 5];
    tracker.uaf.history.training_colors = [Some(UafSportColor::Blue); 5];
    tracker.card_bonds = [Some(80); 9];
    tracker.zhong_ma_blue = Some([0, 9, 9, 0, 0]);
    let b = tracker.bundle.as_mut().unwrap();
    (b.max_vital, b.lobby_vital, b.swept_mask, b.sweep_complete) = (Some(100), Some(67), 31, true);
    b.caps = [1700, 1548, 1548, 1500, 1300].map(Some);
    b.conditions = Some(crate::vision_uaf_conditions::UafConditions { failure_bias: 0, charming: false, positive: false });
    for (slot, tile) in b.tiles.iter_mut().enumerate() {
        *tile = Some(uma_vision::ObservedTileDetail {
            slot, stat_gains: [Some(20), Some(0), Some(5), Some(0), Some(0)],
            skill_pt_gain: Some(7), vital_delta_pct: Some(-19.), fail_rate: Some(0), ..Default::default()
        });
    }
    b.tiles[0].as_mut().unwrap().partners = vec![
        uma_vision::ObservedPartner { occupied: true, deck_slot: Some(0), card_type: Some(5), ..Default::default() },
        uma_vision::ObservedPartner { occupied: true, deck_slot: Some(3), card_type: Some(0), bond_pct: Some(80), ..Default::default() },
    ];
    let profile = || crate::vision_career_uaf::UafProfile { trainee_id: None, goal: Some(&cfg.skill_prefs) };
    let assemble = |v: &crate::vision_career::VisionCareerTracker|
        v.assemble_uaf_input(&cfg.races, rt.catalog.as_deref(), rt.card_db.as_ref(), profile()).unwrap();
    let (input, needs) = assemble(tracker);
    let tile = input.tiles[0].unwrap();
    let expected = 1.10 * 1.25 * (1. + 0.1 * 1.85) * 1.25 * 1.10;
    assert!(tile.shining && (tile.card_multiplier.unwrap() - expected).abs() < 1e-6);
    let x = uma_brain::encode_uaf_nn_v2(&input, &uma_brain::compile_objective(&cfg.training),
        &uma_brain::legal_action_mask(&input));
    assert!((x[572] + 1. - expected).abs() < 1e-6 && (x[517] - 0.4).abs() < 1e-6);
    assert_eq!(input.cards[1].desired_hint_weight, 1.);
    // No portrait for slot 2 on this page. Its previous confirmed reading still counts.
    assert_eq!(input.cards[2].friendship, Some(80));
    assert!(!needs.items.iter().any(|m| m.code == "support_bond" && m.blocking));
    tracker.card_bonds[2] = None;
    let (unseen, needs) = assemble(tracker);
    let initial = rt.card_db.as_ref().unwrap().initial_bond(30161, 4).unwrap();
    assert_eq!(unseen.cards[2].friendship, Some(initial));
    assert!(!needs.items.iter().any(|m| m.code == "support_bond" && m.blocking));
    tracker.deck_slots[1].as_mut().unwrap().limit_break = None;
    assert!(assemble(tracker).1.items.iter().any(|m| m.code == "support_limit_break" && m.slot == Some(1) && m.blocking));
    tracker.card_bonds[2] = Some(80);
    tracker.deck_slots[1].as_mut().unwrap().limit_break = Some(4);
    tracker.uaf.history.training_colors[2] = None;
    let missing = assemble(tracker).1;
    assert!(missing.items.iter().any(|m| m.code == "training_color" && m.blocking));
    let (status, _) = materialize_vision_solve(None, &mut rt, &game, &cfg).unwrap();
    assert!(status.missing_fields.iter().any(|k| k == "uaf_training_colors"));
    assert!(rt.vision_tracker.uaf.reading.decided.is_none());
}

#[path = "encounter_test.rs"]
mod encounter_test;
