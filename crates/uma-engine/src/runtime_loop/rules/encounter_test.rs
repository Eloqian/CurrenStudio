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
