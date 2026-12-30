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
fn every_real_forecast_survives_missing_actions_and_an_old_checkpoint() {
    let mut v = VisionCareerTracker::default();
    v.log = serde_json::from_value(serde_json::json!({
        "luck": [{"turn": 14, "total": 72, "joined": true}]
    })).unwrap();
    let mut absent = decision(999.);
    absent.forecast = None;
    v.forecast(&input(15), "target", &absent);
    for turn in 16..=21 {
        v.forecast(&input(turn), "target", &decision(30000.6 + f64::from(turn)));
        v.forecast(&input(turn), "target", &decision(123.));
    }
    assert_eq!(v.log.luck.len(), 7);
    assert_eq!(v.log.luck[0].projected_score, None);
    for point in &v.log.luck[1..] {
        assert_eq!(point.projected_score, Some(30001 + i32::from(point.turn)));
        assert_eq!(point.total, 72);
        assert!(!point.joined);
    }
    let saved = serde_json::to_string(&v.log).unwrap();
    let restored: CareerLog = serde_json::from_str(&saved).unwrap();
    assert_eq!(restored, v.log);
    assert!(!saved.contains("gains") && !saved.contains("objective"));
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
            LuckPoint {turn: 9, projected_score: Some(1000), total: 0, joined: false, gap: None},
            LuckPoint {turn: 10, projected_score: Some(1100), total: expected, joined: true, gap: None},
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
        assert_eq!(v.log.luck.last(), Some(&LuckPoint {
            turn: 5, projected_score: Some(12000), total: 0, joined: false, gap: Some(gap),
        }));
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
    assert_eq!(v.log.luck.last(), Some(&LuckPoint {
        turn: 13, projected_score: Some(1930), total: -90, joined: true, gap: None,
    }));
    v.luck.advance(13, 16, &v.uaf.history);
    v.forecast(&input(16), "a", &decision(3000.));
    assert_eq!(v.log.luck.last(), Some(&LuckPoint {
        turn: 16, projected_score: Some(3000), total: -90, joined: false, gap: Some(LuckGap::Interrupted),
    }));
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
    assert_eq!(v.log.luck.iter().map(|p| p.projected_score).collect::<Vec<_>>(), [Some(1000), Some(1005), Some(1015)]);
}

#[test]
fn the_forecast_credits_only_spending_absent_from_its_skill_balance() {
    for fresh in [false, true] {
        let mut v = VisionCareerTracker::default();
        v.log.manual_spent = 829;
        let mut page = uma_vision::VisionTurnObservation { turn: Some(67), skill_pt: Some(1643), ..Default::default() };
        v.luck.read_result(67, &page, [None; 3], false, &v.log);
        // An empty cart proves the purchase. A zero printed in the shop
        // can still be unreadable in the lobby and on all five trainings.
        v.log.manual_spent += 1643;
        page.skill_pt = fresh.then_some(0);
        v.luck.read_result(67, &page, [None; 3], false, &v.log);
        let mut board = input(67);
        board.skill_pt = if fresh { Some(0) } else { Some(1643) };
        let value = 26000. + f64::from(board.skill_pt.unwrap()) * 2.02;
        v.forecast(&board, "target", &decision(value));
        let projected = (26000_f64 + 2472. * 2.02).round() as i32;
        assert_eq!(v.log.luck[0].projected_score, Some(projected));
        assert_eq!(v.log.spent(), 2472);
        v.uaf.history.consultations_remaining = Some(3);
        v.uaf.history.pending_action = Some(PendingUafAction { turn1: 67, kind: Kind::Rest });
        v.luck.advance(67, 68, &v.uaf.history);
        board.turn = 68;
        board.skill_pt = Some(40);
        v.forecast(&board, "target", &decision(26080.8));
        assert_eq!(v.log.luck[1].projected_score, Some(projected + 81));
        assert_eq!(v.log.luck[1].gap, None);
        assert_eq!(v.log.luck[1].total, 81);
        board.turn = 69;
        board.skill_pt = Some(1643);
        v.forecast(&board, "target", &decision(30000.));
        assert_eq!(v.log.luck[2].projected_score, Some(projected + 4000));
    }
}

#[test]
fn daily_scores_are_scoped_to_finished_careers_and_the_beijing_date() {
    let mut archive = Archive::default();
    let mut report = CareerReport {
        number: Some(1), trainee_id: None, elapsed_ms: None, first_turn: Some(1), skills: vec![], skill_spent: None,
        finished_ms: 15 * 3_600_000, stats: None, factors: None,
        luck: vec![
            LuckPoint { turn: 1, projected_score: None, total: 0, joined: false, gap: None },
            LuckPoint { turn: 2, projected_score: Some(24000), total: 22, joined: true, gap: None },
        ],
    };
    archive.finish("a", report.clone());
    report.luck[1].total = -17;
    archive.finish("a", report.clone());
    report.luck[0].turn = 22;
    report.luck[1] = LuckPoint { turn: 23, projected_score: Some(24580), total: 580, joined: true, gap: None };
    archive.finish("a", report.clone());
    assert_eq!(archive.today("a", report.finished_ms), Some([-17, 22]));
    assert_eq!(archive.today("b", report.finished_ms), None);
    assert_eq!(archive.today("a", 16 * 3_600_000), None);
    let saved = serde_json::to_vec(&archive).unwrap();
    let again: Archive = serde_json::from_slice(&saved).unwrap();
    assert_eq!(again.last.unwrap().luck, report.luck);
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

#[derive(Clone, Copy)]
enum ShopFrame {
    Empty(Option<u32>),
    Staged(u32),
    Price(u32, u32),
    Learned,
    Cancel,
    Leave,
    NextTurn,
    RestartFollow,
    NewRun,
}

fn follow_shop(frames: &[ShopFrame]) -> CareerLog {
    use crate::{ObservedControls, vision_skill_shop::{SkillModal, opt_tests::{bar_shop, opt_catalog}}};
    use ShopFrame::*;
    let cfg = uma_core::AppConfig::default();
    let service = crate::EngineService::new(cfg.clone());
    let mut id = service.commit_vision(crate::runtime_tests::proposal("shop")).unwrap().identity;
    service.capture_state.write().unwrap().connected = true;
    service.set_follow_enabled(true).unwrap();
    let mut rt = service.runtime.lock().unwrap();
    rt.catalog = Some(std::sync::Arc::new(opt_catalog()));
    let mut turn = 31;
    for &frame in frames {
        let mut c = ObservedControls::default();
        let mut scene = SceneId::SkillPurchase;
        match frame {
            Empty(balance) => {
                let mut shop = bar_shop(100, vec![], Default::default(), None);
                shop.skill_pt = balance;
                c.skill_shop = Some(shop);
                c.skill_cart_empty = true;
            }
            Staged(sp) => c.skill_shop = Some(bar_shop(sp, vec![], Default::default(), Some((40, 120)))),
            Price(before, after) => c.skill_modal = Some(SkillModal::Checkout {
                before, after, labels: vec!["王牌较量".into()],
            }),
            Learned => c.skill_acquired_close = Some((45, 104)),
            Cancel => c.dismiss_notice = Some((20, 145)),
            Leave => scene = SceneId::CultivationLobby,
            NextTurn => turn += 1,
            RestartFollow => {
                drop(rt);
                service.set_follow_enabled(false).unwrap();
                service.set_follow_enabled(true).unwrap();
                rt = service.runtime.lock().unwrap();
                continue;
            }
            NewRun => id.source_epoch = SourceEpoch(id.source_epoch.0 + 1),
        }
        let v = &mut rt.vision_tracker;
        id.run_id = v.resolve_run_id(id.source_epoch, ScenarioKind::Uaf, scene, Some(turn));
        if v.bundle.as_ref().is_none_or(|b| b.turn != turn) {
            let page = ObservedControls {
                hud_turn: Some(uma_vision::VisionTurnObservation { turn: Some(turn), ..Default::default() }),
                ..Default::default()
            };
            v.observe_frame(&id.instance_id, id.source_epoch, &id.run_id, ScenarioKind::Uaf, scene, &page);
        }
        rt.follow_result(&id, scene, &c, &cfg, false, None);
    }
    rt.vision_tracker.log.clone()
}

#[test]
fn follow_shop_without_a_readable_quote_needs_a_notice_and_matching_balances() {
    use ShopFrame::*;
    for (before, after) in [(888, 59), (1643, 0)] {
        let log = follow_shop(&[
            Empty(Some(before)), Staged(81), Staged(after), Learned, Learned,
            Empty(None), Empty(Some(after)), Empty(Some(after)),
        ]);
        assert_eq!(log.spent(), before - after);
        assert!(log.skills.is_empty(), "a total cannot identify the skills");
    }
    let log = follow_shop(&[Empty(Some(500)), Staged(140), Price(500, 140), Learned,
        Empty(Some(140)), Empty(Some(140)), Staged(10), Learned, Empty(Some(10))]);
    assert_eq!(log.spent(), 490);
    assert_eq!(log.skills, [LearnedSkill { id: 201901, cost: None }]);
    let log = follow_shop(&[Empty(Some(500)), Staged(140), Learned, Empty(Some(140)),
        Staged(10), RestartFollow, Learned, Empty(Some(10))]);
    assert_eq!(log.spent(), 360, "ending follow forgets only the pending purchase");
}

#[test]
fn follow_shop_never_guesses_a_spend_from_a_cart_or_another_visit() {
    use ShopFrame::*;
    let start = Empty(Some(500));
    let end = Empty(Some(140));
    for frames in [
        vec![Staged(140), Learned, end],
        vec![start, Staged(140), Learned, Empty(None)],
        vec![start, Staged(140), Cancel, end],
        vec![start, Staged(140), Learned, start, end],
        vec![start, Staged(140), Learned, Empty(Some(150))],
        vec![start, Staged(140), Price(500, 150), Learned, end],
        vec![start, Staged(140), Price(600, 140), Learned, end],
        vec![end, Staged(500), Learned, start],
    ] {
        assert_eq!(follow_shop(&frames).spent(), 0);
    }
    for cut in [Leave, NextTurn, NewRun, RestartFollow] {
        assert_eq!(follow_shop(&[start, Staged(140), Learned, cut, end]).spent(), 0);
        assert_eq!(follow_shop(&[start, Staged(140), cut, Learned, end]).spent(), 0);
    }
}

#[test]
fn consecutive_purchases_join_only_at_the_same_balance() {
    use ShopFrame::*;
    for first in [true, false] {
        for second in [true, false] {
            for middle in [Some(Empty(Some(320))), Some(Empty(None)), None] {
                let mut frames = vec![Empty(Some(500)), Staged(320)];
                frames.extend(first.then_some(Price(500, 320)));
                frames.extend([Learned, Learned]);
                frames.extend(middle);
                frames.push(Staged(160));
                frames.extend(second.then_some(Price(320, 160)));
                frames.extend([Learned, Learned, Empty(Some(160)), Empty(Some(160))]);
                let log = follow_shop(&frames);
                assert_eq!(log.spent(), 340);
                assert_eq!(log.skills.len(), usize::from(first) + usize::from(second));
            }
        }
    }
    let first = [Empty(Some(500)), Staged(320), Price(500, 320), Learned];
    for cut in [Leave, NextTurn, NewRun, RestartFollow] {
        let mut frames = first.to_vec();
        frames.extend([cut, Staged(160), Learned, Empty(Some(160))]);
        assert_eq!(follow_shop(&frames).spent(), 0);
    }
    let mut conflict = first.to_vec();
    conflict.extend([Staged(160), Price(330, 160), Learned, Empty(Some(160))]);
    assert_eq!(follow_shop(&conflict).spent(), 0);
    let mut cancelled = first.to_vec();
    cancelled.extend([Staged(160), Price(320, 160), Cancel, Empty(Some(320))]);
    assert_eq!(follow_shop(&cancelled).spent(), 180);
}
