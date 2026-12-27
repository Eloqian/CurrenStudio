use uma_core::{
    ActionIntent, AlarmDateMode, AlarmPhase, AlarmStage, AppConfig, ConsumableKind, ScenarioKind,
    SceneId, SourceEpoch, StateSource,
};
use uma_engine::{
    AlarmEvalInput, AlarmVerdict, CommittedSnapshot, BatchPolicy,
    ScenarioContext, ScenarioRouter, StateCommitter, StateProposal, VisionObservationValidity,
    Watchdog, evaluate_alarm,
};
use uma_vision::ScreenSnapshot;

fn alarm_config() -> AppConfig {
    let mut cfg = AppConfig::default();
    cfg.races.max_alarms_per_run = 3;
    cfg.parity.alarm_date_policy.enabled = true;
    cfg
}

fn game() -> CommittedSnapshot {
    StateCommitter::new("test", StateSource::Vision)
        .commit(StateProposal {
            run_id: "run".into(),
            source: StateSource::Vision,
            source_epoch: SourceEpoch(1),
            scenario: ScenarioKind::Uaf,
            scene: SceneId::AlarmPrompt,
            turn: 24,
            max_turn: ScenarioKind::Uaf.max_turn(),
            input_rev: 1,
            vital: 80,
            mood: 3,
            skill_pt: 100,
            five_status: [100; 5],
            has_illness: false,
            conversion_phase: String::new(),
            conversion_ready: true,
            validity: Some(VisionObservationValidity::ALL),
        })
        .unwrap()
}

fn screen(scene: SceneId) -> ScreenSnapshot {
    ScreenSnapshot {
        frame_id: 1,
        scene,
        stable: true,
        confidence: 1.0,
    }
}

fn decide(ctx: &ScenarioContext<'_>) -> ActionIntent {
    ScenarioRouter::new(BatchPolicy::default(), Watchdog::new(10, 20, 30, 0))
        .decide(ctx)
        .intent
}

fn waits(ctx: &ScenarioContext<'_>, expected: &str) {
    let intent = decide(ctx);
    assert!(
        matches!(&intent, ActionIntent::Wait { reason, .. } if reason == expected),
        "{intent:?}"
    );
}

#[test]
fn a_race_without_a_verified_turn_is_never_retried_in_policy_and_scenario() {
    use ConsumableKind::UseAlarmClock;
    let cfg = alarm_config();
    let screen = screen(SceneId::AlarmPrompt);
    for (free, kind, key) in [
        (true, UseAlarmClock, "free-alarm-24"),
        (false, UseAlarmClock, "alarm-24-2"),
    ] {
        for turn in [None, Some(0)] {
            let input = AlarmEvalInput {
                scenario: ScenarioKind::Uaf,
                turn,
                stage: None,
                finals: None,
                grade: None,
                free_daily_available: free,
                alarms_used_in_run: Some(2),
                free_alarms_in_run: 0,
                alarms_used_this_race: None,
                has_stock_button: true,
                has_carrot_purchase: false,
                races_cfg: &cfg.races,
                date_cfg: &cfg.parity.alarm_date_policy,
            };
            assert_eq!(
                evaluate_alarm(&input),
                AlarmVerdict::Deny("alarm_race_date_unknown")
            );
        }
        let mut g = game();
        for (turn, valid) in [(0, false), (0, true), (24, false), (24, true)] {
            g.turn = turn;
            g.validity.as_mut().unwrap().turn = valid;
            let mut ctx = ScenarioContext::new(&g, &screen, &cfg, 0);
            ctx.alarm.free_daily_available = free;
            ctx.alarm_button = Some((1, 2));
            ctx.alarm.used_in_run = Some(2);
            ctx.flow_input.continue_button = Some((3, 4));
            if turn == 0 || !valid {
                assert!(matches!(decide(&ctx), ActionIntent::Tap { x: 3, .. }));
            } else {
                assert!(
                    matches!(decide(&ctx), ActionIntent::ConsumableTap { action_key, consumable, .. }
                    if action_key == key && consumable == kind)
                );
            }
        }
    }
}

#[test]
fn missing_usage_opens_the_page_that_prints_it_and_observed_caps_win() {
    let mut cfg = alarm_config();
    cfg.races.max_alarms_per_race = 1;
    let g = game();
    for page in [SceneId::RaceResult, SceneId::AlarmPrompt] {
        let s = screen(page);
        let mut ctx = ScenarioContext::new(&g, &s, &cfg, 0);
        ctx.alarm_button = Some((1, 2));
        ctx.flow_input.continue_button = Some((3, 4));
        // No page prints this race's count, so waiting for it would never end.
        assert!(matches!(decide(&ctx), ActionIntent::Tap { x: 3, .. }));
        ctx.alarm.used_this_race = Some(0);
        // The standings do not print the count. The page behind the button does.
        match page {
            SceneId::RaceResult => assert!(matches!(decide(&ctx), ActionIntent::Tap { x: 1, .. })),
            _ => waits(&ctx, "await alarm usage"),
        }
        ctx.vision_alarms_used = Some(2);
        ctx.alarm.used_this_race = Some(1);
        assert!(matches!(decide(&ctx), ActionIntent::Tap { x: 3, .. }));
        ctx.alarm.used_this_race = Some(0);
        ctx.alarm.used_in_run = Some(3);
        assert!(matches!(decide(&ctx), ActionIntent::Tap { x: 3, .. }));
        ctx.alarm.used_in_run = Some(1);
        ctx.vision_alarms_used = Some(3);
        assert!(matches!(decide(&ctx), ActionIntent::Tap { x: 3, .. }));
    }
}

#[test]
fn date_hits_decide_without_stage_and_stage_only_rules_wait_for_evidence() {
    let g = game();
    let s = screen(SceneId::RaceResult);
    for mode in [AlarmDateMode::Allowlist, AlarmDateMode::Denylist] {
        let mut cfg = alarm_config();
        let date = &mut cfg.parity.alarm_date_policy;
        date.date_mode = mode;
        date.allowlist_uaf_tournament = true;
        date.denylist_uaf_tournament = true;
        let mut ctx = ScenarioContext::new(&g, &s, &cfg, 0);
        ctx.alarm_button = Some((1, 2));
        ctx.flow_input.continue_button = Some((3, 4));
        ctx.alarm.used_in_run = Some(1);
        waits(&ctx, "await alarm race stage");
        ctx.alarm.stage = Some(AlarmStage::UafTournament);
        let expected = if mode == AlarmDateMode::Allowlist {
            1
        } else {
            3
        };
        assert!(matches!(decide(&ctx), ActionIntent::Tap { x, .. } if x == expected));

        cfg.parity.alarm_date_policy.allowlist_turns = vec![Some(24)];
        cfg.parity.alarm_date_policy.denylist_turns = vec![Some(24)];
        let mut ctx = ScenarioContext::new(&g, &s, &cfg, 0);
        ctx.alarm_button = Some((1, 2));
        ctx.flow_input.continue_button = Some((3, 4));
        ctx.alarm.used_in_run = Some(1);
        assert!(matches!(decide(&ctx), ActionIntent::Tap { x, .. } if x == expected));
    }
}

#[test]
fn missing_phase_waits_and_domestic_race_declines_finals_only_retries() {
    let mut cfg = alarm_config();
    cfg.races.alarm_phase = AlarmPhase::FinalsOnly;
    let g = game();
    for page in [SceneId::RaceResult, SceneId::AlarmPrompt] {
        let s = screen(page);
        let mut ctx = ScenarioContext::new(&g, &s, &cfg, 0);
        ctx.alarm_button = Some((1, 2));
        ctx.flow_input.continue_button = Some((3, 4));
        ctx.alarm.used_in_run = Some(1);
        waits(&ctx, "await race phase");
        ctx.alarm.finals = Some(false);
        assert!(matches!(decide(&ctx), ActionIntent::Tap { x: 3, .. }));
    }
}

#[test]
fn a_g1_only_rule_retries_a_g1_and_declines_every_other_or_unknown_grade() {
    use uma_brain::RaceGrade::{G1, G2};
    let mut cfg = alarm_config();
    cfg.races.max_alarms_per_race = 2;
    cfg.races.alarm_phase = AlarmPhase::G1Only;
    let g = game();
    for page in [SceneId::RaceResult, SceneId::AlarmPrompt] {
        let s = screen(page);
        for (grade, used_run, used_race, retries) in [
            (Some(G1), 0, 0, true),
            (Some(G1), 2, 1, true),
            (Some(G1), 2, 2, false),
            (Some(G1), 3, 0, false),
            (Some(G2), 0, 0, false),
            (None, 0, 0, false),
        ] {
            for free in [false, true] {
                let mut ctx = ScenarioContext::new(&g, &s, &cfg, 0);
                ctx.alarm_button = Some((1, 2));
                ctx.flow_input.continue_button = Some((3, 4));
                ctx.alarm.used_in_run = Some(used_run);
                ctx.alarm.used_this_race = Some(used_race);
                ctx.alarm.grade = grade;
                ctx.alarm.free_daily_available = free;
                let intent = decide(&ctx);
                let retried = matches!(intent, ActionIntent::Tap { x: 1, .. } | ActionIntent::ConsumableTap { .. });
                // The run cap is for stored clocks. The other rules hold for the free one too.
                let expected = retries || free && grade == Some(G1) && used_race == 0;
                assert_eq!(retried, expected, "{page:?} {grade:?} {used_run} {used_race} {free}: {intent:?}");
            }
        }
    }
}

#[test]
fn purchase_denial_only_uses_a_dedicated_cancel_control() {
    let g = game();
    let s = screen(SceneId::AlarmPrompt);
    for used in [None, Some(3), Some(2)] {
        let cfg = alarm_config();
        let mut ctx = ScenarioContext::new(&g, &s, &cfg, 0);
        ctx.alarm.used_in_run = used;
        ctx.alarm.purchase_prompt = true;
        ctx.flow_input.continue_button = Some((8, 4));
        ctx.flow_input.dismiss_notice = Some((7, 4));
        assert!(matches!(decide(&ctx), ActionIntent::Stop { reason } if reason == "paid_prompt"));
        for cancel in [(1, 4), (2, 5)] {
            ctx.alarm.cancel_button = Some(cancel);
            assert!(matches!(decide(&ctx), ActionIntent::Tap { x, y, reason }
                if (x, y) == cancel && reason == "cancel alarm purchase"));
        }
    }
}

#[test]
fn a_page_without_a_date_is_declined_whatever_it_offers() {
    let mut cfg = alarm_config();
    let mut g = game();
    g.turn = 0;
    g.validity.as_mut().unwrap().turn = false;
    let s = screen(SceneId::AlarmPrompt);
    for (cap, used, free) in [
        (3, Some(3), false),
        (0, None, false),
        (3, Some(2), false),
        (3, None, false),
        (0, Some(0), true),
    ] {
        cfg.races.max_alarms_per_run = cap;
        let mut ctx = ScenarioContext::new(&g, &s, &cfg, 0);
        ctx.alarm_button = Some((1, 2));
        ctx.flow_input.continue_button = Some((3, 4));
        ctx.alarm.used_in_run = used;
        ctx.alarm.free_daily_available = free;
        assert!(matches!(decide(&ctx), ActionIntent::Tap { x: 3, .. }), "{cap} {used:?}");
    }
}
