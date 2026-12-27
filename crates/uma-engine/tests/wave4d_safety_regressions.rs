use uma_core::{
    ActionIntent, AppConfig, CommitSeq, InputLease,
    ScenarioKind::{self, Uaf},
    SceneId::{self, SkillPurchase},
    SnapshotIdentity, SourceEpoch, StateSource,
};
use uma_engine::{
    CommittedSnapshot, BatchPolicy, ScenarioContext, ScenarioRouter, VisionObservationValidity,
    Watchdog,
};
use uma_vision::ScreenSnapshot;

fn game(scenario: ScenarioKind) -> CommittedSnapshot {
    CommittedSnapshot {
        identity: SnapshotIdentity {
            instance_id: "test".into(),
            run_id: "run".into(),
            source_epoch: SourceEpoch(1),
            commit_seq: CommitSeq(2),
        },
        source: StateSource::Vision,
        input_lease: InputLease::Auto,
        scenario,
        scene: SceneId::CultivationLobby,
        turn: 12,
        max_turn: scenario.max_turn(),
        input_rev: 1,
        vital: 80,
        mood: 4,
        skill_pt: 100,
        five_status: [200; 5],
        has_illness: false,
        conversion_phase: String::new(),
        conversion_ready: true,
        fresh: true,
        validity: Some(VisionObservationValidity::ALL),
    }
}

fn screen(scene: SceneId) -> ScreenSnapshot {
    ScreenSnapshot {
        frame_id: 3,
        scene,
        stable: true,
        confidence: 1.0,
    }
}

fn router() -> ScenarioRouter {
    ScenarioRouter::new(BatchPolicy::default(), Watchdog::new(10, 20, 30, 0))
}

fn tapped(intent: ActionIntent, p: (i32, i32)) {
    assert!(
        matches!(intent, ActionIntent::Tap { x, y, .. } if (x, y) == p),
        "{intent:?}"
    );
}

#[test]
fn finished_hub_rejects_generic_buttons_then_accepts_identified_career_completion() {
    let (mut g, s, cfg) = (
        CommittedSnapshot {
            turn: 78,
            skill_pt: 2600,
            ..game(Uaf)
        },
        screen(SkillPurchase),
        AppConfig::default(),
    );
    let mut router = router();
    let mut ctx = ScenarioContext::new(&g, &s, &cfg, 5);
    ctx.skill_list.open = Some((300, 3200));
    ctx.flow_input.continue_button = Some((1500, 3200));
    tapped(router.decide(&ctx).intent, (300, 3200));

    let mut list_ctx = ScenarioContext::new(&g, &s, &cfg, 10);
    list_ctx.flow_input.skills = Some(uma_engine::flow::SkillScreen {
        purchase_path: &[],
        purchased: &[],
        offers: &[],
        finish: (180, 3680),
    });
    tapped(router.decide(&list_ctx).intent, (180, 3680));

    g.skill_pt = 400;
    let mut back_ctx = ScenarioContext::new(&g, &s, &cfg, 15);
    back_ctx.skill_list.open = Some((300, 3200));
    back_ctx.flow_input.continue_button = Some((1500, 3200));
    tapped(router.decide(&back_ctx).intent, (1500, 3200));

    let mut end_confirm_ctx = ScenarioContext::new(&g, &s, &cfg, 20);
    end_confirm_ctx.flow_input.dismiss_notice = Some((540, 2750));
    end_confirm_ctx.flow_input.continue_button = Some((1560, 2750));
    assert!(matches!(
        router.decide(&end_confirm_ctx).intent,
        ActionIntent::Wait { .. }
    ));
    end_confirm_ctx.skill_list.career_completion = end_confirm_ctx.flow_input.continue_button;
    tapped(router.decide(&end_confirm_ctx).intent, (1560, 2750));
}
