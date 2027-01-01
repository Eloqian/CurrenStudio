//! Deterministic search replies, with the installed CPU network validating each board.
use super::*;
use std::sync::Mutex;
use uma_brain::{UafSearch, UafSearchReply, UafSearchRequest, UafSolver};
use uma_core::AppConfig;

#[derive(Debug, Default)]
struct Replies(Mutex<Vec<UafSearchRequest>>);

impl UafSearch for Replies {
    fn revision(&self) -> &str { "r9" }

    fn poll(&self, request: &UafSearchRequest) -> Option<Result<UafSearchReply, String>> {
        let mut sent = self.0.lock().unwrap();
        if sent.last() != Some(request) {
            sent.push(request.clone());
            return None;
        }
        Some(Ok(UafSearchReply {
            action: 50, behind: vec![(50, 0.)], race_loss: None, forecast: None, rollouts: 1, elapsed_ms: 1,
        }))
    }
}

fn solver(search: &Arc<Replies>) -> Arc<UafSolver> {
    let dir = std::path::PathBuf::from(std::env::var_os("CURREN_DATA_DIR").unwrap());
    let model = UafSolver::load(&dir.join("resources/models").join(crate::UAF_MODEL_FILENAME),
        Some(&dir.join("sidecars/onnxruntime.dll")), crate::UafOnnxProvider::Cpu);
    assert!(model.has_model(), "{:?}", model.missing_model());
    Arc::new(model.with_search(search.clone()))
}

#[test]
#[ignore = "needs the offline R9 installation and its CPU runtime"]
fn one_pixel_of_hud_motion_does_not_restart_the_two_searches() {
    let cfg = AppConfig::default();
    let (mut rt, game, _) = joined_late(26, &cfg);
    let search = Arc::new(Replies::default());
    let solver = solver(&search);
    for (fill, tier) in [(171., UAF_SEARCHING), (172., UAF_SEARCHING), (171., comparison::TIER)] {
        let controls = ObservedControls {
            hud_turn: Some(VisionTurnObservation {
                turn: Some(26), vital_pct: Some(fill * 100. / 339.), observed_max_vital: Some(120), ..Default::default()
            }), ..Default::default()
        };
        rt.vision_tracker.observe_frame(&game.identity.instance_id, game.identity.source_epoch, &game.identity.run_id,
            game.scenario, SceneId::CultivationLobby, &controls);
        let b = rt.vision_tracker.bundle.as_ref().unwrap();
        assert_eq!(b.lobby_vital, Some(61));
        assert_eq!(b.vital_pct_rounded(), Some(if fill == 171. { 50 } else { 51 }));
        let (status, _) = materialize_vision_solve(Some(&solver), &mut rt, &game, &cfg).unwrap();
        assert_eq!(status.solver_tier, tier);
    }
    assert_eq!(search.0.lock().unwrap().len(), 2);
}

#[test]
#[ignore = "needs the offline R9 installation and its CPU runtime"]
fn four_cases_renew_the_budget_only_when_more_answers_are_ready() {
    let cfg = AppConfig::default();
    let (mut rt, game, _) = joined_late(56, &cfg);
    let search = Arc::new(Replies::default());
    let solver = solver(&search);
    let limit = crate::uaf_search_process::ANSWER_LIMIT_MS;
    let step = |rt: &mut RuntimeController| {
        rt.vision_tracker.uaf.reading.search_ms = limit;
        let (status, _) = materialize_vision_solve(Some(&solver), rt, &game, &cfg).unwrap();
        assert_eq!(status.solver_tier, UAF_SEARCHING);
        rt.vision_tracker.uaf.reading.search_ms
    };
    assert_eq!(step(&mut rt), limit);
    assert_eq!(step(&mut rt), 0);
    // Leave the second question pending for another poll.
    search.0.lock().unwrap().clear();
    assert_eq!(step(&mut rt), limit);
    for points in [121, 120, 121] {
        rt.vision_tracker.bundle.as_mut().unwrap().skill_pt = Some(points);
        assert_eq!(step(&mut rt), limit);
        assert_eq!(step(&mut rt), limit, "replaying the first result is not progress");
    }
    assert_eq!(step(&mut rt), 0);
    assert_eq!(step(&mut rt), 0);
    let (status, _) = materialize_vision_solve(Some(&solver), &mut rt, &game, &cfg).unwrap();
    assert_eq!(status.solver_tier, comparison::TIER);
}

#[test]
#[ignore = "needs the offline R9 installation and its CPU runtime"]
fn a_replacement_solver_must_answer_every_case_itself() {
    let cfg = AppConfig::default();
    let (mut rt, game, _) = joined_late(26, &cfg);
    let first = solver(&Arc::default());
    let next = Arc::new(Replies::default());
    let second = solver(&next);
    let mut ask = |s: &Arc<UafSolver>| materialize_vision_solve(Some(s), &mut rt, &game, &cfg).unwrap().0.solver_tier;
    assert_eq!(ask(&first), UAF_SEARCHING);
    assert_eq!(ask(&Arc::clone(&first)), UAF_SEARCHING);
    drop(first);
    assert_eq!(ask(&second), UAF_SEARCHING);
    assert_eq!(ask(&second), UAF_SEARCHING);
    assert_eq!(ask(&second), comparison::TIER);
    assert_eq!(next.0.lock().unwrap().len(), 2);
}

#[test]
#[ignore = "needs the offline R9 installation and its CPU runtime"]
fn changes_to_the_board_goal_or_settings_discard_completed_answers() {
    let mut cfg = AppConfig::default();
    let (mut rt, game, _) = joined_late(26, &cfg);
    let solver = solver(&Arc::default());
    let check = |rt: &mut RuntimeController, cfg: &AppConfig| {
        for tier in [UAF_SEARCHING, UAF_SEARCHING, comparison::TIER] {
            let (status, _) = materialize_vision_solve(Some(&solver), rt, &game, cfg).unwrap();
            assert_eq!(status.solver_tier, tier);
        }
        rt.vision_tracker.uaf.reading.decided = None;
    };
    check(&mut rt, &cfg);
    rt.vision_tracker.bundle.as_mut().unwrap().lobby_vital = Some(99);
    check(&mut rt, &cfg);
    rt.vision_tracker.bundle.as_mut().unwrap().conditions.as_mut().unwrap().positive = true;
    check(&mut rt, &cfg);
    rt.vision_tracker.bundle.as_mut().unwrap().restriction = Some(uma_brain::TrainingRestriction::Only(2));
    check(&mut rt, &cfg);
    cfg.training.skill_pt_scale_pct = Some(135);
    check(&mut rt, &cfg);
    cfg.scenario_extras.uaf_search_threads = Some(1);
    check(&mut rt, &cfg);
}

#[test]
#[ignore = "needs the offline R9 installation and its CPU runtime"]
fn a_complete_board_is_searched_again_when_the_profile_changes() {
    let mut cfg = AppConfig::default();
    let (mut rt, game, _) = joined_late(26, &cfg);
    let (solver, models) = installed_solver();
    rt.vision_tracker.uaf.reading.search_ms = crate::uaf_search_process::ANSWER_LIMIT_MS;
    // The first tournament is now confirmed, with one loss in the fourth sport.
    rt.vision_tracker.uaf.history.win_history[0] = [[Some(true); 5]; 3];
    rt.vision_tracker.uaf.history.win_history[0][0][3] = Some(false);
    let mut solve = |profile| {
        cfg.scenario_extras.uaf_model = profile;
        solver.set_search(cfg.scenario_extras.uaf_search());
        let start = std::time::Instant::now();
        let mut ask = || materialize_vision_solve(Some(&solver), &mut rt, &game, &cfg).unwrap().0.solver_tier;
        assert_eq!(ask(), UAF_SEARCHING);
        loop {
            let tier = ask();
            if tier != UAF_SEARCHING {
                assert_eq!(tier, "uaf_nn");
                break;
            }
            assert!(start.elapsed().as_secs() < 45);
            std::thread::yield_now();
        }
        let reading = &mut rt.vision_tracker.uaf.reading;
        assert!(reading.comparison.is_none());
        assert_eq!(reading.search_ms, crate::uaf_search_process::ANSWER_LIMIT_MS);
        let decision = reading.decided.take().unwrap().decision;
        let uma_brain::UafDecisionSource::Search { rollouts, .. } = decision.source else { panic!() };
        rollouts
    };
    let fast = solve(uma_core::UafSearchProfile::Fast);
    assert!(solve(uma_core::UafSearchProfile::Full) > fast);
    drop(solver);
    let _ = std::fs::remove_dir_all(models);
}

/// Viewing each training is necessary. A tournament result no longer shown
/// by the game must not hold up the answer after the last preview.
#[test]
#[ignore = "needs the offline R9 installation and its CPU runtime"]
fn follow_waits_for_every_open_training_then_answers_with_missing_history() {
    use crate::follow::{FollowPhase, FollowSession};
    let cfg = AppConfig::default();
    for only in [None, Some(3)] {
        let (mut rt, game, mut page) = joined_late(26, &cfg);
        let search = Arc::new(Replies::default());
        let solver = solver(&search);
        let mut follow = FollowSession::default();
        let b = rt.vision_tracker.bundle.as_mut().unwrap();
        let mut tiles = std::mem::take(&mut b.tiles);
        if let Some(slot) = only {
            b.restriction = Some(uma_brain::TrainingRestriction::Only(slot));
            b.target_mask = 1 << slot;
        }
        b.swept_mask = 0;
        b.sweep_complete = false;
        let mask = b.target_mask;
        let mut observe = |rt: &mut RuntimeController, page: &ObservedControls| {
            follow.observe(rt, &game, SceneId::Training, page, &cfg, Some(&solver))
        };
        for slot in (0..5).filter(|i| mask & (1 << i) != 0) {
            let waiting = observe(&mut rt, &page);
            assert_eq!(waiting.status.phase, FollowPhase::Collecting);
            assert!(waiting.status.advice.is_none() && waiting.status.encounter_choices.is_none());
            assert!(waiting.advice.is_none() && search.0.lock().unwrap().is_empty());
            assert!(waiting.status.missing.iter().any(|m| m.blocking && m.code == "training_slot" && m.slot == Some(slot)));
            page.selected_training = Some(slot as i32);
            rt.vision_tracker.record_swept_tile(slot, tiles[slot].take().unwrap(), None, Default::default());
        }
        let wins = rt.vision_tracker.uaf.history.win_history;
        for phase in [FollowPhase::Searching, FollowPhase::Searching, FollowPhase::Ready] {
            let result = observe(&mut rt, &page);
            assert_eq!(result.status.phase, phase, "{:?}", result.status.missing);
            assert!(result.advice.is_none());
            if phase == FollowPhase::Ready {
                assert!(result.status.advice.unwrap().reasons.iter().any(|r| r.code == "history_comparison"));
            }
        }
        assert_eq!(search.0.lock().unwrap().len(), 2);
        assert_eq!(rt.vision_tracker.uaf.history.win_history, wins);
        assert!(rt.vision_tracker.log.luck.is_empty());

        let b = rt.vision_tracker.bundle.as_mut().unwrap();
        b.tiles[3] = None;
        b.swept_mask &= !(1 << 3);
        let new_reading = observe(&mut rt, &page);
        assert!(new_reading.status.advice.is_none() && new_reading.advice.is_none());
    }
}

#[test]
fn a_restored_turn_with_no_outing_list_has_a_bounded_comparison() {
    let cfg = AppConfig::default();
    for (turn, listed_elsewhere) in [(26, false), (26, true), (37, false)] {
        let (mut rt, _, _) = joined_late(turn, &cfg);
        let v = &mut rt.vision_tracker;
        let h = &mut v.uaf.history;
        h.friend_stage = Some(1);
        h.friend_outings_used = Some(0);
        v.uaf.before_restored_action = Some(Box::new(h.clone()));
        h.friend_badge = (turn != 37).then_some(listed_elsewhere);
        h.friend_unlisted = listed_elsewhere;
        let history = h.clone();
        assert!(v.friend_unproven(turn));
        let (input, needs) = v.assemble_uaf_input(&cfg.races, rt.catalog.as_deref(), rt.card_db.as_ref(), Default::default()).unwrap();
        assert!(needs.items.iter().any(|m| m.blocking && m.code == "friend_stage"));
        let plan = v.reading_plan(&needs.items, Some(turn), None);
        assert!(!plan.via_lobby() && !plan.header && plan.tiles == 0);
        let boards = v.history_cases(&input, &needs, rt.card_db.as_ref()).unwrap_or_else(|| panic!("{turn}: {needs:?}"));
        assert!(!boards.is_empty());
        for b in boards {
            assert!(b.unconfirmed_for_shared().is_empty() && b.friend.stage >= 1);
            assert!(b.friend.outings_used <= u8::from(turn == 37));
        }
        assert_eq!(v.uaf.history, history);
    }
}

#[test]
#[ignore = "needs the offline R9 installation and its CPU runtime"]
fn an_old_answer_is_not_offered_after_a_profile_or_solver_change_during_a_reread() {
    use crate::follow::{FollowPhase, FollowSession};
    let mut cfg = AppConfig::default();
    let (mut rt, game, page) = joined_late(26, &cfg);
    let search = Arc::new(Replies::default());
    let model = solver(&search);
    let other = solver(&Arc::default());
    for change in 0..5 {
        let mut follow = FollowSession::default();
        rt.vision_tracker.bundle.as_mut().unwrap().skill_pt = Some(120);
        search.0.lock().unwrap().clear();
        for phase in [FollowPhase::Searching, FollowPhase::Searching, FollowPhase::Ready] {
            let r = follow.observe(&mut rt, &game, SceneId::Training, &page, &cfg, Some(&model));
            assert_eq!(r.status.phase, phase);
            assert_eq!(r.status.advice.is_some(), phase == FollowPhase::Ready);
        }
        rt.vision_tracker.bundle.as_mut().unwrap().skill_pt = None;
        let mut active = Some(&model);
        match change {
            0 => {}
            1 => cfg.scenario_extras.uaf_search_threads = Some(1),
            2 => cfg.training.skill_pt_scale_pct = Some(135),
            3 => active = Some(&other),
            _ => active = None,
        }
        let r = follow.observe(&mut rt, &game, SceneId::Training, &page, &cfg, active);
        assert_eq!(r.status.phase, FollowPhase::Collecting);
        assert_eq!(r.status.advice.is_some(), change == 0, "change {change}");
        assert!(r.advice.is_none() && rt.vision_tracker.log.luck.is_empty());
    }
}

#[test]
fn impossible_blue_factors_require_a_new_hud_reading_not_an_empty_retry() {
    let cfg = AppConfig::default();
    let (mut rt, _, _) = joined_late(26, &cfg);
    let v = &mut rt.vision_tracker;
    let db = rt.card_db.as_ref();
    v.zhong_ma_blue = None;
    let caps = v.bundle.as_ref().unwrap().caps;
    let check = |v: &crate::vision_career::VisionCareerTracker| {
        v.assemble_uaf_input(&cfg.races, rt.catalog.as_deref(), db, Default::default()).unwrap()
    };
    v.bundle.as_mut().unwrap().caps[0] = Some(1701);
    let (input, needs) = check(v);
    assert!(v.history_cases(&input, &needs, db).is_none());
    assert!(needs.items.iter().any(|m| m.code == "stat_cap" && m.blocking));
    let plan = v.retry_plan(&needs).unwrap();
    assert!(plan.via_lobby() && plan.tiles == 0);
    v.bundle.as_mut().unwrap().caps = caps;
    let (input, needs) = check(v);
    assert!(v.history_cases(&input, &needs, db).is_some());
    assert_eq!(v.zhong_ma_blue, None);
}

#[test]
fn a_missing_name_cannot_turn_three_outings_into_five_in_one_turn() {
    let cfg = AppConfig::default();
    let (mut rt, _, _) = joined_late(26, &cfg);
    let v = &mut rt.vision_tracker;
    v.deck_slots[1].as_mut().unwrap().card_id = Some(30137);
    let h = &mut v.uaf.history;
    (h.friend_stage, h.friend_outings_used, h.friend_badge_seen) = (Some(2), Some(3), true);
    v.uaf.before_restored_action = Some(Box::new(h.clone()));
    (h.friend_unlisted, h.friend_badge, h.last_turn_not_train) = (true, Some(true), Some(true));
    let (input, needs) = v.assemble_uaf_input(&cfg.races, rt.catalog.as_deref(), rt.card_db.as_ref(), Default::default()).unwrap();
    assert!(v.friend_unproven(26));
    let boards = v.history_cases(&input, &needs, rt.card_db.as_ref()).unwrap_or_else(|| panic!("{needs:?}"));
    let used: std::collections::BTreeSet<_> = boards.iter().map(|b| b.friend.outings_used).collect();
    assert_eq!(used.into_iter().collect::<Vec<_>>(), [3, 4]);
    assert_eq!(v.uaf.history.friend_outings_used, Some(3));
    assert!(!v.reading_plan(&needs.items, Some(26), Some(true)).outing);
    v.settle_friend(4);
    assert!(!v.friend_unproven(26));
    assert_eq!(v.uaf.history.friend_outings_used, Some(4));
}
