//! Independent C++ training-encoder observation, generated with seed 491817, sample 32.
//! The probe projected tile and friend multipliers to f32 and set the six hint weights
//! to [0, 0.5, 0.75, 1, 0.5, 0] before serializing both the state and the tensor.
//! The six static card vectors are direct projections of the sampled deck (LB 4/3/4/4/4/3).

use uma_brain::uaf_input::UafTurnInput;
use uma_brain::{
    UafCardToken, UafFriendState, UafNpcObservation, UafRaceSchedule, UafTileObservation,
    compile_objective, encode_uaf_nn_v2, legal_action_mask,
};
use uma_core::{
    TrainingRulesConfig,
    UafSportColor::{Blue, Yellow},
    UafTurnState,
};

fn observed_turn() -> UafTurnInput {
    UafTurnInput {
        turn: 71,
        consulted_steps: 0,
        is_link_uma: false,
        conditions_known: true,
        failure_rate_bias: 0,
        is_ai_jiao: false,
        is_positive_thinking: false,
        allowed_train_mask: 31,
        is_racing_turn: [
            false, false, false, false, false, false, false, false, false, false, false, true,
            false, false, false, false, false, false, false, false, false, false, false, false,
            false, false, false, false, false, true, false, false, false, true, false, false,
            false, false, false, false, false, false, false, true, false, false, false, false,
            false, false, false, false, false, true, false, true, false, false, false, true, false,
            false, false, false, false, false, false, false, false, false, false, true, false,
            true, false, true, false, true,
        ],
        five_status_bonus: [0, 10, 0, 20, 0],
        stats_disp: [Some(887), Some(1205), Some(1021), Some(947), Some(923)],
        caps_disp: [Some(1718), Some(1517), Some(1570), Some(1504), Some(1327)],
        buff_num: [Some(0), Some(0), None],
        vital: Some(73),
        max_vital: Some(112),
        mood: Some(5),
        skill_pt: Some(3238),
        event_strength: None,
        last_turn_not_train: Some(true),
        locked_training_id: None,
        training_bonus: Some(51),
        skill_score: Some(3.4e+02),
        zhong_ma_blue: Some([2, 2, 9, 0, 3]),
        zhong_ma_extra: None,
        sport_level_age: [8, 1, 0, 3, 0, 1, 6, 9, 9, 8, 0, 0, 1, 0, 3],
        comp_color_wins: [None, None, None, None, None],
        state: UafTurnState {
            training_colors: [
                Some(Yellow),
                Some(Yellow),
                Some(Blue),
                Some(Yellow),
                Some(Blue),
            ],
            sport_levels: [
                Some(50),
                Some(68),
                Some(93),
                Some(56),
                Some(69),
                Some(65),
                Some(70),
                Some(44),
                Some(80),
                Some(51),
                Some(68),
                Some(49),
                Some(70),
                Some(86),
                Some(60),
            ],
            color_totals: [Some(341), None, Some(333)],
            heat_active: [Some(false), Some(false), Some(true)],
            consultations_remaining: Some(1),
            ..Default::default()
        },
        schedule: Some(UafRaceSchedule {
            slot_type: [
                0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 3, 3, 0, 3, 3, 3, 2, 3, 3, 0, 3,
                3, 1, 3, 3, 3, 1, 3, 2, 3, 0, 3, 3, 3, 3, 3, 1, 3, 2, 3, 2, 3, 3, 3, 3, 3, 1, 3, 1,
                3, 3, 3, 1, 3, 0, 3, 3, 3, 3, 3, 3, 2, 2, 3, 1, 0, 1, 0, 1, 0, 1,
            ],
            grade: [
                0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 4, 0, 0, 0, 0, 0, 4, 2, 0, 2, 2, 2, 1, 3, 4, 0, 4,
                2, 4, 1, 2, 2, 1, 3, 1, 3, 0, 3, 2, 3, 2, 2, 1, 1, 1, 2, 1, 2, 2, 2, 3, 2, 1, 4, 1,
                3, 2, 3, 1, 3, 0, 3, 2, 3, 2, 2, 1, 1, 1, 2, 1, 0, 1, 0, 1, 0, 1,
            ],
            distance_type: [
                0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 3, 3, 0, 3, 3, 3, 3, 3, 3, 0, 3,
                3, 3, 3, 3, 3, 3, 3, 3, 3, 0, 3, 3, 3, 3, 3, 3, 3, 3, 4, 4, 3, 3, 3, 4, 3, 3, 3, 4,
                3, 4, 3, 3, 3, 0, 3, 3, 3, 3, 3, 3, 3, 3, 4, 4, 0, 2, 0, 2, 0, 2,
            ],
            surface: [
                0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 0, 1, 1, 1, 1, 1, 1, 0, 1,
                1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1,
                1, 1, 1, 1, 1, 0, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 1, 0, 1, 0, 1,
            ],
            enforce_catalog: true,
        }),
        friend: UafFriendState {
            kind: 1,
            deck_slot: Some(3),
            stage_known: false,
            stage: 0,
            outings_used: 0,
            guyou_effective: false,
            vital_bonus: 1.6,
            status_bonus: 1.25,
        },
        npcs: [
            UafNpcObservation {
                friendship: Some(55),
                at_train: [false, true, false, false, false],
            },
            UafNpcObservation {
                friendship: Some(27),
                at_train: [false, false, false, false, true],
            },
            UafNpcObservation {
                friendship: Some(0),
                at_train: [false, false, false, false, false],
            },
        ],
        cards: [
            UafCardToken {
                friendship: Some(100),
                at_train: [false, false, false, true, false],
                is_hint: true,
                stage: 0,
                guest: None,
                desired_hint_weight: 0.0,
                card_params: [
                    0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.8, 0.6, 0.5, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0,
                    0.0, 0.0, 0.1, 0.3, 0.0, 0.0, 0.0, 1.2, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0,
                    0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
                    0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
                    0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
                ],
            },
            UafCardToken {
                friendship: Some(100),
                at_train: [true, false, false, false, false],
                is_hint: true,
                stage: 0,
                guest: None,
                desired_hint_weight: 0.5,
                card_params: [
                    0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.8, 0.0, 0.65, 0.0, 0.0, 0.0, 0.0, 0.0,
                    0.5, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.75, 0.74, 1.2, 0.0, 0.0, 0.0, 0.0, 1.0,
                    0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
                    0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
                    0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
                ],
            },
            UafCardToken {
                friendship: Some(100),
                at_train: [false, false, false, true, false],
                is_hint: true,
                stage: 0,
                guest: None,
                desired_hint_weight: 0.75,
                card_params: [
                    0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.6, 0.5, 0.25, 0.0, 0.0, 0.0, 0.0, 0.0,
                    0.5, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.75, 0.8, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0,
                    0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
                    0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
                    0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
                ],
            },
            UafCardToken {
                friendship: Some(100),
                at_train: [false, false, false, true, false],
                is_hint: false,
                stage: 0,
                guest: None,
                desired_hint_weight: 1.0,
                card_params: [
                    0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.5, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
                    0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.25, 0.0, 0.0, 1.2, 0.5, 0.0, 0.0, 0.0, 0.0,
                    0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
                    0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
                    0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
                ],
            },
            UafCardToken {
                friendship: Some(100),
                at_train: [false, false, false, true, false],
                is_hint: true,
                stage: 0,
                guest: None,
                desired_hint_weight: 0.5,
                card_params: [
                    0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.2, 0.0, 0.75, 0.5, 0.0, 0.0, 0.0, 1.0,
                    0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.75, 0.8, 1.3, 0.0, 0.0, 0.0, 0.0, 0.0,
                    0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
                    0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
                    0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
                ],
            },
            UafCardToken {
                friendship: Some(100),
                at_train: [false, true, false, false, false],
                is_hint: true,
                stage: 0,
                guest: None,
                desired_hint_weight: 0.0,
                card_params: [
                    0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.8, 1.1, 0.25, 0.0, 0.0, 1.0, 0.0, 0.0,
                    0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.75, 0.8, 0.7, 0.0, 0.0, 0.0, 0.0, 1.0,
                    0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
                    0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
                    0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
                ],
            },
        ],
        tiles: [
            None,
            // As printed. Stamina is above 1200, so the encoder doubles its gains.
            Some(UafTileObservation {
                stat_gains: [8, 18, 0, 13, 0],
                sp_gain: 17,
                vital_change: -17,
                fail_rate: 0,
                level_gain: Some(7),
                shining: false,
                card_multiplier: Some(1.444275),
            }),
            Some(UafTileObservation {
                stat_gains: [0, 2, 29, 0, 5],
                sp_gain: 12,
                vital_change: -16,
                fail_rate: 0,
                level_gain: Some(6),
                shining: false,
                card_multiplier: Some(1.2),
            }),
            Some(UafTileObservation {
                stat_gains: [28, 4, 4, 94, 0],
                sp_gain: 41,
                vital_change: -15,
                fail_rate: 0,
                level_gain: Some(16),
                shining: true,
                card_multiplier: Some(2.72412),
            }),
            Some(UafTileObservation {
                stat_gains: [5, 0, 5, 0, 29],
                sp_gain: 12,
                vital_change: -16,
                fail_rate: 0,
                level_gain: Some(6),
                shining: false,
                card_multiplier: Some(1.2),
            }),
        ],
        requested_races_hit: 6,
        requested_races_missed: 0,
        consecutive_race_turns: 2,
        g1_wins: 11,
        g2g3_wins: 0,
        race_losses: 0,
        affinity_score: 33.0,
        missed_race_penalty: 1.8e+03,
        saihou: 2e+01,
        desired_hint_score: 8.240444,
        pt_score_rate: 2.0,
        breeder_target_g1_wins: 0,
        ..Default::default()
    }
}

#[test]
fn breeder_tensor_matches_training_encoder_snapshot() {
    let input = observed_turn();
    // These values belong to the sampled training run.
    let mut objective = compile_objective(&TrainingRulesConfig {
        deficit_penalty_x10: 60,
        overflow_discount_pct: 25,
        skill_pt_scale_pct: Some(135),
        ..Default::default()
    });
    objective.requested_targets_disp = [600, 1100, 600, 0, 0];
    objective.terminal_priorities = [
        0.7687736304195923,
        1.280985817688451,
        0.9987636327159183,
        1.0,
        1.0,
    ];
    objective.stat_weights = [1.0, 1.0, 1.0, 1.0, 1.0];
    let actual = encode_uaf_nn_v2(&input, &objective, &legal_action_mask(&input));
    assert_eq!(actual.len(), 1634);
    assert_eq!(&actual[587..590], &[0.0, 0.0, 1.0]);

    let expected: Vec<f32> =
        serde_json::from_str(include_str!("fixtures/uaf_breeder_v2_1.json")).unwrap();
    assert_eq!(expected.len(), actual.len());
    for (channel, (observed, expected)) in actual.iter().zip(expected).enumerate() {
        assert_eq!(
            observed.to_bits(),
            expected.to_bits(),
            "channel {channel}: {observed} vs {expected}"
        );
    }
}
