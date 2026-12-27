
use uma_core::*;
use uma_engine::*;
use uma_vision::ScreenSnapshot;

fn snap(scenario: ScenarioKind, turn: u16) -> CommittedSnapshot {
    CommittedSnapshot {
        identity: SnapshotIdentity {
            instance_id: "inst".into(),
            run_id: "r1".into(),
            source_epoch: SourceEpoch(1),
            commit_seq: CommitSeq(2),
        },
        source: StateSource::Vision,
        input_lease: InputLease::Auto,
        scenario,
        scene: SceneId::AlarmPrompt,
        turn,
        max_turn: scenario.max_turn().max(turn),
        input_rev: 1,
        vital: 80,
        mood: 4,
        skill_pt: 200,
        five_status: [300; 5],
        has_illness: false,
        conversion_phase: String::new(),
        conversion_ready: true,
        fresh: true,
        validity: Some(VisionObservationValidity::ALL),
    }
}

fn screen(scene: SceneId, frame_id: u64) -> ScreenSnapshot {
    ScreenSnapshot { frame_id, scene, confidence: 1.0, stable: true }
}

#[test]
fn alarm_policy_single_source_precedence_and_anti_inheritance_bugs() {
    let mut cfg = AppConfig::default();
    cfg.races.max_alarms_per_run = 3;
    cfg.parity.alarm_date_policy.enabled = true;
    cfg.parity.alarm_date_policy.date_mode = AlarmDateMode::Allowlist;
    // Populate denylist with turn 20 & gm_scenario_race; allowlist must NOT read these!
    cfg.parity.alarm_date_policy.denylist_turns = vec![Some(20)];
    cfg.parity.alarm_date_policy.denylist_uaf_tournament = true;
    // Empty allowlist fails closed.
    let g_gm = snap(ScenarioKind::Uaf, 20);
    let mut router = ScenarioRouter::new(BatchPolicy::default(), Watchdog::new(10, 20, 30, 0));
    let s_res = screen(SceneId::RaceResult, 1);
    let s_prompt = screen(SceneId::AlarmPrompt, 2);
    for (sc, expected_reason) in [(&s_res, "continue"), (&s_prompt, "continue without alarm")] {
        let mut ctx = ScenarioContext::new(&g_gm, sc, &cfg, 0);
        ctx.vision_alarms_used = Some(0);
        ctx.alarm.stage = Some(AlarmStage::UafTournament);
        ctx.alarm_button = Some((10, 10));
        ctx.flow_input.continue_button = Some((20, 20));
        assert!(matches!(router.decide(&ctx).intent, ActionIntent::Tap { ref reason, .. } if reason == expected_reason));
    }

    let g_fin = snap(ScenarioKind::Uaf, 78);
    cfg.parity.alarm_date_policy.allowlist_uaf_tournament = true;
    let mut ctx_ok_res = ScenarioContext::new(&g_fin, &s_res, &cfg, 0);
    ctx_ok_res.vision_alarms_used = Some(0);
    ctx_ok_res.alarm.finals = Some(true);
    ctx_ok_res.alarm.stage = Some(AlarmStage::UafTournament);
    ctx_ok_res.alarm_button = Some((10, 10));
    ctx_ok_res.flow_input.continue_button = Some((20, 20));
    assert!(matches!(router.decide(&ctx_ok_res).intent, ActionIntent::Tap { x: 10, y: 10, .. }));
    let mut ctx_ok_pr = ScenarioContext::new(&g_fin, &s_prompt, &cfg, 0);
    ctx_ok_pr.vision_alarms_used = Some(0);
    ctx_ok_pr.alarm.finals = Some(true);
    ctx_ok_pr.alarm.stage = Some(AlarmStage::UafTournament);
    ctx_ok_pr.alarm_button = Some((10, 10));
    assert!(matches!(router.decide(&ctx_ok_pr).intent, ActionIntent::ConsumableTap { consumable: ConsumableKind::UseAlarmClock, .. }));

    // Quote mismatch denies paid alarm purchase.
    let mut ctx_paid = ScenarioContext::new(&g_fin, &s_prompt, &cfg, 0);
    ctx_paid.vision_alarms_used = Some(0);
    ctx_paid.alarm.finals = Some(true);
    ctx_paid.alarm.stage = Some(AlarmStage::UafTournament);
    ctx_paid.alarm.purchase_prompt = true;
    ctx_paid.alarm.cancel_button = Some((20, 20));
    assert!(matches!(router.decide(&ctx_paid).intent, ActionIntent::Tap { x: 20, y: 20, .. }));
}

#[test]
fn integration_hooks_preserve_parity_and_guard_router() {
    let cfg = AppConfig::default();
    let mut router = ScenarioRouter::new(BatchPolicy::default(), Watchdog::new(10, 20, 30, 0));
    let g_unsup = snap(ScenarioKind::Unsupported, 1);
    let s_prep = screen(SceneId::PrepScenario, 1);
    let ctx_u = ScenarioContext::new(&g_unsup, &s_prep, &cfg, 0);
    assert!(matches!(
        router.decide(&ctx_u).intent,
        ActionIntent::Stop { ref reason } if reason == "unsupported scenario"
    ));

    // 7. Unsanitized alarm turn slots outside 14..=72 are ignored by evaluate_alarm.
    let mut acfg = AppConfig::default();
    acfg.races.max_alarms_per_run = 3;
    acfg.parity.alarm_date_policy.enabled = true;
    acfg.parity.alarm_date_policy.date_mode = AlarmDateMode::Allowlist;
    acfg.parity.alarm_date_policy.allowlist_turns = vec![Some(5), Some(75)];
    let inp = AlarmEvalInput {
        scenario: ScenarioKind::Uaf, turn: Some(5), stage: None, finals: None, grade: None,
        free_daily_available: false, alarms_used_in_run: Some(0), free_alarms_in_run: 0, alarms_used_this_race: Some(0),
        has_stock_button: true, has_carrot_purchase: false,
        races_cfg: &acfg.races, date_cfg: &acfg.parity.alarm_date_policy,
    };
    assert_eq!(evaluate_alarm(&inp), AlarmVerdict::Deny("alarm_allowlist_empty"));
}
