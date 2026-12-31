use super::*;

/// Only Ryoka's first joint training is unknown. A later sighting of the bond
/// resolves it, without a hypothetical result entering the career log.
#[test]
#[ignore = "needs the offline R9 installation and its CPU runtime"]
fn two_histories_for_an_unseen_first_meeting() {
    use crate::follow::{FollowPhase, FollowSession};
    let cfg = uma_core::AppConfig::default();
    let (solver, models) = installed_solver();
    let package = uma_brain::game_data::GameData::decode(&crate::runtime_tests::game_data_files()).unwrap();
    let mut rt = RuntimeController::from_config(&cfg);
    rt.catalog = Some(Arc::new(package.catalog));
    rt.card_db = Some(package.cards);
    let service = EngineService::new(cfg.clone());
    let mut p = crate::runtime_tests::proposal("follow-test");
    (p.scenario, p.max_turn, p.turn) = (ScenarioKind::Uaf, 78, 1);
    let game = service.commit_vision(p.clone()).unwrap();
    let mut controls = opening(&mut rt, &game,
        [(30188, 1), (30110, 1), (30178, 4), (30179, 3), (30154, 3), (30183, 4)],
        [&[2], &[], &[1, 5], &[3, 4], &[]]);
    p.turn = 2;
    let game = service.commit_vision(p).unwrap();
    let v = &mut rt.vision_tracker;
    let h = &mut v.uaf.history;
    h.sport_levels[10] = Some(7);
    h.sport_levels[14] = Some(5);
    h.sport_level_last_turn = [Some(2); 15];
    h.color_totals = [5, 5, 15].map(Some);
    (h.friend_stage, h.friend_badge, h.doubt.bond) = (None, Some(false), v.card_bonds[0].take());
    v.bundle.as_mut().unwrap().turn = 2;
    controls.hud_turn.as_mut().unwrap().turn = Some(2);
    let mut follow = FollowSession::default();
    for bond in [None, Some(39)] {
        rt.vision_tracker.card_bonds[0] = bond;
        let start = std::time::Instant::now();
        let reply = loop {
            let r = follow.observe(&mut rt, &game, SceneId::Training, &controls, &cfg, Some(&solver));
            if r.status.phase != FollowPhase::Searching { break r; }
            assert!(start.elapsed().as_secs() < 45);
            std::thread::yield_now();
        };
        let s = reply.status;
        assert_eq!(s.phase, FollowPhase::Ready, "{:?}", s.missing);
        assert_ne!(s.advice.is_some(), s.encounter_choices.is_some());
        assert_eq!(rt.vision_tracker.uaf.history.friend_stage, bond.map(|_| 1));
        assert_eq!(rt.vision_tracker.log.luck.is_empty(), bond.is_none());
        assert_eq!(reply.advice.is_none(), bond.is_none());
        if bond.is_none() {
            if let Some(a) = s.advice {
                assert!(a.reasons.iter().any(|r| r.code == "encounter_agrees"));
                assert!(a.options.is_empty());
            } else {
                let [a, b] = s.encounter_choices.unwrap();
                assert_ne!((&a.kind, a.slot, a.swaps), (&b.kind, b.slot, b.swaps));
            }
        }
    }
    drop(follow);
    drop(solver);
    let _ = std::fs::remove_dir_all(models);
}

/// The current board is visible, but the player joined after one or more tournaments.
fn joined_late(
    turn: u16, cfg: &uma_core::AppConfig,
) -> (RuntimeController, CommittedSnapshot, ObservedControls) {
    let package = uma_brain::game_data::GameData::decode(&crate::runtime_tests::game_data_files()).unwrap();
    let mut rt = RuntimeController::from_config(cfg);
    rt.catalog = Some(Arc::new(package.catalog));
    rt.card_db = Some(package.cards);
    let mut p = crate::runtime_tests::proposal("mid-career");
    (p.scenario, p.max_turn, p.turn) = (ScenarioKind::Uaf, 78, turn);
    let game = EngineService::new(cfg.clone()).commit_vision(p).unwrap();
    let mut controls = opening(&mut rt, &game,
        [(30188, 1), (30110, 1), (30178, 4), (30179, 3), (30154, 3), (30183, 4)],
        [&[2], &[], &[1, 5], &[3, 4], &[]]);
    controls.hud_turn.as_mut().unwrap().turn = Some(turn);
    let v = &mut rt.vision_tracker;
    // The opening fixture's original trainee has a mandatory race on turn 56.
    v.uma_id = Some(100201);
    v.started_from_turn1 = false;
    let board = v.bundle.as_mut().unwrap();
    board.turn = turn;
    let h = &mut v.uaf.history;
    let mut levels = [Some(12); 15];
    levels[3] = Some(9); // A known loss among the unknown results.
    if turn == 32 {
        // No first-turn observations and another outing companion owns the badge.
        v.zhong_ma_blue = None;
        v.card_bonds = [None; 9];
        v.deck_slots[1].as_mut().unwrap().card_id = Some(30137);
        h.friend_stage = None;
        h.friend_outings_used = None;
        h.friend_badge_seen = true;
        h.friend_badge = Some(true);
        h.friend_unlisted = true;
        h.last_turn_not_train = None;
        board.caps = [1720, 1505, 1523, 1513, 1302].map(Some);
    }
    if turn == 56 {
        v.zhong_ma_blue = None;
        board.caps = [1722, 1507, 1524, 1514, 1300].map(Some);
        levels = [Some(32); 15];
        levels[3] = Some(29);
        // A capped sport hides its gain. None of the other gains rules out rest,
        // so read_previous_turn cannot settle the previous action.
        levels[0] = Some(100);
        h.tile_level_gains = [None, Some(6), Some(6), Some(6), Some(6)];
        h.last_turn_not_train = None;
    }
    h.apply_sport_levels(turn, levels, true);
    h.sync_heat_and_buff([Some(false); 3], [Some(0); 3]);
    assert!(h.wins_lost(turn));
    (rt, game, controls)
}

fn late_advice(turn: u16, manual: bool) {
    use crate::follow::{FollowKind, FollowPhase, FollowSession};
    use uma_core::UafAction;
    let cfg = uma_core::AppConfig::default();
    let (mut rt, game, controls) = joined_late(turn, &cfg);
    let v = &rt.vision_tracker;
    let h = &v.uaf.history;
    let (wins, previous, blue) = (h.win_history, h.last_turn_not_train, v.zhong_ma_blue);
    let (input, _) = v.assemble_uaf_input(&cfg.races, rt.catalog.as_deref(), rt.card_db.as_ref(),
        crate::vision_career_uaf::UafProfile { trainee_id: None, goal: Some(&cfg.skill_prefs) }).unwrap();
    let (solver, models) = installed_solver();
    let mut follow = FollowSession::default();
    // A missing HUD number is still a reason to read the page before choosing.
    let pt = rt.vision_tracker.bundle.as_mut().unwrap().skill_pt.take();
    if manual {
        let read = follow.observe(&mut rt, &game, SceneId::Training, &controls, &cfg, Some(&solver));
        assert!(read.status.advice.is_none());
        assert!(read.status.missing.iter().any(|m| m.blocking && m.code == "skill_points"));
    } else {
        let (_, needs) = materialize_vision_solve(Some(&solver), &mut rt, &game, &cfg).unwrap();
        assert!(needs.items.iter().any(|m| m.blocking && m.code == "skill_points"));
        assert!(rt.vision_tracker.uaf.reading.decided.is_none());
    }
    rt.vision_tracker.bundle.as_mut().unwrap().skill_pt = pt;
    let start = std::time::Instant::now();
    loop {
        assert!(start.elapsed().as_secs() < 45, "T{turn} history comparison stalled");
        // A new publication of the same readings should not preempt the next search.
        rt.vision_tracker.bundle.as_mut().unwrap().input_rev += 1;
        if manual {
            let read = follow.observe(&mut rt, &game, SceneId::Training, &controls, &cfg, Some(&solver));
            let s = read.status;
            if s.phase != FollowPhase::Searching {
                assert_eq!(s.phase, FollowPhase::Ready, "T{turn}: {:?}", s.missing);
                let a = s.advice.unwrap();
                assert!(a.reasons.iter().any(|r| r.code == "history_comparison"));
                let mut legal = (0..UafAction::COUNT).filter_map(UafAction::from_index)
                    .filter(|&action| uma_brain::is_uaf_action_legal(&input, action));
                let swaps: Vec<_> = a.swaps.iter().map(|s| (s.from, s.to)).collect();
                assert!(legal.any(|action| match action {
                    UafAction::Train { slot, consultation } => a.slot == Some(usize::from(slot))
                        && consultation.atomic_steps() == swaps
                        && a.kind == if swaps.is_empty() { FollowKind::Train } else { FollowKind::Consult },
                    UafAction::Rest => a.kind == FollowKind::Rest,
                    UafAction::Outing => a.kind == FollowKind::Outing,
                    UafAction::Race => false,
                }), "{a:?}");
                break;
            }
        } else {
            let (status, needs) = materialize_vision_solve(Some(&solver), &mut rt, &game, &cfg).unwrap();
            if status.solver_tier != UAF_SEARCHING {
                assert_eq!(status.solver_tier, "uaf_history_comparison", "T{turn}: {:?}", needs.items);
                assert!(needs.complete(), "{:?}", needs.items);
                let chosen = rt.vision_tracker.uaf.reading.decided.as_ref().unwrap();
                assert_eq!(chosen.identity, game.identity);
                assert!(chosen.decision.forecast.is_none());
                assert_ne!(chosen.decision.action, UafAction::Race);
                assert!(uma_brain::is_uaf_action_legal(&input, chosen.decision.action));
                break;
            }
        }
        std::thread::yield_now();
    }
    let v = &rt.vision_tracker;
    assert_eq!(v.uaf.history.win_history, wins);
    if turn == 32 {
        assert_eq!(v.uaf.history.friend_stage, None);
        assert_eq!(v.uaf.history.friend_outings_used, None);
    } else {
        assert_eq!(v.uaf.history.last_turn_not_train, previous);
    }
    assert_eq!(v.zhong_ma_blue, blue);
    assert!(v.log.luck.is_empty());
    drop(follow);
    drop(solver);
    let _ = std::fs::remove_dir_all(models);
}

#[test]
#[ignore = "needs the offline R9 installation and its CPU runtime"]
fn mid_career_automatic_without_tournament_results() {
    late_advice(26, false);
}

#[test]
#[ignore = "needs the offline R9 installation and its CPU runtime"]
fn mid_career_follow_without_tournament_results() {
    late_advice(26, true);
}

#[test]
#[ignore = "needs the offline R9 installation and its CPU runtime"]
fn mid_career_automatic_after_inheritance_and_an_unseen_turn() {
    late_advice(56, false);
}

#[test]
#[ignore = "needs the offline R9 installation and its CPU runtime"]
fn mid_career_follow_after_inheritance_and_an_unseen_turn() {
    late_advice(56, true);
}

#[test]
fn a_cold_start_respects_known_losses_and_another_friends_badge() {
    let cfg = uma_core::AppConfig::default();
    for turn in [26, 32] {
        let (rt, _, _) = joined_late(turn, &cfg);
        let v = &rt.vision_tracker;
        let (input, needs) = v.assemble_uaf_input(&cfg.races, rt.catalog.as_deref(), rt.card_db.as_ref(),
            crate::vision_career_uaf::UafProfile { trainee_id: None, goal: Some(&cfg.skill_prefs) }).unwrap();
        let cases = v.history_cases(&input, &needs, rt.card_db.as_ref()).unwrap_or_else(|| panic!("{needs:?}"));
        for case in &cases {
            let wins = case.comp_color_wins[0].unwrap();
            assert!(wins[0] <= 4);
            if turn == 26 { assert!(wins.iter().sum::<u8>() >= 9); }
            assert!(case.unconfirmed_for_shared().is_empty());
        }
        if turn == 32 {
            assert!(cases.iter().any(|case| case.friend.stage == 0));
            assert!(cases.iter().any(|case| case.friend.stage == 1));
            assert!(cases.iter().any(|case| case.friend.outings_used == 5));
        }
    }
}

#[test]
#[ignore = "needs the offline R9 installation and its CPU runtime"]
fn mid_career_without_a_saved_friend_or_factors() {
    late_advice(32, false);
    late_advice(32, true);
}
