use uma_core::{
    ActionIntent, AppConfig, CommitSeq, InputLease, ScenarioKind, SceneId, SnapshotIdentity, SourceEpoch,
    StateSource, UAF_TOURNAMENT_TURNS_1BASED,
};
use uma_engine::{
    CommittedSnapshot, BatchPolicy, ObservedControls, ScenarioContext, ScenarioRouter,
    VisionObservationValidity, Watchdog, flow::TurnOption,
};
use uma_vision::{
    ScreenSnapshot, UAF_SUBPAGE_CONCERT_PROMPT, UAF_SUBPAGE_HEAT_CUTIN, UAF_SUBPAGE_TOURNAMENT_RESULT,
    UafTournamentResultObservation,
};

fn game(turn: u16) -> CommittedSnapshot {
    CommittedSnapshot {
        identity: SnapshotIdentity {
            instance_id: "fixture".into(),
            run_id: "tournament".into(),
            source_epoch: SourceEpoch(1),
            commit_seq: CommitSeq(1),
        },
        source: StateSource::Vision,
        input_lease: InputLease::Auto,
        scenario: ScenarioKind::Uaf,
        scene: SceneId::CultivationLobby,
        turn,
        max_turn: ScenarioKind::Uaf.max_turn(),
        input_rev: 1,
        vital: 80,
        mood: 4,
        skill_pt: 100,
        five_status: [200; 5],
        has_illness: false,
        conversion_phase: String::new(),
        conversion_ready: false,
        fresh: true,
        validity: Some(VisionObservationValidity::ALL),
    }
}

fn decide(ctx: &ScenarioContext<'_>) -> ActionIntent {
    ScenarioRouter::new(BatchPolicy::default(), Watchdog::new(10, 20, 30, 0))
        .decide(ctx)
        .intent
}

#[test]
fn tournament_only_lobby_needs_no_preview_and_yields_to_goal_race() {
    let cfg = AppConfig::default();
    let lobby = ScreenSnapshot {
        frame_id: 1,
        scene: SceneId::CultivationLobby,
        stable: true,
        confidence: 1.0,
    };
    let mut controls = ObservedControls::default();
    controls.uaf.tournament_open = Some((4, 5));
    let race = [TurnOption {
        train: 9,
        target: (9, 2),
        visual_score: None,
        consumes: None,
    }];
    for turn in UAF_TOURNAMENT_TURNS_1BASED {
        let g = game(turn);
        let mut ctx = ScenarioContext::new(&g, &lobby, &cfg, 0);
        assert!(!matches!(decide(&ctx), ActionIntent::Tap { .. }));
        ctx.bind_turn_priorities(&controls, None, None);
        assert!(matches!(decide(&ctx), ActionIntent::Tap { x: 4, y: 5, .. }));
        ctx.rule_turn.mandatory_race = Some(true);
        ctx.flow_input.turn_options = &race;
        assert!(matches!(decide(&ctx), ActionIntent::Tap { x: 9, y: 2, .. }));

        let off_day = game(turn - 1);
        let mut ctx = ScenarioContext::new(&off_day, &lobby, &cfg, 0);
        ctx.bind_turn_priorities(&controls, None, None);
        assert!(!matches!(decide(&ctx), ActionIntent::Tap { x: 4, y: 5, .. }));
    }
}

#[test]
fn tournament_followups_keep_their_own_controls() {
    let g = game(24);
    let cfg = AppConfig::default();
    for (scene, tag, point) in [
        (SceneId::RaceResult, UAF_SUBPAGE_TOURNAMENT_RESULT, (3, 4)),
        (SceneId::SystemModal, UAF_SUBPAGE_HEAT_CUTIN, (5, 6)),
        (SceneId::SystemModal, UAF_SUBPAGE_CONCERT_PROMPT, (7, 8)),
    ] {
        let screen = ScreenSnapshot {
            frame_id: 2,
            scene,
            stable: true,
            confidence: 1.0,
        };
        let mut ctx = ScenarioContext::new(&g, &screen, &cfg, 0);
        ctx.scene_subpage = Some(tag);
        ctx.uaf.tournament_result = Some(UafTournamentResultObservation {
            visible: true,
            advance_button: Some((3, 4)),
            ..Default::default()
        });
        ctx.flow_input.dismiss_notice = Some((5, 6));
        ctx.uaf.concert_skip = Some((7, 8));
        assert!(matches!(decide(&ctx), ActionIntent::Tap { x, y, .. } if (x, y) == point));
    }
}
