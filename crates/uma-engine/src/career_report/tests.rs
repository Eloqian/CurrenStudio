use super::*;
use crate::vision_uaf_state::{PendingUafAction, PendingUafActionKind as Kind};
use uma_brain::{UafDecision, UafDecisionSource, UafTurnInput, uaf_search::UafForecast};
use uma_core::{ScenarioKind, SourceEpoch, UafAction, UafConsultationKind as Swap, UafSportColor as C};

const COLOURS: [C; 5] = [C::Blue, C::Red, C::Red, C::Blue, C::Yellow];
fn train(swap: Swap, slot: u8) -> UafAction { UafAction::Train { consultation: swap, slot } }

fn input(turn: u16) -> UafTurnInput {
    let mut b = UafTurnInput { turn, skill_pt: Some(400), ..Default::default() };
    b.state.training_colors = COLOURS.map(Some);
    b.state.consultations_remaining = Some(3);
    b.is_racing_turn[11] = true;
    b
}

fn decision(baseline: f64) -> UafDecision {
    let forecast = UafForecast {
        baseline,
        gains: vec![
            (train(Swap::None, 0), -25.0), (train(Swap::RedToBlue, 0), 44.0),
            (train(Swap::AllToYellow, 0), 90.0), (UafAction::Rest, 0.0), (UafAction::Outing, -20.0),
        ],
    };
    UafDecision {
        forecast: Some(forecast),
        action: train(Swap::AllToYellow, 0),
        source: UafDecisionSource::Search { revision: "r9".into(), rollouts: 20 },
        value_mean: 0., value_stdev: 0., value: 0., top_candidates: Vec::new(), elapsed_ms: 0.,
    }
}

fn played(tracker: &mut VisionCareerTracker, turn: u16, slot: u8, colors: [C; 5], left: u8) {
    let history = &mut tracker.uaf.history;
    history.consultations_remaining = Some(left);
    history.pending_action = Some(PendingUafAction {
        turn1: turn,
        kind: Kind::Train {
            slot, color: Some(colors[usize::from(slot)]), training_colors: colors.map(Some),
            level_gains: [None;5], fail_rate: None, stat_before: None, friend_on_tile: None,
        },
    });
    tracker.luck.advance(turn, turn+1, history);
}

#[test]
fn gain_is_for_the_actual_action_and_swaps_are_part_of_that_action() {
    for (colors, left, expected) in [
        (COLOURS, 3, 125),
        ([C::Blue, C::Blue, C::Blue, C::Blue, C::Yellow], 2, 56),
        ([C::Yellow; 5], 1, 10),
    ] {
        let mut v = VisionCareerTracker::default();
        v.forecast(&input(9), "one", &decision(1000.));
        let mut swapped = input(9);
        swapped.state.training_colors = colors.map(Some);
        swapped.state.consultations_remaining = Some(left);
        v.forecast(&swapped, "one", &decision(1100.));
        played(&mut v, 9, 0, colors, left);
        // Training payment can be reconciled after the HUD has already advanced.
        v.record_receipt(ConsumableKind::CommitTraining, "turn-9-action-0", true);
        v.forecast(&input(10), "one", &decision(1100.));
        v.forecast(&input(10), "one", &decision(1110.));
        assert_eq!(v.log.luck, [
            LuckPoint {turn: 9, total: 0, joined: false, gap: None},
            LuckPoint {turn: 10, total: expected, joined: true, gap: None},
        ]);
    }
}

#[test]
fn a_missed_tap_an_unknown_action_or_a_new_goal_breaks_the_line() {
    for (slot, applied, objective, gap) in [
        (0, false, "a", LuckGap::ResultUnread),
        (1, true, "a", LuckGap::ActionNotEvaluated),
        (0, true, "b", LuckGap::ObjectiveChanged),
    ] {
        let mut v = VisionCareerTracker::default();
        v.forecast(&input(4), "a", &decision(3000.));
        played(&mut v, 4, slot, COLOURS, 3);
        v.record_receipt(ConsumableKind::CommitTraining, &format!("turn-4-action-{slot}"), applied);
        v.forecast(&input(5), objective, &decision(12000.));
        assert_eq!(v.log.luck.last(), Some(&LuckPoint { turn: 5, total: 0, joined: false, gap: Some(gap) }));
    }
}

#[test]
fn a_race_between_decisions_is_not_an_extra_decision() {
    let mut v = VisionCareerTracker::default();
    v.forecast(&input(11), "a", &decision(2020.));
    v.uaf.history.consultations_remaining = Some(3);
    v.uaf.history.pending_action = Some(PendingUafAction { turn1: 11, kind: Kind::Rest });
    v.luck.advance(11, 12, &v.uaf.history);
    v.uaf.history.pending_action = Some(PendingUafAction { turn1: 12, kind: Kind::ObservedRace });
    v.luck.advance(12, 13, &v.uaf.history);
    v.forecast(&input(13), "a", &decision(1930.));
    assert_eq!(v.log.luck.last(), Some(&LuckPoint { turn: 13, total: -90, joined: true, gap: None }));
    v.luck.advance(13, 16, &v.uaf.history);
    v.forecast(&input(16), "a", &decision(3000.));
    assert_eq!(v.log.luck.last(), Some(&LuckPoint { turn: 16, total: -90, joined: false, gap: Some(LuckGap::Interrupted) }));
}

#[test]
fn only_settled_skills_of_this_career_offset_the_change() {
    let mut v = VisionCareerTracker::default();
    let owner = v.resolve_run_id(SourceEpoch(1), ScenarioKind::Uaf, SceneId::Training, Some(1));
    v.forecast(&input(1), "a", &decision(1000.));
    v.uaf.history.consultations_remaining = Some(3);
    v.uaf.history.pending_action = Some(PendingUafAction { turn1: 1, kind: Kind::Rest });
    v.luck.advance(1, 2, &v.uaf.history);
    let key = format!("vision-skill-buy-{owner}-2-r0-batch20:160,31:40-sp420");
    let buy = ConsumableKind::PurchaseSkill;
    v.record_receipt(buy, "evolve-20", true);
    v.record_receipt(buy, "vision-skill-buy-other-2-r0-batch20:160-sp420", true);
    v.record_receipt(buy, &key, false);
    assert!(v.log.skills.is_empty());
    v.record_receipt(buy, &key, true);
    let hud = uma_vision::VisionTurnObservation { turn: Some(2), skill_pt: Some(220), ..Default::default() };
    for _ in 0..2 { v.luck.read_result(2, &hud, [None;3], false, &v.log); }
    let mut next = input(2);
    next.skill_pt = Some(220);
    v.forecast(&next, "a", &decision(601.));
    assert_eq!(v.log.spent(), 200);
    assert_eq!(v.log.luck.last().unwrap().total, 5);
    v.uaf.history.pending_action = Some(PendingUafAction { turn1: 2, kind: Kind::Rest });
    v.luck.advance(2, 3, &v.uaf.history);
    v.forecast(&input(3), "a", &decision(611.));
    assert_eq!(v.log.luck.last().unwrap().total, 15);
}

#[test]
fn daily_scores_are_scoped_to_finished_careers_and_the_beijing_date() {
    let mut archive = Archive::default();
    let mut report = CareerReport {
        number: Some(1), trainee_id: None, elapsed_ms: None, first_turn: Some(1), skills: vec![], skill_spent: None,
        finished_ms: 15 * 3_600_000, stats: None, factors: None,
        luck: vec![LuckPoint { turn: 1, total: 0, joined: false, gap: None }, LuckPoint { turn: 2, total: 22, joined: true, gap: None }],
    };
    archive.finish("a", report.clone());
    report.luck[1].total = -17;
    archive.finish("a", report.clone());
    report.luck[0].turn = 22;
    report.luck[1] = LuckPoint { turn: 23, total: 580, joined: true, gap: None };
    archive.finish("a", report.clone());
    assert_eq!(archive.today("a", report.finished_ms), Some([-17, 22]));
    assert_eq!(archive.today("b", report.finished_ms), None);
    assert_eq!(archive.today("a", 16 * 3_600_000), None);
    let saved = serde_json::to_vec(&archive).unwrap();
    let again: Archive = serde_json::from_slice(&saved).unwrap();
    assert_eq!(again.last.unwrap().luck[1].total, 580);
    let mut old: serde_json::Value = serde_json::from_slice(&saved).unwrap();
    assert!(old["last"]["luck"][0].get("gap").is_none());
    old["last"]["luck"][1] = serde_json::json!({"turn":23,"total":0,"joined":false,"gap":"future_reason"});
    let future: Archive = serde_json::from_value(old).unwrap();
    assert_eq!(future.last.unwrap().luck[1].gap, Some(LuckGap::Unknown));
}

#[test]
fn a_completed_report_survives_reconnect_but_stays_with_its_instance() {
    let cfg = uma_core::AppConfig::default();
    let service = crate::EngineService::new(cfg.clone());
    let game = service.commit_vision(crate::runtime_tests::proposal("finish")).unwrap();
    {
        let mut rt = service.runtime.lock().unwrap();
        rt.finish_report(&game.identity, Some(1), Some(101601), Some([1100; 5]), None);
    }
    service.reset_capture_instance(&cfg);
    let first = service.snapshot().career.previous.unwrap();
    assert_eq!(first.trainee_id, Some(101601));
    assert_eq!(first.stats, Some([1100; 5]));
    assert!(service.runtime.lock().unwrap().career_view("another", SceneId::Home).previous.is_none());
}

#[test]
fn watching_the_end_needs_both_the_kept_page_and_home_and_does_not_count_a_batch() {
    let cfg = uma_core::AppConfig::default();
    let service = crate::EngineService::new(cfg.clone());
    let mut game = service.commit_vision(crate::runtime_tests::proposal("follow")).unwrap();
    let mut rt = service.runtime.lock().unwrap();
    game.identity.run_id = rt.vision_tracker.resolve_run_id(
        game.identity.source_epoch, ScenarioKind::Uaf, SceneId::Training, Some(60),
    );
    let observe = |rt: &mut RuntimeController, scene, kept| {
        rt.follow_result(&game.identity, scene, &Default::default(), &cfg, kept, kept.then_some([900;5]));
    };
    observe(&mut rt, SceneId::FactorConfirm, false);
    observe(&mut rt, SceneId::Home, false);
    assert!(rt.parity.archive.last.is_none());
    observe(&mut rt, SceneId::FactorResult, false);
    observe(&mut rt, SceneId::SystemModal, true);
    assert!(rt.parity.archive.last.is_none());
    observe(&mut rt, SceneId::Home, false);
    let report = rt.parity.archive.last.as_ref().unwrap();
    assert_eq!(report.stats, Some([900; 5]));
    assert_eq!(report.number, None);
    assert!(report.factors.is_none());
    assert_eq!(rt.router.completed_runs(), 0);
}

#[test]
fn following_does_not_keep_a_choice_the_player_backed_out_of() {
    use crate::ObservedControls;
    use uma_vision::{ObservedFactorScreen, UniversalScreenHit, factor_scan::FactorViewport};
    let cfg = uma_core::AppConfig::default();
    let service = crate::EngineService::new(cfg.clone());
    let mut game = service.commit_vision(crate::runtime_tests::proposal("follow")).unwrap();
    let mut rt = service.runtime.lock().unwrap();
    game.identity.run_id = rt.vision_tracker.resolve_run_id(
        game.identity.source_epoch, ScenarioKind::Uaf, SceneId::Training, Some(78),
    );
    let see = |rt: &mut RuntimeController, scene, index| {
        let page = ObservedFactorScreen {
            blue_stat: Some(0), blue_stars: 1, red_tag: Some("mile".into()), red_stars: 2,
            carousel_count: Some(2), carousel_index: Some(index),
            viewport: FactorViewport { at_top: Some(true), at_bottom: Some(true), ..Default::default() },
            ..Default::default()
        };
        let controls = ObservedControls {
            factor_screen: Some(page),
            factor_modal: (scene == SceneId::FactorConfirm).then_some(
                UniversalScreenHit::FactorConfirmAccept { tap: (1,2), cancel: (3,4), tag: 4 }),
            ..Default::default()
        };
        rt.follow_result(&game.identity, scene, &controls, &cfg, false, None);
    };
    see(&mut rt, SceneId::FactorResult, 0);
    see(&mut rt, SceneId::FactorConfirm, 0);
    see(&mut rt, SceneId::FactorResult, 0);
    assert!(rt.vision_tracker.passive.accepted.is_some());
    see(&mut rt, SceneId::FactorResult, 1);
    assert!(rt.vision_tracker.passive.accepted.is_none());
    see(&mut rt, SceneId::FactorConfirm, 1);
    rt.follow_result(&game.identity, SceneId::SystemModal, &Default::default(), &cfg, true, None);
    rt.follow_result(&game.identity, SceneId::Home, &Default::default(), &cfg, false, None);
    assert_eq!(rt.parity.archive.last.as_ref().unwrap().factors.as_ref().unwrap().chosen, 1);
}
