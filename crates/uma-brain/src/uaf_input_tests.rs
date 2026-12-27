use uma_core::{TrainingRulesConfig, UafAction, UafConsultationKind, UafSportColor};

use crate::objective::{compile_objective, to_internal_u32};
use crate::uaf_input::*;
use crate::uaf_solver::{UafOnnxProvider, UafRewardContract, UafSolver};

fn breeder_objective() -> crate::objective::ObjectiveSpec {
    compile_objective(&TrainingRulesConfig::default())
}

#[test]
fn uaf_nn_v2_1_channels_overcap_and_zero_leak_masks() {
    use UafSportColor::{Blue, Red, Yellow};
    let mut inp = UafTurnInput { turn: 25, ..Default::default() }; // turn0 = 24; 1 tournament finished (turn1=24)
    inp.consulted_steps = 2;
    inp.stats_disp = [Some(1400), Some(1200), Some(800), None, Some(1500)];
    inp.caps_disp = [Some(1800), None, None, None, None];
    inp.vital = Some(75);
    inp.max_vital = Some(100);
    inp.mood = None; // unknown -> all 0 (never fabricate 3!)
    inp.state.consultations_remaining = Some(2);
    inp.state.training_colors = [Some(Blue), Some(Red), Some(Yellow), Some(Blue), Some(Red)];
    inp.buff_num = [Some(0), None, Some(3)];
    inp.state.heat_active = [Some(false), Some(true), Some(true)];
    inp.last_turn_not_train = None;
    inp.state.color_totals = [Some(120), None, None];
    inp.friend.kind = 1;
    inp.friend.deck_slot = Some(4);
    inp.friend.stage_known = false;
    inp.friend.stage = 2;
    inp.friend.outings_used = 3;
    inp.friend.guyou_effective = true;
    inp.cards[4].stage = 2;
    inp.comp_color_wins[0] = None; // unknown completed tournament -> zero fabrication!
    inp.zhong_ma_blue = None;

    let legal = legal_action_mask(&inp);
    let spec = breeder_objective();
    let buf = encode_uaf_nn_v2(&inp, &spec, &legal);
    assert_eq!(buf.len(), 1634);
    assert_eq!(buf[60 + 24], 1.0); // turn0 = 24
    assert_eq!(buf[60 + 25], 0.0);
    // Over-1200 parity: 1400 disp -> 1600 internal; 1500 disp -> 1800 internal.
    assert_eq!(to_internal_u32(1400), 1600);
    assert!((buf[229] - 1600.0 * 0.003).abs() < 1e-6);
    assert!((buf[230] - 1200.0 * 0.003).abs() < 1e-6);
    assert_eq!(buf[232], 0.0); // unobserved stat -> 0
    assert!((buf[233] - 1800.0 * 0.003).abs() < 1e-6);
    // Caps: 1800 disp -> 2400 internal -> delta +200 vs 2200 -> 2.0.
    assert!((buf[234] - 2.0).abs() < 1e-6);
    // Unknown mood leaves [224..229] all zero.
    assert!(buf[224..229].iter().all(|&v| v == 0.0));
    // [577..586] 10 pure-vision UAF observability channels.
    assert_eq!(&buf[577..580], &[1.0, 0.0, 1.0]); // mask_buff_num_exact
    assert_eq!(&buf[580..583], &[0.0, 1.0, 1.0]); // obs_heat_active
    assert_eq!(buf[583], 0.0); // mask_last_turn_not_train_known
    assert_eq!(buf[419], 0.0);
    assert_eq!(&buf[584..587], &[1.0, 0.0, 0.0]); // color_total_known
    assert!(buf[456] > 0.0); // Blue total 120 encoded
    assert!(buf[456 + 13..456 + 39].iter().all(|&v| v == 0.0)); // Red/Yellow unknown -> all 13 zero!
    // Unknown buff_num[1] leaves [430..436] all zero.
    assert!(buf[430..436].iter().all(|&v| v == 0.0));
    assert_eq!(buf[424], 1.0); // buff_num[0] == Some(0)
    assert_eq!(buf[436 + 3], 1.0); // buff_num[2] == Some(3)
    // Lianghua hidden stage/outings/guyou & card[4][5] gated to 0.
    assert_eq!(buf[442], 1.0); // SSR
    assert!(buf[444..453].iter().all(|&v| v == 0.0));
    assert_eq!(buf[455], 0.0);
    assert_eq!(buf[1100 + 4 * 89 + 5], 0.0);
    // Zero fabricated tournament loss counts / flags.
    assert!(buf[495..516].iter().all(|&v| v == 0.0));
    assert!(buf[567..572].iter().all(|&v| v == 0.0));
    // Reachable limit when zhong_ma_blue == None excludes hidden blue (inherits=2 at turn0=24 -> +14).
    let expected_reach0 = (1200.0 + 0.5 * (2400.0 + 14.0 - 1200.0)) / 1800.0;
    assert!((buf[605] as f64 - expected_reach0).abs() < 1e-5);
    // Consulted steps at [1099] = 2/3.
    assert!((buf[1099] - (2.0 / 3.0)).abs() < 1e-6);
}

#[test]
fn desired_hint_aggregates_are_deck_permutation_invariant() {
    let mut a = UafTurnInput { turn: 10, ..Default::default() };
    a.tiles[0] = Some(UafTileObservation { level_gain: Some(1), card_multiplier: Some(1.0), ..Default::default() });
    a.cards[0].desired_hint_weight = 0.9;
    a.cards[0].is_hint = true;
    a.cards[0].at_train[0] = true;
    a.cards[2].desired_hint_weight = 0.3;
    a.cards[2].is_hint = true;
    a.cards[2].at_train[0] = true;
    let mut b = a.clone();
    b.cards.swap(0, 5);
    b.cards.swap(2, 1);
    let spec = breeder_objective();
    let fa = encode_uaf_nn_v2(&a, &spec, &legal_action_mask(&a));
    let fb = encode_uaf_nn_v2(&b, &spec, &legal_action_mask(&b));
    assert!((fa[1092] - 0.6).abs() < 1e-6);
    assert!((fa[1097] - 0.2).abs() < 1e-6);
    assert_eq!(&fa[0..1100], &fb[0..1100]);
}

#[test]
fn legality_enforces_lock_summer_camp_race_window_and_consultation_rules() {
    use UafSportColor::{Blue, Red};
    let mut inp = UafTurnInput { turn: 38, ..Default::default() }; // summer camp
    inp.locked_training_id = Some(2);
    inp.state.consultations_remaining = Some(2);
    inp.state.training_colors = [Some(Blue), Some(Blue), Some(Blue), Some(Red), Some(Red)];
    let m = legal_action_mask(&inp);
    assert!(!m[UafAction::Outing.to_index().unwrap()]);
    assert!(m[UafAction::Rest.to_index().unwrap()]);
    assert!(m[UafAction::Race.to_index().unwrap()]);
    assert!(m[2]); // train 2 allowed
    assert!(!m[0]); // train 0 locked out
    // AllToBlue requires both Red and Yellow; Yellow absent -> illegal.
    assert!(!m[UafAction::Train { consultation: UafConsultationKind::AllToBlue, slot: 2 }.to_index().unwrap()]);
    // RedToBlue on Blue tile 2 -> legal (1 token, tile is Blue==to, Red exists).
    assert!(m[UafAction::Train { consultation: UafConsultationKind::RedToBlue, slot: 2 }.to_index().unwrap()]);
    // Missing remaining consultations -> all consultations illegal.
    inp.state.consultations_remaining = None;
    let m2 = legal_action_mask(&inp);
    assert!(!m2[UafAction::Train { consultation: UafConsultationKind::RedToBlue, slot: 2 }.to_index().unwrap()]);
    // Already consulted 2 steps this turn -> further consultations illegal even with rem >= 1.
    inp.state.consultations_remaining = Some(1);
    inp.consulted_steps = 2;
    assert!(!is_uaf_action_legal(&inp, UafAction::Train { consultation: UafConsultationKind::RedToBlue, slot: 2 }));
    inp.consulted_steps = 0;
    // Finals turn 74 (turn0=73) -> optional race illegal.
    inp.turn = 74;
    inp.locked_training_id = None;
    assert!(!is_uaf_action_legal(&inp, UafAction::Race));
}

#[test]
fn reward_contract_rejects_stale_schema_and_a_missing_model_decides_nothing() {
    let valid = r#"{
        "contract_version":"uaf_dual_v2","schema_version":"uaf_nn_v2.1","track":"shared",
        "io":{"input_dim":1634,"global_dim":1100,"card_dim":89,"card_num":6,"policy_dim":53,"value_dim":3},
        "search":{"policy_temperature":250.0,"expected_search_stdev":1500.0},
        "value_norm":{"transform":"linear","mean_shift":100.0,"mean_scale":20.0,"stdev_shift":0.0,"stdev_scale":10.0,"value_shift":50.0,"value_scale":5.0}
    }"#;
    let c = UafRewardContract::from_json_str(valid).unwrap();
    assert_eq!(c.value_norm.denormalize(2.0, -5.0, 1.0), (140.0, 0.0, 55.0));
    for unsupported in ["warhorse", "score", "breeder"] {
        assert!(UafRewardContract::from_json_str(&valid.replace("shared", unsupported)).is_err());
    }
    // Stale v2 schema strictly rejected.
    assert!(UafRewardContract::from_json_str(&valid.replace("uaf_nn_v2.1", "uaf_nn_v2")).is_err());
    // Wrong contract version & non-positive scale & non-linear transform rejected.
    assert!(UafRewardContract::from_json_str(&valid.replace("uaf_dual_v2", "uaf_v0")).is_err());
    assert!(UafRewardContract::from_json_str(&valid.replace("\"mean_scale\":20.0", "\"mean_scale\":0.0")).is_err());
    assert!(UafRewardContract::from_json_str(&valid.replace("linear", "log")).is_err());
    assert!(UafRewardContract::from_json_str(&valid.replace("1634", "1121")).is_err());
    for field in ["global_dim", "card_dim", "card_num"] {
        let mut wrong = serde_json::to_value(&c).unwrap();
        wrong["io"][field] = 1.into();
        assert!(UafRewardContract::from_json_str(&wrong.to_string()).is_err(), "{field}");
    }

    let solver = UafSolver::load(
        std::path::Path::new("nonexistent_uaf_model.onnx"),
        None,
        UafOnnxProvider::Auto,
    );
    assert!(!solver.has_model());
    let inp = UafTurnInput { turn: 5, ..Default::default() };
    let spec = breeder_objective();
    assert!(solver.solve_nn(&inp, &spec).unwrap_err().starts_with("uaf_onnx_unavailable: "));
    // Relative runtime DLL path rejected cleanly (even if model path is checked first).
    let tmp = std::env::temp_dir().join(format!("uaf_dummy_{}.onnx", std::process::id()));
    let _ = std::fs::write(&tmp, b"");
    let rel = UafSolver::load(&tmp, Some(std::path::Path::new("onnxruntime.dll")), UafOnnxProvider::Cpu);
    assert!(!rel.has_model());
    let _ = std::fs::remove_file(&tmp);
}

#[test]
fn printed_gains_reach_the_network_in_internal_points() {
    let mut inp = UafTurnInput {
        stats_disp: [Some(1221), Some(1180), Some(800), Some(1200), Some(1990)],
        caps_disp: [Some(2000); 5],
        ..Default::default()
    };
    inp.tiles[0] = Some(UafTileObservation {
        stat_gains: [46, 30, 24, 1, 20], sp_gain: 40, level_gain: Some(3), card_multiplier: Some(1.0),
        ..Default::default()
    });
    let features = encode_uaf_nn_v2(&inp, &breeder_objective(), &legal_action_mask(&inp));
    // 1180 + 30 crosses 1200. The gain above the cap stays whole, and skill points have one unit.
    let points: Vec<i32> = features[517..523].iter().map(|v| (v * 50.).round() as i32).collect();
    assert_eq!(points, [92, 40, 24, 2, 40, 40]);
    assert_eq!(inp.tiles[0].unwrap().stat_gains, [46, 30, 24, 1, 20]);
}

#[test]
fn vitality_and_training_masks_gate_whole_groups() {
    let mut inp = UafTurnInput { vital: Some(75), ..Default::default() };
    inp.tiles[0] = Some(UafTileObservation {
        stat_gains: [5; 5], sp_gain: 4, vital_change: -10, fail_rate: 20, level_gain: None,
        shining: true, card_multiplier: Some(1.5),    });
    inp.cards[0].is_hint = true;
    inp.cards[0].at_train[0] = true;
    inp.cards[0].desired_hint_weight = 0.5;
    let encode = |i: &UafTurnInput| encode_uaf_nn_v2(i, &breeder_objective(), &legal_action_mask(i));
    let masked = encode(&inp);
    assert!(masked[517..567].iter().all(|v| *v == 0.0));
    for i in [222, 223, 572, 1078, 1086, 1092] { assert_eq!(masked[i], 0.0); }
    inp.max_vital = Some(110);
    inp.tiles[0].as_mut().unwrap().level_gain = Some(3);
    inp.tiles[0].as_mut().unwrap().card_multiplier = None;
    let no_multiplier = encode(&inp);
    assert_eq!(&no_multiplier[517..577], &masked[517..577]);
    assert_eq!((no_multiplier[1086], no_multiplier[1092]), (0.0, 0.0));
    inp.tiles[0].as_mut().unwrap().card_multiplier = Some(1.5);
    let known = encode(&inp);
    for i in [222, 223, 517, 523, 552, 557, 562, 572, 1078, 1086, 1092] { assert_ne!(known[i], 0.0); }
}

#[test]
fn the_progress_of_another_friend_or_group_is_sent_as_unseen_or_as_the_passion_on_the_page() {
    let mut input = UafTurnInput {
        friend: UafFriendState { kind: 1, deck_slot: Some(0), ..Default::default() }, ..Default::default()
    };
    let encode = |input: &UafTurnInput| encode_uaf_nn_v2(input, &breeder_objective(), &legal_action_mask(input));
    assert_eq!(encode(&input)[1091], 0.0);
    // Two of them beside the scenario friend, whose own progress stays masked.
    (input.cards[2].guest, input.cards[4].guest) = (Some(UafGuest::Unseen), Some(UafGuest::Passion));
    let x = encode(&input);
    let card = |slot: usize| &x[1100 + slot * 89..][4..6];
    assert_eq!((x[1091], card(0), card(1)), (1.0, &[0.0, 0.0][..], &[0.0, 0.0][..]));
    assert_eq!((card(2), card(4)), (&[1.0, -1.0 / 3.0][..], &[1.0, 1.0][..]));
}
