use uma_brain::*;
use uma_core::{ActionIntent, AppConfig, CommitSeq, ConsumableKind::*, InputLease, PrepConfig,
    ScenarioKind::{self, *}, SceneId::{self, *}, SnapshotIdentity, SourceEpoch, StateSource, TpRecoveryPolicy::*};
use uma_engine::{scenarios::{LegacyFilterState, PrepDeckState}, *};
use uma_vision::ScreenSnapshot;

fn game(scenario: ScenarioKind) -> CommittedSnapshot {
    CommittedSnapshot {
        identity: SnapshotIdentity { instance_id: "test".into(), run_id: "run".into(), source_epoch: SourceEpoch(1), commit_seq: CommitSeq(2) },
        source: StateSource::Vision, input_lease: InputLease::Auto, scenario, scene: CultivationLobby,
        turn: 12, max_turn: scenario.max_turn(), input_rev: 1, vital: 80, mood: 4, skill_pt: 100, five_status: [200; 5],
        has_illness: false, conversion_phase: String::new(), conversion_ready: true, fresh: true, validity: Some(VisionObservationValidity::ALL),
    }
}

fn screen(scene: SceneId) -> ScreenSnapshot {
    ScreenSnapshot { frame_id: 3, scene, stable: true, confidence: 1.0 }
}

fn router() -> ScenarioRouter {
    ScenarioRouter::new(BatchPolicy::default(), Watchdog::new(10, 20, 30, 0))
}

fn action(ctx: &ScenarioContext<'_>) -> ActionIntent {
    let mut router = router();
    router.set_policy(BatchPolicy { max_runs: ctx.config.policy.max_runs });
    router.decide(ctx).intent
}

fn tapped(intent: ActionIntent, p: (i32, i32)) {
    assert!(matches!(intent, ActionIntent::Tap { x, y, .. } if (x, y) == p), "{intent:?}");
}

fn spent(intent: ActionIntent, kind: uma_core::ConsumableKind, key: &str, p: (i32, i32)) {
    assert!(matches!(&intent, ActionIntent::ConsumableTap { x, y, consumable, action_key, .. }
        if *consumable == kind && action_key == key && (*x, *y) == p), "{intent:?}");
}

#[test]
fn trainee_and_borrow_require_the_configured_identity() {
    let cfg = PrepConfig { trainee_id: Some(12), borrow_card_id: Some(30149), ..Default::default() };
    let (mut filter, mut deck) = (LegacyFilterState::default(), PrepDeckState::default());
    let mut decide = |scene, obs: &PrepObservation| {
        let intent = PrepFlow::decide_with_state(scene, &cfg, obs, 12, &mut filter, &mut deck);
        deck.note_dispatched(obs.frame_id, &intent);
        intent
    };
    let mut obs = PrepObservation { observed_trainee_id: Some(11), confirm_button: Some((1, 2)), ..Default::default() };
    assert!(matches!(decide(PrepTrainee, &obs), ActionIntent::Wait { .. }));
    obs.trainee_grid = Some(TraineeGrid { page: "a".into(), top: 1, hits: vec![(0, (3, 4))], unread: false, later: swipe(), page_limit: 9 });
    tapped(decide(PrepTrainee, &obs), (3, 4));
    obs.observed_trainee_id = Some(12); tapped(decide(PrepTrainee, &obs), (1, 2));
    let wrong = PrepObservation { observed_borrow_card_id: Some(30097), friend_slot_button: Some((80, 50)), confirm_button: Some((50, 90)), ..Default::default() };
    tapped(decide(PrepDeck, &wrong), (80, 50));
    let miss_p1 = PrepObservation { friend_picker_open: true, friend_picker_page_sig: Some("a".into()), friend_picker_scroll: Some(swipe()), observed_friend_supports: vec![FriendSupport { card_id: None, mlb: true, is_friend: true, already_in_deck: false, target: (40, 30), selected: false }], ..Default::default() };
    assert!(matches!(decide(PrepDeck, &miss_p1), ActionIntent::Swipe { y1: 90, y2: 20, .. }));
    let hit_p2 = PrepObservation { friend_picker_open: true, friend_picker_page_sig: Some("b".into()), friend_picker_scroll: Some(swipe()), observed_friend_supports: vec![FriendSupport { card_id: Some(30149), mlb: true, is_friend: true, already_in_deck: false, target: (40, 60), selected: false }], ..Default::default() };
    tapped(decide(PrepDeck, &hit_p2), (40, 60));
    let mut deck_read = PrepObservation { frame_id: 2, confirm_button: Some((50, 90)), ..Default::default() };
    tapped(decide(PrepDeck, &deck_read), (50, 90));
    deck_read.observed_borrow_card_id = Some(30149);
    tapped(decide(PrepDeck, &deck_read), (50, 90));
    tapped(decide(PrepDeck, &wrong), (80, 50));
    let miss_end = PrepObservation { friend_picker_open: true, friend_picker_page_sig: Some("end".into()), friend_picker_scroll: Some(swipe()), ..Default::default() };
    for _ in 0..2 { assert!(matches!(decide(PrepDeck, &miss_end), ActionIntent::Swipe { .. })); }
    // The button of the list is not read. That says nothing about the card.
    assert!(matches!(decide(PrepDeck, &miss_end), ActionIntent::Wait { .. }));
}

#[path = "scenarios_and_prep/recovery.rs"]
mod recovery;

#[test]
fn race_entry_uses_the_planned_offer_and_alarm_usage_enforces_the_cap() {
    let (g, entry, mut cfg) = (game(Uaf), screen(RaceEntry), AppConfig::default());
    cfg.races.enable_optional_g1 = true;
    cfg.parity.alarm_date_policy.enabled = true;
    cfg.races.max_alarms_per_run = 3;
    let mut ctx = ScenarioContext::new(&g, &entry, &cfg, 0);
    let mut race = RaceTurnContext { turn: 12, alarms_used: 2, ..Default::default() };
    race.available_races.push(RaceOffer { race_id: 44, name: "test".into(), grade: RaceGrade::G1,
        expected_fans: 100, target: Some((4, 4)) });
    ctx.race_turn = Some(&race);
    assert!(matches!(action(&ctx), ActionIntent::Wait { .. }));
    ctx.flow_input.paid_race = Some(true);
    tapped(action(&ctx), (4, 4));
    ctx.selected_race_id = Some(44);
    assert!(matches!(action(&ctx), ActionIntent::Stop { reason } if reason == "paid_prompt"));
    let alarm = screen(AlarmPrompt);
    ctx.screen = &alarm;
    ctx.alarm_button = Some((1, 2));
    spent(action(&ctx), UseAlarmClock, "alarm-12-2", (1, 2));
    let budgets = [3, 4].map(|alarms_used| RaceTurnContext { alarms_used, ..race.clone() });
    for exhausted in &budgets {
        ctx.race_turn = Some(exhausted);
        ctx.flow_input.continue_button = None;
        assert!(matches!(action(&ctx), ActionIntent::Wait { .. }));
        ctx.flow_input.continue_button = Some((6, 7));
        tapped(action(&ctx), (6, 7));
    }
}

#[test]
fn race_entry_without_offers_requires_verified_identity_and_explicit_price() {
    let (g, entry, cfg) = (game(Uaf), screen(RaceEntry), AppConfig::default());
    let mut ctx = ScenarioContext::new(&g, &entry, &cfg, 0);
    ctx.flow_input.continue_button = Some((5, 6));
    assert!(matches!(action(&ctx), ActionIntent::Wait { .. }));
    ctx.flow_input.paid_race = Some(false);
    assert!(matches!(action(&ctx), ActionIntent::Wait { .. }));
    ctx.flow_input.paid_race = Some(true);
    assert!(matches!(action(&ctx), ActionIntent::Wait { .. }));
    ctx.selected_race_id = Some(44);
    assert!(matches!(action(&ctx), ActionIntent::Stop { reason } if reason == "paid_prompt"));
    ctx.flow_input.paid_race = Some(false);
    tapped(action(&ctx), (5, 6));
}

#[test]
fn pure_vision_alarm_uses_observed_count_and_enforces_race_and_run_caps() {
    let mut cfg = AppConfig::default();
    cfg.parity.alarm_date_policy.enabled = true;
    cfg.races.max_alarms_per_race = 1;
    cfg.races.max_alarms_per_run = 3;
    let (g, alarm) = (game(Uaf), screen(AlarmPrompt));
    let mut ctx = ScenarioContext::new(&g, &alarm, &cfg, 0);
    ctx.alarm_button = Some((1550, 2750));
    ctx.flow_input.continue_button = Some((600, 2750));
    // No page prints how often this race was run again.
    tapped(action(&ctx), (600, 2750));

    ctx.alarm.used_this_race = Some(0);
    assert!(matches!(action(&ctx), ActionIntent::Wait { .. }));
    ctx.alarm.used_in_run = Some(1);
    ctx.vision_alarms_used = Some(0);
    spent(action(&ctx), UseAlarmClock, "alarm-12-1", (1550, 2750));

    // Per-race cap reached.
    ctx.alarm.used_this_race = Some(1);
    tapped(action(&ctx), (600, 2750));

    // Per-run cap reached via observed remaining alarms (`used_in_run >= 3`).
    ctx.alarm.used_this_race = Some(0);
    ctx.alarm.used_in_run = Some(3);
    tapped(action(&ctx), (600, 2750));
}

#[test]
fn event_advisor_selects_a_visible_override_and_unknown_events_respect_policy() {
    let (g, s, mut cfg) = (game(Uaf), screen(EventChoice), AppConfig::default());
    cfg.events.overrides.insert(13, 2);
    let query = EventQuery { event_id: Some(13), available_choices: vec![0, 2], ..Default::default() };
    let catalog = GameCatalog::default();
    let known = EventAdvisor::advise(&catalog, &query, &cfg.events);
    let unknown = EventAdvisor::advise(&catalog, &EventQuery::default(), &cfg.events);
    let mut ctx = ScenarioContext::new(&g, &s, &cfg, 0);
    ctx.flow_input.choice_buttons = &[(0, (1, 1)), (2, (2, 2))];
    ctx.event_decision = Some(&known);
    tapped(action(&ctx), (2, 2));
    ctx.event_decision = Some(&unknown);
    tapped(action(&ctx), (1, 1));
    cfg.events.pause_on_unknown = true;
    let mut ctx = ScenarioContext::new(&g, &s, &cfg, 0);
    ctx.flow_input.choice_buttons = &[(0, (1, 1)), (2, (2, 2))];
    ctx.event_decision = Some(&unknown);
    assert!(matches!(action(&ctx), ActionIntent::Stop { reason } if reason == "event choice unknown"));
}

#[test]
fn unsupported_pauses_and_uaf_uses_shared_prep() {
    let g = game(Uaf);
    let cfg = AppConfig::default();
    let prep = screen(PrepScenario);
    let mut ctx = ScenarioContext::new(&g, &prep, &cfg, 0);
    ctx.prep.scenario_button = Some((1, 7));
    tapped(action(&ctx), (1, 7));
    let unsupported = game(Unsupported);
    ctx.game = &unsupported;
    assert!(matches!(action(&ctx), ActionIntent::Stop { reason } if reason == "unsupported scenario"));
}

#[test]
fn watchdog_tracks_progress_across_prep_and_uaf_and_holds_pause_until_resume() {
    let (g, prep, mut cfg) = (game(Uaf), screen(PrepConfirm), AppConfig::default());
    cfg.ops.auto_relaunch_game = false;
    let mut ctx = ScenarioContext::new(&g, &prep, &cfg, 0);
    let mut router = router();
    ctx.now_ms = 100;
    ctx.prep.confirm_button = Some((2, 4));
    tapped(router.decide(&ctx).intent, (2, 4));
    let unstable = ScreenSnapshot { stable: false, ..screen(Home) };
    ctx.screen = &unstable;
    ctx.now_ms += 10;
    let decision = router.decide(&ctx);
    assert_eq!(decision.stall.level, StallLevel::Minor);
    assert!(matches!(decision.intent, ActionIntent::Wait { .. }));
    ctx.now_ms += 30;
    ctx.downloading = true;
    assert_eq!(router.decide(&ctx).stall.level, StallLevel::Healthy);
    ctx.downloading = false;
    assert!(matches!(router.decide(&ctx).intent, ActionIntent::Stop { .. }));
    ctx.screen = &prep;
    assert!(matches!(router.decide(&ctx).intent, ActionIntent::Stop { .. }));
    router.resume(ctx.now_ms);
    tapped(router.decide(&ctx).intent, (2, 4));
    for (fresh, lease) in [(false, InputLease::Auto), (true, InputLease::HudReadOnly)] {
        let observed = CommittedSnapshot { fresh, input_lease: lease, ..g.clone() };
        let mut blocked = ScenarioContext::new(&observed, &prep, &cfg, ctx.now_ms);
        blocked.prep.confirm_button = Some((2, 4));
        assert!(matches!(router.decide(&blocked).intent, ActionIntent::Wait { .. }));
    }
}

fn swipe() -> ListSwipe {
    ListSwipe { from: (8, 90), to: (8, 20), duration_ms: 300 }
}

#[test]
fn an_open_deck_row_is_chosen_by_the_borrow_settings() {
    let cfg = PrepConfig { require_mlb_friend: true, prefer_friend_only: true, ..Default::default() };
    let mut obs = PrepObservation::default();
    for (mlb, is_friend, x) in [(false, true, 1), (true, false, 2), (true, true, 3)] {
        obs.observed_friend_supports.push(FriendSupport { card_id: None, mlb, is_friend, already_in_deck: false, target: (x, 1), selected: x == 1 });
    }
    tapped(PrepFlow::decide(PrepDeck, &cfg, &obs, 12), (3, 1));
}

#[test]
fn a_kept_deck_fills_an_empty_slot_by_the_borrow_settings() {
    let cfg = PrepConfig { preserve_current_parents_and_deck: true, borrow_card_id: Some(30149), deck_preset: Some(4), require_mlb_friend: true, ..Default::default() };
    let (mut filter, mut state) = (LegacyFilterState::default(), PrepDeckState::default());
    let mut step = |frame_id, obs: PrepObservation| {
        let intent = PrepFlow::decide_with_state(PrepDeck, &cfg, &PrepObservation { frame_id, ..obs }, 0, &mut filter, &mut state);
        state.note_dispatched(frame_id, &intent);
        intent
    };
    tapped(step(1, PrepObservation { friend_slot_empty: true, friend_slot_button: Some((5, 5)), confirm_button: Some((9, 9)), ..Default::default() }), (5, 5));
    let row = |id, target, selected| FriendSupport { card_id: Some(id), mlb: true, is_friend: false, already_in_deck: false, target, selected };
    let list = |selected| PrepObservation { friend_picker_open: true, confirm_button: Some((7, 7)),
        observed_friend_supports: vec![row(30001, (1, 1), false), row(30149, (2, 2), selected)], ..Default::default() };
    tapped(step(2, list(false)), (2, 2));
    tapped(step(3, list(true)), (7, 7));
    tapped(step(4, PrepObservation { friend_slot_button: Some((5, 5)), confirm_button: Some((9, 9)), ..Default::default() }), (9, 9));
}

#[test]
fn event_settings_follow_fresh_controls() {
    let cfg = PrepConfig { double_tp_event: true, time_saver_mode: true, event_difficulty_tier: 3, ..Default::default() };
    let mut obs = PrepObservation { double_tp: Some(PrepToggle { enabled: false, button: (1, 1) }),
        time_saver: Some(PrepToggle { enabled: false, button: (2, 2) }), scenario_button: Some((4, 4)), ..Default::default() };
    let next = |o: &_| PrepFlow::decide(PrepScenario, &cfg, o, 0);
    tapped(next(&obs), (1, 1));
    obs.double_tp.as_mut().unwrap().enabled = true;
    tapped(next(&obs), (2, 2));
    obs.time_saver.as_mut().unwrap().enabled = true;
    tapped(next(&obs), (4, 4));
}

#[test]
fn the_crane_game_and_the_stops_of_the_settings_are_left_to_the_player() {
    let mut cfg = AppConfig::default();
    cfg.prep.stop_before_skills = true;
    cfg.prep.stop_before_factors = true;
    {
        let scenario = uma_core::ScenarioKind::Uaf;
        let (g, s) = (game(scenario), screen(CraneGame));
        assert!(matches!(action(&ScenarioContext::new(&g, &s, &cfg, 0)), ActionIntent::Stop { .. }));
        for scene in [SkillPurchase, SkillEvolution, FactorResult, FactorConfirm] {
            assert!(matches!(action(&ScenarioContext::new(&g, &screen(scene), &cfg, 0)), ActionIntent::Stop { .. }));
        }
    }
}

#[path = "scenarios_and_prep/skills_and_factors.rs"]
mod skills_and_factors;
