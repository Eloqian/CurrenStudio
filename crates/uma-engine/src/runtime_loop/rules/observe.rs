use super::*;

pub(in crate::runtime_loop) fn observe_and_propose_vision(
    committer: &std::sync::RwLock<crate::StateCommitter>,
    runtime: &std::sync::Mutex<crate::runtime_parity::state::RuntimeController>,
    prev_game: Option<&CommittedSnapshot>,
    epoch: uma_core::SourceEpoch,
    scenario: ScenarioKind,
    screen: &ScreenSnapshot,
    controls: &ObservedControls,
) -> bool {
    let scene = screen.scene;
    let mut hud = controls.hud_turn.clone();
    let inst_id = committer
        .read()
        .expect("committer rwlock poisoned")
        .instance_id()
        .to_owned();
    let (run_id, input_rev, locked_vital, observed_illness, conversion_ready, restored) = {
        let mut rt = runtime.lock().expect("runtime mutex poisoned");
        rt.check_career_scope(scene, controls);
        let hud_turn = controls.hud_turn.as_ref().and_then(|h| h.turn);
        let run_id = rt
            .vision_tracker
            .resolve_run_id(epoch, scenario, scene, hud_turn);
        if rt.vision_tracker.is_pending_rewind() {
            return false;
        }
        let restored = rt
            .vision_tracker
            .restore_checkpoint(&inst_id, scenario, scene, controls);
        crate::follow::end_turn(&mut rt, controls);
        rt.vision_tracker.observe_frame(&inst_id, epoch, &run_id, scenario, scene, controls);
        crate::follow::collect_training(&mut rt, scene, controls);
        rt.vision_tracker.trace_observation(screen, controls);
        let b = rt.vision_tracker.bundle.as_ref();
        // Commit the same five readings the solver and the checkpoint see.
        if let (Some(page), Some(board)) = (&mut hud, b)
            && matches!(scene, SceneId::CultivationLobby | SceneId::Training)
            && page.turn.is_none_or(|turn| turn == board.turn)
        {
            page.five_status = board.stats;
        }
        (
            run_id,
            b.map_or(0, |v| v.input_rev),
            b.and_then(|v| v.vital_pct_rounded()),
            b.and_then(|v| v.illness),
            b.is_some_and(|v| v.sweep_complete),
            restored,
        )
    };
    let input = crate::runtime_parity::state::VisionProposalInput {
        prev_game,
        epoch,
        run_id: &run_id,
        input_rev,
        scenario,
        scene,
        hud: hud.as_ref(),
        locked_vital,
        observed_illness,
        conversion_ready,
    };
    let committed = crate::runtime_parity::state::vision_state_proposal(input).and_then(|prop| {
        committer
            .write()
            .expect("committer rwlock poisoned")
            .commit(prop)
            .ok()
    });
    if let (Some(restored), Some(game)) = (restored, committed.as_ref().or(prev_game))
        && game.identity.run_id == run_id
        && game.identity.source_epoch == epoch
    {
        let mut rt = runtime.lock().expect("runtime mutex poisoned");
        if let Some(grades) = restored.grades {
            let trainee = rt.vision_tracker.uma_id;
            grades.rebind(&mut rt.aptitudes, &game.identity, trainee);
        }
        if game.scenario == uma_core::ScenarioKind::Uaf {
            let rt = &mut *rt;
            rt.vision_race.restore_uaf_race_history(game, &rt.vision_tracker.uaf.history);
        }
        if let Some(result) = restored.uaf_finish {
            rt.vision_race.restore_uaf_finish(game, result);
        }
        if let Some((race_id, grade)) = restored.entered_race {
            rt.vision_race.restore_entered_race(game, race_id, grade);
        }
    }
    committed.is_some()
}

#[test]
fn the_turn_keeps_its_stats_through_a_race_menu_flash_without_stopping() {
    use std::sync::{Mutex, RwLock};
    let rt = Mutex::new(crate::runtime_parity::state::RuntimeController::from_config(&Default::default()));
    let state = RwLock::new(crate::StateCommitter::new("test", uma_core::StateSource::Vision));
    let epoch = state.read().unwrap().current_epoch();
    let show = |frame_id, scene, turn, wit| {
        let prev = state.read().unwrap().latest().cloned();
        let screen = ScreenSnapshot { frame_id, scene, confidence: 1., stable: true };
        let controls = ObservedControls {
            hud_turn: Some(uma_vision::VisionTurnObservation {
                turn: Some(turn), five_status: [Some(843), Some(495), Some(671), Some(542), wit], ..Default::default()
            }),
            ..Default::default()
        };
        let changed = observe_and_propose_vision(&state, &rt, prev.as_ref(), epoch, ScenarioKind::Uaf, &screen, &controls);
        assert_eq!(changed, matches!(frame_id, 1 | 3 | 4 | 7 | 8), "frame {frame_id}");
        let committed = state.read().unwrap().latest().unwrap().clone();
        assert!(committed.fresh);
        assert_eq!((committed.scene, committed.turn), (scene, turn));
        let runtime = rt.lock().unwrap();
        let board = runtime.vision_tracker.turn_bundle(&committed).unwrap();
        assert_eq!(board.stats[4], committed.valid_five_status().map(|v| v[4]));
        assert_eq!(board.stats[4], runtime.vision_tracker.build_rule_turn().stats[4]);
        (board.stats[4], board.input_rev)
    };
    let lobby = SceneId::CultivationLobby;
    let initial = show(1, lobby, 48, Some(455));
    assert_eq!(initial.0, Some(455));
    assert_eq!(show(2, lobby, 48, Some(155)), initial);
    assert_eq!(show(3, SceneId::RaceEntry, 48, None).0, Some(455));
    assert_eq!(show(4, lobby, 48, Some(455)), initial);
    assert_eq!(show(5, lobby, 48, Some(455)), initial);
    // An actual correction can land on a later picture. A new turn needs no history.
    assert_eq!(show(6, lobby, 48, Some(458)), initial);
    assert_eq!(show(7, SceneId::Training, 48, Some(458)).0, Some(458));
    assert_eq!(show(8, lobby, 49, Some(481)).0, Some(481));
}
