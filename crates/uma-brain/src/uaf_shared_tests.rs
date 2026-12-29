//! The shared network against the outputs its authors recorded.
use super::*;
use crate::uaf_input::UafFriendState;
use uma_core::{UafSportColor, UafTurnState};

fn spec() -> ObjectiveSpec {
    crate::objective::compile_objective(&uma_core::TrainingRulesConfig::default())
}

const CONTRACT: &str = r#"{"contract_version":"uaf_dual_v2","schema_version":"uaf_nn_v2.1","track":"shared",
    "io":{"input_dim":1634,"global_dim":1100,"card_dim":89,"card_num":6,"policy_dim":53,"value_dim":3},
    "search":{"expected_search_stdev":1900.0,"policy_temperature":1.0},
    "value_norm":{"mean_scale":300.0,"mean_shift":38000.0,"value_scale":300.0,"value_shift":38000.0,
        "stdev_scale":150.0,"stdev_shift":0.0}}"#;

fn board() -> UafTurnInput {
    UafTurnInput {
        turn: 20, vital: Some(80), max_vital: Some(110), mood: Some(5), skill_pt: Some(268),
        stats_disp: [Some(500); 5], caps_disp: [Some(1500); 5],
        conditions_known: true, zhong_ma_blue: Some([0, 9, 9, 0, 0]), buff_num: [Some(0); 3],
        sport_level_age: [0; 15],
        state: UafTurnState {
            sport_levels: [Some(12); 15], color_totals: [Some(60); 3], consultations_remaining: Some(3),
            training_colors: [Some(UafSportColor::Blue); 5], ..Default::default()
        },
        last_turn_not_train: Some(false), comp_color_wins: [Some([5; 3]); 5],
        tiles: [Some(crate::uaf_input::UafTileObservation {
            stat_gains: [5; 5], sp_gain: 4, level_gain: Some(3), card_multiplier: Some(1.0), ..Default::default()
        }); 5],
        cards: std::array::from_fn(|_| crate::uaf_input::UafCardToken { friendship: Some(80), ..Default::default() }),
        npcs: std::array::from_fn(|_| crate::uaf_input::UafNpcObservation { friendship: Some(0), ..Default::default() }),
        ..Default::default()
    }
}

#[test]
fn only_the_shared_contract_is_valid() {
    UafRewardContract::from_json_str(CONTRACT).unwrap();
    for track in ["shared", "breeder"] {
        let old = CONTRACT.replace("uaf_dual_v2", "uaf_dual_v1").replace("shared", track);
        assert!(UafRewardContract::from_json_str(&old).is_err());
    }
}

#[test]
fn a_searched_decision_names_the_release_that_answered() {
    for (revision, label) in [("r82", "uaf_search_r82"), ("r83", "uaf_search_r83")] {
        let mut network = UafDecision {
            forecast: None,
            source: UafDecisionSource::Search { revision: String::new(), rollouts: 0 }, action: UafAction::Rest,
            value_mean: 0., value_stdev: 0., value: 0., top_candidates: Vec::new(), elapsed_ms: 0.,
        };
        let own = UafAction::Rest.to_index().unwrap();
        network.top_candidates = [UafAction::Outing, UafAction::Rest]
            .map(|action| UafCandidate { action, policy_prob: 0.5, score: 0., behind: None }).to_vec();
        let reply = crate::uaf_search::UafSearchReply { forecast: None, action: own, behind: vec![(own, 0.), (99, 3.)], race_loss: Some(207.), rollouts: 8, elapsed_ms: 5 };
        let decision = reply.decide(revision, network).unwrap();
        assert_eq!(decision.source.engine_label(), label);
        let behind = |c: &UafCandidate| c.behind;
        assert_eq!(decision.top_candidates.iter().find(|c| c.action.to_index() == Some(own)).and_then(behind), Some(0.));
        assert!(decision.top_candidates.iter().filter(|c| c.action == UafAction::Outing).all(|c| c.behind.is_none()));
        assert_eq!(decision.top_candidates.last().map(|c| (c.action, c.behind)), Some((UafAction::Race, Some(207.))));
    }
}

#[test]
fn a_value_carried_over_or_unread_is_named() {
    assert!(board().unconfirmed_for_shared().is_empty());
    let one = |change: fn(&mut UafTurnInput)| {
        let mut b = board();
        change(&mut b);
        b.unconfirmed_for_shared()
    };
    assert_eq!(one(|b| b.sport_level_age[14] = 1), ["uaf_sport_levels"]);
    assert_eq!(one(|b| b.state.sport_levels[3] = None), ["uaf_sport_levels"]);
    assert_eq!(one(|b| b.conditions_known = false), ["conditions"]);
    assert_eq!(one(|b| b.zhong_ma_blue = None), ["blue_factors"]);
    assert_eq!(one(|b| b.friend = UafFriendState { kind: 1, ..Default::default() }), ["friend_stage"]);
    assert_eq!(one(|b| b.buff_num[1] = None), ["heat_charges"]);
    assert_eq!(one(|b| b.npcs[1].friendship = None), ["npc_bonds"]);
    assert_eq!(one(|b| b.cards[5].friendship = None), ["support_bond"]);
    assert_eq!(one(|b| b.last_turn_not_train = None), ["previous_turn_action"]);
    assert_eq!(one(|b| (b.turn, b.comp_color_wins) = (25, [None; 5])), ["tournament_wins"]);
    assert_eq!(one(|b| b.tiles[2] = None), ["training_preview"]);
    // A partner bonus the game never shows leaves the whole training unread for the network.
    assert_eq!(one(|b| b.tiles[2].as_mut().unwrap().card_multiplier = None), ["training_preview"]);
    // A closed training shows nothing and is not chosen either.
    assert!(one(|b| (b.tiles[2], b.allowed_train_mask) = (None, 0b1_1011)).is_empty());
}

#[test]
fn only_the_scenario_ryoka_on_a_training_needs_the_third_npc_bond() {
    let mut b = board();
    b.npcs[2].friendship = None;
    assert!(b.unconfirmed_for_shared().is_empty());
    b.npcs[2].at_train[2] = true;
    assert_eq!(b.unconfirmed_for_shared(), ["npc_bonds"]);
    for kind in [1, 2] {
        b.friend = UafFriendState { kind, stage_known: true, deck_slot: Some(1), ..Default::default() };
        assert!(b.unconfirmed_for_shared().is_empty());
        let x = encode_uaf_nn_v2(&b, &spec(), &legal_action_mask(&b));
        assert_eq!(x[275..284], [0.; 9]);
    }
}

#[test]
fn channel_239_counts_only_the_points_still_unspent() {
    let b = board();
    let x = encode_uaf_nn_v2(&b, &spec(), &legal_action_mask(&b));
    assert!((x[239] - 268.0 * 2.0 * 0.0002).abs() < 1e-6);
    assert_eq!((x[240], &x[587..590]), (0.0, &[0.0, 0.0, 1.0][..]));
    assert!(x[1035..1050].iter().all(|v| *v == 1.0) && x[1050..1065].iter().all(|v| *v == 0.0));
}

#[test]
fn r83_keeps_the_r82_input_contract_and_race_mask() {
    let cases: serde_json::Value = serde_json::from_str(include_str!("../tests/fixtures/uaf_r83_ort_cases.json")).unwrap();
    let mut contract = cases["contract"].clone();
    assert_eq!(contract["revision"], "r83");
    contract["revision"] = "r82".into();
    // Only the input contract is retained from the previous release, not its weights or scores.
    let previous: serde_json::Value = serde_json::from_str(include_str!("../tests/fixtures/uaf_r82_contract.json")).unwrap();
    assert_eq!(contract, previous);
    for row in cases["fixtures"].as_array().unwrap() {
        let x = row["features"].as_array().unwrap();
        assert_eq!(x.len(), 1634);
        assert_eq!(x[58].as_f64(), Some(0.0));
        assert_eq!(row["onnx_output"].as_array().unwrap().len(), 56);
        for field in ["onnx_action", "search_action"] {
            let action = row[field].as_u64().unwrap() as usize;
            assert!(action < 52 && x[6 + action].as_f64() == Some(1.0));
        }
    }
}

#[test]
#[ignore = "requires CURREN_ORT_DLL and CURREN_UAF_SHARED_R83"]
fn the_r83_network_repeats_its_recorded_outputs() {
    let network = "CURREN_UAF_SHARED_R83";
    let cases = include_str!("../tests/fixtures/uaf_r83_ort_cases.json");
    let var = |name: &str| std::path::PathBuf::from(std::env::var_os(name).expect(name));
    let model = UafOnnxSolver::load(&var(network), Some(&var("CURREN_ORT_DLL")), UafOnnxProvider::Cpu).unwrap();
    let cases: serde_json::Value = serde_json::from_str(cases).unwrap();
    let floats = |v: &serde_json::Value| v.as_array().unwrap().iter().map(|x| x.as_f64().unwrap() as f32).collect::<Vec<_>>();
    assert_eq!(model.contract().revision.as_deref(), cases["contract"]["revision"].as_str());
    let cases = cases["fixtures"].as_array().unwrap();
    assert_eq!(cases.len(), 14);
    for case in cases {
        let x = floats(&case["features"]);
        let out = model.evaluate_raw(x.as_slice().try_into().unwrap()).unwrap();
        for (i, (got, want)) in out.iter().zip(floats(&case["onnx_output"])).enumerate() {
            assert!((got - want).abs() <= 1e-3 * want.abs().max(1.0), "case {} output {i}: {got} {want}", case["case"]);
        }
        let best = (0..53).filter(|&i| x[6 + i] > 0.0).max_by(|&a, &b| out[a].total_cmp(&out[b])).unwrap();
        assert_eq!(best as u64, case["onnx_action"].as_u64().unwrap());
    }
    // The race action stays closed even where the page offers a race.
    let solver = UafSolver::from_model(model);
    let dec = solver.solve_nn(&board(), &spec()).unwrap();
    assert!(dec.action != UafAction::Race && dec.top_candidates.iter().all(|c| c.action != UafAction::Race));
    let mut stale = board();
    stale.sport_level_age[0] = 2;
    assert_eq!(solver.solve_nn(&stale, &spec()).unwrap_err(), "uaf_input_incomplete:uaf_sport_levels");
}
