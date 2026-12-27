use uma_brain::{RaceGrade, RaceOffer, RaceTurnContext};
use uma_core::{
    ActionIntent, AppConfig, CommitSeq, InputLease, RaceScheduleConfig, ScenarioKind, SceneId,
    SnapshotIdentity, SourceEpoch, StateSource,
};
use uma_engine::{
    CommittedSnapshot, BatchPolicy, ScenarioContext, ScenarioRouter, VisionObservationValidity,
    Watchdog,
    flow::TurnOption,
};
use uma_vision::ScreenSnapshot;

fn snapshot(scenario: ScenarioKind, turn: u16) -> CommittedSnapshot {
    CommittedSnapshot {
        identity: SnapshotIdentity {
            instance_id: "test".into(),
            run_id: "race-run".into(),
            source_epoch: SourceEpoch(1),
            commit_seq: CommitSeq(turn.into()),
        },
        source: StateSource::Vision,
        input_lease: InputLease::Auto,
        scenario,
        scene: SceneId::CultivationLobby,
        turn,
        max_turn: scenario.max_turn(),
        input_rev: 1,
        vital: 80,
        mood: 4,
        skill_pt: 120,
        five_status: [500; 5],
        has_illness: false,
        conversion_phase: String::new(),
        conversion_ready: true,
        fresh: true,
        validity: Some(VisionObservationValidity::ALL),
    }
}

fn screen(scene: SceneId) -> ScreenSnapshot {
    ScreenSnapshot {
        frame_id: 1,
        scene,
        stable: true,
        confidence: 1.0,
    }
}

fn lobby_options() -> Vec<TurnOption> {
    (0..=9)
        .map(|train| TurnOption {
            train,
            target: (100 + train * 10, 200),
            visual_score: None,
            consumes: None,
        })
        .collect()
}

fn tapped(intent: ActionIntent, expected: (i32, i32)) {
    assert!(
        matches!(intent, ActionIntent::Tap { x, y, .. } if (x, y) == expected),
        "expected tap at {expected:?}, got {intent:?}"
    );
}

#[test]
fn uaf_lobby_triggers_planned_race_and_waits_without_a_decision() {
    let opts = lobby_options();
    let scr = screen(SceneId::CultivationLobby);
    let cfg = AppConfig {
        ..Default::default()
    };
    let mut router = ScenarioRouter::new(BatchPolicy::default(), Watchdog::new(10, 20, 30, 0));
    let planned_game = snapshot(ScenarioKind::Uaf, 23);
    let mut ctx = ScenarioContext::new(&planned_game, &scr, &cfg, 0);
    ctx.flow_input.turn_options = &opts;
    ctx.planned_race_turns = vec![22];
    tapped(router.decide(&ctx).intent, (190, 200));

    let other_game = snapshot(ScenarioKind::Uaf, 24);
    let mut ctx_other = ScenarioContext::new(&other_game, &scr, &cfg, 10);
    ctx_other.flow_input.turn_options = &opts;
    ctx_other.rule_turn = uma_brain::RuleTurnInput { fresh: true, vitality: Some(80), mood: Some(4), stats: [Some(100); 5], illness: Some(false), ..Default::default() };
    ctx_other.rule_turn.trainings[0] = Some(uma_brain::RuleTraining { gains:[10;5],skill_points:1,low_bonds:0,hints:0,rainbows:0,failure_rate:Some(0) });
    ctx_other.planned_race_turns = vec![22];
    assert!(matches!(router.decide(&ctx_other).intent, ActionIntent::Wait { .. }));
}

#[test]
fn lobby_triggers_optional_g1_and_respects_disabled_fallback() {
    let opts = lobby_options();
    let scr = screen(SceneId::CultivationLobby);
    let race_ctx = RaceTurnContext {
        turn: 25,
        current_fans: 20_000,
        is_goal_race_turn: false,
        available_races: vec![RaceOffer {
            race_id: 1004,
            name: "G1".into(),
            grade: RaceGrade::G1,
            expected_fans: 12_000,
            target: Some((300, 400)),
        }],
        ..Default::default()
    };

    {
        let scenario = uma_core::ScenarioKind::Uaf;
        let game = snapshot(scenario, 25);
        let mut cfg = AppConfig {
            races: RaceScheduleConfig {
                enable_optional_g1: true,
                enable_fan_farming: false,
                target_fans: 10_000,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut router =
            ScenarioRouter::new(BatchPolicy::default(), Watchdog::new(10, 20, 30, 0));
        let mut ctx = ScenarioContext::new(&game, &scr, &cfg, 0);
        ctx.flow_input.turn_options = &opts;
        ctx.race_turn = Some(&race_ctx);
        tapped(router.decide(&ctx).intent, (190, 200));

        cfg.races.enable_optional_g1 = false;
        let mut ctx_skip = ScenarioContext::new(&game, &scr, &cfg, 10);
        ctx_skip.flow_input.turn_options = &opts;
        ctx_skip.race_turn = Some(&race_ctx);
        let skipped = router.decide(&ctx_skip).intent;
        assert!(
            !matches!(skipped, ActionIntent::Tap { x: 190, y: 200, .. }),
            "{scenario:?} should skip optional race when G1 and fan farming are off: {skipped:?}"
        );
    }
}

