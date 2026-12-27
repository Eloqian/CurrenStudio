//! Cross-crate replays of verified observations through the public race rules.
use uma_brain::{RaceGrade, RaceOffer, RacePlanner, RaceTurnContext, race_planner::FirstWinTracker};
use uma_core::{ActionIntent, AppConfig, ScenarioKind, SceneId, SourceEpoch, StateSource};
use uma_engine::{
    ObservedControls, ScenarioContext, ScenarioRouter, StateCommitter, StateProposal,
    VisionObservationValidity, Watchdog,
};
use uma_vision::{ScreenSnapshot, scene::parse_race_rank, turn_reader::parse_countdown};

fn game(turn: u16) -> uma_engine::CommittedSnapshot {
    StateCommitter::new("race", StateSource::Vision)
        .commit(StateProposal {
            run_id: "calendar".into(),
            source: StateSource::Vision,
            source_epoch: SourceEpoch(1),
            scenario: ScenarioKind::Uaf,
            scene: SceneId::CultivationLobby,
            turn,
            max_turn: ScenarioKind::Uaf.max_turn(),
            input_rev: 0,
            vital: 80,
            mood: 3,
            skill_pt: 140,
            five_status: [300; 5],
            has_illness: false,
            conversion_phase: "training".into(),
            conversion_ready: true,
            validity: Some(VisionObservationValidity::ALL),
        })
        .unwrap()
}

#[test]
fn accepted_finish_controls_first_win_recovery_across_turns() {
    let mut results = FirstWinTracker::default();
    results.record_result(&game(12).identity, 12, parse_race_rank("第2名"));
    let mut cfg = AppConfig::default();
    cfg.races.enable_optional_g1 = true;
    let offer = |race_id, grade| RaceOffer {
        race_id,
        grade,
        name: format!("event {race_id}"),
        expected_fans: 800,
        target: None,
    };
    let mut turn = RaceTurnContext {
        turn: 14,
        needs_first_win: results.outstanding(&game(14).identity),
        available_races: vec![offer(10, RaceGrade::G1), offer(11, RaceGrade::Maiden)],
        ..Default::default()
    };
    assert_eq!(RacePlanner::plan(&turn, &cfg.races).race_id, Some(11));
    results.record_result(&game(14).identity, 14, parse_race_rank("第?名"));
    assert_eq!(results.outstanding(&game(15).identity), Some(true));
    results.record_result(&game(15).identity, 15, parse_race_rank("第1名"));
    turn.turn = 16;
    turn.needs_first_win = results.outstanding(&game(16).identity);
    assert_eq!(RacePlanner::plan(&turn, &cfg.races).race_id, Some(10));
}

#[test]
fn decorated_deadline_routes_through_lobby_and_respects_a_completed_miss() {
    let g = game(25);
    let mut cfg = AppConfig::default();
    cfg.races.goal_check_lead_turns = 3;
    cfg.races.enable_fan_farming = false;
    let scr = ScreenSnapshot {
        frame_id: 1,
        scene: g.scene,
        confidence: 1.0,
        stable: true,
    };
    let controls = ObservedControls {
        goal_fan_urgency: parse_countdown("剩余3回合").map(|left| (left, 1200)),
        turn_options: vec![uma_engine::flow::TurnOption {
            train: 9,
            target: (52, 67),
            visual_score: None,
            consumes: None,
        }],
        ..Default::default()
    };
    let mut ctx = ScenarioContext::new(&g, &scr, &cfg, 0);
    ctx.flow_input = controls.as_flow_input();
    ctx.bind_turn_priorities(&controls, None, None);
    let mut router = ScenarioRouter::new(Default::default(), Watchdog::new(5000, 20000, 60000, 0));
    assert!(matches!(
        router.decide(&ctx).intent,
        ActionIntent::Tap { x: 52, y: 67, .. }
    ));
    ctx.skipped_optional_race_turn = true;
    assert!(!matches!(
        router.decide(&ctx).intent,
        ActionIntent::Tap { x: 52, y: 67, .. }
    ));
}
